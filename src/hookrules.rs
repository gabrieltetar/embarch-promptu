use crate::claude;
use crate::frontmatter;
use serde::Serialize;
use serde_yaml::Value;
use std::path::{Path, PathBuf};

pub const RULES_DIR_KEY: &str = "hook_rules_dir";

const ACTIONS: [&str; 2] = ["block", "warn"];
const ENFORCED_PREFIX: &str = "Enforced by ";
const MARKDOWN_SUFFIX: &str = ".md";

#[derive(Debug, Clone, Serialize)]
pub struct HookRule {
    pub name: String,
    pub source: &'static str,
    pub event: Option<String>,
    pub action: Option<String>,
    pub matches: Option<String>,
    pub applies: String,
    pub file: String,
    pub problem: Option<String>,
}

pub fn rules_dir(t: &toml::Table) -> Option<PathBuf> {
    let raw = t.get(RULES_DIR_KEY).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty())?;
    match raw.strip_prefix("~/") {
        Some(rest) => claude::home().map(|h| h.join(rest)),
        None => Some(PathBuf::from(raw)),
    }
}

fn rule_files(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "md"))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(prefix)))
        .collect();
    out.sort();
    out
}

fn describe_conditions(v: &Value) -> Option<String> {
    let items = v.as_sequence()?;
    let parts: Vec<String> = items
        .iter()
        .filter_map(|c| {
            let m = c.as_mapping()?;
            let get = |k: &str| m.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            let part = format!("{} {} {}", get("field"), get("operator"), get("pattern"));
            Some(part.trim().to_string()).filter(|p| !p.is_empty())
        })
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" and "))
    }
}

fn read_rule(path: &Path, source: &'static str, in_repo: bool) -> Option<HookRule> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let stem = path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let file = path.display().to_string();
    let mut rule = HookRule {
        name: stem,
        source,
        event: None,
        action: None,
        matches: None,
        applies: if in_repo { "this repo".into() } else { "everywhere".into() },
        file,
        problem: None,
    };
    let front = frontmatter::parse(&text);
    let map = match (front.present, front.map) {
        (true, Some(m)) => m,
        (true, None) => {
            rule.problem = Some(format!("frontmatter does not parse: {}", front.error.unwrap_or_default()));
            return Some(rule);
        }
        (false, _) => {
            rule.problem = Some("no frontmatter".into());
            return Some(rule);
        }
    };
    if frontmatter::text(&map, "enabled").is_some_and(|e| e.trim().eq_ignore_ascii_case("false")) {
        return None;
    }
    if let Some(n) = frontmatter::text(&map, "name").filter(|n| !n.trim().is_empty()) {
        rule.name = n;
    }
    rule.event = frontmatter::text(&map, "event");
    rule.matches = frontmatter::text(&map, "pattern").or_else(|| map.get("conditions").and_then(describe_conditions));
    if !in_repo {
        if let Some(cwd) = frontmatter::text(&map, "cwd").filter(|c| !c.trim().is_empty()) {
            rule.applies = format!("folders matching {cwd}");
        }
    }
    let mut problems = vec![];
    match frontmatter::text(&map, "action").map(|a| a.trim().to_ascii_lowercase()) {
        Some(a) if ACTIONS.contains(&a.as_str()) => rule.action = Some(a),
        Some(a) => problems.push(format!("unknown action \"{a}\"")),
        None => problems.push("no action".to_string()),
    }
    if rule.matches.is_none() {
        problems.push("no pattern or conditions".to_string());
    }
    if !problems.is_empty() {
        rule.problem = Some(problems.join("; "));
    }
    Some(rule)
}

pub fn collect(rules_dir: Option<&Path>, checkout: &Path) -> Vec<HookRule> {
    let mut out = vec![];
    if let Some(d) = rules_dir {
        out.extend(rule_files(d, "").iter().filter_map(|p| read_rule(p, "user", false)));
    }
    let repo = checkout.join(".claude");
    out.extend(rule_files(&repo, "hookify.").iter().filter(|p| p.to_string_lossy().ends_with(".local.md")).filter_map(|p| read_rule(p, "repo", true)));
    out
}

pub fn enforced_by(body: &str, rules_dir: Option<&Path>) -> Option<String> {
    let line = body.lines().find_map(|l| l.trim().strip_prefix(ENFORCED_PREFIX))?;
    let named = line.trim().trim_matches('`').trim_end_matches('.').trim_matches('`').trim();
    if !named.ends_with(MARKDOWN_SUFFIX) {
        return None;
    }
    let path = Path::new(named);
    if path.is_absolute() {
        return Some(named.to_string());
    }
    match (rules_dir, path.file_name()) {
        (Some(d), Some(n)) => Some(d.join(n).display().to_string()),
        _ => Some(named.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_enforced_by_line_resolves_against_the_rules_folder() {
        let dir = Path::new("/r/rules");
        assert_eq!(enforced_by("why\n\nEnforced by hook-rules/no-x.md\n", Some(dir)).as_deref(), Some("/r/rules/no-x.md"));
        assert_eq!(enforced_by("Enforced by `hook-rules/no-x.md`.", Some(dir)).as_deref(), Some("/r/rules/no-x.md"));
        assert_eq!(enforced_by("Enforced by hook-rules/no-x.md", None).as_deref(), Some("hook-rules/no-x.md"));
        assert_eq!(enforced_by("Enforced by /abs/y.md", Some(dir)).as_deref(), Some("/abs/y.md"));
        assert_eq!(enforced_by("Enforced by the hook", Some(dir)), None);
        assert_eq!(enforced_by("nothing", Some(dir)), None);
    }
}
