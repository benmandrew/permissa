#include "permissa/src/shim.h"
#include "permissa/src/main.rs.h"

#include <algorithm>
#include <cmath>
#include <memory>
#include <regex>
#include <set>
#include <stdexcept>
#include <unordered_map>

#include <spot/parseaut/public.hh>
#include <spot/tl/apcollect.hh>
#include <spot/tl/parse.hh>
#include <spot/twaalgos/game.hh>
#include <spot/twaalgos/isdet.hh>
#include <spot/twaalgos/minimize.hh>
#include <spot/twaalgos/parity.hh>
#include <spot/twaalgos/product.hh>
#include <spot/twaalgos/sccfilter.hh>
#include <spot/twaalgos/synthesis.hh>
#include <spot/twaalgos/translate.hh>

static bool
is_regex(const std::string& p)
{
  return p.size() >= 2 && p.front() == '/' && p.back() == '/';
}

// As in ltlsynt: a pattern enclosed in slashes is a regular expression
// searched in the name; any other pattern is an exact name.
static bool
matches_any(const std::string& name, const rust::Vec<rust::String>& patterns)
{
  for (auto& rp : patterns)
    {
      std::string p(rp);
      if (is_regex(p))
        {
          std::regex re;
          try
            {
              re = std::regex(p.substr(1, p.size() - 2));
            }
          catch (const std::regex_error& e)
            {
              throw std::runtime_error("invalid regex " + p + ": " + e.what());
            }
          if (std::regex_search(name, re))
            return true;
        }
      else if (p == name)
        return true;
    }
  return false;
}

// Sort the propositions of f, and every proposition declared by name, into
// inputs and outputs. With one list, a proposition that does not match it goes
// to the other side. With both, each proposition must match exactly one.
static void
partition(spot::formula f, const rust::Vec<rust::String>& ins,
          const rust::Vec<rust::String>& outs, SpotGame& game)
{
  std::set<std::string> names;
  std::unique_ptr<spot::atomic_prop_set> aps(spot::atomic_prop_collect(f));
  for (const spot::formula& ap : *aps)
    names.insert(ap.ap_name());
  for (auto* list : {&ins, &outs})
    for (auto& p : *list)
      if (!is_regex(std::string(p)))
        names.insert(std::string(p));
  for (const std::string& name : names)
    {
      bool in = matches_any(name, ins), out = matches_any(name, outs);
      if (in && out)
        throw std::runtime_error(name + " is both an input and an output");
      if (!in && !out && !ins.empty() && !outs.empty())
        throw std::runtime_error(name + " is neither an input nor an output");
      (out || (!in && outs.empty()) ? game.outs : game.ins).push_back(name);
    }
}

std::unique_ptr<SpotGame>
game_from_ltl(rust::Str formula, const rust::Vec<rust::String>& ins,
              const rust::Vec<rust::String>& outs)
{
  spot::formula f = spot::parse_formula(std::string(formula));
  auto game = std::make_unique<SpotGame>();
  partition(f, ins, outs, *game);
  // ltl_to_game accepts only outputs that occur in the formula.
  std::vector<std::string> o;
  std::unique_ptr<spot::atomic_prop_set> aps(spot::atomic_prop_collect(f));
  for (const std::string& name : game->outs)
    if (aps->count(spot::formula::ap(name)))
      o.push_back(name);
  spot::synthesis_info si;
  game->g = spot::ltl_to_game(f, o, si);
  return game;
}

std::unique_ptr<SpotGame>
breach_game_from_ltl(rust::Str assumptions, rust::Str guarantees,
                     const rust::Vec<rust::String>& ins,
                     const rust::Vec<rust::String>& outs)
{
  spot::formula a = spot::parse_formula(std::string(assumptions));
  spot::formula c = spot::parse_formula(std::string(guarantees));
  spot::formula f = spot::formula::Implies(a, c);
  auto game = std::make_unique<SpotGame>();
  partition(spot::formula::And({a, c}), ins, outs, *game);

  auto dict = spot::make_bdd_dict();
  spot::translator tgame(dict);
  tgame.set_type(spot::postprocessor::Parity);
  tgame.set_pref(spot::postprocessor::Deterministic
                 | spot::postprocessor::Complete);
  auto spec = tgame.run(f);

  // The monitor accepts the prefixes that can still meet the guarantees, and
  // the sink collects the others. Asking the translator for a monitor is not
  // enough: for some liveness formulas it returns a Buchi automaton, whose
  // acceptance would then leak into the game.
  auto mon = spot::minimize_monitor(
      spot::scc_filter(spot::translator(dict).run(c)));
  if (!spot::is_deterministic(spec) || !spot::is_deterministic(mon)
      || !mon->acc().is_t())
    throw std::runtime_error("cannot build a deterministic breach game");
  unsigned n = mon->num_states();
  unsigned sink = mon->new_state();
  // With no edge at all, the guarantees contradict each other from the start.
  if (mon->out(mon->get_init_state_number()).begin()
      == mon->out(mon->get_init_state_number()).end())
    mon->set_init_state(sink);
  for (unsigned s = 0; s < n; ++s)
    {
      bdd covered = bddfalse;
      for (auto& e : mon->out(s))
        covered |= e.cond;
      if (covered != bddtrue)
        mon->new_edge(s, sink, !covered);
    }
  mon->new_edge(sink, sink, bddtrue);
  mon->prop_complete(true);

  auto prod = spot::product(spec, mon);
  auto* pairs = prod->get_named_prop<spot::product_states>("product-states");
  for (auto& p : *pairs)
    game->breached.push_back(p.second == sink);
  spot::change_parity_here(prod, spot::parity_kind_max, spot::parity_style_odd);
  spot::colorize_parity_here(prod, true);

  bdd vout = bddtrue;
  for (const spot::formula& ap : prod->ap())
    if (std::find(game->outs.begin(), game->outs.end(), ap.ap_name())
        != game->outs.end())
      vout &= bdd_ithvar(dict->varnum(ap));
  unsigned n0 = prod->num_states();
  game->g = spot::split_2step(prod, vout, true);
  // breached is indexed by the product's states, which the split keeps. It
  // adds system states after them and, where the product has no edge, a sink of
  // its own. No continuation from that sink meets a -> c, so none meets c.
  auto& players = spot::get_state_players(game->g);
  for (unsigned s = 0; s < n0; ++s)
    if (players[s])
      throw std::runtime_error("the split renumbered the breach game");
  for (unsigned s = n0; s < players.size(); ++s)
    game->breached.push_back(!players[s]);
  return game;
}

std::unique_ptr<SpotGame>
game_from_hoa(rust::Str path)
{
  auto pa = spot::parse_aut(std::string(path), spot::make_bdd_dict());
  if (pa->format_errors(std::cerr) || pa->aborted || !pa->aut)
    throw std::runtime_error("cannot read game from " + std::string(path));
  auto game = std::make_unique<SpotGame>();
  game->g = pa->aut;
  return game;
}

bool
solve(const SpotGame& game)
{
  return spot::solve_game(game.g);
}

// Share of valuations that satisfy b. bdd_satcountset() would do, but BuDDy
// caches its sub-counts relative to the number of variables, and they go stale
// when a later translation in the same process adds one.
static double
density(const bdd& b, std::unordered_map<int, double>& memo)
{
  if (b == bddtrue)
    return 1.0;
  if (b == bddfalse)
    return 0.0;
  if (auto it = memo.find(b.id()); it != memo.end())
    return it->second;
  double d = (density(bdd_low(b), memo) + density(bdd_high(b), memo)) / 2;
  memo.emplace(b.id(), d);
  return d;
}

GameData
extract(const SpotGame& game)
{
  const auto& g = game.g;
  GameData d;
  std::vector<std::string> ins = game.ins, outs = game.outs;
  if (ins.empty() && outs.empty())
    {
      outs = spot::get_synthesis_output_aps(g);
      for (const spot::formula& ap : g->ap())
        if (std::find(outs.begin(), outs.end(), ap.ap_name()) == outs.end())
          ins.push_back(ap.ap_name());
    }
  for (auto& n : ins)
    d.ins.push_back(rust::String(n));
  for (auto& n : outs)
    d.outs.push_back(rust::String(n));

  const auto& players = spot::get_state_players(g);
  const auto& winners = spot::get_state_winners(g);
  double all_in = std::exp2(ins.size()), all_out = std::exp2(outs.size());
  d.init = g->get_init_state_number();
  for (unsigned s = 0; s < g->num_states(); ++s)
    {
      d.player.push_back(players[s]);
      d.winner.push_back(winners[s]);
      // The edges keep their labels alive, so node numbers stay unique.
      std::unordered_map<int, double> memo;
      for (auto& e : g->out(s))
        d.edges.push_back(Edge{
            e.src, e.dst, density(e.cond, memo) * (players[s] ? all_out : all_in)});
    }
  for (bool b : game.breached)
    d.breached.push_back(b);
  return d;
}
