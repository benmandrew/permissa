# permissa

Rust CLI that counts depth-n controller and counterstrategy prefixes of LTL synthesis games. Spot is called through a `cxx` C++ shim. Usage is in `README.md`.

## Layout

- `src/shim.h`, `src/shim.cc`: stages 1–3. Build the game (`ltl_to_game` or `parse_aut`), solve it (`solve_game`), and extract owners, winners, and per-edge valuation counts (`bdd_satcountset`).
- `src/game.rs`: stage 4 (the count), in plain Rust with no `cxx` types. `Game::new` validates the shim's data.
- `src/fmt.rs`: number and TSV-field formatting.
- `src/main.rs`: `cxx` bridge and the `clap` CLI, including `--man` (`clap_mangen`) and `--completions` (`clap_complete`).
- `build.rs`: finds Spot with pkg-config and embeds an rpath.
- `tests/brute.py`: brute-force check of the binary, using Spot's Python bindings.
- `fuzz/`: `cargo-fuzz` targets. They include `src/game.rs` and `src/fmt.rs` by path and must never depend on `permissa`, Spot, or the shim.

## Build and test

```
PKG_CONFIG_PATH=$HOME/usr/lib/pkgconfig cargo build --release
PYTHONPATH=$HOME/usr/lib/python3.10/site-packages python3 tests/brute.py
```

Run `tests/brute.py` after any change to the count or to the output format.

## Constraints

- Only plain data crosses the FFI boundary. Keep Spot and BuDDy types out of Rust.
- Spot 2.12 or later and C++20. The crate is GPL-3.0-or-later because it links Spot.
- Semantics:
  - A prefix counts when every play it allows stays in its side's winning region for n rounds. This is exact because parity objectives are prefix-independent.
  - A valuation with no edge violates the spec: the system loses and the environment wins.
  - `--breach` builds its own game: the deterministic parity automaton of A -> G times a monitor of G, split afterwards. `breached` marks the states where the monitor has failed, and the sinks that Spot's split adds. Build the monitor with `minimize_monitor`: the translator's `Monitor` type returns a Büchi automaton for some liveness formulas.
  - `ltlsynt` can answer `UNREALIZABLE` where permissa answers realisable, when the system wins by making the assumptions fail. `ltlsynt --decompose=no` agrees with permissa there.
  - A breach also needs the environment to win, so it cannot come from breaking A.
  - `force` and `play` never rise when G weakens or A strengthens. This holds per side, not for an arbitrary weakening of A -> G.
- Propositions are counted from the declared lists and the formula, not from the game, because Spot can simplify a proposition away. Scaling is in `extract`.
- Do not use `bdd_satcountset`: BuDDy's cached sub-counts go stale when a later translation in the same process adds a variable.
- The game must be a deterministic split game, with disjoint edge labels at each state. `Game::new` rejects any other game.
- Counts are doubly exponential in n, so all arithmetic is log₂ `f64`. The free-bit total overflows near |I|·n ≈ 1000.
- CLI conventions:
  - Data goes to stdout. Errors and `--time` go to stderr.
  - The exit status follows `ltlsynt`: 0 if all specs are realisable, 1 if any is unrealisable, 2 on error. An error on one spec does not stop the run.
  - `-F` streams: each formula is processed and printed as its line arrives.
  - `SIGPIPE` is reset to its default, so a closed pipe ends the process with status 141.
  - `--ins` and `--outs` follow `ltlsynt`: `/RE/` is a regex. The shim (`matches_any`) splits the propositions.
  - Overflow is an error: `analyse` refuses any depth whose free-bit total is not finite.
  - `--format table` is for people and may change. `tsv` and `json` are stable interfaces with full-precision numbers.
- `tests/brute.py` parses `--format tsv --last`. Keep the two in step.
- Games from `ltlsynt` need `--polarity=no --global-equivalence=no`. Its default simplifications keep realisability but remove strategies.
- Known limitation: liveness obligations (`F g`) never reduce counts at finite depth. A planned fix is to count over a bounded-synthesis safety game.

## Conventions

- Plain English, British spelling.
- Run `cargo fmt` before committing.
- `cargo clippy --all-targets -- -D warnings` must pass. `Cargo.toml` enables `pedantic` and `nursery`.
