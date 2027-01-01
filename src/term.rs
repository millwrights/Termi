//! One tab = one PTY + alacritty grid. Rendering and key mapping are free functions.

use eframe::egui;
use std::borrow::Cow;
use std::collections::HashMap;
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{Color, CursorShape, Rgb};
use egui::{Color32, FontId, Key, Modifiers, Painter, Pos2, Rect, Stroke, Vec2, vec2};

use crate::agent::{self, Agent, State};
use crate::run;

#[derive(Clone)]
pub struct Listener {
    tx: Sender<Event>,
    ctx: egui::Context,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let _ = self.tx.send(event);
        self.ctx.request_repaint();
    }
}

pub struct Tab {
    pub id: u64,
    pub term: Arc<FairMutex<Term<Listener>>>,
    loop_tx: EventLoopSender,
    events: Receiver<Event>,
    pid: u32,
    fd: i32,
    pub title: String,
    /// Foreground process group that set `title`; a title only names the session of whoever set it.
    title_pgid: i32,
    fg: i32,
    pub cmd: String,
    /// Set by the user (⌘R); wins over the automatic label.
    pub name: Option<String>,
    pub cwd: PathBuf,
    pub agent: Option<&'static dyn Agent>,
    /// Restored agent, kept until the foreground is that agent, something else, or the hold expires.
    pub held_agent: Option<String>,
    pub held_since: Option<Instant>,
    pub state: State,
    /// Finished working while you weren't looking; cleared when the tab is viewed.
    pub done: bool,
    pub exited: bool,
    size: WindowSize,
    held_view: Option<HeldView>,
    settling: Option<Settling>,
    /// Set when this tab runs one command instead of a shell.
    run: Option<Run>,
}

struct Run {
    launched: Instant,
    /// When the shell's start-up files were done.
    started: Option<Instant>,
    status: Option<std::process::ExitStatus>,
    printed: bool,
    finished: bool,
}

/// No practical limit: the library indexes lines with an i32. Memory grows with output;
/// clearing the scrollback (`ESC [3J`) or closing the tab frees it.
const HISTORY: usize = i32::MAX as usize;

pub struct Cell {
    pub w: f32,
    pub h: f32,
}

impl Tab {
    /// `shell`: a program to run as a login shell; empty = the user's login shell.
    pub fn spawn(id: u64, cwd: PathBuf, shell: &str, ctx: &egui::Context) -> std::io::Result<Tab> {
        let shell = (!shell.is_empty()).then(|| tty::Shell::new(shell.into(), vec!["-l".into()]));
        Tab::open(id, cwd, shell, (80, 24), None, ctx)
    }

    /// Runs `command` with the user's aliases and PATH. The tab outlives it, read only.
    pub fn run(id: u64, command: &str, cwd: PathBuf, shell: &str, size: (u16, u16), ctx: &egui::Context) -> std::io::Result<Tab> {
        let shell = if shell.is_empty() { std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into()) } else { shell.into() };
        let args = ["-l", "-i", "-c", &run::script(command)].map(String::from).to_vec();
        let state = Run { launched: Instant::now(), started: None, status: None, printed: false, finished: false };
        let mut tab = Tab::open(id, cwd, Some(tty::Shell::new(shell, args)), size, Some(state), ctx)?;
        tab.name = Some(run::label(command));
        Ok(tab)
    }

    fn open(id: u64, cwd: PathBuf, shell: Option<tty::Shell>, (cols, lines): (u16, u16), run: Option<Run>, ctx: &egui::Context) -> std::io::Result<Tab> {
        let size = WindowSize {
            num_lines: lines,
            num_cols: cols,
            cell_width: 8,
            cell_height: 16,
        };
        // Cursor launches us with NO_COLOR=1, and the PTY would inherit it. Then ls, Claude, Codex and the rest draw monochrome.
        unsafe { std::env::remove_var("NO_COLOR") };
        let env = HashMap::from([
            ("TERM".into(), "xterm-256color".into()),
            ("TERM_PROGRAM".into(), "Termi".into()),
            ("COLORTERM".into(), "truecolor".into()),
            ("CLICOLOR".into(), "1".into()),
            ("TERMI_TAB".into(), id.to_string()),
            (
                "TERMI_STATE_DIR".into(),
                agent::state_dir().to_string_lossy().into_owned(),
            ),
        ]);
        let opts = tty::Options {
            shell,
            working_directory: Some(cwd.clone()),
            drain_on_exit: run.is_some(),
            env,
        };
        let pty = tty::new(&opts, size, id)?;
        let (pid, fd) = (pty.child().id(), pty.file().as_raw_fd());

        let (tx, events) = channel();
        let listener = Listener {
            tx,
            ctx: ctx.clone(),
        };
        let dims = TermSize::new(size.num_cols as usize, size.num_lines as usize);
        let term = Arc::new(FairMutex::new(Term::new(
            Config { scrolling_history: HISTORY, ..Config::default() },
            &dims,
            listener.clone(),
        )));
        let ev_loop = EventLoop::new(term.clone(), listener, pty, run.is_some(), false)?;
        let loop_tx = ev_loop.channel();
        ev_loop.spawn();

        Ok(Tab {
            id,
            term,
            loop_tx,
            events,
            pid,
            fd,
            size,
            held_view: None,
            settling: None,
            run,
            cwd,
            title: String::new(),
            title_pgid: 0,
            fg: 0,
            cmd: String::new(),
            name: None,
            agent: None,
            held_agent: None,
            held_since: None,
            state: State::Idle,
            done: false,
            exited: false,
        })
    }

    pub fn write(&self, bytes: impl Into<Vec<u8>>) {
        let _ = self.loop_tx.send(Msg::Input(Cow::Owned(bytes.into())));
    }

    /// Typed input: straight to the PTY, snap back to the live screen.
    pub fn paste_raw(&self, text: &str) {
        if self.finished() {
            return;
        }
        self.write(text.as_bytes());
        self.term.lock().scroll_display(Scroll::Bottom);
    }

    /// Text as the program wants to receive a paste (bracketed if it asked for it).
    pub fn paste(&self, text: &str) {
        if self.finished() {
            return;
        }
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        self.write(if bracketed {
            format!("\x1b[200~{text}\x1b[201~")
        } else {
            text
        });
        self.term.lock().scroll_display(Scroll::Bottom);
    }

    /// A shell at its prompt takes two steps, see `Settling`. Until the second, new sizes wait.
    pub fn resize(&mut self, cols: u16, lines: u16, cell: &Cell) {
        self.settle();
        let from = (self.size.num_cols, self.size.num_lines);
        if self.settling.is_some() || (cols, lines) == from || cols == 0 || lines == 0 {
            return;
        }
        self.size = WindowSize {
            num_cols: cols,
            num_lines: lines,
            cell_width: cell.w as u16,
            cell_height: cell.h as u16,
        };
        let (from, to) = ((from.0 as usize, from.1 as usize), (cols as usize, lines as usize));
        let prompt = to.0 != from.0 && self.at_prompt();
        {
            let mut t = self.term.lock();
            let broken = if prompt && to.0 > from.0 { break_wraps(&mut t) } else { Vec::new() };
            if !prompt || to.0 > from.0 {
                self.held_view = resize_in_place(&mut t, self.held_view, to.0, to.1);
            }
            self.settling = prompt.then(|| Settling { since: Instant::now(), from, to, broken });
        }
        let _ = self.loop_tx.send(Msg::Resize(self.size));
    }

    /// Time left until a resize at the prompt takes its second step.
    pub fn settles_in(&self) -> Option<Duration> {
        self.settling.as_ref().map(|s| SETTLE.saturating_sub(s.since.elapsed()))
    }

    fn settle(&mut self) {
        if self.settles_in() != Some(Duration::ZERO) {
            return;
        }
        let Some(s) = self.settling.take() else { return };
        let mut t = self.term.lock();
        if s.to.0 > s.from.0 {
            self.held_view = resize_in_place(&mut t, self.held_view, s.from.0, s.from.1);
            rejoin_wraps(&mut t, &s.broken);
        }
        self.held_view = resize_in_place(&mut t, self.held_view, s.to.0, s.to.1);
    }

    /// The foreground is the shell last polled, on the normal screen.
    fn at_prompt(&self) -> bool {
        is_shell(&self.cmd)
            && unsafe { libc::tcgetpgrp(self.fd) } == self.fg
            && !self.term.lock().mode().contains(TermMode::ALT_SCREEN)
    }

    /// Drain events coming from the PTY thread.
    pub fn pump(&mut self, ctx: &egui::Context) {
        self.settle();
        while let Ok(ev) = self.events.try_recv() {
            match ev {
                Event::Title(t) if t == run::STARTED => {
                    self.run.iter_mut().for_each(|run| run.started = Some(Instant::now()));
                }
                Event::Title(t) => {
                    self.title = t;
                    self.title_pgid = unsafe { libc::tcgetpgrp(self.fd) };
                }
                Event::ResetTitle => self.title.clear(),
                Event::PtyWrite(s) => self.write(s),
                Event::ClipboardStore(_, s) => ctx.copy_text(s),
                Event::ColorRequest(i, fmt) => {
                    let c = self.term.lock().colors()[i].unwrap_or_else(|| to_rgb(index_color(i)));
                    self.write(fmt(c));
                }
                Event::TextAreaSizeRequest(fmt) => self.write(fmt(self.size)),
                // Exit follows once the last output has been read.
                Event::ChildExit(status) if self.run.is_some() => {
                    self.run.iter_mut().for_each(|run| run.status = Some(status));
                }
                Event::Exit if self.run.is_some() => self.finish(),
                Event::ChildExit(_) | Event::Exit => self.exited = true,
                _ => {}
            }
        }
    }

    /// The command ended: leave its output on the normal screen, with how it ended below.
    fn finish(&mut self) {
        let printed = self.printed();
        let Some(run) = self.run.as_mut().filter(|run| !run.finished) else { return };
        (run.printed, run.finished) = (printed, true);
        let status = run.status.unwrap_or_default();
        let mut term = self.term.lock();
        let show = |term: &mut Term<Listener>, text: &str| {
            alacritty_terminal::vte::ansi::Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new()
                .advance(term, text.as_bytes())
        };
        // Full screen, mouse, paste and scroll modes off; cursor hidden.
        show(&mut term, "\x1b[?1049l\x1b[?1000;1002;1003;1006;2004;25l\x1b[r\x1b[0m");
        let row = text_end(&term) + 1;
        let gap = if printed { "\r\n" } else { "" };
        show(&mut term, &format!("\x1b[{row};1H{gap}\x1b[2m{}\x1b[0m", run::footer(status)));
        drop(term);
        // Its process and terminal are gone; their ids may be reused.
        self.cmd.clear();
        self.agent = None;
        self.held_agent = None;
        self.state = State::Idle;
    }

    pub fn is_run(&self) -> bool {
        self.run.is_some()
    }

    pub fn finished(&self) -> bool {
        self.run.as_ref().is_some_and(|run| run.finished)
    }

    /// Text on the screen or above it, or a full-screen program.
    fn printed(&self) -> bool {
        let term = self.term.lock();
        term.mode().contains(TermMode::ALT_SCREEN)
            || term.grid().history_size() > 0
            || term.grid().display_iter().any(|c| c.c != ' ')
    }

    pub fn fate(&self) -> run::Fate {
        let Some(run) = &self.run else { return run::Fate::Show };
        let printed = if run.finished { run.printed } else { self.printed() };
        let ok = run.finished.then(|| run.status.unwrap_or_default().success());
        run::fate(run.launched.elapsed(), run.started.map(|t| t.elapsed()), printed, ok)
    }

    /// Foreground process, cwd, agent + its state. Called ~1/s.
    pub fn poll(&mut self) {
        if self.finished() {
            return;
        }
        self.fg = unsafe { libc::tcgetpgrp(self.fd) };
        let fg = if self.fg > 0 {
            self.fg as u32
        } else {
            self.pid
        };
        // ponytail: one `ps` per tab per poll; sysctl(KERN_PROCARGS2) if this ever shows up in a profile.
        self.cmd = std::process::Command::new("ps")
            .args(["-o", "command=", "-p", &fg.to_string()])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_default();
        if let Some(cwd) = proc_cwd(fg).or_else(|| proc_cwd(self.pid)) {
            self.cwd = cwd;
        }
        self.agent = agent::detect(&self.cmd);
        if self.agent.is_some()
            || self
                .held_since
                .is_some_and(|t| t.elapsed() > Duration::from_secs(15))
        {
            self.held_agent = None;
            self.held_since = None;
        }
        let prev = self.state;
        self.state = match self.agent {
            Some(a) => agent::resolve(a, &self.screen_text(), self.id),
            None => State::Idle,
        };
        if let (Some(a), Some(_)) = (self.agent, std::env::var_os("TERMI_DEBUG")) {
            debug_log(self.id, a.name(), self.state, &self.screen_text());
        }
        // ponytail: 1s poll, so a turn shorter than that can finish unseen; hooks catch those.
        self.done = match self.state {
            State::Idle => self.done || (prev == State::Working && self.agent.is_some()),
            _ => false,
        };
    }

    pub fn screen_text(&self) -> String {
        let term = self.term.lock();
        let mut out = String::new();
        let mut line = None;
        for c in term.grid().display_iter() {
            if line != Some(c.point.line) {
                out.push('\n');
                line = Some(c.point.line);
            }
            out.push(c.c);
        }
        out
    }

    pub fn live_screen(&self) -> bool {
        self.term.lock().grid().display_offset() == 0
    }

    pub fn foreground_id(&self) -> i32 { self.fg }

    /// Label shown on the tab.
    pub fn label(&self) -> String {
        if let Some(n) = &self.name {
            return n.clone();
        }
        match self.agent {
            Some(a) => session_name(&self.title, a.name())
                .filter(|_| self.title_pgid == self.fg)
                .unwrap_or_else(|| a.name().to_owned()),
            None => self
                .cmd
                .split_whitespace()
                .next()
                .unwrap_or("zsh")
                .rsplit('/')
                .next()
                .unwrap_or("")
                .trim_start_matches('-')
                .to_owned(),
        }
    }

    pub fn start_selection(&self, p: Pos2, origin: Pos2, cell: &Cell) {
        let mut t = self.term.lock();
        let (point, side) = to_point(&t, p, origin, cell);
        t.selection = Some(Selection::new(SelectionType::Simple, point, side));
    }

    pub fn update_selection(&self, p: Pos2, origin: Pos2, cell: &Cell) {
        let mut t = self.term.lock();
        let (point, side) = to_point(&t, p, origin, cell);
        if let Some(s) = t.selection.as_mut() {
            s.update(point, side);
        }
    }

    /// Selects the word under `p`. Quotes, brackets, colons and spaces end a word, so paths stay whole.
    pub fn select_word(&self, p: Pos2, origin: Pos2, cell: &Cell) {
        let mut t = self.term.lock();
        let (point, side) = to_point(&t, p, origin, cell);
        t.selection = Some(Selection::new(SelectionType::Semantic, point, side));
    }

    pub fn selected_text(&self) -> Option<String> {
        self.term.lock().selection_to_string()
    }

    /// Wheel movement over the pane, positive = up. `p` is the pointer.
    pub fn scroll(&self, lines: i32, p: Pos2, origin: Pos2, cell: &Cell) {
        let mut term = self.term.lock();
        let (point, _) = to_point(&term, p, origin, cell);
        let row = point.line.0 + term.grid().display_offset() as i32;
        match wheel(*term.mode(), lines, point.column.0, row.max(0) as usize) {
            Some(bytes) => {
                drop(term);
                self.write(bytes);
            }
            None => term.scroll_display(Scroll::Delta(lines)),
        }
    }

    /// Lines above the live screen, and how many of them are scrolled back.
    pub fn scrollback(&self) -> (usize, usize) {
        let term = self.term.lock();
        (term.grid().history_size(), term.grid().display_offset())
    }

    pub fn scroll_to(&self, offset: usize) {
        let mut term = self.term.lock();
        let delta = offset as i64 - term.grid().display_offset() as i64;
        term.scroll_display(Scroll::Delta(delta as i32));
    }
}

impl Drop for Tab {
    /// Stops the IO thread, which drops the Pty, which hangs up the shell.
    fn drop(&mut self) {
        let _ = self.loop_tx.send(Msg::Shutdown);
    }
}

/// TERMI_DEBUG=1: append each agent poll (state + bottom of screen) to $TMPDIR/termi/debug.log,
/// the raw material for tuning `busy_marks`/`ask_marks`.
fn debug_log(tab: u64, agent: &str, state: State, screen: &str) {
    use std::io::Write;
    let lines: Vec<&str> = screen
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .collect();
    let tail = lines[lines.len().saturating_sub(15)..].join("\n");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(agent::state_dir().join("debug.log"))
    {
        let _ = writeln!(f, "== tab {tab} {agent} {state:?}\n{tail}");
    }
}

/// Session name from an agent's terminal title: drop spinner/status glyphs,
/// ignore the agent's default title ("Claude Code"), cap the length.
// ponytail: "title mentions the agent = default title" heuristic.
fn session_name(title: &str, agent: &str) -> Option<String> {
    let name = title
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .trim();
    if name.is_empty() || name.to_lowercase().contains(agent) {
        return None;
    }
    Some(match name.char_indices().nth(24) {
        Some((i, _)) => format!("{}…", &name[..i]),
        None => name.to_owned(),
    })
}

/// What the wheel sends to the program. None = scroll our own history.
/// A program that asked for the mouse gets wheel reports. A full-screen one that did not gets arrow keys.
fn wheel(mode: TermMode, lines: i32, col: usize, row: usize) -> Option<Vec<u8>> {
    let up = lines > 0;
    let report = if mode.intersects(TermMode::MOUSE_MODE) {
        let button = if up { 64 } else { 65 };
        if mode.contains(TermMode::SGR_MOUSE) {
            format!("\x1b[<{button};{};{}M", col + 1, row + 1).into_bytes()
        } else {
            // Legacy encoding: one byte each, offset 32, so it cannot address past 223.
            let byte = |n: usize| (n.min(222) + 33) as u8;
            vec![0x1b, b'[', b'M', 32 + button, byte(col), byte(row)]
        }
    } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
        if up { b"\x1bOA".to_vec() } else { b"\x1bOB".to_vec() }
    } else {
        return None;
    };
    Some(report.repeat(lines.unsigned_abs() as usize))
}

/// Scroll bar thumb in `track`: its height is the visible share, its place the scrollback offset.
/// None without history.
pub fn thumb(track: Rect, history: usize, offset: usize, rows: usize, min: f32) -> Option<Rect> {
    if history == 0 {
        return None;
    }
    let share = rows as f32 / (history + rows) as f32;
    let h = (track.height() * share).max(min).min(track.height());
    let back = offset.min(history) as f32 / history as f32;
    let top = track.top() + (track.height() - h) * (1.0 - back);
    Some(Rect::from_min_size(Pos2::new(track.left(), top), vec2(track.width(), h)))
}

/// Scrollback offset that puts a thumb of height `h` at `top`. Inverse of `thumb`.
pub fn thumb_offset(track: Rect, history: usize, h: f32, top: f32) -> usize {
    let room = track.height() - h;
    if room <= 0.0 {
        return 0;
    }
    let back = 1.0 - ((top - track.top()) / room).clamp(0.0, 1.0);
    (back as f64 * history as f64).round() as usize
}

fn to_point<T>(t: &Term<T>, p: Pos2, origin: Pos2, cell: &Cell) -> (Point, Side) {
    let x = ((p.x - origin.x) / cell.w).max(0.0);
    let col = (x as usize).min(t.columns() - 1);
    let row = (((p.y - origin.y) / cell.h).max(0.0) as i32).min(t.screen_lines() as i32 - 1);
    let side = if x.fract() < 0.5 {
        Side::Left
    } else {
        Side::Right
    };
    (
        Point::new(Line(row - t.grid().display_offset() as i32), Column(col)),
        side,
    )
}

/// Resize so that going back to the old size brings the old screen back. The library alone cuts lines
/// below the cursor, drifts when long lines rewrap, and loses a scrolled-back view.
/// A screen with blank rows below its text keeps its top line; a full one keeps its bottom line.
/// Returns the scrolled-back view to pass to the next resize.
fn resize_in_place<T: EventListener>(t: &mut Term<T>, held: Option<HeldView>, cols: usize, lines: usize) -> Option<HeldView> {
    // Full-screen programs redraw themselves and have no history.
    if t.mode().contains(TermMode::ALT_SCREEN) {
        t.resize(TermSize::new(cols, lines));
        return None;
    }
    let back = t.grid().display_offset() as i32;
    let view = held
        .filter(|held| held.at == place(t))
        .map(|held| held.top)
        .or_else(|| (back > 0).then(|| mark(t, -back)));
    t.scroll_display(Scroll::Bottom);

    let (old_cols, old_lines) = (t.columns(), t.screen_lines());
    let full = |t: &Term<T>| text_end(t) + 1 == t.screen_lines() as i32;
    if lines < old_lines {
        let over = text_end(t) + 1 - lines as i32;
        let cursor = t.grid().cursor.point.line.0;
        push_up(t, over.clamp(0, cursor));
        t.resize(TermSize::new(old_cols, lines));
    } else if lines > old_lines {
        let (full, history) = (full(t), t.grid().history_size());
        t.resize(TermSize::new(old_cols, lines));
        if !full {
            push_up(t, (history - t.grid().history_size()) as i32);
        }
    }
    if cols != old_cols {
        let (full, top) = (full(t), mark(t, 0));
        t.resize(TermSize::new(cols, lines));
        let at = find(t, top);
        if at > 0 && !full {
            push_up(t, at);
        } else if at < 0 {
            // Growing takes rows from history; shrinking back drops the blank ones at the bottom.
            let blank = lines as i32 - 1 - text_end(t);
            t.resize(TermSize::new(cols, lines + blank.min(-at) as usize));
            t.resize(TermSize::new(cols, lines));
        }
    }
    view.map(|top| {
        let at = find(t, top);
        t.scroll_display(Scroll::Delta((-at).max(0)));
        HeldView { top, at: place(t) }
    })
}

/// The top row of a scrolled-back view. A bigger pane may not be able to start there, so it is kept
/// for the way back, until output or scrolling changes the place.
#[derive(Clone, Copy)]
struct HeldView {
    top: Mark,
    at: (usize, usize, Point),
}

/// Scroll offset, history size and cursor.
fn place<T>(t: &Term<T>) -> (usize, usize, Point) {
    (t.grid().display_offset(), t.grid().history_size(), t.grid().cursor.point)
}

/// Told of a new width, a shell moves up the rows its prompt took at the old one, erases down and prints
/// again. If the text has rewrapped by then, it erases output above a wrapped prompt or leaves part of it.
/// So the rows hold still until it has printed: growing, screen rows stay broken at the old width and are
/// rejoined after; shrinking, the grid follows after.
struct Settling {
    since: Instant,
    from: (usize, usize),
    to: (usize, usize),
    broken: Vec<BrokenWrap>,
}

/// How long a shell gets to print its prompt again.
const SETTLE: Duration = Duration::from_millis(100);

/// A row split from the next: its place from the top of history, and both texts.
struct BrokenWrap {
    row: usize,
    text: [String; 2],
}

fn row_text<T>(t: &Term<T>, line: i32) -> String {
    (0..t.columns()).map(|c| t.grid()[Line(line)][Column(c)].c).collect()
}

fn break_wraps<T>(t: &mut Term<T>) -> Vec<BrokenWrap> {
    let (history, last) = (t.grid().history_size(), t.last_column());
    (0..t.screen_lines() as i32 - 1)
        .filter_map(|l| {
            wraps(t, l).then(|| {
                t.grid_mut()[Line(l)][last].flags.remove(Flags::WRAPLINE);
                BrokenWrap { row: history + l as usize, text: [row_text(t, l), row_text(t, l + 1)] }
            })
        })
        .collect()
}

/// At the width they were broken at. Rows the shell printed over stay as it left them.
fn rejoin_wraps<T>(t: &mut Term<T>, broken: &[BrokenWrap]) {
    let (history, last) = (t.grid().history_size() as i32, t.last_column());
    for b in broken {
        let line = b.row as i32 - history;
        let held = line >= t.topmost_line().0
            && line < t.bottommost_line().0
            && row_text(t, line) == b.text[0]
            && row_text(t, line + 1) == b.text[1];
        if held {
            t.grid_mut()[Line(line)][last].flags.insert(Flags::WRAPLINE);
        }
    }
}

/// An interactive shell: no script or command among its arguments.
fn is_shell(cmd: &str) -> bool {
    let mut words = cmd.split_whitespace();
    let name = words.next().unwrap_or("").rsplit('/').next().unwrap_or("").trim_start_matches('-');
    ["zsh", "bash", "fish", "sh", "dash", "ksh", "tcsh", "nu"].contains(&name)
        && words.all(|w| w.starts_with('-') && w != "-c")
}

/// Last row holding text or the cursor.
fn text_end<T>(t: &Term<T>) -> i32 {
    let cursor = t.grid().cursor.point.line.0;
    (cursor..t.screen_lines() as i32).rev().find(|&l| !t.grid()[Line(l)].is_clear()).unwrap_or(cursor)
}

/// Move `n` rows from the top of the screen into history.
fn push_up<T>(t: &mut Term<T>, n: i32) {
    if n <= 0 {
        return;
    }
    let rows = Line(0)..Line(t.screen_lines() as i32);
    let grid = t.grid_mut();
    grid.scroll_up(&rows, n as usize);
    grid.cursor.point.line = Line((grid.cursor.point.line.0 - n).max(0));
    grid.saved_cursor.point.line = Line((grid.saved_cursor.point.line.0 - n).max(0));
    t.selection = None;
}

/// A row's place in the text, independent of width: unwrapped lines up from the end, and cells into its own.
#[derive(Clone, Copy)]
struct Mark {
    lines_up: usize,
    cells: usize,
}

/// Does `line` continue on the next row?
fn wraps<T>(t: &Term<T>, line: i32) -> bool {
    line >= t.topmost_line().0 && t.grid()[Line(line)][t.last_column()].flags.contains(Flags::WRAPLINE)
}

fn mark<T>(t: &Term<T>, line: i32) -> Mark {
    Mark {
        lines_up: (line..text_end(t)).filter(|&l| !wraps(t, l)).count(),
        cells: (1..).take_while(|n| wraps(t, line - n)).count() * t.columns(),
    }
}

fn find<T>(t: &Term<T>, mark: Mark) -> i32 {
    let top = t.topmost_line().0;
    let mut line = text_end(t);
    let mut left = mark.lines_up;
    while line > top && (left > 0 || wraps(t, line - 1)) {
        line -= 1;
        left -= usize::from(!wraps(t, line));
    }
    let into = (0..(mark.cells / t.columns()) as i32).take_while(|n| wraps(t, line + n)).count();
    line + into as i32
}

fn proc_cwd(pid: u32) -> Option<PathBuf> {
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as i32;
    let n = unsafe {
        libc::proc_pidinfo(
            pid as i32,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            &mut info as *mut _ as *mut _,
            size,
        )
    };
    if n != size {
        return None;
    }
    let raw = unsafe { std::ffi::CStr::from_ptr(info.pvi_cdir.vip_path.as_ptr() as *const _) };
    Some(PathBuf::from(raw.to_str().ok()?))
}

// ---------- colors: one global theme, plain xterm by default ----------

pub struct Theme {
    pub name: &'static str,
    bg: u32,
    fg: u32,
    pub ansi: [u32; 16],
    pub light: bool,
}

const SOLARIZED: [u32; 16] = [
    0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5, 0x002b36,
    0xcb4b16, 0x586e75, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3,
];

pub const THEMES: [Theme; 4] = [
    Theme {
        name: "xterm",
        bg: 0x000000,
        fg: 0xe5e5e5,
        ansi: [
            0x000000, 0xcd0000, 0x00cd00, 0xcdcd00, 0x0000ee, 0xcd00cd, 0x00cdcd, 0xe5e5e5,
            0x7f7f7f, 0xff0000, 0x00ff00, 0xffff00, 0x5c5cff, 0xff00ff, 0x00ffff, 0xffffff,
        ],
        light: false,
    },
    Theme {
        name: "solarized dark",
        bg: 0x002b36,
        fg: 0x839496,
        ansi: SOLARIZED,
        light: false,
    },
    Theme {
        name: "solarized light",
        bg: 0xfdf6e3,
        fg: 0x657b83,
        ansi: SOLARIZED,
        light: true,
    },
    Theme {
        name: "gruvbox",
        bg: 0x282828,
        fg: 0xebdbb2,
        ansi: [
            0x282828, 0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286, 0x689d6a, 0xa89984,
            0x928374, 0xfb4934, 0xb8bb26, 0xfabd2f, 0x83a598, 0xd3869b, 0x8ec07c, 0xebdbb2,
        ],
        light: false,
    },
];

// ponytail: one global theme read by every painter; thread it through if windows ever get their own.
static THEME: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Unknown names fall back to xterm.
pub fn set_theme(name: &str) {
    THEME.store(
        THEMES.iter().position(|t| t.name == name).unwrap_or(0),
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// Tests that touch the global theme take this so they don't see each other's.
#[cfg(test)]
pub static THEME_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn theme() -> &'static Theme {
    &THEMES[THEME.load(std::sync::atomic::Ordering::Relaxed)]
}

pub fn background() -> Color32 {
    hex(theme().bg)
}

pub fn foreground() -> Color32 {
    hex(theme().fg)
}

pub fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn to_rgb(c: Color32) -> Rgb {
    Rgb {
        r: c.r(),
        g: c.g(),
        b: c.b(),
    }
}

fn dim(c: Color32) -> Color32 {
    let d = |v: u8| (v as u16 * 2 / 3) as u8;
    Color32::from_rgb(d(c.r()), d(c.g()), d(c.b()))
}

/// xterm 256-color table + alacritty's extra named slots.
fn index_color(i: usize) -> Color32 {
    const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];
    match i {
        0..16 => hex(theme().ansi[i]),
        16..232 => {
            let i = i - 16;
            Color32::from_rgb(CUBE[i / 36], CUBE[i / 6 % 6], CUBE[i % 6])
        }
        232..256 => Color32::from_gray(8 + 10 * (i - 232) as u8),
        256 | 258 => foreground(),
        257 => background(),
        259..267 => dim(hex(theme().ansi[i - 259])),
        267 => Color32::WHITE,
        _ => dim(foreground()),
    }
}

fn resolve(c: Color, colors: &alacritty_terminal::term::color::Colors, bold: bool) -> Color32 {
    let i = match c {
        Color::Spec(rgb) => return Color32::from_rgb(rgb.r, rgb.g, rgb.b),
        Color::Indexed(i) => i as usize,
        Color::Named(n) => n as usize,
    };
    // bold-is-bright, like every default terminal
    let i = if bold && i < 8 { i + 8 } else { i };
    colors[i]
        .map(|c| Color32::from_rgb(c.r, c.g, c.b))
        .unwrap_or_else(|| index_color(i))
}

// ---------- render ----------

pub struct Fonts {
    pub regular: FontId,
    pub bold: FontId,
}

pub fn paint(
    tab: &Tab,
    painter: &Painter,
    origin: Pos2,
    cell: &Cell,
    fonts: &Fonts,
    focused: bool,
) {
    let term = tab.term.lock();
    let content = term.renderable_content();
    let off = content.display_offset as i32;
    let cursor = content.cursor;
    let at = |row: i32, col: usize| origin + vec2(col as f32 * cell.w, row as f32 * cell.h);

    // ponytail: ASCII runs painted as one string, everything else per cell; glyph atlas renderer if perf bites.
    let mut run: Option<(i32, usize, Color32, bool, String)> = None;
    let flush = |run: &mut Option<(i32, usize, Color32, bool, String)>| {
        if let Some((row, col, fg, bold, text)) = run.take() {
            painter.text(
                at(row, col),
                egui::Align2::LEFT_TOP,
                text,
                if bold {
                    fonts.bold.clone()
                } else {
                    fonts.regular.clone()
                },
                fg,
            );
        }
    };

    for c in content.display_iter {
        let row = c.point.line.0 + off;
        let col = c.point.column.0;
        let flags = c.cell.flags;
        if flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        let bold = flags.contains(Flags::BOLD);
        let mut fg = resolve(c.cell.fg, content.colors, bold);
        let mut bg = resolve(c.cell.bg, content.colors, false);
        if flags.contains(Flags::DIM) {
            fg = dim(fg);
        }
        let selected = content.selection.is_some_and(|s| s.contains(c.point));
        let is_cursor = focused && c.point == cursor.point && cursor.shape == CursorShape::Block;
        if flags.contains(Flags::INVERSE) ^ selected ^ is_cursor {
            std::mem::swap(&mut fg, &mut bg);
        }
        let width = if flags.contains(Flags::WIDE_CHAR) {
            2.0
        } else {
            1.0
        };
        if bg != background() {
            painter.rect_filled(
                Rect::from_min_size(at(row, col), vec2(cell.w * width, cell.h)),
                0.0,
                bg,
            );
        }
        if flags.contains(Flags::UNDERLINE) {
            let y = at(row, col).y + cell.h - 1.0;
            painter.hline(
                at(row, col).x..=at(row, col).x + cell.w,
                y,
                Stroke::new(1.0, fg),
            );
        }
        let ch = if flags.contains(Flags::HIDDEN) {
            ' '
        } else {
            c.cell.c
        };
        let continues = run.as_ref().is_some_and(|(r, start, f, b, t)| {
            *r == row && start + t.len() == col && *f == fg && *b == bold
        });
        if !ch.is_ascii() || !continues {
            flush(&mut run);
        }
        if ch.is_ascii() {
            run.get_or_insert_with(|| (row, col, fg, bold, String::new()))
                .4
                .push(ch);
        } else {
            painter.text(
                at(row, col),
                egui::Align2::LEFT_TOP,
                ch,
                if bold {
                    fonts.bold.clone()
                } else {
                    fonts.regular.clone()
                },
                fg,
            );
        }
    }
    flush(&mut run);

    let p = at(cursor.point.line.0 + off, cursor.point.column.0);
    let r = Rect::from_min_size(p, vec2(cell.w, cell.h));
    match cursor.shape {
        CursorShape::Block if !focused => {
            painter.rect_stroke(
                r,
                0.0,
                Stroke::new(1.0, foreground()),
                egui::StrokeKind::Inside,
            );
        }
        CursorShape::HollowBlock => {
            painter.rect_stroke(
                r,
                0.0,
                Stroke::new(1.0, foreground()),
                egui::StrokeKind::Inside,
            );
        }
        CursorShape::Beam => {
            painter.rect_filled(Rect::from_min_size(p, vec2(2.0, cell.h)), 0.0, foreground());
        }
        CursorShape::Underline => {
            painter.rect_filled(
                Rect::from_min_size(p + vec2(0.0, cell.h - 2.0), vec2(cell.w, 2.0)),
                0.0,
                foreground(),
            );
        }
        _ => {}
    }
}

// ---------- keys ----------

/// egui key → bytes for the PTY. None = not ours (text arrives via Event::Text).
pub fn key_bytes(key: Key, m: Modifiers, app_cursor: bool) -> Option<Cow<'static, [u8]>> {
    let s = |b: &'static str| Some(Cow::Borrowed(b.as_bytes()));
    let arrow = |c: char| {
        let pre = if app_cursor { "\x1bO" } else { "\x1b[" };
        Some(Cow::Owned(format!("{pre}{c}").into_bytes()))
    };
    if m.command {
        return None;
    }
    if m.ctrl {
        let name = key.name();
        if name.len() == 1 && name.as_bytes()[0].is_ascii_uppercase() {
            return Some(Cow::Owned(vec![name.as_bytes()[0] - b'A' + 1]));
        }
    }
    match key {
        Key::Enter if m.shift => s("\x1b\r"),
        Key::Enter => s("\r"),
        Key::Tab if m.shift => s("\x1b[Z"),
        Key::Tab => s("\t"),
        Key::Backspace if m.alt => s("\x1b\x7f"),
        Key::Backspace => s("\x7f"),
        Key::Escape => s("\x1b"),
        Key::Delete => s("\x1b[3~"),
        Key::ArrowLeft if m.alt => s("\x1bb"),
        Key::ArrowRight if m.alt => s("\x1bf"),
        Key::ArrowUp => arrow('A'),
        Key::ArrowDown => arrow('B'),
        Key::ArrowRight => arrow('C'),
        Key::ArrowLeft => arrow('D'),
        Key::Home => s("\x1b[H"),
        Key::End => s("\x1b[F"),
        Key::PageUp => s("\x1b[5~"),
        Key::PageDown => s("\x1b[6~"),
        _ => None,
    }
}

pub fn grid_size(area: Vec2, cell: &Cell) -> (u16, u16) {
    (
        (area.x / cell.w).floor() as u16,
        (area.y / cell.h).floor() as u16,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_colors() {
        let _theme = THEME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let none = Modifiers::NONE;
        assert_eq!(
            key_bytes(Key::C, Modifiers::CTRL, false).unwrap().as_ref(),
            b"\x03"
        );
        assert_eq!(
            key_bytes(Key::ArrowUp, none, true).unwrap().as_ref(),
            b"\x1bOA"
        );
        assert_eq!(
            key_bytes(Key::ArrowUp, none, false).unwrap().as_ref(),
            b"\x1b[A"
        );
        assert!(key_bytes(Key::T, Modifiers::COMMAND, false).is_none());
        assert!(key_bytes(Key::A, none, false).is_none());
        assert_eq!(
            session_name("✳ Fix login bug", "claude").as_deref(),
            Some("Fix login bug")
        );
        assert_eq!(session_name("⠂ Claude Code", "claude"), None);
        assert_eq!(session_name("", "codex"), None);
        assert_eq!(
            session_name("a very long session name that goes on", "grok").as_deref(),
            Some("a very long session name…")
        );
        assert_eq!(dim(Color32::WHITE), Color32::from_gray(170));
        assert_eq!(index_color(16), Color32::BLACK);
        assert_eq!(index_color(231), Color32::WHITE);
        assert_eq!(
            index_color(alacritty_terminal::vte::ansi::NamedColor::Background as usize),
            background()
        );
    }

    #[test]
    fn more_keys() {
        let (none, shift, alt) = (Modifiers::NONE, Modifiers::SHIFT, Modifiers::ALT);
        let b = |k, m| key_bytes(k, m, false).map(|b| b.into_owned());
        assert_eq!(b(Key::Enter, none).unwrap(), b"\r");
        assert_eq!(b(Key::Enter, shift).unwrap(), b"\x1b\r");
        assert_eq!(b(Key::Tab, shift).unwrap(), b"\x1b[Z");
        assert_eq!(b(Key::Backspace, none).unwrap(), b"\x7f");
        assert_eq!(b(Key::Backspace, alt).unwrap(), b"\x1b\x7f");
        assert_eq!(b(Key::ArrowLeft, alt).unwrap(), b"\x1bb");
        assert_eq!(b(Key::ArrowRight, alt).unwrap(), b"\x1bf");
        assert_eq!(b(Key::Delete, none).unwrap(), b"\x1b[3~");
        assert_eq!(b(Key::A, Modifiers::CTRL).unwrap(), b"\x01");
        assert_eq!(b(Key::Z, Modifiers::CTRL).unwrap(), b"\x1a");
        // ctrl + a non-letter falls through to the plain mapping
        assert_eq!(b(Key::Escape, Modifiers::CTRL).unwrap(), b"\x1b");
    }

    #[test]
    fn wheel_goes_to_whoever_asked_for_it() {
        let shell = TermMode::default();
        assert_eq!(wheel(shell, 3, 0, 0), None);
        // less, vim: full screen, no mouse
        let pager = shell | TermMode::ALT_SCREEN;
        assert_eq!(wheel(pager, 2, 4, 5).unwrap(), b"\x1bOA\x1bOA");
        assert_eq!(wheel(pager, -1, 4, 5).unwrap(), b"\x1bOB");
        assert_eq!(wheel(pager - TermMode::ALTERNATE_SCROLL, 1, 4, 5), None);
        // Claude fullscreen: never arrows, which it reads as prompt history
        let claude = pager | TermMode::MOUSE_MOTION | TermMode::SGR_MOUSE;
        assert_eq!(wheel(claude, 2, 4, 5).unwrap(), b"\x1b[<64;5;6M\x1b[<64;5;6M");
        assert_eq!(wheel(claude, -1, 4, 5).unwrap(), b"\x1b[<65;5;6M");
        let legacy = shell | TermMode::MOUSE_REPORT_CLICK;
        assert_eq!(wheel(legacy, 1, 0, 500).unwrap(), [0x1b, b'[', b'M', 96, 33, 255]);
    }

    #[test]
    fn claude_startup_modes_turn_the_wheel_into_mouse_reports() {
        use alacritty_terminal::event::VoidListener;
        use alacritty_terminal::vte::ansi::Processor;
        let mut term = Term::new(Config::default(), &TermSize::new(80, 24), VoidListener);
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, b"\x1b[?1049h\x1b[?1000h\x1b[?1002h\x1b[?1003h\x1b[?1006h");
        assert_eq!(wheel(*term.mode(), 1, 0, 0).unwrap(), b"\x1b[<64;1;1M");
        parser.advance(&mut term, b"\x1b[?1006l\x1b[?1003l\x1b[?1002l\x1b[?1000l\x1b[?1049l");
        assert_eq!(wheel(*term.mode(), 1, 0, 0), None);
    }

    #[test]
    fn history_keeps_every_line_and_survives_a_resize() {
        use alacritty_terminal::event::VoidListener;
        use alacritty_terminal::vte::ansi::Processor;
        let config = Config { scrolling_history: HISTORY, ..Config::default() };
        let mut term = Term::new(config, &TermSize::new(20, 10), VoidListener);
        let mut parser: Processor = Processor::new();
        for i in 0..15_000 {
            parser.advance(&mut term, format!("{i}\r\n").as_bytes());
        }
        assert_eq!(term.grid().history_size(), 15_000 - 9);
        term.resize(TermSize::new(30, 12));
        term.scroll_display(Scroll::Top);
        assert_eq!(term.grid().display_iter().next().unwrap().c, '0');
        parser.advance(&mut term, b"\x1b[3J");
        assert_eq!(term.grid().history_size(), 0);
    }

    /// Every row on screen, and the whole text with wrapped rows joined.
    fn contents<T>(t: &Term<T>) -> (Vec<String>, String) {
        let spacer = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
        let row = |l: i32| {
            let cells = (0..t.columns()).map(|c| &t.grid()[Line(l)][Column(c)]);
            cells.filter(|c| !c.flags.intersects(spacer)).map(|c| c.c).collect::<String>()
        };
        let top = -(t.grid().display_offset() as i32);
        let screen = (top..top + t.screen_lines() as i32).map(|l| row(l).trim_end().to_owned()).collect();
        let text: String = (t.topmost_line().0..=t.bottommost_line().0)
            .map(|l| if wraps(t, l) { row(l) } else { row(l).trim_end().to_owned() + "\n" })
            .collect();
        (screen, text.trim_end().to_owned())
    }

    fn filled(text: &str, cols: usize, lines: usize) -> Term<alacritty_terminal::event::VoidListener> {
        let config = Config { scrolling_history: HISTORY, ..Config::default() };
        let mut t = Term::new(config, &TermSize::new(cols, lines), alacritty_terminal::event::VoidListener);
        alacritty_terminal::vte::ansi::Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new()
            .advance(&mut t, text.as_bytes());
        t
    }

    #[test]
    fn enlarging_and_restoring_brings_the_screen_back() {
        let line = |n: usize, len: usize| format!("{n}:{}\r\n", "abcdefghij".repeat(20)[..len].to_owned());
        for lens in [vec![10], vec![5, 95, 30, 200, 39, 40, 38, 0], vec![150]] {
            for n in [3, 10, 23, 200] {
                let body: String = (0..n).map(|i| line(i, lens[i % lens.len()])).collect();
                let screens = [
                    (format!("{body}$ "), 0),
                    (format!("{body}$ {}", "x".repeat(70)), 0),
                    // a prompt box with status lines under the cursor, as Claude draws it
                    (format!("{body}> in\r\n\r\none\r\ntwo\x1b[3A\x1b[5G"), 0),
                    (format!("{body}\x1b[2J\x1b[H{}$ ", line(1, 95)), 0),
                    (format!("{body}漢字漢字漢字漢字漢字漢字漢字漢字漢字漢字漢字漢字\r\n$ "), 0),
                    (format!("{body}$ "), 7),
                    (format!("{body}$ "), 50),
                ];
                for (text, back) in screens {
                    for (cols, lines) in [(81, 24), (40, 49), (81, 49), (200, 100), (41, 25)] {
                        let mut t = filled(&text, 40, 24);
                        t.scroll_display(Scroll::Delta(back));
                        let before = (contents(&t), place(&t));
                        let held = resize_in_place(&mut t, None, cols, lines);
                        assert_eq!(contents(&t).1, before.0.1, "enlarged text");
                        resize_in_place(&mut t, held, 40, 24);
                        assert_eq!((contents(&t), place(&t)), before, "{n} lines of {lens:?}, back {back}, via {cols}x{lines}");
                    }
                }
            }
        }
    }

    #[test]
    fn output_while_enlarged_survives_the_way_back() {
        let mut t = filled(&"word ".repeat(100), 40, 24);
        t.scroll_display(Scroll::Delta(5));
        let held = resize_in_place(&mut t, None, 90, 50);
        let more: String = (0..60).map(|i| format!("\r\nnew {i} {}", "y".repeat(70))).collect();
        alacritty_terminal::vte::ansi::Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new()
            .advance(&mut t, more.as_bytes());
        let text = contents(&t).1;
        resize_in_place(&mut t, held, 40, 24);
        let (screen, after) = contents(&t);
        assert_eq!(after, text);
        assert!(screen[22].starts_with("new 59"), "stays on the live screen: {screen:?}");
    }

    #[test]
    fn a_shell_redrawing_a_wrapped_prompt_keeps_the_output_above() {
        let print = |t: &mut Term<_>, s: &str| {
            alacritty_terminal::vte::ansi::Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new()
                .advance(t, s.as_bytes())
        };
        let output: String = (0..30).map(|i| format!("{i}:{}\r\n", "o".repeat(95))).collect();
        let prompt = format!("/{}\r\n$ {}", "p".repeat(60), "x".repeat(70));
        // up the rows it took at the old width, erase down, print
        let redraw = |rows: usize| format!("\x1b[{}A\r\x1b[J{prompt}", rows - 1);
        let mut t = filled(&(output + &prompt), 40, 24);
        let before = (contents(&t), place(&t));

        let broken = break_wraps(&mut t);
        resize_in_place(&mut t, None, 81, 49);
        print(&mut t, &redraw(4));
        resize_in_place(&mut t, None, 40, 24);
        rejoin_wraps(&mut t, &broken);
        resize_in_place(&mut t, None, 81, 49);
        assert_eq!(contents(&t).1, before.0.1, "enlarged");

        print(&mut t, &redraw(2));
        resize_in_place(&mut t, None, 40, 24);
        assert_eq!((contents(&t), place(&t)), before, "restored");
    }

    #[test]
    fn only_interactive_shells_count_as_a_prompt() {
        for cmd in ["-zsh", "/bin/zsh -l", "bash", "zsh -f", "/opt/homebrew/bin/fish"] {
            assert!(is_shell(cmd), "{cmd}");
        }
        for cmd in ["", "zsh build.sh", "bash -c make", "node cli.js", "claude", "ssh host"] {
            assert!(!is_shell(cmd), "{cmd}");
        }
    }

    #[test]
    fn thumb_tracks_the_scrollback_both_ways() {
        let track = Rect::from_min_size(Pos2::new(90.0, 10.0), vec2(6.0, 200.0));
        assert_eq!(thumb(track, 0, 0, 24, 20.0), None);
        let live = thumb(track, 24, 0, 24, 20.0).unwrap();
        assert_eq!((live.top(), live.bottom()), (110.0, 210.0));
        assert_eq!(thumb(track, 24, 24, 24, 20.0).unwrap().top(), 10.0);
        // deep history keeps a thumb you can grab
        assert_eq!(thumb(track, 1_000_000, 0, 24, 20.0).unwrap().height(), 20.0);
        for offset in [0, 250, 1000] {
            let t = thumb(track, 1000, offset, 24, 20.0).unwrap();
            assert_eq!(thumb_offset(track, 1000, t.height(), t.top()), offset);
        }
        assert_eq!(thumb_offset(track, 1000, 20.0, -500.0), 1000);
        assert_eq!(thumb_offset(track, 1000, 20.0, 900.0), 0);
        assert_eq!(thumb_offset(track, 1000, 200.0, 50.0), 0);
    }

    #[test]
    fn grid_and_names() {
        assert_eq!(
            grid_size(vec2(100.0, 50.0), &Cell { w: 8.0, h: 16.0 }),
            (12, 3)
        );
        assert_eq!(hex(0x123456), Color32::from_rgb(0x12, 0x34, 0x56));
        // cut on char boundaries, not bytes
        assert_eq!(
            session_name("ééééééééééééééééééééééééééé", "x").as_deref(),
            Some("éééééééééééééééééééééééé…")
        );
    }

    #[test]
    fn themes_and_palette() {
        use alacritty_terminal::term::color::Colors;
        use alacritty_terminal::vte::ansi::NamedColor;
        let _theme = THEME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_theme("gruvbox");
        assert_eq!(background(), hex(0x282828));
        assert_eq!(index_color(1), hex(0xcc241d));
        // bold-is-bright for the first 8, not for true colour
        let colors = Colors::default();
        assert_eq!(
            resolve(Color::Named(NamedColor::Red), &colors, true),
            hex(0xfb4934)
        );
        assert_eq!(
            resolve(Color::Named(NamedColor::Red), &colors, false),
            hex(0xcc241d)
        );
        assert_eq!(
            resolve(Color::Spec(Rgb { r: 1, g: 2, b: 3 }), &colors, true),
            Color32::from_rgb(1, 2, 3)
        );
        set_theme("nope");
        assert_eq!(theme().name, "xterm");
        assert_eq!(index_color(232), Color32::from_gray(8));
        assert_eq!(index_color(255), Color32::from_gray(238));
        assert_eq!(index_color(NamedColor::DimRed as usize), dim(hex(0xcd0000)));
        assert_eq!(index_color(NamedColor::Foreground as usize), foreground());
        assert_eq!(to_rgb(Color32::from_rgb(1, 2, 3)), Rgb { r: 1, g: 2, b: 3 });
    }
}
