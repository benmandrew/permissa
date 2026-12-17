// Narrow C++ interface to Spot. No Spot or BuDDy type crosses into Rust:
// the game is opaque, and extract() flattens it into plain vectors.
#pragma once
#include <memory>
#include <string>
#include <vector>

#include "rust/cxx.h"
#include <spot/twa/twagraph.hh>

struct GameData;

struct SpotGame {
  spot::twa_graph_ptr g;
  // The propositions to count over, which can include some that Spot dropped
  // from the game. Both are empty for a game read from HOA.
  std::vector<std::string> ins, outs;
  // For the states of a breach game: the guarantees can no longer be met.
  // Empty for any other game.
  std::vector<bool> breached;
};

// Stage 1: build the split parity game for an LTL formula (as ltlsynt does).
// At least one of ins and outs is non-empty; see partition() for patterns.
std::unique_ptr<SpotGame> game_from_ltl(rust::Str formula,
                                        const rust::Vec<rust::String>& ins,
                                        const rust::Vec<rust::String>& outs);
// Stage 1 (alternative): the game of assumptions -> guarantees, whose states
// also record whether the guarantees have been irreparably violated.
std::unique_ptr<SpotGame>
breach_game_from_ltl(rust::Str assumptions, rust::Str guarantees,
                     const rust::Vec<rust::String>& ins,
                     const rust::Vec<rust::String>& outs);
// Stage 1 (alternative): read a game, e.g. from ltlsynt --print-game-hoa.
std::unique_ptr<SpotGame> game_from_hoa(rust::Str path);
// Stage 2: solve the game. Returns true when the system wins from the start.
bool solve(const SpotGame& game);
// Stage 3: owners, winners, and edges with valuation counts.
GameData extract(const SpotGame& game);
