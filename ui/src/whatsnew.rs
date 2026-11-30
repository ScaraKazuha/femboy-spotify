//! The update log. CHANGELOG.md (in the repository's folder) is built into the app:
//! after an update the app opens it by itself, once per version, and "What's new" in
//! the ••• menu opens it any time. (The same lines are a release's text on GitHub:
//! see .github/workflows/release.yml.)

use crate::util::*;

const LOG: &str = include_str!("../../CHANGELOG.md");

/// This app's version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The log's versions with their lines, the newest first. (What stands before the
/// first "## " heading is the file's own introduction.)
fn sections(log: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in log.lines() {
        let line = line.trim_end();
        if let Some(version) = line.strip_prefix("## ") {
            out.push((version.trim().to_string(), String::new()));
        } else if let Some((_, text)) = out.last_mut() {
            text.push_str(line);
            text.push('\n');
        }
    }
    out.into_iter().map(|(v, t)| (v, t.trim().to_string())).collect()
}

/// The newest `count` versions as the card shows them.
fn text(log: &str, count: usize) -> String {
    sections(log).iter().take(count).map(|(v, t)| format!("{v}\n{t}")).collect::<Vec<_>>().join("\n\n")
}

/// Opens the log (the newest four versions).
pub fn open() {
    let plain = crate::icons::plain();
    set_text(&el("whatsnew-title"), if plain { "What's new" } else { "what's new ♡" });
    set_text(&el("whatsnew-ok"), if plain { "OK" } else { "yay ♡" });
    set_text(&el("whatsnew-notes"), &text(LOG, 4));
    remove_class(&el("whatsnew"), "hidden");
}

/// At start: when the app is another version than at its last start, the log opens
/// by itself, once. Not at the very first start (there is nothing to be told yet),
/// and not in the demo (unless it is asked for with "?whatsnew").
pub fn greet() {
    let demo = crate::bridge::is_demo();
    if demo {
        if crate::demo::has_flag("whatsnew") {
            open();
        }
        return;
    }
    let seen: String = store_get("seenVersion", String::new());
    if seen == VERSION {
        return;
    }
    store_set("seenVersion", &VERSION);
    // (somebody who used the app before has settings in the store, also from the
    // versions that did not keep "seenVersion" yet)
    let used_before = !seen.is_empty() || crate::prefs::KEYS.iter().any(|k| store_raw(k).is_some());
    if used_before {
        open();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_starts_with_this_version() {
        // (a release without its lines in CHANGELOG.md would greet with the old ones)
        let all = sections(LOG);
        assert_eq!(all.first().map(|(v, _)| v.as_str()), Some(VERSION));
        assert!(all.iter().all(|(_, t)| !t.is_empty()));
    }

    #[test]
    fn sections_are_cut_at_headings() {
        let log = "# title\nintro\n\n## 2.0.0\n- b\n- c\n\n## 1.0.0\n- a\n";
        assert_eq!(sections(log), vec![("2.0.0".to_string(), "- b\n- c".to_string()), ("1.0.0".to_string(), "- a".to_string())]);
        assert_eq!(text(log, 1), "2.0.0\n- b\n- c");
    }
}
