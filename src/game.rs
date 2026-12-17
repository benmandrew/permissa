//! Stage 4: count extendable prefixes on an extracted game.
//!
//! This module uses only plain data, with no `cxx` or Spot types, so that the
//! fuzz targets in `fuzz/` can include it without building the shim.

const NEG_INF: f64 = f64::NEG_INFINITY;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Sys,
    Env,
}

/// How the environment's chance of forcing a breach is measured.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Breach {
    /// Share of environment prefixes that force a breach against every system.
    Force,
    /// Chance that uniformly random environment moves lead to a breach against
    /// the system that avoids it best.
    Play,
}

pub struct Edge {
    pub src: u32,
    pub dst: u32,
    /// Number of input (environment state) or output (system state) valuations.
    pub count: f64,
}

/// A game as the shim extracts it.
pub struct GameData {
    pub n_in: usize,
    pub n_out: usize,
    pub init: u32,
    /// true = system-owned state
    pub player: Vec<bool>,
    /// true = system wins from this state
    pub winner: Vec<bool>,
    pub edges: Vec<Edge>,
    /// true = the guarantees can no longer be met; empty outside breach games
    pub breached: Vec<bool>,
}

/// Game in compressed adjacency form.
pub struct Game {
    pub n_in: usize,
    pub n_out: usize,
    init: usize,
    player: Vec<bool>,
    winner: Vec<bool>,
    /// edges of state s are succ[off[s]..off[s+1]] as (count, dst)
    off: Vec<usize>,
    succ: Vec<(f64, usize)>,
    /// valuations with no edge, per state
    missing: Vec<f64>,
    /// empty outside breach games
    breached: Vec<bool>,
}

#[derive(Debug)]
pub struct Row {
    pub side: &'static str,
    pub n: usize,
    pub log2_p: f64,
    pub log2_count: f64,
    pub free_bits: f64,
    pub freedom: f64,
}

impl Game {
    /// Check that `d` is a deterministic split game and convert it.
    pub fn new(d: &GameData) -> Result<Self, String> {
        let n = d.player.len();
        let (n_in, n_out) = (d.n_in, d.n_out);
        if d.winner.len() != n {
            return Err(format!(
                "{n} states but {} winners; game is not solved",
                d.winner.len()
            ));
        }
        if !d.breached.is_empty() && d.breached.len() != n {
            return Err(format!("{n} states but {} breach flags", d.breached.len()));
        }
        if d.init as usize >= n {
            return Err(format!("initial state {} does not exist", d.init));
        }
        if d.player[d.init as usize] {
            return Err("initial state is owned by the system; game is not split".into());
        }
        for k in [n_in, n_out] {
            if !(k as f64).exp2().is_finite() {
                return Err(format!("{k} propositions: too many to count valuations"));
            }
        }
        let mut off = vec![0usize; n + 1];
        for e in &d.edges {
            let (s, t) = (e.src as usize, e.dst as usize);
            if s >= n || t >= n {
                return Err(format!("edge {s} -> {t}: state does not exist"));
            }
            if d.player[s] == d.player[t] {
                return Err(format!(
                    "edge {s} -> {t}: same owner at both ends; game is not split"
                ));
            }
            if !(e.count.is_finite() && e.count >= 0.0) {
                return Err(format!("edge {s} -> {t}: bad valuation count {}", e.count));
            }
            off[s + 1] += 1;
        }
        for s in 0..n {
            off[s + 1] += off[s];
        }
        let mut fill = off.clone();
        let mut succ = vec![(0.0, 0usize); d.edges.len()];
        for e in &d.edges {
            let s = e.src as usize;
            succ[fill[s]] = (e.count, e.dst as usize);
            fill[s] += 1;
        }
        let mut missing = vec![0.0; n];
        for s in 0..n {
            let k = if d.player[s] { n_out } else { n_in };
            let total: f64 = succ[off[s]..off[s + 1]].iter().map(|&(c, _)| c).sum();
            let all = (k as f64).exp2();
            if total > all * (1.0 + 1e-9) {
                return Err(format!(
                    "state {s}: edge labels overlap; game is not deterministic"
                ));
            }
            missing[s] = (all - total).max(0.0);
        }
        Ok(Self {
            n_in,
            n_out,
            init: d.init as usize,
            player: d.player.clone(),
            winner: d.winner.clone(),
            off,
            succ,
            missing,
            breached: d.breached.clone(),
        })
    }

    pub const fn states(&self) -> usize {
        self.player.len()
    }

    pub const fn edges(&self) -> usize {
        self.succ.len()
    }

    /// Rows for both sides at each depth in `depths` (increasing, all >= 1).
    /// Refuses depths whose counts overflow f64.
    pub fn rows(&self, depths: &[usize]) -> Result<Vec<Row>, String> {
        let Some(&max) = depths.last() else {
            return Ok(Vec::new());
        };
        if depths[0] == 0 || depths.windows(2).any(|w| w[0] >= w[1]) {
            return Err("depths must be increasing and at least 1".into());
        }
        // |log2 P| never exceeds the free bits, so if those fit in an f64, so does
        // every count. Refuse rather than print overflowed values.
        for side in [Side::Sys, Side::Env] {
            if !self.free_bits(max, side).is_finite() {
                return Err(format!(
                    "depth {max} is too large: counts exceed the f64 range \
                     (|I|={}, |O|={})",
                    self.n_in, self.n_out
                ));
            }
        }
        let mut rows = Vec::new();
        for (side, name) in [(Side::Sys, "sys"), (Side::Env, "env")] {
            let ps = self.count(max, side);
            for &n in depths {
                let log2_p = ps[n - 1];
                let free_bits = self.free_bits(n, side);
                let log2_count = log2_p + free_bits;
                // Freedom is undefined with no extendable prefix or no decisions.
                let freedom = if log2_count == NEG_INF || free_bits == 0.0 {
                    f64::NAN
                } else {
                    log2_count / free_bits
                };
                rows.push(Row {
                    side: name,
                    n,
                    log2_p,
                    log2_count,
                    free_bits,
                    freedom,
                });
            }
        }
        if !self.breached.is_empty() {
            for (how, name) in [(Breach::Force, "force"), (Breach::Play, "play")] {
                let ps = self.breach(max, how);
                for &n in depths {
                    let log2_p = ps[n - 1];
                    // A play is not a set of prefixes, so it has only log2 P.
                    let free_bits = match how {
                        Breach::Force => self.free_bits(n, Side::Env),
                        Breach::Play => f64::NAN,
                    };
                    let log2_count = log2_p + free_bits;
                    rows.push(Row {
                        side: name,
                        n,
                        log2_p,
                        log2_count,
                        free_bits,
                        freedom: if log2_count == NEG_INF || free_bits == 0.0 {
                            f64::NAN
                        } else {
                            log2_count / free_bits
                        },
                    });
                }
            }
        }
        Ok(rows)
    }

    /// log2 of the chance that the environment forces a breach within 1..=depth
    /// rounds. A breach is a state that the environment wins and from which the
    /// guarantees can no longer be met, so the environment has not given up its
    /// own assumptions to reach it. Returns an empty list outside breach games.
    pub fn breach(&self, depth: usize, how: Breach) -> Vec<f64> {
        if self.breached.is_empty() {
            return Vec::new();
        }
        let n = self.player.len();
        let done = |s: usize| self.breached[s] && !self.winner[s] && !self.player[s];
        let mut env: Vec<f64> = (0..n)
            .map(|s| if done(s) { 0.0 } else { NEG_INF })
            .collect();
        let mut sys = vec![NEG_INF; n];
        let mut out = Vec::with_capacity(depth);
        for _ in 0..depth {
            // A missing valuation violates the specification, which is a breach.
            for s in (0..n).filter(|&s| self.player[s]) {
                sys[s] = match how {
                    Breach::Force => self.combine(s, &env, 0.0, false, self.n_out),
                    Breach::Play => self.succ[self.off[s]..self.off[s + 1]]
                        .iter()
                        .filter(|&&(c, _)| c > 0.0)
                        .map(|&(_, t)| env[t])
                        .fold(0.0, f64::min),
                };
            }
            for s in (0..n).filter(|&s| !self.player[s] && !done(s)) {
                env[s] = self.combine(s, &sys, 0.0, true, self.n_in);
            }
            out.push(env[self.init]);
        }
        out
    }

    /// log2 P at the initial state for depths 1..=depth: the probability that a
    /// uniformly random prefix of the given side is extendable.
    pub fn count(&self, depth: usize, side: Side) -> Vec<f64> {
        let me = side == Side::Sys;
        let n = self.player.len();
        let win: Vec<bool> = self.winner.iter().map(|&w| w == me).collect();
        let missing_val = if me { NEG_INF } else { 0.0 }; // no edge = spec violated
        let sys_states: Vec<usize> = (0..n).filter(|&s| self.player[s] && win[s]).collect();
        let env_states: Vec<usize> = (0..n).filter(|&s| !self.player[s] && win[s]).collect();

        let mut env_prev = vec![NEG_INF; n];
        let mut env_cur = vec![NEG_INF; n];
        let mut sys = vec![NEG_INF; n];
        for &s in &env_states {
            env_prev[s] = 0.0;
        }
        let mut out = Vec::with_capacity(depth);
        for _ in 0..depth {
            for &s in &sys_states {
                sys[s] = self.combine(s, &env_prev, missing_val, me, self.n_out);
            }
            for &s in &env_states {
                env_cur[s] = self.combine(s, &sys, missing_val, !me, self.n_in);
            }
            out.push(env_cur[self.init]);
            std::mem::swap(&mut env_prev, &mut env_cur);
        }
        out
    }

    /// Value of state s given successor values `val`. `chooser` is true when the
    /// counted side picks the valuation here: one uniform choice, so average.
    /// Otherwise every valuation leads to an independent subtree: product.
    #[inline]
    fn combine(&self, s: usize, val: &[f64], missing_val: f64, chooser: bool, k: usize) -> f64 {
        let edges = &self.succ[self.off[s]..self.off[s + 1]];
        let miss = self.missing[s];
        if chooser {
            let mut m = NEG_INF;
            for &(c, t) in edges {
                if c > 0.0 && val[t] > m {
                    m = val[t];
                }
            }
            if miss > 0.0 && missing_val > m {
                m = missing_val;
            }
            if m == NEG_INF {
                return NEG_INF;
            }
            let mut acc = 0.0;
            for &(c, t) in edges {
                if c > 0.0 && val[t] != NEG_INF {
                    acc += c * (val[t] - m).exp2();
                }
            }
            if miss > 0.0 && missing_val != NEG_INF {
                acc += miss * (missing_val - m).exp2();
            }
            m + acc.log2() - k as f64
        } else {
            if miss > 0.0 && missing_val == NEG_INF {
                return NEG_INF;
            }
            // missing_val is 0 here, so missing valuations add nothing
            let mut acc = 0.0;
            for &(c, t) in edges {
                if c > 0.0 {
                    if val[t] == NEG_INF {
                        return NEG_INF;
                    }
                    acc += c * val[t];
                }
            }
            acc
        }
    }

    pub fn free_bits(&self, n: usize, side: Side) -> f64 {
        let (i, o) = (self.n_in as f64, self.n_out as f64);
        match side {
            Side::Sys => o * (1..=n).map(|k| (i * k as f64).exp2()).sum::<f64>(),
            Side::Env => i * (0..n).map(|k| (o * k as f64).exp2()).sum::<f64>(),
        }
    }
}
