//! Count depth-n controller and counterstrategy prefixes of an LTL synthesis game.
//!
//! Stages: (1) build the split parity game with Spot, (2) solve it with Spot,
//! (3) extract owners, winners, and per-edge valuation counts through the C++
//! shim, (4) count in Rust.
//!
//! A depth-n system prefix maps input histories of length 1..n to outputs; it is
//! extendable when every play it allows stays in the system's winning region for
//! n rounds. Parity objectives are prefix-independent, so extendable prefixes are
//! exactly the first n rounds of winning strategies. The environment side swaps
//! roles. Everything is computed in log2, because counts grow doubly
//! exponentially in n.

use std::fmt::Write as _;
use std::io::Write as _;
use std::time::Instant;

use clap::Parser;

#[cxx::bridge]
mod ffi {
    struct Edge {
        src: u32,
        dst: u32,
        /// Number of input (environment state) or output (system state) valuations.
        count: f64,
    }

    struct GameData {
        ins: Vec<String>,
        outs: Vec<String>,
        init: u32,
        /// true = system-owned state
        player: Vec<bool>,
        /// true = system wins from this state
        winner: Vec<bool>,
        edges: Vec<Edge>,
    }

    unsafe extern "C++" {
        include!("permissa/src/shim.h");
        type SpotGame;
        fn game_from_ltl(formula: &str, outs: &Vec<String>) -> Result<UniquePtr<SpotGame>>;
        fn game_from_hoa(path: &str) -> Result<UniquePtr<SpotGame>>;
        fn solve(game: &SpotGame) -> Result<bool>;
        fn extract(game: &SpotGame) -> Result<GameData>;
    }
}

#[derive(Parser)]
#[command(about = "Count controller and counterstrategy prefixes of an LTL synthesis game")]
struct Args {
    /// LTL formula
    #[arg(short, long, required_unless_present = "game", conflicts_with = "game")]
    formula: Option<String>,
    /// HOA game, e.g. from `ltlsynt --print-game-hoa`
    #[arg(long)]
    game: Option<String>,
    /// Comma-separated output propositions (required with --formula)
    #[arg(long, value_delimiter = ',')]
    outs: Vec<String>,
    /// Depth (number of rounds)
    #[arg(short = 'n', long, default_value_t = 5)]
    depth: usize,
    /// Print only the row for the final depth
    #[arg(long)]
    last: bool,
    /// Print the wall time of each stage to stderr
    #[arg(long)]
    time: bool,
}

const NEG_INF: f64 = f64::NEG_INFINITY;

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Sys,
    Env,
}

/// Game in compressed adjacency form.
struct Game {
    n_in: usize,
    n_out: usize,
    init: usize,
    player: Vec<bool>,
    winner: Vec<bool>,
    /// edges of state s are succ[off[s]..off[s+1]] as (count, dst)
    off: Vec<usize>,
    succ: Vec<(f64, usize)>,
    /// valuations with no edge, per state
    missing: Vec<f64>,
}

impl Game {
    fn new(d: &ffi::GameData) -> Result<Game, String> {
        let n = d.player.len();
        let (n_in, n_out) = (d.ins.len(), d.outs.len());
        let mut off = vec![0usize; n + 1];
        for e in &d.edges {
            off[e.src as usize + 1] += 1;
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
        Ok(Game {
            n_in,
            n_out,
            init: d.init as usize,
            player: d.player.clone(),
            winner: d.winner.clone(),
            off,
            succ,
            missing,
        })
    }

    /// log2 P at the initial state for depths 1..=depth: the probability that a
    /// uniformly random prefix of the given side is extendable.
    fn count(&self, depth: usize, side: Side) -> Vec<f64> {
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

    fn free_bits(&self, n: usize, side: Side) -> f64 {
        let (i, o) = (self.n_in as f64, self.n_out as f64);
        match side {
            Side::Sys => o * (1..=n).map(|k| (i * k as f64).exp2()).sum::<f64>(),
            Side::Env => i * (0..n).map(|k| (o * k as f64).exp2()).sum::<f64>(),
        }
    }
}

/// Format like Python's "{:.4g}".
fn fmt_g(x: f64) -> String {
    if x == NEG_INF {
        return "-inf".into();
    }
    if !x.is_finite() {
        return format!("{x}");
    }
    if x == 0.0 {
        return "0".into();
    }
    let p = 4i32;
    let s = format!("{:.*e}", (p - 1) as usize, x);
    let (mant, exp) = s.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let strip = |m: &str| -> String {
        if m.contains('.') {
            m.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            m.to_string()
        }
    };
    if exp < -4 || exp >= p {
        let sign = if exp < 0 { '-' } else { '+' };
        format!("{}e{}{:02}", strip(mant), sign, exp.abs())
    } else {
        strip(&format!("{:.*}", (p - 1 - exp) as usize, x))
    }
}

fn run(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    if args.formula.is_some() && args.outs.is_empty() {
        return Err("--outs is required with --formula".into());
    }
    let t0 = Instant::now();
    let game = match &args.formula {
        Some(f) => ffi::game_from_ltl(f, &args.outs)?,
        None => ffi::game_from_hoa(args.game.as_deref().unwrap())?,
    };
    let t1 = Instant::now();
    let realisable = ffi::solve(&game)?;
    let t2 = Instant::now();
    let data = ffi::extract(&game)?;
    let g = Game::new(&data)?;
    let t3 = Instant::now();
    let p_sys = g.count(args.depth, Side::Sys);
    let p_env = g.count(args.depth, Side::Env);
    let t4 = Instant::now();

    let mut out = String::new();
    writeln!(
        out,
        "inputs={} outputs={} states={} realisable={}",
        data.ins.join(","),
        data.outs.join(","),
        g.player.len(),
        if realisable { "True" } else { "False" }
    )?;
    writeln!(
        out,
        "{:4} {:>3} {:>12} {:>12} {:>12} {:>8}",
        "side", "n", "log2 P", "log2 count", "free bits", "freedom"
    )?;
    for (side, name, ps) in [(Side::Sys, "sys", &p_sys), (Side::Env, "env", &p_env)] {
        let from = if args.last { args.depth } else { 1 };
        for n in from..=args.depth {
            let lp = ps[n - 1];
            let bits = g.free_bits(n, side);
            let lc = lp + bits;
            let fr = if lc == NEG_INF {
                NEG_INF
            } else if bits > 0.0 {
                lc / bits
            } else {
                1.0
            };
            writeln!(
                out,
                "{:4} {:>3} {:>12} {:>12} {:>12} {:>8}",
                name,
                n,
                fmt_g(lp),
                fmt_g(lc),
                fmt_g(bits),
                fmt_g(fr)
            )?;
        }
    }
    // A closed pipe (e.g. `| head`) is not an error.
    match std::io::stdout().lock().write_all(out.as_bytes()) {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => return Err(e.into()),
        _ => {}
    }
    if args.time {
        let ms = |a: Instant, b: Instant| (b - a).as_secs_f64() * 1e3;
        eprintln!(
            "time ms: game={:.1} solve={:.1} extract={:.1} count={:.1} total={:.1} (states={} edges={})",
            ms(t0, t1),
            ms(t1, t2),
            ms(t2, t3),
            ms(t3, t4),
            ms(t0, t4),
            g.player.len(),
            g.succ.len()
        );
    }
    Ok(())
}

fn main() {
    if let Err(e) = run(Args::parse()) {
        eprintln!("permissa: {e}");
        std::process::exit(2);
    }
}
