//! Shared code for the fuzz targets: game generators and a brute-force oracle.
//!
//! Only permissa's own Rust code is fuzzed. `game.rs` and `fmt.rs` are included
//! by path, so Spot and the C++ shim are never built or called.

#[path = "../../src/fmt.rs"]
pub mod fmt;
#[path = "../../src/game.rs"]
pub mod game;

use arbitrary::{Arbitrary, Result, Unstructured};
use game::{Edge, GameData};

/// A state as the generator sees it, before it is turned into edges.
pub struct State {
    pub sys: bool,
    pub win: bool,
    /// For each valuation of the owner's propositions, the successor (an
    /// index into the states), or None if no edge carries that valuation.
    pub succ: Vec<Option<usize>>,
}

/// A split game with concrete valuations. The brute-force oracle reads the
/// valuation table; `Game::new` gets only the merged per-edge counts, as it
/// does from the shim.
pub struct Labelled {
    pub n_in: usize,
    pub n_out: usize,
    pub states: Vec<State>,
}

impl Labelled {
    /// A valid split game: state 0 is the initial environment state, and every
    /// edge goes to a state of the other owner.
    pub fn arbitrary(u: &mut Unstructured, max_bits: usize, max_states: usize) -> Result<Self> {
        let n_in = u.int_in_range(0..=max_bits)?;
        let n_out = u.int_in_range(0..=max_bits)?;
        let n = u.int_in_range(1..=max_states)?;
        let mut owners: Vec<(bool, bool)> = Vec::with_capacity(n);
        for i in 0..n {
            let sys = i > 0 && bool::arbitrary(u)?;
            owners.push((sys, bool::arbitrary(u)?));
        }
        let mut states = Vec::with_capacity(n);
        for &(sys, win) in &owners {
            let targets: Vec<usize> = (0..n).filter(|&t| owners[t].0 != sys).collect();
            let k = if sys { n_out } else { n_in };
            let mut succ = Vec::with_capacity(1 << k);
            for _ in 0..1usize << k {
                // Bias towards having an edge; a missing valuation ends the play.
                let has = !targets.is_empty() && u.ratio(7, 8)?;
                succ.push(if has {
                    Some(*u.choose(&targets)?)
                } else {
                    None
                });
            }
            states.push(State { sys, win, succ });
        }
        Ok(Labelled {
            n_in,
            n_out,
            states,
        })
    }

    /// The game as the shim would extract it: one edge per successor, whose
    /// count is the number of valuations leading there.
    pub fn data(&self) -> GameData {
        let mut edges = Vec::new();
        for (s, st) in self.states.iter().enumerate() {
            let mut dsts: Vec<usize> = st.succ.iter().flatten().copied().collect();
            dsts.sort_unstable();
            dsts.dedup();
            for t in dsts {
                let count = st.succ.iter().filter(|&&d| d == Some(t)).count();
                edges.push(Edge {
                    src: s as u32,
                    dst: t as u32,
                    count: count as f64,
                });
            }
        }
        GameData {
            n_in: self.n_in,
            n_out: self.n_out,
            init: 0,
            player: self.states.iter().map(|s| s.sys).collect(),
            winner: self.states.iter().map(|s| s.win).collect(),
            edges,
        }
    }

    /// Exact count of extendable depth-n prefixes for one side, by enumerating
    /// every prefix and every play it allows. Returns (good, total).
    ///
    /// A system prefix maps each input history of length 1..=n to an output.
    /// An environment prefix maps each output history of length 0..n to an
    /// input. A prefix is extendable when every play it allows visits only
    /// states won by its side for n rounds. A valuation with no edge loses for
    /// the system and wins for the environment, ending the play.
    pub fn brute(&self, n: usize, sys_side: bool) -> (u64, u64) {
        let (mine, theirs) = if sys_side {
            (1usize << self.n_out, 1usize << self.n_in)
        } else {
            (1usize << self.n_in, 1usize << self.n_out)
        };
        let lens: Vec<usize> = if sys_side {
            (1..=n).collect()
        } else {
            (0..n).collect()
        };
        // Index each history (a sequence of the other side's valuations).
        let mut offset = Vec::new();
        let mut decisions = 0usize;
        for &l in &lens {
            offset.push(decisions);
            decisions += theirs.pow(l as u32);
        }
        let hist_index = |h: &[usize]| -> usize {
            let pos = lens.iter().position(|&l| l == h.len()).unwrap();
            offset[pos] + h.iter().fold(0, |a, &v| a * theirs + v)
        };
        let total = (mine as u64).pow(decisions as u32);
        let win = |s: usize| self.states[s].win == sys_side;

        let mut good = 0u64;
        let mut prefix = vec![0usize; decisions];
        for code in 0..total {
            let mut c = code;
            for d in prefix.iter_mut() {
                *d = (c % mine as u64) as usize;
                c /= mine as u64;
            }
            let ok = (0..(theirs as u64).pow(n as u32)).all(|play| {
                let mut seq = vec![0usize; n];
                let mut p = play;
                for v in seq.iter_mut().rev() {
                    *v = (p % theirs as u64) as usize;
                    p /= theirs as u64;
                }
                self.survives(&seq, &prefix, &hist_index, sys_side, &win)
            });
            good += ok as u64;
        }
        (good, total)
    }

    fn survives(
        &self,
        seq: &[usize],
        prefix: &[usize],
        hist_index: &dyn Fn(&[usize]) -> usize,
        sys_side: bool,
        win: &dyn Fn(usize) -> bool,
    ) -> bool {
        let mut s = 0;
        if !win(s) {
            return false;
        }
        for r in 0..seq.len() {
            // Environment move, then system move.
            for env_turn in [true, false] {
                let v = if env_turn == sys_side {
                    seq[r]
                } else if sys_side {
                    prefix[hist_index(&seq[..=r])]
                } else {
                    prefix[hist_index(&seq[..r])]
                };
                match self.states[s].succ[v] {
                    None => return !sys_side,
                    Some(t) => s = t,
                }
                if !win(s) {
                    return false;
                }
            }
        }
        true
    }
}
