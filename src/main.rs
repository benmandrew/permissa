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

use std::error::Error;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::time::Instant;

use clap::error::ErrorKind;
use clap::{ArgGroup, CommandFactory, FromArgMatches, Parser, ValueEnum};
use clap_complete::Shell;
use serde_json::json;

mod fmt;
mod game;

use fmt::{fmt_full, fmt_g, tsv_field};
use game::{Edge, Game, GameData, Row};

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
        /// true = the guarantees can no longer be met; empty outside breach games
        breached: Vec<bool>,
    }

    unsafe extern "C++" {
        include!("permissa/src/shim.h");
        type SpotGame;
        fn game_from_ltl(
            formula: &str,
            ins: &Vec<String>,
            outs: &Vec<String>,
        ) -> Result<UniquePtr<SpotGame>>;
        fn breach_game_from_ltl(
            assumptions: &str,
            guarantees: &str,
            ins: &Vec<String>,
            outs: &Vec<String>,
        ) -> Result<UniquePtr<SpotGame>>;
        fn game_from_hoa(path: &str) -> Result<UniquePtr<SpotGame>>;
        fn solve(game: &SpotGame) -> Result<bool>;
        fn extract(game: &SpotGame) -> Result<GameData>;
    }
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum Format {
    /// Aligned columns for reading
    Table,
    /// Tab-separated values with one header row, full precision
    Tsv,
    /// One JSON object per specification (JSON Lines)
    Json,
}

// Each flag is an independent command-line switch.
#[allow(clippy::struct_excessive_bools)]
#[derive(Parser)]
#[command(
    version,
    about = "Count controller and counterstrategy prefixes of an LTL synthesis game",
    after_help = "Exit status: 0 if every specification is realisable, 1 if any is \
                  unrealisable, 2 on error.",
    group(ArgGroup::new("input").multiple(true).args(["formula", "file", "game"])),
    group(ArgGroup::new("partition").multiple(true).args(["ins", "outs"]))
)]
struct Args {
    /// LTL formula (repeatable)
    #[arg(short = 'f', long = "formula", value_name = "FORMULA")]
    formula: Vec<String>,
    /// File of LTL formulas, one per line; `-` reads stdin (repeatable)
    #[arg(short = 'F', long = "file", value_name = "FILE")]
    file: Vec<String>,
    /// HOA game, e.g. from `ltlsynt --print-game-hoa`; `-` reads stdin (repeatable)
    #[arg(long, value_name = "FILE")]
    game: Vec<String>,
    /// Comma-separated input propositions. `/RE/` is a regex. Without --outs, all
    /// others are outputs
    #[arg(
        long,
        visible_alias = "inputs",
        value_name = "PROPS",
        value_delimiter = ','
    )]
    ins: Vec<String>,
    /// Comma-separated output propositions. `/RE/` is a regex. Without --ins, all
    /// others are inputs
    #[arg(
        long,
        visible_alias = "outputs",
        value_name = "PROPS",
        value_delimiter = ','
    )]
    outs: Vec<String>,
    /// Depths: one value N prints depths 1..N; a comma-separated list prints only those
    #[arg(
        short = 'n',
        long,
        value_name = "N",
        value_delimiter = ',',
        default_value = "5",
        value_parser = clap::value_parser!(u64).range(1..)
    )]
    depth: Vec<u64>,
    /// Also print how likely the environment is to force an irreparable violation
    /// of the guarantees. Write a formula as `A |- G`, or as `G` with no assumptions
    #[arg(long, conflicts_with = "game")]
    breach: bool,
    /// Print only the rows for the largest depth
    #[arg(long)]
    last: bool,
    /// Output format
    #[arg(long, value_enum, default_value_t = Format::Table)]
    format: Format,
    /// Print the wall time of each stage to stderr
    #[arg(long)]
    time: bool,
    /// Print a shell completion script and exit
    #[arg(long, value_name = "SHELL", exclusive = true)]
    completions: Option<Shell>,
    /// Print the man page (roff) and exit
    #[arg(long, exclusive = true)]
    man: bool,
}

impl Args {
    /// The depths to print, in increasing order.
    fn depths(&self) -> Vec<usize> {
        let mut d: Vec<usize> = self
            .depth
            .iter()
            .map(|&n| usize::try_from(n).unwrap_or(usize::MAX))
            .collect();
        d.sort_unstable();
        d.dedup();
        let max = *d.last().unwrap();
        if self.last {
            vec![max]
        } else if d.len() == 1 {
            (1..=max).collect()
        } else {
            d
        }
    }
}

/// JSON has no NaN or infinity: map them to null.
fn json_num(x: f64) -> serde_json::Value {
    if x.is_finite() {
        json!(x)
    } else {
        serde_json::Value::Null
    }
}

enum Job {
    Formula(String),
    Game(String),
}

impl Job {
    fn label(&self) -> &str {
        match self {
            Self::Formula(f) | Self::Game(f) => f,
        }
    }
}

struct Report {
    ins: Vec<String>,
    outs: Vec<String>,
    states: usize,
    edges: usize,
    realisable: bool,
    rows: Vec<Row>,
    /// game, solve, extract, count (ms)
    times: [f64; 4],
}

/// Copy the shim's game into the plain types of `game`.
fn plain(d: &ffi::GameData) -> GameData {
    GameData {
        n_in: d.ins.len(),
        n_out: d.outs.len(),
        init: d.init,
        player: d.player.clone(),
        winner: d.winner.clone(),
        edges: d
            .edges
            .iter()
            .map(|e| Edge {
                src: e.src,
                dst: e.dst,
                count: e.count,
            })
            .collect(),
        breached: d.breached.clone(),
    }
}

/// Split `A |- G` into assumptions and guarantees. `|->` is a PSL operator, so
/// it does not count as a separator.
fn split_spec(spec: &str) -> (&str, &str) {
    spec.match_indices("|-")
        .find(|&(i, _)| !spec[i + 2..].starts_with('>'))
        .map_or(("1", spec), |(i, _)| (&spec[..i], &spec[i + 2..]))
}

fn analyse(job: &Job, args: &Args, depths: &[usize]) -> Result<Report, Box<dyn Error>> {
    let t0 = Instant::now();
    let game = match job {
        Job::Formula(f) if args.breach => {
            let (a, g) = split_spec(f);
            ffi::breach_game_from_ltl(a, g, &args.ins, &args.outs)?
        }
        Job::Formula(f) => ffi::game_from_ltl(f, &args.ins, &args.outs)?,
        Job::Game(path) => ffi::game_from_hoa(path)?,
    };
    let t1 = Instant::now();
    let realisable = ffi::solve(&game)?;
    let t2 = Instant::now();
    let data = ffi::extract(&game)?;
    let g = Game::new(&plain(&data))?;
    let t3 = Instant::now();
    let rows = g.rows(depths)?;
    let t4 = Instant::now();
    let ms = |a: Instant, b: Instant| (b - a).as_secs_f64() * 1e3;
    Ok(Report {
        ins: data.ins,
        outs: data.outs,
        states: g.states(),
        edges: g.edges(),
        realisable,
        rows,
        times: [ms(t0, t1), ms(t1, t2), ms(t2, t3), ms(t3, t4)],
    })
}

fn write_report(
    out: &mut impl Write,
    format: Format,
    index: usize,
    spec: &str,
    r: &Report,
) -> std::io::Result<()> {
    match format {
        Format::Table => {
            if index > 0 {
                writeln!(out)?;
            }
            writeln!(out, "spec: {spec}")?;
            writeln!(
                out,
                "inputs={} outputs={} states={} realisable={}",
                r.ins.join(","),
                r.outs.join(","),
                r.states,
                r.realisable
            )?;
            writeln!(
                out,
                "{:4} {:>3} {:>12} {:>12} {:>12} {:>8}",
                "side", "n", "log2 P", "log2 count", "free bits", "freedom"
            )?;
            for w in &r.rows {
                writeln!(
                    out,
                    "{:4} {:>3} {:>12} {:>12} {:>12} {:>8}",
                    w.side,
                    w.n,
                    fmt_g(w.log2_p),
                    fmt_g(w.log2_count),
                    fmt_g(w.free_bits),
                    fmt_g(w.freedom)
                )?;
            }
        }
        Format::Tsv => {
            if index == 0 {
                writeln!(out, "spec\tside\tn\tlog2_p\tlog2_count\tfree_bits\tfreedom")?;
            }
            let spec = tsv_field(spec);
            for w in &r.rows {
                writeln!(
                    out,
                    "{spec}\t{}\t{}\t{}\t{}\t{}\t{}",
                    w.side,
                    w.n,
                    fmt_full(w.log2_p),
                    fmt_full(w.log2_count),
                    fmt_full(w.free_bits),
                    fmt_full(w.freedom)
                )?;
            }
        }
        Format::Json => {
            let rows: Vec<_> = r
                .rows
                .iter()
                .map(|w| {
                    json!({
                        "side": w.side,
                        "n": w.n,
                        "log2_p": json_num(w.log2_p),
                        "log2_count": json_num(w.log2_count),
                        "free_bits": json_num(w.free_bits),
                        "freedom": json_num(w.freedom),
                    })
                })
                .collect();
            let obj = json!({
                "spec": spec,
                "inputs": r.ins,
                "outputs": r.outs,
                "states": r.states,
                "edges": r.edges,
                "realisable": r.realisable,
                "rows": rows,
            });
            writeln!(out, "{obj}")?;
        }
    }
    out.flush()
}

/// Lines of a formula file, or of stdin for `-`, read as they arrive.
fn open_lines(path: &str) -> std::io::Result<Box<dyn BufRead>> {
    if path == "-" {
        Ok(Box::new(BufReader::new(std::io::stdin())))
    } else {
        Ok(Box::new(BufReader::new(std::fs::File::open(path)?)))
    }
}

/// Runs jobs one at a time and writes each report as soon as it is ready.
struct Runner<'a, W: Write> {
    args: &'a Args,
    depths: Vec<usize>,
    out: W,
    index: usize,
    errors: bool,
    unrealisable: bool,
}

impl<W: Write> Runner<'_, W> {
    fn run(&mut self, job: &Job) {
        let report = match analyse(job, self.args, &self.depths) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("permissa: {}: {e}", job.label());
                self.errors = true;
                return;
            }
        };
        self.unrealisable |= !report.realisable;
        if let Err(e) = write_report(
            &mut self.out,
            self.args.format,
            self.index,
            job.label(),
            &report,
        ) {
            eprintln!("permissa: {e}");
            std::process::exit(2);
        }
        self.index += 1;
        if self.args.time {
            let [game, solve, extract, count] = report.times;
            eprintln!(
                "permissa: time ms: game={game:.1} solve={solve:.1} extract={extract:.1} count={count:.1} \
                 total={:.1} states={} edges={} spec={}",
                game + solve + extract + count,
                report.states,
                report.edges,
                job.label()
            );
        }
    }

    fn error(&mut self, msg: impl std::fmt::Display) {
        eprintln!("permissa: {msg}");
        self.errors = true;
    }
}

fn usage_error(kind: ErrorKind, msg: &str) -> ! {
    Args::command().error(kind, msg).exit()
}

fn main() {
    // Die from SIGPIPE like other filters, so that `permissa ... | head`
    // ends with status 141 instead of reporting success.
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    let matches = Args::command().get_matches();
    let args = Args::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());

    if let Some(shell) = args.completions {
        clap_complete::generate(
            shell,
            &mut Args::command(),
            "permissa",
            &mut std::io::stdout(),
        );
        return;
    }
    if args.man {
        if let Err(e) = clap_mangen::Man::new(Args::command()).render(&mut std::io::stdout()) {
            eprintln!("permissa: {e}");
            std::process::exit(2);
        }
        return;
    }

    let has_formulas = !args.formula.is_empty() || !args.file.is_empty();
    if !has_formulas && args.game.is_empty() {
        usage_error(
            ErrorKind::MissingRequiredArgument,
            "give at least one of -f, -F, or --game",
        );
    }
    if has_formulas && args.ins.is_empty() && args.outs.is_empty() {
        usage_error(
            ErrorKind::MissingRequiredArgument,
            "--ins or --outs is required with -f and -F",
        );
    }
    let stdin_uses = args
        .file
        .iter()
        .chain(&args.game)
        .filter(|p| *p == "-")
        .count();
    if stdin_uses > 1 {
        usage_error(
            ErrorKind::ArgumentConflict,
            "stdin (`-`) can be read only once",
        );
    }

    // Keep the command-line order of -f, -F, and --game.
    let mut sources: Vec<(usize, &str, &String)> = Vec::new();
    for (id, list) in [
        ("formula", &args.formula),
        ("file", &args.file),
        ("game", &args.game),
    ] {
        if let Some(idx) = matches.indices_of(id) {
            sources.extend(idx.zip(list).map(|(i, v)| (i, id, v)));
        }
    }
    sources.sort_by_key(|s| s.0);

    let mut runner = Runner {
        args: &args,
        depths: args.depths(),
        out: BufWriter::new(std::io::stdout().lock()),
        index: 0,
        errors: false,
        unrealisable: false,
    };
    for (_, id, value) in sources {
        match id {
            "formula" => runner.run(&Job::Formula(value.clone())),
            "game" => runner.run(&Job::Game(value.clone())),
            _ => match open_lines(value) {
                Err(e) => runner.error(format!("{value}: {e}")),
                Ok(lines) => {
                    for line in lines.lines() {
                        match line {
                            Ok(l) if l.trim().is_empty() => {}
                            Ok(l) => runner.run(&Job::Formula(l.trim().to_string())),
                            Err(e) => {
                                runner.error(format!("{value}: {e}"));
                                break;
                            }
                        }
                    }
                }
            },
        }
    }
    std::process::exit(if runner.errors {
        2
    } else {
        i32::from(runner.unrealisable)
    });
}
