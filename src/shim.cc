#include "permissa/src/shim.h"
#include "permissa/src/main.rs.h"

#include <algorithm>
#include <memory>
#include <regex>
#include <sstream>
#include <stdexcept>

#include <spot/parseaut/public.hh>
#include <spot/tl/apcollect.hh>
#include <spot/tl/parse.hh>
#include <spot/twaalgos/game.hh>
#include <spot/twaalgos/synthesis.hh>

// As in ltlsynt: a pattern enclosed in slashes is a regular expression
// searched in the name; any other pattern is an exact name.
static bool
matches_any(const std::string& name, const rust::Vec<rust::String>& patterns)
{
  for (auto& rp : patterns)
    {
      std::string p(rp);
      if (p.size() >= 2 && p.front() == '/' && p.back() == '/')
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

std::unique_ptr<SpotGame>
game_from_ltl(rust::Str formula, const rust::Vec<rust::String>& ins,
              const rust::Vec<rust::String>& outs)
{
  spot::formula f = spot::parse_formula(std::string(formula));
  // With --outs, matching propositions are outputs; with --ins, every
  // proposition that does not match is an output.
  std::unique_ptr<spot::atomic_prop_set> aps(spot::atomic_prop_collect(f));
  std::vector<std::string> o;
  for (const spot::formula& ap : *aps)
    {
      const std::string& name = ap.ap_name();
      if (outs.empty() ? !matches_any(name, ins) : matches_any(name, outs))
        o.push_back(name);
    }
  spot::synthesis_info si;
  return std::make_unique<SpotGame>(SpotGame{spot::ltl_to_game(f, o, si)});
}

std::unique_ptr<SpotGame>
game_from_hoa(rust::Str path)
{
  auto pa = spot::parse_aut(std::string(path), spot::make_bdd_dict());
  if (pa->format_errors(std::cerr) || pa->aborted || !pa->aut)
    throw std::runtime_error("cannot read game from " + std::string(path));
  return std::make_unique<SpotGame>(SpotGame{pa->aut});
}

bool
solve(const SpotGame& game)
{
  return spot::solve_game(game.g);
}

GameData
extract(const SpotGame& game)
{
  const auto& g = game.g;
  GameData d;
  std::vector<std::string> outs = spot::get_synthesis_output_aps(g);
  auto is_out = [&](const std::string& n) {
    return std::find(outs.begin(), outs.end(), n) != outs.end();
  };

  // Variable sets for counting valuations of input and output labels.
  bdd vin = bddtrue, vout = bddtrue;
  for (const spot::formula& ap : g->ap())
    {
      bdd v = bdd_ithvar(g->get_dict()->varnum(ap));
      if (is_out(ap.ap_name()))
        {
          vout &= v;
          d.outs.push_back(rust::String(ap.ap_name()));
        }
      else
        {
          vin &= v;
          d.ins.push_back(rust::String(ap.ap_name()));
        }
    }

  const auto& players = spot::get_state_players(g);
  const auto& winners = spot::get_state_winners(g);
  d.init = g->get_init_state_number();
  for (unsigned s = 0; s < g->num_states(); ++s)
    {
      d.player.push_back(players[s]);
      d.winner.push_back(winners[s]);
      const bdd& vs = players[s] ? vout : vin;
      for (auto& e : g->out(s))
        d.edges.push_back(Edge{e.src, e.dst, bdd_satcountset(e.cond, vs)});
    }
  return d;
}
