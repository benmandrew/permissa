# permissa

permissa measures how realisable a *linear temporal logic* (LTL) specification is by counting strategies. For each depth *n*, it counts the *strategy prefixes* of the system (controllers) and of the environment (counterstrategies) that extend to a winning strategy. It uses [Spot](https://spot.lre.epita.fr/) to build and solve the synthesis game.

## Build

Building needs Spot 2.12 or later, a C++20 compiler, and Rust. Point `PKG_CONFIG_PATH` at the directory that holds `libspot.pc`:

```console
$ PKG_CONFIG_PATH=$HOME/usr/lib/pkgconfig cargo install --path .
```

## Usage

Give one or more formulas, and the output propositions (`--outs`), the input propositions (`--ins`), or both:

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

| Column | Meaning |
|---|---|
| `log2 P` | log₂ of the probability that a uniformly random prefix extends to a winning strategy |
| `log2 count` | log₂ of the number of such prefixes |
| `free bits` | number of binary decisions in one prefix |
| `freedom` | `log2 count` / `free bits`, from 0 (one choice) to 1 (no constraint) |

Only the side that wins has finite values. The counts only see constraints that apply within *n* rounds, so an obligation such as `F g` never reduces them.

To compare variants of one specification, give both `--ins` and `--outs` in full, so that all variants are counted over the same propositions.

For scripts, use `--format tsv` or `--format json`. The exit status is 0 if every specification is realisable, 1 if any is unrealisable, and 2 on error. `permissa --help` lists every option, including those that print a man page and shell completions.

### Breaches

A *breach* is a point where the guarantees can no longer be met and the environment still wins. `--breach` measures how soon the environment can force one, which separates unrealisable specifications that have similar `env` rows. Write the specification as `A |- G`, or as `G` if it has no assumptions:

```console
$ permissa -f 'G(r1 -> X !r1) |- G(!(g1 & g2)) & G(r1 -> g1) & G(r2 -> g2)' --ins r1,r2 --outs g1,g2 --breach --last
```

This adds two rows per depth, and `log2 P` has a different meaning in each:

| Side | `log2 P` |
|---|---|
| `force` | log₂ of the share of environment prefixes that force a breach within *n* rounds, whatever the system does |
| `play` | log₂ of the probability that uniformly random inputs lead to a breach within *n* rounds, against the system that avoids it best |

### Games from `ltlsynt`

`--game` reads a game in *Hanoi Omega-Automata* (HOA) format. Turn off the output simplifications of `ltlsynt`, because they remove strategies and make the counts wrong:

```console
$ ltlsynt -f 'G(r -> F g)' --outs=g --polarity=no --global-equivalence=no --print-game-hoa \
    | permissa --game - -n 100 --last
```

## Test

`tests/brute.py` compares the binary with brute-force enumeration on small games. It needs a release build and Spot's Python bindings:

```console
$ PKG_CONFIG_PATH=$HOME/usr/lib/pkgconfig cargo build --release
$ PYTHONPATH=$HOME/usr/lib/python3.10/site-packages python3 tests/brute.py
```

The fuzz targets in `fuzz/` need [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) and a nightly toolchain, but not Spot:

```console
$ cd fuzz
$ cargo +nightly fuzz run --target x86_64-unknown-linux-gnu brute
```

## Licence

permissa links Spot and is licensed under the GPL, version 3 or later.
