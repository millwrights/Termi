//! Every font installed on this Mac. Scanned once, on first use.

use std::sync::OnceLock;

use eframe::egui::{self, Event, FontId, Key, Modifiers};
use fontdb::{Database, Family, Query, Weight};

static DB: OnceLock<Database> = OnceLock::new();

fn db() -> &'static Database {
    DB.get_or_init(|| {
        let mut db = Database::new();
        db.load_system_fonts();
        db
    })
}

/// Family name of each installed face, sorted, without duplicates. Localised names are skipped.
pub fn families() -> Vec<String> {
    let mut names: Vec<String> = db()
        .faces()
        .filter_map(|face| face.families.first().map(|(name, _)| name.clone()))
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

/// Regular and bold bytes of `family`, each with its face index in a collection. Bold falls back to regular.
pub fn load(family: &str) -> Option<[(Vec<u8>, u32); 2]> {
    let db = db();
    let face = |weight| {
        let query = Query {
            families: &[Family::Name(family)],
            weight,
            ..Default::default()
        };
        let id = db.query(&query)?;
        db.with_face_data(id, |data, index| (data.to_vec(), index))
    };
    let regular = face(Weight::NORMAL)?;
    let bold = face(Weight::BOLD).unwrap_or_else(|| regular.clone());
    Some([regular, bold])
}

/// Font picker on the settings font row. Type to filter, ↑↓ to move, ⏎ to choose, esc to cancel.
pub struct Picker {
    filter: String,
    cursor: usize,
    choices: Vec<String>,
}

pub enum Pick {
    Open,
    Chose(String),
    Cancel,
}

const ROWS: usize = 14;

impl Picker {
    /// `choices` are in display order. The cursor starts on `current` when it is listed.
    pub fn new(choices: Vec<String>, current: &str) -> Picker {
        let cursor = choices.iter().position(|c| c == current).unwrap_or(0);
        Picker { filter: String::new(), cursor, choices }
    }

    /// Choices containing the filter, ignoring case.
    pub fn matches(&self) -> Vec<&str> {
        let needle = self.filter.to_lowercase();
        self.choices
            .iter()
            .filter(|c| c.to_lowercase().contains(&needle))
            .map(String::as_str)
            .collect()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, font: &FontId, current: &str) -> Pick {
        let ctx = ui.ctx().clone();
        let typed: String = ctx.input_mut(|i| {
            let mut text = String::new();
            i.events.retain(|event| match event {
                Event::Text(t) => {
                    text.push_str(t);
                    false
                }
                _ => true,
            });
            text
        });
        let before = self.filter.clone();
        self.filter.extend(typed.chars().filter(|c| !c.is_control()));
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace)) {
            self.filter.pop();
        }
        if self.filter != before {
            self.cursor = 0;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            return Pick::Cancel;
        }
        let n = self.matches().len();
        if n > 0 {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
                self.cursor = (self.cursor + n - 1) % n;
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
                self.cursor = (self.cursor + 1) % n;
            }
        }
        self.cursor = self.cursor.min(n.saturating_sub(1));
        let matches = self.matches();
        if n > 0 && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            return Pick::Chose(matches[self.cursor].to_owned());
        }

        use egui::{Color32, RichText};
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        let t = |s: String| RichText::new(s).font(font.clone());
        ui.label(t("── font ── type to filter · ↑↓ move · ⏎ choose · esc cancel".into()).color(Color32::from_gray(127)));
        ui.label(t(format!("   filter: {}█", self.filter)));
        ui.label(t(String::new()));
        if matches.is_empty() {
            ui.label(t("   no installed font matches".into()).color(Color32::from_gray(127)));
        }
        let first = self.cursor.saturating_sub(ROWS / 2).min(n.saturating_sub(ROWS));
        for (i, name) in matches.iter().enumerate().skip(first).take(ROWS) {
            let mark = if *name == current { "*" } else { " " };
            let line = t(format!(" {} {mark} {name} ", if i == self.cursor { '>' } else { ' ' }));
            ui.label(if i == self.cursor {
                line.color(crate::term::background()).background_color(crate::term::foreground())
            } else {
                line.color(crate::term::foreground())
            });
        }
        Pick::Open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_are_sorted_and_unique() {
        let names = families();
        assert!(names.windows(2).all(|w| w[0].to_lowercase() <= w[1].to_lowercase()));
        assert!(names.windows(2).all(|w| w[0] != w[1]));
    }

    #[test]
    fn an_installed_family_loads_regular_and_bold() {
        let all = families();
        assert!(all.len() > 20, "scan found {} families", all.len());
        let Some(name) = all.into_iter().find(|f| f == "Menlo" || f == "Helvetica") else { panic!("no Menlo or Helvetica") };
        let [(regular, _), (bold, _)] = load(&name).expect("installed family loads");
        assert!(regular.len() > 1000 && bold.len() > 1000);
    }

    #[test]
    fn unknown_family_does_not_load() {
        assert!(load("No Such Font Family 4417").is_none());
    }

    #[test]
    fn picker_filters_ignoring_case_and_keeps_order() {
        let picker = Picker::new(
            vec!["Meslo".into(), "Menlo".into(), "Monaco".into(), "Courier New".into()],
            "Menlo",
        );
        assert_eq!(picker.cursor, 1);
        assert_eq!(picker.matches(), ["Meslo", "Menlo", "Monaco", "Courier New"]);
        let picker = Picker { filter: "ME".into(), ..picker };
        assert_eq!(picker.matches(), ["Meslo", "Menlo"]);
    }
}
