//! Arbitrary data in place of the shim's output: `Game::new` must reject it
//! cleanly or accept a game that `rows` can count without panicking.
#![no_main]

use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use permissa_fuzz::game::{Edge, Game, GameData};

#[derive(Arbitrary, Debug)]
struct Input {
    n_in: u16,
    n_out: u16,
    init: u32,
    player: Vec<bool>,
    winner: Vec<bool>,
    edges: Vec<(u32, u32, f64)>,
    breached: Vec<bool>,
    depths: Vec<u16>,
}

fuzz_target!(|x: Input| {
    let data = GameData {
        n_in: x.n_in as usize,
        n_out: x.n_out as usize,
        init: x.init,
        player: x.player,
        winner: x.winner,
        edges: x
            .edges
            .into_iter()
            .map(|(src, dst, count)| Edge { src, dst, count })
            .collect(),
        breached: x.breached,
    };
    let Ok(g) = Game::new(&data) else { return };
    // Bound the work: count is O(depth * edges).
    let depths: Vec<usize> = x.depths.iter().map(|&d| d as usize % 512).collect();
    if let Ok(rows) = g.rows(&depths) {
        for r in rows {
            assert!(!r.log2_p.is_nan() && r.log2_p <= 1e-9, "{r:?}");
            assert!(r.free_bits.is_finite() || r.side == "play", "{r:?}");
        }
    }
});
