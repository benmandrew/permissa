//! Differential test: `Game::count` and `Game::breach` against brute-force enumeration of every
//! prefix, on games with at most one input and one output proposition.
#![no_main]

use arbitrary::Unstructured;
use libfuzzer_sys::fuzz_target;
use permissa_fuzz::game::{Breach, Game, Side};
use permissa_fuzz::Labelled;

fn run(u: &mut Unstructured) -> arbitrary::Result<()> {
    let lab = Labelled::arbitrary(u, 1, 6)?;
    let depth = u.int_in_range(1..=3)?;
    let g = Game::new(&lab.data()).expect("generated game is valid");
    for (side, sys_side) in [(Side::Sys, true), (Side::Env, false)] {
        let ps = g.count(depth, side);
        for n in 1..=depth {
            let (good, total) = lab.brute(n, sys_side);
            let want = (good as f64 / total as f64).log2();
            let got = ps[n - 1];
            let close = got == want || (got - want).abs() <= 1e-9 * want.abs().max(1.0);
            assert!(
                close,
                "{side:?} n={n}: count gives log2 P = {got}, brute force gives \
                 {good}/{total} (log2 {want})"
            );
        }
    }
    let (force, play) = (
        g.breach(depth, Breach::Force),
        g.breach(depth, Breach::Play),
    );
    for n in 1..=depth {
        let (good, total) = lab.brute_force(n);
        let wants = [good as f64 / total as f64, lab.brute_play(0, n)];
        for (got, want) in [force[n - 1], play[n - 1]].into_iter().zip(wants) {
            assert!(
                (got.exp2() - want).abs() <= 1e-9,
                "breach n={n}: got {}, brute force gives {want}",
                got.exp2()
            );
        }
    }
    Ok(())
}

fuzz_target!(|bytes: &[u8]| {
    let _ = run(&mut Unstructured::new(bytes));
});
