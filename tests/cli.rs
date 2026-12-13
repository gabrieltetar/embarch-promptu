//! The `promptu` binary end to end, against a scratch Claude Code config
//! folder and scratch Promptu config, with invented memory files
//! (`tests/fixtures/memory`). Every run clears the environment, so nothing
//! here reads the real `~/.claude` or `~/.config`.

use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_promptu");
const TODAY: &str = "2026-10-29";

struct Scratch {
    root: PathBuf,
}

impl Scratch {
    fn new(tag: &str) -> Scratch {
        let root = std::env::temp_dir().join(format!(
            "promptu-it-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(root.join("home")).unwrap();
        std::fs::create_dir_all(root.join("claude/projects")).unwrap();
        std::fs::create_dir_all(root.join("cfg")).unwrap();
        Scratch { root }
    }

    fn claude(&self) -> PathBuf {
        self.root.join("claude")
    }

    /// A git checkout under the scratch home.
    fn repo(&self, name: &str) -> PathBuf {
        let r = self.root.join("home/work").join(name);
        std::fs::create_dir_all(r.join(".git")).unwrap();
        r
    }

    fn memdir(&self, project: &Path) -> PathBuf {
        let folder: String = project.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        self.claude().join("projects").join(folder).join("memory")
    }

    /// The fixture memory folder, copied in for `project`.
    fn seed(&self, project: &Path) -> PathBuf {
        let dir = self.memdir(project);
        std::fs::create_dir_all(&dir).unwrap();
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/memory");
        for e in std::fs::read_dir(src).unwrap().flatten() {
            std::fs::copy(e.path(), dir.join(e.file_name())).unwrap();
        }
        dir
    }

    fn mode(&self, mode: &str) {
        std::fs::write(self.root.join("cfg/config.toml"), format!("# test\nmemory_hook = \"{mode}\"\nvoice_skill = \"x\"\n")).unwrap();
    }

    fn cmd(&self, cwd: &Path) -> Command {
        let mut c = Command::new(BIN);
        c.env_clear()
            .env("HOME", self.root.join("home"))
            .env("CLAUDE_CONFIG_DIR", self.claude())
            .env("PROMPTU_CONFIG_DIR", self.root.join("cfg"))
            .env("PROMPTU_TODAY", TODAY)
            .env("TZ", "UTC")
            .current_dir(cwd);
        c
    }

    fn hook(&self, ev: &Value) -> Output {
        self.hook_raw(ev.to_string().as_bytes(), &[])
    }

    fn hook_raw(&self, input: &[u8], env: &[(&str, &str)]) -> Output {
        let mut c = self.cmd(&self.root);
        c.arg("hook").envs(env.iter().copied()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = c.spawn().unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        child.wait_with_output().unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn pre(tool: &str, file: &Path, input: Value) -> Value {
    let mut ti = input;
    ti["file_path"] = json!(file.to_string_lossy());
    json!({
        "session_id": "s-test", "transcript_path": "/dev/null", "cwd": "/",
        "permission_mode": "default", "hook_event_name": "PreToolUse",
        "tool_name": tool, "tool_input": ti, "tool_use_id": "t1"
    })
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).to_string()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).to_string()
}

/// The context a PreToolUse/PostToolUse reply carries, checking its shape.
fn context(o: &Output, event: &str) -> String {
    assert_eq!(o.status.code(), Some(0), "stderr: {}", stderr(o));
    let v: Value = serde_json::from_str(stdout(o).trim()).unwrap_or_else(|e| panic!("{e}: {}", stdout(o)));
    let h = &v["hookSpecificOutput"];
    assert_eq!(h["hookEventName"], event);
    // Warn never decides a permission: the user's own prompt still applies.
    assert!(h.get("permissionDecision").is_none(), "{v}");
    assert_eq!(v.as_object().unwrap().len(), 1, "{v}");
    h["additionalContext"].as_str().unwrap().to_string()
}

fn silent(o: &Output) {
    assert_eq!(o.status.code(), Some(0), "stderr: {}", stderr(o));
    assert!(o.stdout.is_empty(), "stdout: {}", stdout(o));
    assert!(o.stderr.is_empty(), "stderr: {}", stderr(o));
}

const GOOD_RULE: &str = "---\nname: changelog-line\ndescription: Every change gets one changelog line\nkind: rule\nmetadata:\n  type: feedback\n---\n\nEvery change gets one changelog line.\n";
const NO_KIND: &str = "---\nname: changelog-line\ndescription: Every change gets one changelog line\nmetadata:\n  type: feedback\n---\n\nEvery change gets one changelog line.\n";

#[test]
fn writes_outside_memory_and_other_tools_pass_untouched() {
    let s = Scratch::new("outside");
    let repo = s.repo("app");
    let dir = s.seed(&repo);
    silent(&s.hook(&pre("Write", &repo.join("notes.md"), json!({ "content": NO_KIND }))));
    silent(&s.hook(&pre("Read", &dir.join("x.md"), json!({}))));
    silent(&s.hook(&pre("Write", &dir.join("data.json"), json!({ "content": "{}" }))));
    // A subfolder of a memory folder is not a memory file.
    silent(&s.hook(&pre("Write", &dir.join("logs/x.md"), json!({ "content": NO_KIND }))));
    // A MEMORY.md that is not in a memory folder.
    silent(&s.hook(&pre("Write", &repo.join("MEMORY.md"), json!({ "content": "- [x](y.md) — z\n" }))));
}

#[test]
fn a_well_labelled_write_is_silent() {
    let s = Scratch::new("good");
    let dir = s.seed(&s.repo("app"));
    silent(&s.hook(&pre("Write", &dir.join("changelog-line.md"), json!({ "content": GOOD_RULE }))));
}

#[test]
fn warn_mode_lets_the_write_through_and_tells_claude_what_to_fix() {
    let s = Scratch::new("warn");
    let dir = s.seed(&s.repo("app"));
    // No config file: warn is the default.
    let o = s.hook(&pre("Write", &dir.join("changelog-line.md"), json!({ "content": NO_KIND })));
    let ctx = context(&o, "PreToolUse");
    assert!(ctx.contains("warn mode") && ctx.contains("- T2:"), "{ctx}");
    assert!(ctx.contains("changelog-line.md"));
}

#[test]
fn block_mode_refuses_an_error_with_exit_2_and_lets_a_warning_through() {
    let s = Scratch::new("block");
    let dir = s.seed(&s.repo("app"));
    s.mode("block");
    let o = s.hook(&pre("Write", &dir.join("changelog-line.md"), json!({ "content": NO_KIND })));
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
    assert!(stderr(&o).contains("refused") && stderr(&o).contains("- T2:"), "{}", stderr(&o));

    // A trap with no source is a warning only.
    let trap = GOOD_RULE.replace("kind: rule", "kind: trap");
    let ctx = context(&s.hook(&pre("Write", &dir.join("t.md"), json!({ "content": trap }))), "PreToolUse");
    assert!(ctx.contains("T5") && !ctx.contains("warn mode"), "{ctx}");

    // The environment wins over the file.
    let o = s.hook_raw(pre("Write", &dir.join("changelog-line.md"), json!({ "content": NO_KIND })).to_string().as_bytes(), &[("PROMPTU_MEMORY_HOOK", "warn")]);
    assert!(context(&o, "PreToolUse").contains("T2"));
}

#[test]
fn off_mode_and_bad_input_fail_open() {
    let s = Scratch::new("open");
    let dir = s.seed(&s.repo("app"));
    s.mode("block");
    for input in [&b""[..], b"not json", b"{\"hook_event_name\": 3}", b"[]", b"{\"tool_name\":\"Write\",\"tool_input\":{\"file_path\":7}}"] {
        silent(&s.hook_raw(input, &[]));
    }
    s.mode("off");
    silent(&s.hook(&pre("Write", &dir.join("changelog-line.md"), json!({ "content": NO_KIND }))));
    // An unknown mode is warn, never block.
    s.mode("strict");
    assert!(context(&s.hook(&pre("Write", &dir.join("changelog-line.md"), json!({ "content": NO_KIND }))), "PreToolUse").contains("warn mode"));
}

#[test]
fn an_edit_is_checked_as_the_file_it_leaves_and_one_that_would_not_apply_is_left_alone() {
    let s = Scratch::new("edit");
    let dir = s.seed(&s.repo("app"));
    s.mode("block");
    let f = dir.join("clamp-trap.md");
    // Dropping a field: T7.
    let o = s.hook(&pre("Edit", &f, json!({ "old_string": "source: docs/missing-fixture-note.md\n", "new_string": "" })));
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("T7") && stderr(&o).contains("`source`"), "{}", stderr(&o));
    // An appended update paragraph: T6, with its line.
    let o = s.hook(&pre("Edit", &f, json!({ "old_string": "Push the lever fully down first.\n", "new_string": "Push the lever fully down first.\n\n**Update 2026-10-29:** it was the clamp.\n" })));
    assert!(stderr(&o).contains("T6 (line 12)"), "{}", stderr(&o));
    // old_string not in the file: Claude Code refuses the edit itself.
    silent(&s.hook(&pre("Edit", &f, json!({ "old_string": "no such text", "new_string": "x" }))));
    // A clean body edit passes.
    silent(&s.hook(&pre("Edit", &f, json!({ "old_string": "Push the lever fully down first.", "new_string": "Push the lever all the way down first." }))));
    // MultiEdit applies in order.
    let o = s.hook(&pre("MultiEdit", &f, json!({ "edits": [
        { "old_string": "kind: trap", "new_string": "kind: status" },
        { "old_string": "first.", "new_string": "first!" }
    ] })));
    let err = stderr(&o);
    assert!(err.contains("T3") && err.contains("T4"), "{err}");
}

#[test]
fn an_index_write_is_checked_on_the_lines_it_touches_only() {
    let s = Scratch::new("index");
    let dir = s.seed(&s.repo("app"));
    s.mode("block");
    let idx = dir.join("MEMORY.md");
    // The legacy long line above every header is untouched: a short new line passes.
    let o = s.hook(&pre("Edit", &idx, json!({
        "old_string": "## tooling\n",
        "new_string": "## tooling\n- [Orphan](orphan.md) — prefers metric units in reports\n"
    })));
    silent(&o);
    // A long new line, a duplicate link, and a new domain.
    let long = format!("- [Soak again](soak-test.md) — {}\n", "a fact that rambles ".repeat(9));
    let o = s.hook(&pre("Edit", &idx, json!({ "old_string": "## tooling\n", "new_string": format!("## tooling\n{long}\n## fleet\n") })));
    let err = stderr(&o);
    assert_eq!(o.status.code(), Some(2));
    for want in ["I1", "I4", "I3", "use one of: testing · tooling"] {
        assert!(err.contains(want), "{want}: {err}");
    }
    // A link to a file not there yet is a warning, so it goes through.
    let o = s.hook(&pre("Edit", &idx, json!({ "old_string": "## tooling\n", "new_string": "## tooling\n- [Soon](soon.md) — written next\n" })));
    assert!(context(&o, "PreToolUse").contains("I5"));
}

#[test]
fn block_mode_can_create_a_new_index_and_give_a_legacy_one_its_domains() {
    let s = Scratch::new("headers");
    let repo = s.repo("app");
    let dir = s.memdir(&repo);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("soak.md"), "").unwrap();
    s.mode("block");
    let idx = dir.join("MEMORY.md");
    let with_headers = "## testing\n- [Soak](soak.md) — the soak runs nightly\n";
    // A new index: its headers are free.
    silent(&s.hook(&pre("Write", &idx, json!({ "content": with_headers }))));
    // An index with no headers yet: the write that adds them goes through...
    std::fs::write(&idx, "- [Soak](soak.md) — the soak runs nightly\n").unwrap();
    silent(&s.hook(&pre("Write", &idx, json!({ "content": with_headers }))));
    // ...and once it has them, a new one is refused,
    std::fs::write(&idx, with_headers).unwrap();
    let o = s.hook(&pre("Edit", &idx, json!({ "old_string": "## testing\n", "new_string": "## testing\n\n## other\n" })));
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("I3") && stderr(&o).contains("use one of: testing"), "{}", stderr(&o));
    // ...and so is the first of two writes that would dodge that: dropping
    // every header so the next write starts from none.
    let o = s.hook(&pre("Edit", &idx, json!({ "old_string": "## testing\n", "new_string": "" })));
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("removes every domain header"), "{}", stderr(&o));
}

#[test]
fn post_tool_use_on_the_index_names_the_orphans() {
    let s = Scratch::new("post");
    let dir = s.seed(&s.repo("app"));
    let ev = json!({
        "session_id": "s", "cwd": "/", "hook_event_name": "PostToolUse", "tool_name": "Edit",
        "tool_input": { "file_path": dir.join("MEMORY.md"), "old_string": "a", "new_string": "b" },
        "tool_response": {}, "tool_use_id": "t"
    });
    let ctx = context(&s.hook(&ev), "PostToolUse");
    assert!(ctx.contains("O1") && ctx.contains("orphan.md"), "{ctx}");
    // A topic-file write gets nothing after the fact.
    let mut topic = ev.clone();
    topic["tool_input"]["file_path"] = json!(dir.join("orphan.md"));
    silent(&s.hook(&topic));
}

#[test]
fn a_configured_memory_folder_and_a_relative_path_are_recognised() {
    let s = Scratch::new("cfgdir");
    let repo = s.repo("app");
    let custom = s.root.join("home/elsewhere/mem");
    std::fs::create_dir_all(&custom).unwrap();
    std::fs::write(s.claude().join("settings.json"), json!({ "autoMemoryDirectory": "~/elsewhere/mem" }).to_string()).unwrap();
    let mut ev = pre("Write", Path::new("note.md"), json!({ "content": NO_KIND }));
    ev["cwd"] = json!(repo.to_string_lossy());
    // Relative to cwd it is repo/note.md: not memory.
    silent(&s.hook(&ev));
    ev["cwd"] = json!(custom.to_string_lossy());
    ev["tool_input"]["file_path"] = json!(custom.join("note.md"));
    let mut in_repo = ev.clone();
    in_repo["cwd"] = json!(repo.to_string_lossy());
    assert!(context(&s.hook(&in_repo), "PreToolUse").contains("T2"));
}

fn inventory(s: &Scratch, cwd: &Path) -> Value {
    let o = s.cmd(cwd).args(["memory", "--json"]).output().unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    serde_json::from_slice(&o.stdout).unwrap()
}

fn entry<'a>(inv: &'a Value, file: &str) -> &'a Value {
    inv["entries"].as_array().unwrap().iter().find(|e| e["file"].as_str().unwrap().ends_with(file)).unwrap_or_else(|| panic!("{file}"))
}

fn flags(e: &Value) -> Vec<&str> {
    e["flags"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect()
}

#[test]
fn the_inventory_groups_and_flags_the_fixture() {
    let s = Scratch::new("inv");
    let repo = s.repo("app");
    std::fs::create_dir_all(repo.join("tools")).unwrap();
    std::fs::write(repo.join("tools/lint.sh"), "#!/bin/sh\n").unwrap();
    std::fs::write(repo.join("CLAUDE.md"), "# app\n\nIntro line.\n\n## Build\nUse the build script.\n\n## Git\nWork on main.\n").unwrap();
    std::fs::write(s.claude().join("CLAUDE.md"), "## Units\nUse metric units.\n").unwrap();
    let dir = s.seed(&repo);
    std::fs::create_dir_all(dir.join("notes")).unwrap();
    std::fs::write(dir.join("notes/extra.md"), "x").unwrap();
    let mut index = std::fs::read_to_string(dir.join("MEMORY.md")).unwrap();
    index.push_str("- [Top](#top) — an anchor\n- [Site](https://example.com/a) — a page\n- [Extra](notes/extra.md) — a file in a subfolder\n");
    std::fs::write(dir.join("MEMORY.md"), index).unwrap();
    let inv = inventory(&s, &repo.join("tools"));

    assert_eq!(inv["promptu"], 1);
    assert_eq!(inv["hook"], "warn");
    assert_eq!(inv["project_root"], repo.to_string_lossy().as_ref());
    assert_eq!(inv["memory"]["path"], dir.to_string_lossy().as_ref());
    assert_eq!(inv["memory"]["chosen_by"], "default");
    assert_eq!(inv["memory"]["source_root"], repo.to_string_lossy().as_ref());
    let scopes: Vec<&str> = inv["scopes"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(scopes, ["user", "auto", "project", "hooks"]);
    assert_eq!(inv["scopes"][1]["domains"], json!(["testing", "tooling"]));
    assert_eq!(inv["scopes"][2]["domains"], json!(["Build", "Git"]));

    let board = entry(&inv, "soak-test.md");
    assert_eq!((board["domain"].as_str(), board["kind"].as_str(), board["type"].as_str()), (Some("testing"), Some("status"), Some("project")));
    assert_eq!(flags(board), ["review_by_past"]);
    assert_eq!(board["modified"], "2026-09-15");
    assert_eq!(board["age_days"], 44);
    assert_eq!(board["id"].as_str().unwrap().len(), 6);
    assert_eq!(flags(entry(&inv, "clamp-trap.md")), ["source_missing"]);
    // The harness-moved shape (every label under metadata:) reads the same.
    let flash = entry(&inv, "lint-script.md");
    assert_eq!((flash["kind"].as_str(), flash["type"].as_str()), (Some("rule"), Some("feedback")));
    assert_eq!(flash["source"], json!(["tools/lint.sh"]));
    assert!(flags(flash).is_empty());
    assert_eq!(entry(&inv, "lint-script.md")["stale"], false);
    assert_eq!(flags(entry(&inv, "old-habit.md")), ["no_kind", "no_domain"]);
    assert_eq!(flags(entry(&inv, "orphan.md")), ["unindexed"]);
    assert_eq!(flags(entry(&inv, "gone.md")), ["dead_link"]);
    // An anchor and a URL are not memories; a file in a subfolder is not dead.
    assert!(inv["entries"].as_array().unwrap().iter().all(|e| !e["file"].as_str().unwrap().contains("#top") && !e["file"].as_str().unwrap().contains("example.com")));
    let sub = entry(&inv, "notes/extra.md");
    assert!(flags(sub).is_empty() && sub["stale"] == false, "{sub}");
    assert!(entry(&inv, "old-habit.md")["chars"].as_u64().unwrap() > 150);

    // Order: domains in header order, the domainless last; kinds in their
    // fixed order inside a domain, the unlabelled last.
    let auto: Vec<&str> = inv["entries"].as_array().unwrap().iter().filter(|e| e["scope"] == "auto").map(|e| e["file"].as_str().unwrap().rsplit('/').next().unwrap()).collect();
    assert_eq!(auto, ["clamp-trap.md", "soak-test.md", "lint-script.md", "gone.md", "extra.md", "orphan.md", "old-habit.md"]);
    let md = entry(&inv, "app/CLAUDE.md");
    assert_eq!(md["id"], "claude-md");
    assert_eq!(inv["counts"]["stale"], 5);

    // The text view says the same, one line per entry.
    let o = s.cmd(&repo).arg("memory").output().unwrap();
    let text = stdout(&o);
    assert!(text.contains("  ## testing") && text.contains("review_by_past") && text.contains("warn mode"), "{text}");
}

#[test]
fn a_worktree_session_reads_the_main_checkouts_memory_and_sources() {
    let s = Scratch::new("wt");
    let main = s.repo("app");
    // A source only the main checkout holds (a git-excluded folder, say).
    std::fs::create_dir_all(main.join("docs")).unwrap();
    std::fs::write(main.join("docs/missing-fixture-note.md"), "x").unwrap();
    s.seed(&main);
    let wt = s.root.join("home/work/app-ABC-1");
    std::fs::create_dir_all(&wt).unwrap();
    let wtgit = main.join(".git/worktrees/app-ABC-1");
    std::fs::create_dir_all(&wtgit).unwrap();
    std::fs::write(wt.join(".git"), format!("gitdir: {}\n", wtgit.display())).unwrap();
    std::fs::write(wtgit.join("commondir"), "../..\n").unwrap();
    std::fs::write(wtgit.join("gitdir"), format!("{}\n", wt.join(".git").display())).unwrap();

    let inv = inventory(&s, &wt);
    assert_eq!(inv["project_root"], main.to_string_lossy().as_ref());
    assert_eq!(inv["memory"]["source_root"], main.to_string_lossy().as_ref());
    assert!(flags(entry(&inv, "clamp-trap.md")).is_empty());
}

#[test]
fn memory_check_reads_non_ascii_files_without_panicking() {
    let s = Scratch::new("utf8");
    let repo = s.repo("app");
    let dir = s.memdir(&repo);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("café.md"),
        "---\nname: café\ndescription: Ünïcödé everywhere\nkind: status\nreview-by: 2026-1é-01\n---\n\nUpdated 2026-10-0é: still fine\n",
    )
    .unwrap();
    std::fs::write(dir.join("MEMORY.md"), "## résumé\n- [Café](café.md) — façade, naïve, 日本語\n").unwrap();
    let o = s.cmd(&repo).args(["memory", "check", "--json"]).output().unwrap();
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    let r: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(r["errors"], 1); // T4 only: the "Updated" line has no real date
    let o = s.cmd(&repo).args(["memory"]).output().unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
}

/// The exit-3 path, through a panic only a debug build can be asked for
/// (`PROMPTU_DEBUG_PANIC`; `debug_panic` in main.rs is empty in a release
/// build). The binary under test is a debug build whenever this test is.
#[cfg(debug_assertions)]
#[test]
fn a_panic_in_a_memory_command_is_one_line_and_exit_3() {
    let s = Scratch::new("panic");
    let repo = s.repo("app");
    s.seed(&repo);
    for args in [&["memory", "check"][..], &["memory", "--json"][..]] {
        let o = s.cmd(&repo).args(args).env("PROMPTU_DEBUG_PANIC", "1").output().unwrap();
        assert_eq!(o.status.code(), Some(3), "{args:?}");
        assert!(o.stdout.is_empty());
        let err = stderr(&o);
        assert_eq!(err.lines().count(), 1, "{err}");
        assert!(err.starts_with("promptu: internal error: PROMPTU_DEBUG_PANIC is set: a test asked for this panic (at src/main.rs:"), "{err}");
    }
    // The hook fails open instead, and the variable does not reach it.
    let o = s.hook_raw(b"{}", &[("PROMPTU_DEBUG_PANIC", "1")]);
    silent(&o);
}

#[test]
fn memory_check_reports_and_gates() {
    let s = Scratch::new("check");
    let repo = s.repo("app");
    s.seed(&repo);
    let o = s.cmd(&repo).args(["memory", "check", "--json"]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let r: Value = serde_json::from_slice(&o.stdout).unwrap();
    let by: Vec<(String, Vec<String>)> = r["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            let name = f["path"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
            (name, f["findings"].as_array().unwrap().iter().map(|x| x["check"].as_str().unwrap().to_string()).collect())
        })
        .collect();
    let get = |n: &str| by.iter().find(|(f, _)| f == n).map(|(_, c)| c.clone()).unwrap();
    assert_eq!(by[0].0, "MEMORY.md");
    assert_eq!(get("MEMORY.md"), ["I1", "I2", "I5", "O1"]);
    assert_eq!(get("soak-test.md"), ["T4"]);
    assert_eq!(get("old-habit.md"), ["T2"]);
    assert!(get("lint-script.md").is_empty());
    assert!(get("clamp-trap.md").is_empty());
    assert_eq!(r["errors"], 4);

    // The index named on its own: no O1, which is a check on a folder.
    let idx = s.memdir(&repo).join("MEMORY.md");
    let o = s.cmd(&repo).args(["memory", "check", "--json"]).arg(&idx).output().unwrap();
    let r: Value = serde_json::from_slice(&o.stdout).unwrap();
    let checks: Vec<&str> = r["files"][0]["findings"].as_array().unwrap().iter().map(|x| x["check"].as_str().unwrap()).collect();
    assert_eq!(checks, ["I1", "I2", "I5"]);
    // A clean file alone passes; a missing path is a usage error.
    let clean = s.memdir(&repo).join("lint-script.md");
    assert_eq!(s.cmd(&repo).args(["memory", "check"]).arg(&clean).output().unwrap().status.code(), Some(0));
    assert_eq!(s.cmd(&repo).args(["memory", "check", "/no/such/place"]).output().unwrap().status.code(), Some(2));
}

/// One transcript line, as Claude Code writes it.
fn record(kind: &str, cwd: &Path, ts: &str, content: Value, extra: Value) -> String {
    let mut r = json!({"type": kind, "cwd": cwd.to_string_lossy(), "timestamp": ts, "message": {"role": kind, "content": content}});
    for (k, v) in extra.as_object().unwrap() {
        r[k] = v.clone();
    }
    r.to_string()
}

#[test]
fn where_it_is_used_comes_from_this_projects_footers_of_the_last_30_days() {
    let s = Scratch::new("used");
    let repo = s.repo("app");
    let other = s.repo("other");
    s.seed(&repo);
    // The ids, from the inventory itself; nothing scanned with --no-used.
    let o = s.cmd(&repo).args(["memory", "--json", "--no-used"]).output().unwrap();
    let inv: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(inv["used_scanned"], false);
    assert_eq!(inv["used_claude_md"], json!([]));
    let clamp = entry(&inv, "clamp-trap.md")["id"].as_str().unwrap().to_string();
    let soak = entry(&inv, "soak-test.md")["id"].as_str().unwrap().to_string();

    let sent = |n: &str, fill: &str| format!("## Goal\nrough words\n\n— promptu bench-session@{n} asked=board:other filled={fill}");
    let rendered = format!("{{\n  \"footer\": \"— promptu research-explain@1 filled=use:memory.{soak}\",\n  \"prompt\": \"x\"\n}}");
    let lines = [
        // Sent from the chat: two fills, one of them the global CLAUDE.md.
        record("user", &repo.join("src"), "2026-10-20T10:00:00Z", json!(sent("1", &format!("flash:memory.{clamp},gate:memory.claude-md"))), json!({})),
        // The same footer again in this transcript: counted once.
        record("user", &repo, "2026-10-21T10:00:00Z", json!(sent("1", &format!("flash:memory.{clamp},gate:memory.claude-md"))), json!({})),
        // A fill the owner changed (`!`), sent as blocks.
        record("user", &repo, "2026-10-25T09:00:00Z", json!([{"type": "text", "text": format!("## Goal\nx\n\n— promptu debug-failure@1 filled=first:memory.{clamp}!")}]), json!({})),
        // Render's JSON in a tool result, the terminal skill's: shown, never sent, so no use (P3).
        record("user", &repo, "2026-10-26T09:00:00Z", json!([{"type": "tool_result", "tool_use_id": "t1", "content": rendered}]), json!({})),
        // Too old, a meta line, a sidechain, another project, Claude's own text: none count.
        record("user", &repo, "2026-09-20T10:00:00Z", json!(sent("2", &format!("flash:memory.{soak}"))), json!({})),
        record("user", &repo, "2026-10-22T10:00:00Z", json!(sent("3", &format!("flash:memory.{soak}"))), json!({"isMeta": true})),
        record("user", &repo, "2026-10-22T10:00:00Z", json!(sent("4", &format!("flash:memory.{soak}"))), json!({"isSidechain": true})),
        record("user", &other, "2026-10-22T10:00:00Z", json!(sent("5", &format!("flash:memory.{soak}"))), json!({})),
        record("assistant", &repo, "2026-10-22T10:00:00Z", json!([{"type": "text", "text": sent("6", &format!("flash:memory.{soak}"))}]), json!({})),
        "not json — promptu x".to_string(),
    ];
    let tdir = s.claude().join("projects/-x-app");
    std::fs::create_dir_all(tdir.join("s1/subagents")).unwrap();
    std::fs::write(tdir.join("s1.jsonl"), lines.join("\n") + "\n").unwrap();
    // A subagent's own transcript, and a file untouched for two months: not read.
    std::fs::write(tdir.join("s1/subagents/a.jsonl"), record("user", &repo, "2026-10-22T10:00:00Z", json!(sent("7", &format!("flash:memory.{soak}"))), json!({})) + "\n").unwrap();
    let old = tdir.join("s0.jsonl");
    std::fs::write(&old, record("user", &repo, "2026-10-22T10:00:00Z", json!(sent("8", &format!("flash:memory.{soak}"))), json!({})) + "\n").unwrap();
    let f = std::fs::File::options().write(true).open(&old).unwrap();
    f.set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_756_684_800)).unwrap(); // 2025-09-01

    let inv = inventory(&s, &repo);
    assert_eq!(inv["used_scanned"], true);
    assert_eq!(
        entry(&inv, "clamp-trap.md")["used"],
        json!([
            {"pattern": "debug-failure", "question": "first", "date": "2026-10-25", "changed": true},
            {"pattern": "bench-session", "question": "flash", "date": "2026-10-20", "changed": false},
        ])
    );
    assert_eq!(entry(&inv, "soak-test.md")["used"], json!([]));
    assert_eq!(inv["used_claude_md"], json!([{"pattern": "bench-session", "question": "gate", "date": "2026-10-20", "changed": false}]));
    // The text view counts them.
    let text = stdout(&s.cmd(&repo).arg("memory").output().unwrap());
    assert!(text.contains("used 2×") && text.contains("CLAUDE.md used 1×"), "{text}");
}

#[test]
fn patterns_lists_the_task_patterns_for_a_picker() {
    let s = Scratch::new("patterns");
    let o = s.cmd(&s.root).args(["patterns", "--json", "--have", "desk"]).output().unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["promptu"], 1);
    let list = v["patterns"].as_array().unwrap();
    let names: Vec<&str> = list.iter().map(|p| p["name"].as_str().unwrap()).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);
    assert_eq!(names.len(), 11);
    assert!(!names.iter().any(|n| n.starts_with('_') || *n == "house-rules" || *n == "bench-state"));
    let ii = list.iter().find(|p| p["name"] == "implement-issue").unwrap();
    assert_eq!((ii["version"].as_u64(), ii["desk"].as_str()), (Some(1), Some("default")));
    assert!(ii["summary"].as_str().unwrap().starts_with("Build a feature") && ii["description"].as_str().unwrap().len() > ii["summary"].as_str().unwrap().len());
    let text = stdout(&s.cmd(&s.root).arg("patterns").output().unwrap());
    assert_eq!(text.lines().count(), 11);
    assert!(text.lines().any(|l| l.starts_with("handoff@1  Have this session")), "{text}");
    // A set that does not load is a usage error.
    let o = s.cmd(&s.root).arg("patterns").env("PROMPTU_PATTERNS", "/no/such/folder").output().unwrap();
    assert_eq!(o.status.code(), Some(2));
}

/// One synthetic call and its result, as two transcript lines.
fn call_lines(id: &str, tool: &str, input: Value, result: &str) -> String {
    format!(
        "{}\n{}\n",
        json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":tool,"input":input}]}}),
        json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":id,"content":result}]}})
    )
}

#[test]
fn calls_counts_per_subagent_and_class_from_synthetic_transcripts() {
    let s = Scratch::new("calls");
    let proj = s.claude().join("projects/p");
    let subs = proj.join("sess1/subagents");
    std::fs::create_dir_all(&subs).unwrap();
    std::fs::write(
        proj.join("sess1.jsonl"),
        call_lines("m1", "Read", json!({"file_path": "/w/src/a.rs"}), "abcde") + &call_lines("m2", "Bash", json!({"command": "cargo build"}), "ok"),
    )
    .unwrap();
    std::fs::write(
        subs.join("agent-abc123.jsonl"),
        call_lines("s1", "Bash", json!({"command": "git log -3"}), "0123456789") + &call_lines("s2", "Read", json!({"file_path": "/w/app/prj.conf"}), "xy"),
    )
    .unwrap();
    std::fs::write(subs.join("agent-abc123.meta.json"), r#"{"description":"review round"}"#).unwrap();

    // By session id; the table has one row per thread and a total.
    let o = s.cmd(&s.root).args(["calls", "sess1"]).output().unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let t = stdout(&o);
    assert!(t.lines().any(|l| l.starts_with("main") && l.contains(" 2 ") && l.contains("7")), "{t}");
    assert!(t.lines().any(|l| l.contains("abc123 review round") && l.contains("1/10")), "{t}");
    assert!(t.lines().last().unwrap().starts_with("total") && t.contains("19"), "{t}");

    // One class, one subagent: its calls with sizes.
    let o = s.cmd(&s.root).args(["calls", "sess1", "--subagent", "abc", "--class", "git"]).output().unwrap();
    let t = stdout(&o);
    assert!(t.contains("[git]: 1 calls, 10 chars") && t.contains("10  Bash  git log -3"), "{t}");
    assert!(!t.contains("cargo"), "{t}");

    // JSON carries the same numbers.
    let o = s.cmd(&s.root).args(["calls", "sess1", "--json"]).output().unwrap();
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v[1]["by_class"]["config"], json!({"calls": 1, "result_chars": 2}));

    let o = s.cmd(&s.root).args(["calls", "nope"]).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    let o = s.cmd(&s.root).args(["calls", "sess1", "--subagent", "zzz"]).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn prior_lists_an_earlier_runs_questions_and_answers_and_writes_nothing() {
    let s = Scratch::new("prior");
    let repo = s.repo("app");
    let prompt = "## Goal\ninterview me\n\n— promptu research-explain@1 asked=a:rec";
    let dir = s.claude().join("projects/-x-app");
    std::fs::create_dir_all(&dir).unwrap();
    let ask = json!([{"type": "tool_use", "id": "t1", "name": "AskUserQuestion", "input": {"questions": [{"question": "Which board?", "header": "Board", "multiSelect": false, "options": [{"label": "A", "description": "a"}, {"label": "B", "description": "b"}]}]}}]);
    let mine = [
        record("user", &repo, "2026-11-01T10:00:00Z", json!(prompt), json!({})),
        record("assistant", &repo, "2026-11-01T10:01:00Z", ask, json!({})),
        record("user", &repo, "2026-11-01T10:02:00Z", json!([{"type": "tool_result", "tool_use_id": "t1", "content": "User answered: Which board?=B"}]), json!({})),
    ];
    std::fs::write(dir.join("mine.jsonl"), mine.join("\n") + "\n").unwrap();
    // Another prompt's session, with its own question: not listed.
    let other = [record("user", &repo, "2026-11-02T10:00:00Z", json!("## Goal\nfix a bug\n\n— promptu debug-failure@1"), json!({})), record("assistant", &repo, "2026-11-02T10:01:00Z", json!([{"type": "tool_use", "id": "t9", "name": "AskUserQuestion", "input": {"questions": [{"question": "LEAKED?", "options": []}]}}]), json!({}))];
    std::fs::write(dir.join("other.jsonl"), other.join("\n") + "\n").unwrap();
    let pf = s.root.join("prompt.md");
    std::fs::write(&pf, prompt).unwrap();
    let before: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| (e.file_name(), std::fs::metadata(e.path()).unwrap().len())).collect();

    let o = s.cmd(&repo).arg("prior").arg(&pf).arg("--projects").arg(&dir).arg("--json").output().unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(v["sessions"][0]["session"], "mine");
    assert_eq!(v["sessions"][0]["calls"][0]["questions"][0]["options"][1]["label"], "B");
    assert_eq!(v["sessions"][0]["calls"][0]["answer"], "User answered: Which board?=B");
    assert!(!String::from_utf8_lossy(&o.stdout).contains("LEAKED"));
    // The default folder is this project's under the config home.
    let o = s.cmd(&repo).arg("prior").arg(&pf).output().unwrap();
    assert_eq!(o.status.code(), Some(2), "{}", stderr(&o));
    // The text view; a missing folder is exit 2.
    let o = s.cmd(&repo).arg("prior").arg(&pf).arg("--projects").arg(&dir).output().unwrap();
    assert!(stdout(&o).contains("answer: User answered: Which board?=B"), "{}", stdout(&o));
    let o = s.cmd(&repo).arg("prior").arg(&pf).arg("--projects").arg(s.root.join("nope")).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    let after: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| (e.file_name(), std::fs::metadata(e.path()).unwrap().len())).collect();
    assert_eq!(before, after);
}

#[test]
fn a_shell_write_to_a_memory_index_warns_and_names_edit_and_a_read_is_silent() {
    let s = Scratch::new("bash");
    let dir = s.seed(&s.repo("app"));
    let idx = dir.join("MEMORY.md");
    let bash = |cmd: String| {
        let mut ev = pre("Bash", &idx, json!({ "command": cmd }));
        ev["tool_input"].as_object_mut().unwrap().remove("file_path");
        ev
    };
    let i = idx.display();
    for cmd in [format!("python3 -c \"open('{i}','w').write('x')\""), format!("echo '- [a](a.md) — b' >> {i}"), format!("sed -i 's/a/b/' {i}")] {
        let ctx = context(&s.hook(&bash(cmd.clone())), "PreToolUse");
        assert!(ctx.contains("Edit tool"), "{cmd}: {ctx}");
    }
    // Block mode still never refuses a Bash command.
    s.mode("block");
    assert!(context(&s.hook(&bash(format!("echo x >> {i}"))), "PreToolUse").contains("Edit tool"));
    // Reads, and writes elsewhere, get nothing.
    for cmd in [format!("cat {i}"), format!("grep -n tooling {i} 2>&1"), format!("wc -l {i} > /dev/null"), "echo x >> /tmp/MEMORY.md".to_string(), format!("echo x >> {}", dir.join("soak-test.md").display())] {
        silent(&s.hook(&bash(cmd)));
    }
}

fn rule(name: &str, enabled: bool, action: &str, extra: &str) -> String {
    format!("---\nname: {name}\nenabled: {enabled}\nevent: bash\naction: {action}\n{extra}---\nMessage body.\n")
}

fn hook_fixture(s: &Scratch, repo: &Path) -> PathBuf {
    let rules = s.root.join("rules");
    std::fs::create_dir_all(&rules).unwrap();
    std::fs::write(rules.join("no-force.md"), rule("no-force", true, "block", "pattern: git push --force\n")).unwrap();
    std::fs::write(rules.join("off.md"), rule("off", false, "warn", "pattern: x\n")).unwrap();
    std::fs::write(rules.join("scoped.md"), rule("scoped", true, "warn", "cwd: /work/.*\nconditions:\n  - field: command\n    operator: regex_match\n    pattern: rm -rf\n  - field: file_path\n    operator: contains\n    pattern: build\n")).unwrap();
    std::fs::write(rules.join("plain.md"), "no frontmatter at all\n").unwrap();
    std::fs::write(rules.join("odd.md"), rule("odd", true, "explode", "pattern: y\n")).unwrap();
    std::fs::create_dir_all(repo.join(".claude")).unwrap();
    std::fs::write(repo.join(".claude/hookify.local-one.local.md"), rule("local-one", true, "warn", "pattern: TODO\n")).unwrap();
    std::fs::write(repo.join(".claude/hookify.skipped.local.md"), rule("skipped", false, "warn", "pattern: z\n")).unwrap();
    std::fs::write(repo.join(".claude/hookify.notlocal.md"), rule("notlocal", true, "warn", "pattern: z\n")).unwrap();
    rules
}

fn hook<'a>(inv: &'a Value, name: &str) -> &'a Value {
    inv["hooks"].as_array().unwrap().iter().find(|h| h["name"] == name).unwrap_or_else(|| panic!("{name}"))
}

#[test]
fn the_inventory_lists_enabled_hook_rules_from_both_folders() {
    let s = Scratch::new("hooks");
    let repo = s.repo("app");
    let rules = hook_fixture(&s, &repo);
    std::fs::write(s.root.join("cfg/config.toml"), format!("hook_rules_dir = \"{}\"\n", rules.display())).unwrap();
    let inv = inventory(&s, &repo);

    let names: Vec<&str> = inv["hooks"].as_array().unwrap().iter().map(|h| h["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["no-force", "odd", "plain", "scoped", "local-one"]);
    let h = hook(&inv, "no-force");
    assert_eq!((h["action"].as_str(), h["matches"].as_str(), h["applies"].as_str()), (Some("block"), Some("git push --force"), Some("everywhere")));
    assert_eq!(h["file"], rules.join("no-force.md").to_string_lossy().as_ref());
    assert_eq!(h["problem"], Value::Null);
    let h = hook(&inv, "scoped");
    assert_eq!(h["matches"], "command regex_match rm -rf and file_path contains build");
    assert_eq!(h["applies"], "folders matching /work/.*");
    let h = hook(&inv, "local-one");
    assert_eq!((h["source"].as_str(), h["applies"].as_str()), (Some("repo"), Some("this repo")));
    assert!(hook(&inv, "plain")["problem"].as_str().unwrap().contains("no frontmatter"));
    assert!(hook(&inv, "odd")["problem"].as_str().unwrap().contains("unknown action"));
    assert_eq!(inv["scopes"][3]["files"].as_array().unwrap().len(), 5);

    let o = s.cmd(&repo).arg("memory").output().unwrap();
    let text = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(text.contains("Hooks · 5 rules") && text.contains("no-force") && text.contains("[no frontmatter]"), "{text}");
}

#[test]
fn with_no_rules_folder_only_the_repos_hookify_rules_are_listed() {
    let s = Scratch::new("hooks-unset");
    let repo = s.repo("app");
    hook_fixture(&s, &repo);
    let inv = inventory(&s, &repo);
    let names: Vec<&str> = inv["hooks"].as_array().unwrap().iter().map(|h| h["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["local-one"]);
}

#[test]
fn a_memory_entry_with_an_enforced_by_line_names_the_rule_file() {
    let s = Scratch::new("hooks-enforced");
    let repo = s.repo("app");
    let rules = hook_fixture(&s, &repo);
    std::fs::write(s.root.join("cfg/config.toml"), format!("hook_rules_dir = \"{}\"\n", rules.display())).unwrap();
    let dir = s.seed(&repo);
    let first = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.file_name().unwrap() != "MEMORY.md").min().unwrap();
    let mut body = std::fs::read_to_string(&first).unwrap();
    body.push_str("\nEnforced by hook-rules/no-force.md\n");
    std::fs::write(&first, body).unwrap();
    let inv = inventory(&s, &repo);
    let e = entry(&inv, first.file_name().unwrap().to_str().unwrap());
    assert_eq!(e["enforced_by"], rules.join("no-force.md").to_string_lossy().as_ref());
    let others = inv["entries"].as_array().unwrap().iter().filter(|e| e["enforced_by"] != Value::Null).count();
    assert_eq!(others, 1);
}

fn session_start_event(source: &str) -> Value {
    json!({ "session_id": "s-test", "transcript_path": "/dev/null", "cwd": "/", "hook_event_name": "SessionStart", "source": source })
}

fn session_start(s: &Scratch, input: &[u8]) -> Output {
    let mut c = s.cmd(&s.root);
    c.args(["hook", "--session-start"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn session_start_puts_the_memory_contract_in_front_of_claude_on_every_source() {
    let s = Scratch::new("session-start");
    for source in ["startup", "resume", "clear", "compact"] {
        let text = context(&session_start(&s, session_start_event(source).to_string().as_bytes()), "SessionStart");
        assert!(text.starts_with("Promptu checks every write into Claude Code's auto memory and says what to fix."), "{text}");
        assert!(text.contains("`kind:`") && text.contains("150 characters") && text.contains("\"Update:\""), "{text}");
    }
    s.mode("block");
    let text = context(&session_start(&s, session_start_event("startup").to_string().as_bytes()), "SessionStart");
    assert!(text.contains("refuses one that breaks these rules"), "{text}");
}

#[test]
fn session_start_is_silent_when_off_on_other_events_and_on_bad_input() {
    let s = Scratch::new("session-start-quiet");
    silent(&s.hook(&session_start_event("startup")));
    for input in [&b""[..], b"not json", b"[]", b"{\"hook_event_name\":\"PreToolUse\",\"tool_name\":\"Write\"}"] {
        silent(&session_start(&s, input));
    }
    s.mode("off");
    silent(&session_start(&s, session_start_event("startup").to_string().as_bytes()));
}

#[test]
fn the_plugin_registers_the_session_start_hook_beside_the_write_checks() {
    let raw = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin/hooks/hooks.json")).unwrap();
    let hooks: Value = serde_json::from_str(&raw).unwrap();
    let start = &hooks["hooks"]["SessionStart"];
    assert_eq!(start.as_array().unwrap().len(), 1);
    assert!(start[0].get("matcher").is_none());
    assert_eq!(start[0]["hooks"][0]["command"], "promptu hook --session-start");
    assert_eq!(hooks["hooks"]["PreToolUse"][0]["hooks"][0]["command"], "promptu hook");
    assert_eq!(hooks["hooks"]["PostToolUse"][0]["hooks"][0]["command"], "promptu hook");
}
