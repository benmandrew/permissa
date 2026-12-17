#!/usr/bin/env python3
"""Brute-force check of the permissa binary.

Enumerates every depth-n strategy prefix of both players on small specs,
simulates each one on the game built by Spot's Python bindings, and compares
the number of extendable prefixes with the binary's `log2_count` column.

Feasible only for one input, one output and n <= 2.
Usage: tests/brute.py [path/to/permissa]   (default: target/release/permissa)
Needs Spot's Python bindings on PYTHONPATH.
"""

import csv
import io
import itertools
import subprocess
import sys

import buddy
import spot

SPECS = [
    "G(r -> F g)",
    "G(r -> X g)",
    "G(r <-> g)",
    "G(r -> g) && G(!r -> !g) && G F g",
    "G(g <-> X r)",
]
INS, OUTS = ["r"], ["g"]


def valuations(names):
    for bits in itertools.product([False, True], repeat=len(names)):
        yield dict(zip(names, bits))


def step(g, s, val):
    """Successor of state s under valuation val, or None if no edge matches."""
    d = g.get_dict()
    cube = buddy.bddtrue
    for n, b in val.items():
        v = buddy.bdd_ithvar(d.varnum(spot.formula.ap(n)))
        cube &= v if b else buddy.bdd_not(v)
    for e in g.out(s):
        if (e.cond & cube) != buddy.bddfalse:
            return e.dst
    return None


def brute_count(g, winners, n, side):
    me = side == "sys"
    win = lambda s: s is not None and winners[s] == me
    mine, theirs = (OUTS, INS) if me else (INS, OUTS)
    myvals, thvals = list(valuations(mine)), list(valuations(theirs))
    # histories on which the counted side decides
    ks = range(1, n + 1) if me else range(0, n)
    hists = [h for k in ks for h in itertools.product(range(len(thvals)), repeat=k)]

    good = 0
    for choice in itertools.product(range(len(myvals)), repeat=len(hists)):
        strat = dict(zip(hists, choice))

        def ok(s, h, depth):
            if not win(s):
                return False
            if depth == n:
                return True
            if me:
                for j, iv in enumerate(thvals):
                    u = step(g, s, iv)
                    if not win(u):
                        return False
                    if not ok(step(g, u, myvals[strat[h + (j,)]]), h + (j,), depth + 1):
                        return False
                return True
            u = step(g, s, myvals[strat[h]])
            if u is None:
                return True  # spec violated: environment wins
            if not win(u):
                return False
            for j, ov in enumerate(thvals):
                t = step(g, u, ov)
                if t is not None and not ok(t, h + (j,), depth + 1):
                    return False
            return True

        good += ok(g.get_init_state_number(), (), 0)
    return good


def tool_count(binary, f, n):
    """Map side -> exact count, read from the binary's TSV log2_count column."""
    out = subprocess.run(
        [binary, "-f", f, "--outs", ",".join(OUTS), "-n", str(n), "--last", "--format", "tsv"],
        capture_output=True, text=True)
    if out.returncode not in (0, 1):  # 1 = unrealisable
        sys.exit(f"{binary} failed on {f}: {out.stderr}")
    rows = list(csv.DictReader(io.StringIO(out.stdout), delimiter="\t"))
    return {r["side"]: 0 if r["log2_count"] == "-inf" else round(2 ** float(r["log2_count"]))
            for r in rows}


def main():
    binary = sys.argv[1] if len(sys.argv) > 1 else "target/release/permissa"
    failures = 0
    for f in SPECS:
        g = spot.ltl_to_game(spot.formula(f), OUTS, spot.synthesis_info())
        spot.solve_game(g)
        winners = list(spot.get_state_winners(g))
        for n in (1, 2):
            tool = tool_count(binary, f, n)
            for side in ("sys", "env"):
                b = brute_count(g, winners, n, side)
                status = "OK" if b == tool[side] else "MISMATCH"
                failures += status != "OK"
                print(f"{status:8} {side} n={n} brute={b} tool={tool[side]}  {f}")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
