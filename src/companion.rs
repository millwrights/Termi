//! Owns the TypeScript/AppKit companion: agent sessions and keep awake.

use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::keys::{Action, Keymap, event_match};

/// What the user asked for in a companion window.
#[derive(Debug, PartialEq)]
pub enum Request {
    /// Go to this tab.
    Focus(u64),
    /// Run this shell command.
    Run(String),
}

pub struct Companion {
    child: Option<Child>,
    /// False when it only hosts the agents window, because the companion is off in settings.
    pub shown: bool,
    directory: PathBuf,
    /// Shortcut presses so far. The companion acts on the change.
    agents_presses: u64,
    /// The system-wide shortcut, which opens on the display with the pointer.
    anywhere_presses: u64,
    run_presses: u64,
    awake_presses: u64,
    commands: String,
    tasks: String,
    avatar_updated: Instant,
    avatar_context: eframe::egui::Context,
    avatar_wire: String,
    sessions: String,
    session_updated: Instant,
    session_sampled: Instant,
    revision: u64,
    consumed: Vec<String>,
    session_tokens: std::collections::HashMap<u64, (String, String)>,
}

impl Companion {
    pub fn start(shown: bool) -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("termi-companion-{}-{nonce}", std::process::id()));
        let mut companion = Self {
            child: None,
            shown,
            directory,
            agents_presses: 0,
            anywhere_presses: 0,
            run_presses: 0,
            awake_presses: 0,
            commands: String::new(),
            tasks: String::new(),
            avatar_updated: Instant::now() - Duration::from_secs(1),
            avatar_context: Default::default(),
            avatar_wire: String::new(),
            sessions: String::new(),
            session_updated: Instant::now() - Duration::from_secs(2),
            session_sampled: Instant::now() - Duration::from_secs(2),
            revision: 0,
            consumed: Vec::new(),
            session_tokens: Default::default(),
        };
        let launch = || -> std::io::Result<Child> {
            std::fs::DirBuilder::new()
                .mode(0o700)
                .create(&companion.directory)?;
            let script = companion.directory.join("companion.js");
            std::fs::write(&script, include_str!("../companion/generated/companion.js"))?;
            Command::new("/usr/bin/osascript")
                .args(["-l", "JavaScript"])
                .arg(script)
                .arg(&companion.directory)
                .arg(std::process::id().to_string())
                .args((!shown).then_some("--agents-only"))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .spawn()
        };
        match launch() {
            Ok(child) => companion.child = Some(child),
            Err(error) => eprintln!("termi: companion could not start: {error}"),
        }
        companion
    }

    /// False once its process ended, or never started.
    pub fn running(&mut self) -> bool {
        self.child.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None)))
    }

    pub fn toggle_agents(&mut self) { self.agents_presses += 1; }

    pub fn toggle_agents_anywhere(&mut self) { self.anywhere_presses += 1; }

    pub fn toggle_command_bar(&mut self) { self.run_presses += 1; }

    pub fn toggle_awake(&mut self) { self.awake_presses += 1; }

    pub fn publish_commands(&mut self, keys: &Keymap) {
        let wire = commands_wire([self.agents_presses, self.anywhere_presses, self.run_presses, self.awake_presses], keys);
        if wire != self.commands && self.write_atomic("commands", &wire).is_ok() { self.commands = wire; }
    }

    pub fn publish_tasks(&mut self, active: Option<u64>, tasks: &[(u64, crate::agent::State)]) {
        use crate::agent::State;
        let mut wire = format!("active {}\n", active.unwrap_or(0));
        for (id, state) in tasks {
            let status = match state { State::Working => "working", State::NeedsInput => "waiting", State::Idle => "idle" };
            wire.push_str(&format!("{id} {status}\n"));
        }
        if wire != self.tasks && self.write_atomic("tasks", &wire).is_ok() { self.tasks = wire; }
    }

    pub fn publish_sessions(&mut self, tabs: &[crate::term::Tab], speech: bool) {
        use crate::agent::State;
        if self.session_sampled.elapsed() < Duration::from_millis(250) { return; }
        self.session_sampled = Instant::now();
        self.session_tokens.retain(|id, _| tabs.iter().any(|tab| tab.id == *id && tab.agent.is_some()));
        let sessions: Vec<_> = tabs.iter().filter_map(|tab| {
            let agent = tab.agent?;
            let mut session = serde_json::json!({"id":tab.id.to_string(), "agent":agent.name(),
                "label":tab.label(), "cwd":tab.cwd.to_string_lossy(), "done":tab.done,
                "state":match tab.state {State::Working => "working", State::NeedsInput => "waiting", State::Idle => "idle"},
                "screen": if tab.live_screen() {tab.screen_text()} else {String::new()},
                "foreground":tab.foreground_id(), "command":tab.cmd});
            let content = session.to_string();
            if self.session_tokens.get(&tab.id).is_none_or(|(before, _)| before != &content) {
                self.revision += 1;
                self.session_tokens.insert(tab.id, (content, self.revision.to_string()));
            }
            session["token"] = self.session_tokens[&tab.id].1.clone().into();
            Some(session)
        }).collect();
        let content = serde_json::json!({"sessions":sessions,"speech":speech}).to_string();
        if content == self.sessions && self.session_updated.elapsed() < Duration::from_millis(500) { return; }
        let updated = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        let wire = serde_json::json!({"sessions":sessions,"updated":updated,"speech":speech}).to_string();
        if self.write_atomic("sessions", &wire).is_ok() {
            self.sessions = content;
            self.session_updated = Instant::now();
        }
    }

    /// Consume once, then recheck the foreground process and exact live screen before typing.
    pub fn take_action(&mut self, tabs: &mut [crate::term::Tab]) -> Option<Request> {
        let path = self.directory.join("action");
        let text = std::fs::read_to_string(&path).ok()?;
        std::fs::remove_file(path).ok()?;
        let action: serde_json::Value = serde_json::from_str(&text).ok()?;
        if let Some(command) = run_request(&action) { return Some(Request::Run(command)); }
        let result = self.apply_action(&action, tabs);
        if action["kind"] == "respond" {
            let _ = self.write_atomic("action-result", &serde_json::json!({
                "token":action["token"], "sent":result.is_some()
            }).to_string());
        }
        result.flatten().map(Request::Focus)
    }

    fn apply_action(&mut self, action: &serde_json::Value, tabs: &mut [crate::term::Tab]) -> Option<Option<u64>> {
        let id = action["id"].as_str()?.parse::<u64>().ok()?;
        let tab = tabs.iter_mut().find(|tab| tab.id == id)?;
        if action["kind"] == "focus" { return Some(Some(id)); }
        let token = action["token"].as_str()?;
        if action["kind"] != "respond"
            || self.consumed.iter().any(|entry| entry == token)
            || self.session_updated.elapsed() > Duration::from_millis(1500) { return None; }
        let published: serde_json::Value = serde_json::from_str(&self.sessions).ok()?;
        let session = published["sessions"].as_array()?.iter().find(|session| session["id"] == id.to_string())?;
        if session["token"] != token { return None; }
        tab.poll();
        let screen = tab.screen_text();
        if !tab.live_screen() { return None; }
        let live = serde_json::json!({"id":tab.id.to_string(), "agent":tab.agent.map(|a| a.name()),
            "foreground":tab.foreground_id(),"command":tab.cmd,"screen":screen,
            "state":if tab.state == crate::agent::State::NeedsInput {"waiting"} else {"other"}});
        let keys = response_keys(action, session, &live)?;
        self.consumed.push(token.to_owned());
        if self.consumed.len() > 64 { self.consumed.remove(0); }
        tab.write(keys.as_bytes());
        Some(None)
    }

    fn write_atomic(&self, name: &str, data: &str) -> std::io::Result<()> {
        let pending = self.directory.join(format!("{name}.pending"));
        std::fs::write(&pending, data)?;
        std::fs::rename(pending, self.directory.join(name))
    }

    pub fn needs_avatar(&self) -> bool {
        self.child.is_some() && self.avatar_updated.elapsed() >= Duration::from_millis(50)
    }

    pub fn avatar_context(&self) -> eframe::egui::Context { self.avatar_context.clone() }

    pub fn publish_avatar(&mut self, wire: &str) {
        self.avatar_updated = Instant::now();
        if wire != self.avatar_wire && self.write_atomic("avatar", wire).is_ok() { self.avatar_wire = wire.to_owned(); }
    }
}

/// Bindings go along because the focused agents window must recognise its own shortcut.
fn commands_wire([agents, anywhere, run, awake]: [u64; 4], keys: &Keymap) -> String {
    let bindings = |action| -> Vec<_> {
        keys.bindings(action).iter().map(|binding| {
            let (chars, mods) = event_match(binding);
            serde_json::json!({"chars":chars, "mods":mods})
        }).collect()
    };
    serde_json::json!({"agents":agents, "anywhere":anywhere, "run":run, "awake":awake,
        "keys":{"agents":bindings(Action::ToggleAgents), "awake":bindings(Action::ToggleAwake)}}).to_string()
}

fn run_request(action: &serde_json::Value) -> Option<String> {
    let command = action["command"].as_str().filter(|_| action["kind"] == "run")?.trim();
    (!command.is_empty() && !command.contains('\0')).then(|| command.to_owned())
}

fn response_keys<'a>(action: &'a serde_json::Value, published: &serde_json::Value, live: &serde_json::Value) -> Option<&'a str> {
    let keys = action["keys"].as_str()?;
    if !valid_response(keys) || live["state"] != "waiting" || action["id"] != live["id"]
        || action["token"] != published["token"] || action["screen"] != live["screen"]
        || !["id", "agent", "foreground", "command", "screen"].iter().all(|key| published[key] == live[key]) { return None; }
    Some(keys)
}

fn valid_response(keys: &str) -> bool {
    let Some(movement) = keys.strip_suffix('\r') else { return false; };
    movement.len() <= 24 && (movement.is_empty()
        || movement.as_bytes().chunks(3).all(|key| key == b"\x1b[A")
        || movement.as_bytes().chunks(3).all(|key| key == b"\x1b[B"))
}

/// Drawing commands come directly from the tab painter, including its animation phase.
pub fn avatar_commands(id: u64, shapes: &[eframe::egui::epaint::ClippedShape]) -> String {
    use eframe::egui::Shape;
    use serde_json::json;
    let colour = |c: eframe::egui::Color32| c.to_srgba_unmultiplied();
    let commands: Vec<_> = shapes.iter().filter_map(|s| match &s.shape {
        Shape::Rect(r) => Some(json!({"kind":"rect","x":r.rect.min.x,"y":r.rect.min.y,
            "w":r.rect.width(),"h":r.rect.height(),"radius":r.corner_radius.nw,
            "fill":colour(r.fill),"stroke":colour(r.stroke.color),"lineWidth":r.stroke.width})),
        Shape::Circle(c) => Some(json!({"kind":"circle","x":c.center.x,"y":c.center.y,"radius":c.radius,
            "fill":colour(c.fill),"stroke":colour(c.stroke.color),"lineWidth":c.stroke.width})),
        Shape::LineSegment {points,stroke} => Some(json!({"kind":"line",
            "points":points.map(|p| [p.x,p.y]),"stroke":colour(stroke.color),"lineWidth":stroke.width})),
        Shape::Path(p) => Some(json!({"kind":"path","points":p.points.iter().map(|p| [p.x,p.y]).collect::<Vec<_>>(),
            "fill":colour(p.fill)})),
        _ => None,
    }).collect();
    json!({"id":id.to_string(),"width":32,"height":22,"commands":commands}).to_string()
}

impl Drop for Companion {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_requires_the_reviewed_pane_process_and_exact_prompt() {
        let published = serde_json::json!({"id":"7", "token":"12", "agent":"codex", "foreground":123,
            "command":"codex", "screen":"permission menu", "state":"waiting"});
        let action = serde_json::json!({"kind":"respond", "id":"7", "token":"12", "screen":"permission menu", "keys":"\u{1b}[B\r"});
        assert_eq!(response_keys(&action, &published, &published), Some("\u{1b}[B\r"));
        for (field, value) in [("id", serde_json::json!("8")), ("agent", serde_json::json!("claude")),
            ("foreground", serde_json::json!(124)), ("command", serde_json::json!("zsh")),
            ("screen", serde_json::json!("another prompt")), ("state", serde_json::json!("working"))] {
            let mut live = published.clone();
            live[field] = value;
            assert_eq!(response_keys(&action, &published, &live), None, "changed {field}");
        }
        let mut stale = action.clone();
        stale["token"] = "11".into();
        assert_eq!(response_keys(&stale, &published, &published), None);
        for keys in ["y", "1\r", "\r\r", "\u{1b}[B\u{1b}[A\r", "rm -rf /\r"] {
            let mut invalid = action.clone(); invalid["keys"] = keys.into();
            assert_eq!(response_keys(&invalid, &published, &published), None);
        }
    }

    #[test]
    fn only_a_run_action_with_a_command_runs() {
        let run = |action| run_request(&action);
        assert_eq!(run(serde_json::json!({"kind":"run", "command":" ls -la\n"})).as_deref(), Some("ls -la"));
        for action in [serde_json::json!({"kind":"run", "command":"  "}), serde_json::json!({"kind":"run"}),
            serde_json::json!({"kind":"focus", "id":"1", "command":"ls"}), serde_json::json!({"kind":"run", "command":"a\0b"})] {
            assert_eq!(run(action), None);
        }
    }

    #[test]
    fn commands_carry_counts_and_the_current_bindings() {
        let mut keys = Keymap::default();
        keys.load("shortcut.toggle_agents", "cmd+shift+a");
        let wire: serde_json::Value = serde_json::from_str(&commands_wire([3, 2, 4, 1], &keys)).unwrap();
        assert_eq!(wire, serde_json::json!({"agents":3, "anywhere":2, "run":4, "awake":1, "keys":{
            "agents":[{"chars":["a","A"], "mods":(1 << 20) | (1 << 17)}],
            "awake":[{"chars":["k","K"], "mods":(1 << 20) | (1 << 17)}]}}));
    }
}
