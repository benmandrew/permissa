// Narrow C++ interface to Spot. No Spot or BuDDy type crosses into Rust:
// the game is opaque, and extract() flattens it into plain vectors.
#pragma once
#include <memory>

#include "rust/cxx.h"
#include <spot/twa/twagraph.hh>

struct GameData;

struct SpotGame {
  spot::twa_graph_ptr g;
};

// Stage 1: build the split parity game for an LTL formula (as ltlsynt does).
// Exactly one of ins and outs is non-empty; see matches_any() for patterns.
std::unique_ptr<SpotGame> game_from_ltl(rust::Str formula,
                                        const rust::Vec<rust::String>& ins,
                                        const rust::Vec<rust::String>& outs);
// Stage 1 (alternative): read a game, e.g. from ltlsynt --print-game-hoa.
std::unique_ptr<SpotGame> game_from_hoa(rust::Str path);
// Stage 2: solve the game. Returns true when the system wins from the start.
bool solve(const SpotGame& game);
// Stage 3: owners, winners, and edges with valuation counts.
GameData extract(const SpotGame& game);
