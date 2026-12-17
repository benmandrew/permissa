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
import random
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


# (assumptions, guarantees)
BREACH_SPECS = [
    ("1", "G(g <-> X r)"),
    ("1", "G(r -> g) & G(X r -> !g)"),
    ("G F !r", "G(r -> g) & G(!g)"),
    ("G(r -> X !r)", "G(r -> X g) & G(r -> X X !g) & G(r -> X X g)"),
    ("G F r", "G F g & F G !g"),
    ("1", "G(r -> F g)"),
    # Realisable, with a guarantee that is neither safety nor pure liveness.
    ("X r", "X r & F !g"),
    # Guarantees that no play meets: Spot's split adds a sink of its own.
    ("1", "r & !r"),
    ("r", "G(g) & !g"),
]


def brute_breach(a, c, n):
    """(share of env prefixes that force a breach, random-play chance), where a
    breach is decided on the history alone: the environment wins what is left
    of a -> c, and no continuation satisfies c."""
    g = spot.ltl_to_game(spot.formula(f"({a}) -> ({c})"), OUTS, spot.synthesis_info())
    spot.solve_game(g)
    winners = list(spot.get_state_winners(g))
    vals = [(r, o) for r in (0, 1) for o in (0, 1)]
    memo = {}

    def breach(h):
        if h not in memo:
            s, word = g.get_init_state_number(), []
            for r, o in h:
                word.append(f"{'X' * len(word)}({'' if r else '!'}r & {'' if o else '!'}g)")
                for v in ({"r": r}, {"g": o}):
                    # Propositions Spot dropped do not constrain the step.
                    v = {k: x for k, x in v.items()
                         if any(str(p) == k for p in g.ap())}
                    s = None if s is None else step(g, s, v)
            env = s is None or not winners[s]
            f = spot.formula("&".join([f"({c})"] + word))
            memo[h] = env and spot.translate(f).is_empty()
        return memo[h]

    def play(h):
        if breach(h):
            return 1.0
        if len(h) == n:
            return 0.0
        return sum(min(play(h + ((r, o),)) for o in (0, 1)) for r in (0, 1)) / 2

    def force(h):
        # Subtrees after different outputs are independent.
        if breach(h):
            return 1.0
        if len(h) == n:
            return 0.0
        return sum(force(h + ((r, 0),)) * force(h + ((r, 1),)) for r in (0, 1)) / 2

    return {"force": force(()), "play": play(())}


def tool_rows(binary, *args):
    out = subprocess.run([binary, *args, "--format", "tsv"], capture_output=True, text=True)
    if out.returncode not in (0, 1):
        sys.exit(f"{binary} failed on {args}: {out.stderr}")
    return list(csv.DictReader(io.StringIO(out.stdout), delimiter="\t"))


def check_breach(binary, specs, depth):
    failures = 0
    for a, c in specs:
        both = ["--ins", "r", "--outs", "g", "-n", str(depth)]
        rows = tool_rows(binary, "-f", f"{a} |- {c}", "--breach", *both)
        for n in range(1, depth + 1):
            want = brute_breach(a, c, n)
            for side in ("force", "play"):
                got = next(2 ** float(r["log2_p"]) for r in rows
                           if r["side"] == side and r["n"] == str(n))
                ok = abs(got - want[side]) < 1e-9
                failures += not ok
                print(f"{'OK' if ok else 'MISMATCH':8} {side} n={n} brute={want[side]} tool={got}  {a} |- {c}")
        # The two constructions must agree on the plain counts.
        plain = tool_rows(binary, "-f", f"({a}) -> ({c})", *both)
        key = lambda rs: [(r["side"], r["n"], r["log2_p"]) for r in rs if r["side"] in ("sys", "env")]
        ok = key(plain) == key(rows)
        failures += not ok
        print(f"{'OK' if ok else 'MISMATCH':8} sys/env rows with and without --breach  {a} |- {c}")
    return failures


def random_specs(count):
    """Reproducible (assumptions, guarantees) pairs over r and g."""
    rnd = random.Random(1)

    def formula(d):
        op = rnd.choice(["&", "|", "->", "<->", "X", "G", "F", "W", "R", "lit"]) if d else "lit"
        if op == "lit":
            return rnd.choice(["r", "g", "!r", "!g"])
        if op in "XGF":
            return f"{op}({formula(d - 1)})"
        return f"({formula(d - 1)}) {op} ({formula(d - 1)})"

    return [(rnd.choice(["1", formula(1), formula(2)]), f"({formula(2)}) & ({formula(2)})")
            for _ in range(count)]


def check_declared(binary):
    """Declared propositions count even where the formula never mentions them:
    one free output adds one free bit per input history, and a free input
    multiplies the histories."""
    def last(*args):
        return next(float(r["log2_p"]) for r in tool_rows(binary, *args, "-n", "1") if r["side"] == "sys")
    base = last("-f", "G(r -> g)", "--outs", "g")
    cases = [(last("-f", "G(r -> g)", "--ins", "r", "--outs", "g,h"), base),
             (last("-f", "G(r -> g)", "--ins", "r,q", "--outs", "g"), 2 * base),
             # Spot simplifies r away here, and it still counts.
             (last("-f", "G g & (r | !r | X r)", "--ins", "r", "--outs", "g"), -2.0)]
    failures = 0
    for got, want in cases:
        ok = abs(got - want) < 1e-9
        failures += not ok
        print(f"{'OK' if ok else 'MISMATCH':8} declared propositions: want {want}, got {got}")
    return failures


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
    failures += check_breach(binary, BREACH_SPECS, 3) + check_breach(binary, random_specs(150), 2)
    failures += check_declared(binary)
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
