# permissa

permissa measures how realisable a *linear temporal logic* (LTL) specification is by counting strategies. For each depth *n*, it counts the *strategy prefixes* of the system (controllers) and of the environment (counterstrategies) that extend to a winning strategy. It uses [Spot](https://spot.lre.epita.fr/) to build and solve the synthesis game.

## Build

Building needs Spot 2.12 or later, a C++20 compiler, and Rust. Point `PKG_CONFIG_PATH` at the directory that holds `libspot.pc`:

```console
$ PKG_CONFIG_PATH=$HOME/usr/lib/pkgconfig cargo build --release
```

The binary is `target/release/permissa`.

## Usage

Give a formula and its output propositions. All other propositions are inputs.

```console
$ permissa -f 'G(r -> X g)' --outs g -n 4
inputs=r outputs=g states=6 realisable=True
side   n       log2 P   log2 count    free bits  freedom
sys    1            0            2            2        1
sys    2           -2            4            6   0.6667
sys    3           -6            8           14   0.5714
sys    4          -14           16           30   0.5333
env    1         -inf         -inf            1     -inf
...
```

To read a game in *Hanoi Omega-Automata* (HOA) format from `ltlsynt`, turn off its output simplifications. They keep a specification realisable but remove strategies, so the counts would be wrong:

```console
$ ltlsynt -f 'G(r -> F g)' --outs=g --polarity=no --global-equivalence=no --print-game-hoa \
    | permissa --game - -n 100 --last
```

| Option | Meaning |
|---|---|
| `-f`, `--formula` | LTL formula |
| `--game` | HOA game file, in place of `-f`; `-` reads stdin |
| `--outs` | comma-separated output propositions, needed with `-f` |
| `-n`, `--depth` | number of rounds (default 5) |
| `--last` | print only the row for depth *n* |
| `--time` | print the wall time of each stage to stderr |

## Output

| Column | Meaning |
|---|---|
| `log2 P` | log₂ of the probability that a uniformly random prefix extends to a winning strategy |
| `log2 count` | log₂ of the number of such prefixes |
| `free bits` | decision bits in one prefix: one output valuation per input history for `sys`, one input valuation per output history for `env` |
| `freedom` | `log2 count` / `free bits`, from 0 (one choice) to 1 (no constraint) |

Only the side that wins from the initial state has finite values.

## Test

`tests/brute.py` enumerates every prefix of small games and compares the result with the binary. It needs Spot's Python bindings:

```console
$ PYTHONPATH=$HOME/usr/lib/python3.10/site-packages python3 tests/brute.py
```

The counts only see constraints that bite within *n* rounds, so an obligation such as `F g` never reduces them. permissa links Spot and is licensed under the GPL, version 3 or later.
