//! Valid split games with arbitrary winning regions: `Game::rows` must not
//! panic, and its numbers must obey invariants that hold for any game.
#![no_main]

use arbitrary::Unstructured;
use libfuzzer_sys::fuzz_target;
use permissa_fuzz::game::Game;
use permissa_fuzz::Labelled;

const EPS: f64 = 1e-9;

fn run(u: &mut Unstructured) -> arbitrary::Result<()> {
    let lab = Labelled::arbitrary(u, 4, 12)?;
    // Up to four increasing depths. Large depths reach the overflow check.
    let mut depths: Vec<usize> = Vec::new();
    for _ in 0..u.int_in_range(1..=4)? {
        let d = u.int_in_range(1..=300)?;
        depths.push(d);
    }
    depths.sort_unstable();
    depths.dedup();

    let data = lab.data();
    let g = Game::new(&data).expect("generated game is valid");
    assert_eq!(g.states(), data.player.len());
    assert_eq!(g.edges(), data.edges.len());
    let Ok(rows) = g.rows(&depths) else {
        // Refused only when the free bits overflow.
        let max = *depths.last().unwrap();
        assert!((lab.n_in.max(lab.n_out) * max) as f64 > 1000.0);
        return Ok(());
    };
    assert_eq!(rows.len(), 4 * depths.len());
    for side in ["sys", "env"] {
        let side_rows: Vec<_> = rows.iter().filter(|r| r.side == side).collect();
        let init_won = data.winner[0] == (side == "sys");
        let mut prev = 0.0_f64;
        for (r, &n) in side_rows.iter().zip(&depths) {
            assert_eq!(r.n, n);
            assert!(!r.log2_p.is_nan(), "{r:?}");
            assert!(r.log2_p <= EPS, "probability above 1: {r:?}");
            // A prefix extendable for n + 1 rounds is extendable for n.
            let tol = if prev.is_finite() {
                EPS * prev.abs().max(1.0)
            } else {
                0.0
            };
            assert!(r.log2_p <= prev + tol, "{r:?} after {prev}");
            prev = r.log2_p;
            if !init_won {
                assert_eq!(r.log2_p, f64::NEG_INFINITY, "{r:?}");
            }
            assert!(r.free_bits.is_finite() && r.free_bits >= 0.0, "{r:?}");
            assert_eq!(r.log2_count, r.log2_p + r.free_bits);
            if r.log2_count.is_finite() {
                // At least one prefix, and no more than all of them.
                let tol = EPS * r.free_bits.max(1.0);
                assert!(r.log2_count >= -tol, "{r:?}");
                assert!(r.log2_count <= r.free_bits + tol, "{r:?}");
            }
            if r.log2_count == f64::NEG_INFINITY || r.free_bits == 0.0 {
                assert!(r.freedom.is_nan(), "{r:?}");
            } else {
                assert!((-EPS..=1.0 + EPS).contains(&r.freedom), "{r:?}");
            }
        }
    }
    // The best system does at least as well as any other, and more rounds help
    // the environment.
    let of = |side: &str| -> Vec<f64> {
        let rows = rows.iter().filter(|r| r.side == side);
        rows.map(|r| r.log2_p).collect()
    };
    let (force, play) = (of("force"), of("play"));
    for p in [&force, &play] {
        assert!(p.iter().all(|&x| x <= EPS), "probability above 1: {p:?}");
        assert!(p.windows(2).all(|w| w[0] <= w[1] + EPS), "falls: {p:?}");
    }
    for (f, p) in force.iter().zip(&play) {
        assert!(*f <= p + EPS, "force {f} above play {p}");
    }
    Ok(())
}

fuzz_target!(|bytes: &[u8]| {
    let _ = run(&mut Unstructured::new(bytes));
});
