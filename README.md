# permissa

permissa measures how realisable a *linear temporal logic* (LTL) specification is by counting strategies. For each depth *n*, it counts the *strategy prefixes* of the system (controllers) and of the environment (counterstrategies) that extend to a winning strategy. It uses [Spot](https://spot.lre.epita.fr/) to build and solve the synthesis game.

## Build

Building needs Spot 2.12 or later, a C++20 compiler, and Rust. Point `PKG_CONFIG_PATH` at the directory that holds `libspot.pc`:

```console
$ PKG_CONFIG_PATH=$HOME/usr/lib/pkgconfig cargo build --release
```

The binary is `target/release/permissa`. To install it in `~/.cargo/bin`, with a man page and shell completions:

```console
$ PKG_CONFIG_PATH=$HOME/usr/lib/pkgconfig cargo install --path .
$ permissa --man > ~/.local/share/man/man1/permissa.1
$ permissa --completions bash > ~/.local/share/bash-completion/completions/permissa
```

`--completions` also accepts `zsh`, `fish`, `elvish`, and `powershell`.

## Usage

Give one or more formulas, and either the output propositions (`--outs`) or the input propositions (`--ins`). As in `ltlsynt`, a proposition written `/RE/` is a regular expression, so `--outs=/^g/` makes every proposition starting with `g` an output.

Every proposition declared by name counts, even if no formula mentions it. To compare variants of one specification, give both lists in full, so that all variants are counted over the same propositions. With both lists, a proposition that matches neither is an error.

```console
$ permissa -f 'G(r -> X g)' --outs g -n 4
spec: G(r -> X g)
inputs=r outputs=g states=6 realisable=true
side   n       log2 P   log2 count    free bits  freedom
sys    1            0            2            2        1
sys    2           -2            4            6   0.6667
sys    3           -6            8           14   0.5714
sys    4          -14           16           30   0.5333
env    1         -inf         -inf            1      nan
...
```

For scripts, `--format tsv` prints one header row and full-precision values, and `--format json` prints one JSON object per specification:

```console
$ permissa -f 'G(r -> X g)' -f 'G(g <-> X r)' --outs g -n 4 --last --format tsv
spec	side	n	log2_p	log2_count	free_bits	freedom
G(r -> X g)	sys	4	-14	16	30	0.5333333333333333
G(r -> X g)	env	4	-inf	-inf	15	nan
G(g <-> X r)	sys	4	-inf	-inf	30	nan
G(g <-> X r)	env	4	0	15	15	1
```

### Breach rows

On most unrealisable specifications the `env` rows say little: the environment can put off its win, so nearly every prefix extends to a winning strategy. `--breach` adds two measures of how soon it can win. A *breach* is a point where the guarantees can no longer be met and the environment still wins, so it has not given up its own assumptions to get there. Write the specification as `A |- G`, or as `G` if it has no assumptions:

```console
$ permissa -f 'G(r1 -> X !r1) |- G(!(g1 & g2)) & G(r1 -> g1) & G(r2 -> g2)' --ins r1,r2 --outs g1,g2 --breach --last
spec: G(r1 -> X !r1) |- G(!(g1 & g2)) & G(r1 -> g1) & G(r2 -> g2)
inputs=r1,r2 outputs=g1,g2 states=17 realisable=false
side   n       log2 P   log2 count    free bits  freedom
sys    5         -inf         -inf         2728      nan
env    5       -64.74        617.3          682   0.9051
force   5       -1.394        680.6          682    0.998
play   5      -0.8003          nan          nan      nan
```

| Side | `log2_p` |
|---|---|
| `force` | log₂ of the share of environment prefixes that force a breach within *n* rounds, whatever the system does |
| `play` | log₂ of the probability that uniformly random inputs lead to a breach within *n* rounds, against the system that avoids it best |

Both fall, or stay equal, when a guarantee is weakened or an assumption is strengthened, and both probabilities are 0 (`-inf`) on a realisable specification. They are also 0 on an unrealisable one where no breach can be forced in *n* rounds, such as a conflict between liveness obligations. A `play` row has no count, so its other columns are `nan`.

To read a game in *Hanoi Omega-Automata* (HOA) format from `ltlsynt`, turn off its output simplifications. They keep a specification realisable but remove strategies, so the counts would be wrong:

```console
$ ltlsynt -f 'G(r -> F g)' --outs=g --polarity=no --global-equivalence=no --print-game-hoa \
    | permissa --game - -n 100 --last
```

| Option | Meaning |
|---|---|
| `-f`, `--formula` | LTL formula (repeatable) |
| `-F`, `--file` | file of formulas, one per line; `-` reads stdin (repeatable) |
| `--game` | HOA game file; `-` reads stdin (repeatable) |
| `--ins` | comma-separated input propositions; without `--outs`, all others are outputs |
| `--outs` | comma-separated output propositions; without `--ins`, all others are inputs |
| `-n`, `--depth` | one value *N* prints depths 1 to *N* (default 5); a list such as `10,100,1000` prints only those depths |
| `--breach` | add the `force` and `play` rows; formulas are written `A \|- G` |
| `--last` | print only the rows for the largest depth |
| `--format` | `table` (default), `tsv`, or `json` |
| `--time` | print the wall time of each stage to stderr |
| `--man` | print the man page |
| `--completions` | print a shell completion script |

## Output

| Column | Meaning |
|---|---|
| `log2_p` | log₂ of the probability that a uniformly random prefix extends to a winning strategy |
| `log2_count` | log₂ of the number of such prefixes |
| `free_bits` | decision bits in one prefix: one output valuation per input history for `sys`, one input valuation per output history for `env` |
| `freedom` | `log2_count` / `free_bits`, from 0 (one choice) to 1 (no constraint) |

Only the side that wins from the initial state has finite values. The other side has `-inf` counts and `nan` freedom, which JSON writes as `null`.

The exit status follows `ltlsynt`: 0 if every specification is realisable, 1 if any is unrealisable, and 2 on error. permissa reports an error on one specification and carries on with the rest. Counts past about |I|·*n* = 1000 do not fit in a 64-bit float, and permissa reports an error instead of printing them.

## Test

`tests/brute.py` enumerates every prefix of small games and compares the result with the binary. It checks the breach rows against LTL emptiness on each history, for fixed and random specifications. It needs Spot's Python bindings:

```console
$ PYTHONPATH=$HOME/usr/lib/python3.10/site-packages python3 tests/brute.py
```

The *fuzz targets* in `fuzz/` test the count and the output formatting with [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz). They include `src/game.rs` and `src/fmt.rs` by path and never build or call Spot, so every crash they find is in permissa. They need a nightly toolchain:

```console
$ cd fuzz
$ cargo +nightly fuzz run --target x86_64-unknown-linux-gnu brute -- -max_total_time=60
```

| Target | Input | Check |
| --- | --- | --- |
| `game` | Valid split games with arbitrary winning regions | Bounds and monotonicity of every row |
| `game_raw` | Arbitrary data in place of the shim's output | `Game::new` rejects it or `rows` counts it, with no panic |
| `brute` | Games with at most one input and one output | `Game::count` and `Game::breach` equal brute-force enumeration up to depth 3 |
| `fmt` | Arbitrary `f64` values and strings | `fmt_full` reads back exactly; `fmt_g` matches C's `%.4g` |

Drop `--target` if your `cargo-fuzz` was built for the GNU target; a build for musl selects musl by default, which the sanitisers do not support.

The counts only see constraints that bite within *n* rounds, so an obligation such as `F g` never reduces them. permissa links Spot and is licensed under the GPL, version 3 or later.
