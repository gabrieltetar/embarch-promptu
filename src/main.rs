//! promptu: Promptu's CLI. Memory (build step 1): the hook every memory
//! write passes through, the checks it runs, and the inventory the memory
//! menu draws. Prompts (build step 2): `prep` picks a pattern and fills what
//! the sources say, `next` takes the answers page by page, `render` writes
//! the prompt and its footer, `lint` checks the pattern files.
//! docs/contract.md is the interface; embarch-doc's embarch-promptu/spec.md
//! is current truth.

mod calls;
mod checks;
mod claude;
mod config;
mod footer;
mod frontmatter;
mod hook;
mod hookrules;
mod inventory;
mod lint;
mod mustache;
mod pass;
mod pattern;
mod prior;
mod prep;
mod replay;
mod rewrite;
mod run;
mod sha1;
mod state;
mod used;
mod draft;
mod week;
mod weekapply;
mod weekread;
mod weekrun;
mod weeksession;

use checks::{Before, Finding, Severity};
use clap::{Parser, Subcommand};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(name = "promptu", version, about = "Promptu: Claude Code memory checks and inventory, and a rough prompt turned into a good one")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// The memory that loads in this folder, scope → domain → kind, with stale flags.
    Memory {
        #[command(subcommand)]
        action: Option<MemoryAction>,
        /// Print JSON (docs/contract.md §5).
        #[arg(long)]
        json: bool,
        /// Skip reading the transcripts for "where it's used" (`used_scanned: false`).
        #[arg(long)]
        no_used: bool,
    },
    /// Check a memory write: Claude Code hook JSON on stdin (what the plugin runs).
    Hook {
        /// Answer a SessionStart event with the memory contract the checks enforce (docs/contract.md §3.10).
        #[arg(long)]
        session_start: bool,
    },
    /// Pick a pattern for the rough prompt on stdin, fill what its sources say, plan the questions (docs/contract.md §7).
    Prep {
        /// Use this pattern (or `none`) instead of picking one.
        #[arg(long)]
        pattern: Option<String>,
        /// Take every recommendation: no questions.
        #[arg(long)]
        rec: bool,
        /// The work item: a JSON file (key, title, url, id, text) or plain text.
        #[arg(long)]
        desk: Option<PathBuf>,
        /// Skip the model: the keyword pick, nothing filled.
        #[arg(long)]
        offline: bool,
        /// The EmbArch parts this session has: desk, embarch-api (comma-separated; `none`).
        #[arg(long, value_delimiter = ',')]
        have: Vec<String>,
        /// A desk Start work run: never a `signals.desk: never` pattern; the `default` one when there is no pick.
        #[arg(long)]
        start: bool,
    /// The chat's context usage in whole percent (0 to 100): the pass judges whether the work will outgrow one window. Without it, from the text alone.
        #[arg(long)]
        context_usage: Option<u32>,
    },
    /// Record a page of answers (JSON on stdin) and print the pages left (§7.5).
    Next {
        /// The run id `prep` printed.
        run: String,
    },
    /// Write the prompt and its footer from a run and its answers (§8).
    Render {
        /// The run id `prep` printed.
        run: String,
        /// End the dialog: the questions left take their recommendation, or become stated assumptions (Esc).
        #[arg(long, value_parser = ["recommended", "assume"])]
        rest: Option<String>,
        /// Print the prompt alone instead of JSON.
        #[arg(long)]
        text: bool,
    },
    /// Print a run's rough prompt as typed, from Promptu's log (§8.5): what the chat's card restores the draft to.
    Original {
        /// The run id `prep` printed.
        run: String,
        /// Print the whole log entry as JSON instead of the prompt alone.
        #[arg(long)]
        json: bool,
    },
    /// The wait after the last question, and the rewrite call's time, p50 and p95 over the logged runs (§8.6).
    Stats {
        /// Only runs rewritten by this model.
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// The task patterns this binary carries, for a picker (§7.9).
    Patterns {
        #[arg(long)]
        json: bool,
        /// The EmbArch parts this session has (accepted as `prep` takes it; no pattern is hidden by one).
        #[arg(long, value_delimiter = ',')]
        have: Vec<String>,
    },
    /// Count a recorded session's tool calls and result characters per subagent and activity class.
    Calls {
        /// A session's `.jsonl` file, or its id (looked up under the Claude Code config home's projects/).
        session: String,
        /// Only this subagent (its id, or a prefix of it).
        #[arg(long)]
        subagent: Option<String>,
        /// List this class's calls with their result sizes: git, build, config, source, other.
        #[arg(long, value_parser = ["git", "build", "config", "source", "other"])]
        class: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// What the earlier runs of a prompt asked (AskUserQuestion) and were answered, from a transcript folder (read-only).
    Prior {
        /// The prompt: a file holding its text, or only its Promptu footer line.
        prompt: PathBuf,
        /// A Claude Code transcript folder (`projects/<encoded cwd>/`); default: this project's, under the config home.
        #[arg(long)]
        projects: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// The weekly pass (docs/contract.md §14): `pack` builds the week's events, with no model.
    Week {
        #[command(subcommand)]
        action: WeekAction,
    },
    /// What the Desk section shows: the open count of the waiting weekly sheet (§9). Read-only.
    Desk {
        #[arg(long)]
        json: bool,
    },
    /// Check pattern files: schema, AskUserQuestion's limits, slots, examples (§7.7).
    Lint {
        /// Pattern files or a folder; none: the patterns this binary carries (or PROMPTU_PATTERNS).
        paths: Vec<PathBuf>,
        #[arg(long)]
        json: bool,
        /// Also print every example as rendered.
        #[arg(long)]
        show: bool,
        /// Render the examples with these EmbArch parts only: desk, embarch-api (default: both; `none`).
        #[arg(long, value_delimiter = ',')]
        have: Option<Vec<String>>,
    },
}

#[derive(Subcommand)]
enum WeekAction {
    /// Write the week's events (runs, with each one's footer and the owner's edit) to `week/<week>/pack.json`. No model, no network (§14.4).
    Pack {
        /// An ISO week `YYYY-Www`, local time; default: the week of today.
        #[arg(long)]
        week: Option<String>,
        /// A Claude Code `projects/` folder of transcripts; default: the config home's.
        #[arg(long)]
        projects: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Turn the week's pack into the ✓/✕ sheet: the pass's one model call (§14.4). Writes `sheet.json`, `sheet.md`, `proposed/` and `run.json`.
    Draft {
        /// An ISO week `YYYY-Www`, local time; default: the week of today.
        #[arg(long)]
        week: Option<String>,
        /// A pack file to draft from; default: the week's own, built first when missing.
        #[arg(long)]
        pack: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// `pack`, then `draft`, as one run under a lock: what the timer runs (§14.4). Exit 4 when another run is in progress.
    Run {
        /// An ISO week `YYYY-Www`, local time; default: the week of today.
        #[arg(long)]
        week: Option<String>,
        /// Record the run as the timer's (`kind: scheduled`).
        #[arg(long)]
        scheduled: bool,
        #[arg(long)]
        json: bool,
    },
    /// Print the systemd user service and timer built from `week_schedule`; installs nothing (§14.4).
    Timer {
        /// Also record that the timer was turned on, in `week/timer.json`, for `week status`.
        #[arg(long)]
        enabled: bool,
        #[arg(long)]
        json: bool,
    },
    /// The last run, the next run, a missed run and the waiting sheet (§14.4). Read-only; never asks the scheduler.
    Status {
        #[arg(long)]
        json: bool,
    },
    /// One week's sheet: the open one by default (§14.4). Read-only.
    Show {
        /// An ISO week `YYYY-Www`.
        #[arg(long)]
        week: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Record a verdict on a line or group, a note, or the week's feel (§14.4). Rewrites `sheet.json` and `sheet.md`.
    Mark {
        /// Line ids (`l1`) or group ids (`g1`).
        ids: Vec<String>,
        /// `approve` or `cut` (default `cut`).
        #[arg(long)]
        verdict: Option<String>,
        /// A note for the line.
        #[arg(long)]
        note: Option<String>,
        /// How the week felt: `better`, `same` or `worse`.
        #[arg(long)]
        feel: Option<String>,
        /// An ISO week `YYYY-Www`; default: the open sheet.
        #[arg(long)]
        week: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Apply every approved line: memory lines into the memory folder, pattern lines as a commit on a branch or a patch (§14.4). Never pushes.
    Apply {
        /// An ISO week `YYYY-Www`; default: the open sheet.
        #[arg(long)]
        week: Option<String>,
        /// Run the checks on a temporary copy and write nothing.
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum MemoryAction {
    /// Run the T and I checks on memory files as they stand; with no path, this project's auto-memory folder.
    Check {
        /// Memory files or folders.
        paths: Vec<PathBuf>,
        /// Print JSON (docs/contract.md §4).
        #[arg(long)]
        json: bool,
    },
}

/// A bug, not a finding: what `memory` and `memory check` exit with when they
/// panic, instead of Rust's 101 (docs/contract.md §0).
const INTERNAL_ERROR: i32 = 3;

fn main() {
    let cli = Cli::parse();
    let code = match cli.cmd {
        // The hook fails open on its own terms: exit 0, nothing printed.
        Cmd::Hook { session_start: false } => hook::run(),
        Cmd::Hook { session_start: true } => hook::run_session_start(),
        cmd => {
            std::panic::set_hook(Box::new(|info| eprintln!("{}", internal_error_line(info))));
            std::panic::catch_unwind(|| match cmd {
                Cmd::Memory { action: Some(MemoryAction::Check { paths, json }), .. } => check(&paths, json),
                Cmd::Memory { action: None, json, no_used } => show_inventory(json, !no_used),
                Cmd::Prep { pattern, rec, desk, offline, have, start, context_usage } => run_prep(prep::PrepArgs { pattern, rec, desk, offline, have, start, context_usage }),
                Cmd::Calls { session, subagent, class, json } => run_calls(&session, subagent.as_deref(), class.as_deref(), json),
                Cmd::Prior { prompt, projects, json } => run_prior(&prompt, projects.as_deref(), json),
                Cmd::Week { action: WeekAction::Pack { week, projects, json } } => run_week_pack(week, projects, json),
                Cmd::Week { action: WeekAction::Draft { week, pack, json } } => run_week_draft(week, pack, json),
                Cmd::Week { action: WeekAction::Run { week, scheduled, json } } => run_week_run(weekrun::RunArgs { week, scheduled }, json),
                Cmd::Week { action: WeekAction::Timer { enabled, json } } => run_week_timer(enabled, json),
                Cmd::Week { action: WeekAction::Status { json } } => run_week_status(json),
                Cmd::Week { action: WeekAction::Show { week, json } } => run_week_show(week.as_deref(), json),
                Cmd::Week { action: WeekAction::Mark { ids, verdict, note, feel, week, json } } => run_week_mark(weekapply::MarkArgs { ids, verdict, note, feel, week }, json),
                Cmd::Week { action: WeekAction::Apply { week, dry_run, json } } => run_week_apply(weekapply::ApplyArgs { week, dry_run }, json),
                Cmd::Desk { json } => run_desk(json),
                Cmd::Next { run } => run_next(&run),
                Cmd::Render { run, rest, text } => run_render(&run, rest, text),
                Cmd::Original { run, json } => run_original(&run, json),
                Cmd::Stats { model, json } => run_stats(model.as_deref(), json),
                Cmd::Lint { paths, json, show, have } => run_lint(&paths, json, show, have),
                Cmd::Patterns { json, have: _ } => run_patterns(json),
                Cmd::Hook { .. } => 0,
            })
            .unwrap_or(INTERNAL_ERROR)
        }
    };
    std::process::exit(code);
}

/// One line for a panic, the message and where it happened: Rust's own
/// rendering of a panic is two lines (contract §0 promises one).
fn internal_error_line(info: &std::panic::PanicHookInfo) -> String {
    let payload = info.payload();
    let msg = payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic with no message".into());
    let msg = msg.split_whitespace().collect::<Vec<_>>().join(" ");
    let at = info.location().map(|l| format!(" (at {}:{}:{})", l.file(), l.line(), l.column())).unwrap_or_default();
    format!("promptu: internal error: {msg}{at}")
}

/// A debug build only: `PROMPTU_DEBUG_PANIC` makes the `memory` commands
/// panic, so a test can see the exit-3 path. Compiled out of a release
/// build, where the variable means nothing.
#[cfg(debug_assertions)]
fn debug_panic() {
    if std::env::var_os("PROMPTU_DEBUG_PANIC").is_some() {
        panic!("PROMPTU_DEBUG_PANIC is set:\na test asked for this panic");
    }
}

#[cfg(not(debug_assertions))]
fn debug_panic() {}

/// `promptu calls` (docs/contract.md §9): 0 printed, 2 no such session or subagent.
fn run_calls(session: &str, subagent: Option<&str>, class: Option<&str>, json: bool) -> i32 {
    let Some(path) = calls::find_session(session) else {
        eprintln!("promptu: no session '{session}'");
        return 2;
    };
    let threads = match calls::load(&path, subagent) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("promptu: {e}");
            return 2;
        }
    };
    if json {
        let v: Vec<serde_json::Value> = threads
            .iter()
            .map(|t| {
                let mut v = serde_json::to_value(t).unwrap_or_default();
                if let Some(c) = class {
                    v["calls"] = serde_json::to_value(t.list.iter().filter(|x| x.class == c).collect::<Vec<_>>()).unwrap_or_default();
                }
                v
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
    } else {
        print!("{}", calls::render(&threads, class));
    }
    0
}

/// `promptu week pack` (§14.4): 0 written, 2 a bad `--week` or an unreadable `--projects`.
fn run_week_pack(week: Option<String>, projects: Option<PathBuf>, json: bool) -> i32 {
    debug_panic();
    match week::pack(&week::Args { week, projects }) {
        Ok(v) => {
            if json {
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            } else {
                print!("{}", week::text(&v));
            }
            0
        }
        Err(e) => {
            eprintln!("promptu: {}", e.msg);
            e.code
        }
    }
}

/// `promptu week draft` (§14.4): 0 a sheet written, 1 the drafter failed (one line, no sheet), 2 a usage error.
fn run_week_draft(week: Option<String>, pack: Option<PathBuf>, json: bool) -> i32 {
    debug_panic();
    match draft::draft(&draft::Args { week, pack, run: None }) {
        Ok(v) => {
            if json {
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            } else {
                print!("{}", draft::text(&v));
            }
            0
        }
        Err(e) => {
            eprintln!("promptu: {}", e.msg);
            e.code
        }
    }
}

/// `promptu week run` (§14.4): 0 a sheet written, 1 pack or drafter failed, 2 a usage error, 4 another run in progress.
fn run_week_run(args: weekrun::RunArgs, json: bool) -> i32 {
    debug_panic();
    print_week(weekrun::run(&args), json, weekrun::text)
}

/// `promptu week timer` (§14.4): 0, 3 an internal error. Installs nothing.
fn run_week_timer(enabled: bool, json: bool) -> i32 {
    debug_panic();
    print_week(weekrun::timer(enabled), json, weekrun::timer_text)
}

fn print_week(r: Result<serde_json::Value, week::Fail>, json: bool, text: fn(&serde_json::Value) -> String) -> i32 {
    match r {
        Ok(v) => {
            if json {
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            } else {
                print!("{}", text(&v));
            }
            0
        }
        Err(e) => {
            eprintln!("promptu: {}", e.msg);
            e.code
        }
    }
}

/// `promptu week status` (§14.4): 0 always, 3 an internal error.
fn run_week_status(json: bool) -> i32 {
    debug_panic();
    print_read(weekread::status(), json, weekread::status_text)
}

/// `promptu desk` (§9): 0, also with no sheet or no state folder; 3 an internal error.
fn run_desk(json: bool) -> i32 {
    debug_panic();
    print_read(weekread::desk(), json, weekread::desk_text)
}

/// `promptu week show` (§14.4): 0, 2 an unknown week or no sheet.
fn run_week_show(week: Option<&str>, json: bool) -> i32 {
    debug_panic();
    match weekread::show(week, json) {
        Ok(t) => {
            print!("{t}");
            0
        }
        Err(e) => {
            eprintln!("promptu: {}", e.msg);
            e.code
        }
    }
}

/// `promptu week mark` (§14.4): 0, 2 an unknown id, a settled week or a superseded sheet.
fn run_week_mark(args: weekapply::MarkArgs, json: bool) -> i32 {
    debug_panic();
    print_read(weekapply::mark(&args), json, weekapply::mark_text)
}

/// `promptu week apply` (§14.4): 0 no line failed, 1 one did, 2 no open sheet.
fn run_week_apply(args: weekapply::ApplyArgs, json: bool) -> i32 {
    debug_panic();
    match weekapply::apply(&args) {
        Ok((v, code)) => {
            if json {
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            } else {
                print!("{}", weekapply::apply_text(&v));
            }
            code
        }
        Err(e) => {
            eprintln!("promptu: {}", e.msg);
            e.code
        }
    }
}

fn print_read(r: Result<serde_json::Value, week::Fail>, json: bool, text: fn(&serde_json::Value) -> String) -> i32 {
    match r {
        Ok(v) => {
            if json {
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            } else {
                print!("{}", text(&v));
            }
            0
        }
        Err(e) => {
            eprintln!("promptu: {}", e.msg);
            e.code
        }
    }
}

fn run_prior(prompt: &Path, projects: Option<&Path>, json: bool) -> i32 {
    let text = match std::fs::read_to_string(prompt) {
        Ok(t) if !t.trim().is_empty() => t,
        Ok(_) => {
            eprintln!("promptu: {} is empty", prompt.display());
            return 2;
        }
        Err(e) => {
            eprintln!("promptu: {}: {e}", prompt.display());
            return 2;
        }
    };
    let folder = match projects {
        Some(p) => p.to_path_buf(),
        None => match claude::config_dir() {
            Some(c) => c.join("projects").join(claude::project_folder(&claude::project_root(&cwd()).to_string_lossy())),
            None => {
                eprintln!("promptu: no Claude Code config folder; pass --projects");
                return 2;
            }
        },
    };
    let prior = match prior::scan(&folder, &text) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("promptu: {e}");
            return 2;
        }
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&prior).unwrap_or_default());
    } else {
        print!("{}", prior::render(&prior));
        if prior.sessions.is_empty() {
            println!("no earlier run of this prompt");
        }
        if prior.near_matches > 0 {
            eprintln!("promptu: {} session(s) ended in the same footer under other text, not listed", prior.near_matches);
        }
    }
    0
}

fn cwd() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn read_stdin() -> String {
    use std::io::Read;
    let mut s = String::new();
    let _ = std::io::stdin().read_to_string(&mut s);
    s
}

/// How long `next` and `render` wait for their optional input to start.
const INPUT_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Optional input on stdin, or empty if none comes.
///
/// Reading to end of file never returns when a caller sends nothing but leaves
/// stdin open: a terminal, or a socket or pipe it inherited. So a terminal
/// counts as no input, and anything else has `wait` to send its first byte or
/// close. Once a byte arrives the read runs to end of file. A thread still
/// blocked on a silent stdin ends with the process.
fn read_optional_stdin(wait: std::time::Duration) -> String {
    use std::io::{IsTerminal, Read};
    if std::io::stdin().is_terminal() {
        return String::new();
    }
    let (started_tx, started) = std::sync::mpsc::channel();
    let (done_tx, done) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        let mut chunk = [0u8; 4096];
        let n = stdin.read(&mut chunk).unwrap_or(0);
        let _ = started_tx.send(());
        let mut input = chunk[..n].to_vec();
        if n > 0 {
            let _ = stdin.read_to_end(&mut input);
        }
        let _ = done_tx.send(String::from_utf8(input).unwrap_or_default());
    });
    if started.recv_timeout(wait).is_err() {
        eprintln!("promptu: nothing on stdin after {}s; going on without input", wait.as_secs());
        return String::new();
    }
    done.recv().unwrap_or_default()
}

/// A command's JSON input on stdin; empty means `{}`.
fn stdin_json() -> Result<serde_json::Value, prep::Fail> {
    let s = read_optional_stdin(INPUT_WAIT);
    if s.trim().is_empty() {
        return Ok(serde_json::json!({}));
    }
    serde_json::from_str(&s).map_err(|e| prep::Fail::Usage(format!("stdin is not JSON: {e}")))
}

fn finish(r: Result<serde_json::Value, prep::Fail>, text: bool) -> i32 {
    match r {
        Ok(v) => {
            if text {
                println!("{}", v["prompt"].as_str().unwrap_or_default());
            } else {
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            }
            0
        }
        Err(prep::Fail::Usage(m)) => {
            eprintln!("promptu: {m}");
            2
        }
        Err(prep::Fail::Other(m)) => {
            eprintln!("promptu: {m}");
            1
        }
    }
}

fn run_prep(args: prep::PrepArgs) -> i32 {
    debug_panic();
    finish(prep::prep(&read_stdin(), args), false)
}

fn run_next(run: &str) -> i32 {
    debug_panic();
    finish(stdin_json().and_then(|v| prep::next(run, &v)), false)
}

fn run_render(run: &str, rest: Option<String>, text: bool) -> i32 {
    debug_panic();
    let r = stdin_json().and_then(|mut v| {
        if let (Some(r), Some(o)) = (rest, v.as_object_mut()) {
            o.insert("rest".into(), serde_json::json!(r));
        }
        prep::render(run, &v)
    });
    finish(r, text)
}

/// `promptu original <run>` (§8.5): 0 printed, 2 for no such run or no log entry.
fn run_original(run: &str, json: bool) -> i32 {
    debug_panic();
    match state::load_log(run) {
        Ok(Some(e)) => {
            if json {
                println!("{}", serde_json::to_string_pretty(&e).unwrap_or_default());
            } else {
                // The prompt exactly as typed: no added newline.
                print!("{}", e.original);
            }
            0
        }
        Ok(None) => {
            eprintln!("promptu: no log entry for run `{run}`");
            2
        }
        Err(m) => {
            eprintln!("promptu: {m}");
            2
        }
    }
}

/// `promptu stats` (§8.6).
fn run_stats(model: Option<&str>, json: bool) -> i32 {
    debug_panic();
    let v = rewrite::stats(&state::all_logs(), model);
    if json {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
    } else {
        print!("{}", rewrite::stats_text(&v));
    }
    0
}

/// The task patterns, name order: what the chat's Promptu card offers to
/// force for the next prompt (contract §7.9). Fragments are never picked.
fn run_patterns(json: bool) -> i32 {
    debug_panic();
    let set = match pattern::Set::load() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("promptu: {e}");
            return 2;
        }
    };
    let list: Vec<serde_json::Value> = set
        .patterns
        .values()
        .map(|p| {
            serde_json::json!({
                "name": p.name(),
                "version": p.front.version,
                "summary": run::first_sentence(&p.front.description),
                "description": p.front.description.split_whitespace().collect::<Vec<_>>().join(" "),
                "desk": p.front.signals.desk,
            })
        })
        .collect();
    if json {
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({ "promptu": 1, "patterns": list })).unwrap_or_default());
    } else {
        for p in &list {
            println!("{}@{}  {}", p["name"].as_str().unwrap_or_default(), p["version"], p["summary"].as_str().unwrap_or_default());
        }
    }
    0
}

fn run_lint(paths: &[PathBuf], json: bool, show: bool, have: Option<Vec<String>>) -> i32 {
    debug_panic();
    let set = if paths.is_empty() {
        match pattern::Set::load() {
            Ok(s) => s,
            Err(e) => {
                eprintln!("promptu: {e}");
                return 2;
            }
        }
    } else {
        // A folder is the set; files are linted against their own folder's set.
        let dir = if paths[0].is_dir() { paths[0].clone() } else { paths[0].parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(".")) };
        for p in paths {
            if !p.exists() {
                eprintln!("{}: no such file or folder", p.display());
                return 2;
            }
        }
        match pattern::Set::from_dir(&dir) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("{}: {e}", dir.display());
                return 2;
            }
        }
    };
    let only = (!paths.is_empty() && !paths[0].is_dir()).then_some(paths);
    // Only detected parts: `item` follows from the desk and an example's own
    // work item, never from the command line.
    let parts: Vec<String> = match have {
        None => pattern::DETECTED.iter().map(|p| p.to_string()).collect(),
        Some(h) => h.into_iter().filter(|p| pattern::DETECTED.contains(&p.as_str())).collect(),
    };
    let (report, renders) = lint::lint(&set, only, &config::today().to_string(), &parts);
    if json {
        println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
    } else {
        if show {
            for r in &renders {
                println!("{r}");
            }
        }
        println!("{}", lint::text(&report));
    }
    if report.errors > 0 {
        1
    } else {
        0
    }
}

fn show_inventory(json: bool, scan_used: bool) -> i32 {
    debug_panic();
    let inv = inventory::build(&cwd(), config::today(), scan_used);
    if json {
        println!("{}", serde_json::to_string_pretty(&inv).unwrap_or_default());
    } else {
        println!("{}", inventory::render(&inv));
    }
    0
}

#[derive(Serialize)]
struct FileReport {
    path: String,
    /// `topic` or `index`.
    role: &'static str,
    findings: Vec<Finding>,
}

#[derive(Serialize)]
struct CheckReport {
    promptu: u32,
    today: String,
    files: Vec<FileReport>,
    errors: usize,
    warnings: usize,
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "md"))
        .collect();
    // The index first, then the topic files by name.
    out.sort_by_key(|p| (p.file_name().is_none_or(|n| n != "MEMORY.md"), p.clone()));
    out
}

fn check(paths: &[PathBuf], json: bool) -> i32 {
    debug_panic();
    let today = config::today();
    // Each file, and whether it came from a folder: O1 is a check on a
    // folder, so an index named on its own gets I1, I2, I4 and I5 only
    // (contract §4).
    let mut targets: Vec<(PathBuf, bool)> = vec![];
    if paths.is_empty() {
        let here = cwd();
        match claude::auto_memory_dir(&here) {
            Some((dir, _)) if dir.is_dir() => targets.extend(files_in(&dir).into_iter().map(|f| (f, true))),
            Some((dir, _)) => {
                eprintln!("no auto-memory folder yet for {}: {}", claude::project_root(&here).display(), dir.display());
                return 0;
            }
            None => {
                eprintln!("cannot work out the auto-memory folder (is HOME set?)");
                return 2;
            }
        }
    }
    for p in paths {
        if p.is_dir() {
            targets.extend(files_in(p).into_iter().map(|f| (f, true)));
        } else if p.is_file() {
            targets.push((p.clone(), false));
        } else {
            eprintln!("{}: no such file or folder", p.display());
            return 2;
        }
    }

    let mut files = vec![];
    for (t, from_folder) in &targets {
        let Ok(text) = std::fs::read_to_string(t) else {
            eprintln!("{}: cannot be read as text", t.display());
            return 2;
        };
        let dir = t.parent().unwrap_or(Path::new("."));
        let is_index = t.file_name().is_some_and(|n| n == "MEMORY.md");
        let mut findings = if is_index { checks::index(Before::Unknown, &text, Some(dir)) } else { checks::topic(Before::Unknown, &text, today) };
        if is_index && *from_folder {
            for orphan in checks::orphans(dir, &text) {
                findings.push(Finding { check: "O1", severity: Severity::Warning, line: None, message: format!("{orphan} is not linked from the index: delete it or give it an index line") });
            }
        }
        files.push(FileReport { path: t.display().to_string(), role: if is_index { "index" } else { "topic" }, findings });
    }
    let errors = files.iter().flat_map(|f| &f.findings).filter(|f| f.severity == Severity::Error).count();
    let warnings = files.iter().flat_map(|f| &f.findings).filter(|f| f.severity == Severity::Warning).count();
    let report = CheckReport { promptu: 1, today: today.to_string(), files, errors, warnings };

    if json {
        println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
    } else {
        for f in report.files.iter().filter(|f| !f.findings.is_empty()) {
            println!("{}", f.path);
            for x in &f.findings {
                let sev = if x.severity == Severity::Error { "error" } else { "warn " };
                let at = x.line.map(|n| format!("line {n}: ")).unwrap_or_default();
                println!("  {} {}  {at}{}", x.check, sev, x.message);
            }
        }
        let with = report.files.iter().filter(|f| !f.findings.is_empty()).count();
        println!("{} file(s) checked: {errors} error(s), {warnings} warning(s), in {with} file(s)", report.files.len());
    }
    if errors > 0 {
        1
    } else {
        0
    }
}
