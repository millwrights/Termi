//! Shell commands from the command bar. Each runs in a real terminal that stays hidden until there
//! is something to show.

use std::time::Duration;

use crate::term::Tab;

/// A running command without a tab yet.
pub struct Pending {
    pub tab: Tab,
    /// The app in front when it was typed.
    pub front: i32,
}

#[derive(Debug, PartialEq)]
pub enum Fate {
    Wait,
    Show,
    /// Finished well with nothing to say, like `open <url>`.
    Forget,
}

/// Silent this long counts as long-running, and gets its tab.
const QUIET: Duration = Duration::from_secs(2);
/// Shell start-up files should be done by now. Show why they are not.
const START: Duration = Duration::from_secs(10);

/// `running`: since the start-up files finished, None before. `ok`: how it ended, None while it runs.
pub fn fate(launched: Duration, running: Option<Duration>, printed: bool, ok: Option<bool>) -> Fate {
    match (ok, running) {
        (Some(true), _) if !printed => Fate::Forget,
        (Some(_), _) => Fate::Show,
        (None, Some(t)) if printed || t >= QUIET => Fate::Show,
        (None, None) if launched >= START => Fate::Show,
        (None, _) => Fate::Wait,
    }
}

/// Title that marks the end of the shell's start-up files.
pub const STARTED: &str = "termi-command-started";

/// Clears what the start-up files printed, so only the command's own output counts.
pub fn script(command: &str) -> String {
    format!("printf '\\033[H\\033[2J\\033[3J\\033]0;{STARTED}\\007'\n{command}")
}

/// One line for the tab list.
pub fn label(command: &str) -> String {
    let line = command.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(24) {
        Some((i, _)) => format!("{}…", &line[..i]),
        None => line,
    }
}

/// Last line of a finished command's tab.
pub fn footer(status: std::process::ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt;
    let end = match (status.code(), status.signal()) {
        (Some(code), _) => format!("exit {code}"),
        (None, signal) => format!("signal {}", signal.unwrap_or(0)),
    };
    format!("── {end} · read only ──")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn a_tab_opens_for_output_failure_or_a_long_run() {
        let (now, long) = (Duration::ZERO, Duration::from_secs(60));
        assert_eq!(fate(now, None, true, None), Fate::Wait, "start-up files printing");
        assert_eq!(fate(long, None, false, None), Fate::Show, "start-up files hang");
        assert_eq!(fate(now, Some(now), false, None), Fate::Wait);
        assert_eq!(fate(now, Some(now), true, None), Fate::Show);
        assert_eq!(fate(long, Some(QUIET), false, None), Fate::Show);
        assert_eq!(fate(now, Some(now), false, Some(true)), Fate::Forget);
        assert_eq!(fate(long, Some(long), true, Some(true)), Fate::Show);
        assert_eq!(fate(now, Some(now), false, Some(false)), Fate::Show);
    }

    #[test]
    fn labels_are_one_short_line() {
        assert_eq!(label("ls  -la\n"), "ls -la");
        assert_eq!(label("echo éééééééééééééééééééééééééé"), "echo ééééééééééééééééééé…");
    }

    /// Runs until `until`, with the same shell start as the app.
    fn run(command: &str, until: impl Fn(&Tab) -> bool) -> Tab {
        let ctx = eframe::egui::Context::default();
        let mut tab = Tab::run(u64::MAX - 41, command, std::env::temp_dir(), "/bin/sh", (60, 10), &ctx).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while !until(&tab) {
            assert!(Instant::now() < deadline, "{command}: {}", tab.screen_text());
            std::thread::sleep(Duration::from_millis(5));
            tab.pump(&ctx);
        }
        tab
    }

    #[test]
    fn silent_commands_are_forgotten_and_others_end_read_only() {
        assert_eq!(run("true", Tab::finished).fate(), Fate::Forget);

        let tab = run("seq 1 500; exit 3", Tab::finished);
        assert_eq!(tab.fate(), Fate::Show);
        let text = tab.screen_text();
        assert!(text.contains("500") && text.contains("── exit 3 · read only ──"), "{text}");
        assert!(tab.scrollback().0 > 480, "all output is kept");
        tab.paste("echo no\n");
        tab.paste_raw("x");
        assert_eq!(tab.screen_text(), text);
        assert!(!tab.exited, "the tab stays");

        assert_eq!(run("no-such-command-here", Tab::finished).fate(), Fate::Show);
    }

    #[test]
    fn a_running_command_takes_input() {
        let tab = run("printf 'name? '; read n; echo \"hi $n\"", |t| t.screen_text().contains("name?"));
        assert_eq!(tab.fate(), Fate::Show);
        tab.paste_raw("bo\r");
        let ctx = eframe::egui::Context::default();
        let (mut tab, deadline) = (tab, Instant::now() + Duration::from_secs(20));
        while !tab.finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
            tab.pump(&ctx);
        }
        assert!(tab.screen_text().contains("hi bo"), "{}", tab.screen_text());
    }
}
