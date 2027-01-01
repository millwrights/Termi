//! Native menu bar and Finder Service. A menu item replays its key into egui
//! (see `take`), so the shortcut handlers stay the single source of truth.

use std::cell::RefCell;
use std::ffi::CStr;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use eframe::egui::{self, Key, Modifiers};
use objc2::rc::Retained;
use objc2::{ClassType, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu, NSMenuItem, NSPasteboard, NSUpdateDynamicServices};
use objc2_foundation::{NSArray, NSBundle, NSObject, NSString, NSURL};

use crate::keys::{Action, Keymap};

/// What a menu item does: a rebindable action, or a fixed key (tab numbers, tree arrows).
#[derive(Clone, Copy)]
enum Pick {
    Action(Action),
    Key(Key),
}

/// (menu, title, fallback key equivalent for fixed keys, pick). Empty menu = the app menu.
/// Action items get their key equivalent from the keymap; see `sync`.
const ITEMS: &[(&str, &str, &str, Pick)] = &[
    ("", "Settings…", ",", Pick::Action(Action::Settings)),
    ("Shell", "New Tab", "t", Pick::Action(Action::NewTab)),
    ("Shell", "Split Right", "d", Pick::Action(Action::SplitRight)),
    ("Shell", "Split Down", "d", Pick::Action(Action::SplitDown)),
    ("Shell", "Close Tab", "w", Pick::Action(Action::CloseTab)),
    ("Shell", "Rename Tab", "r", Pick::Action(Action::RenameTab)),
    ("View", "Enlarge or Restore Pane", "\r", Pick::Action(Action::ZoomPane)),
    ("View", "Toggle Board", "g", Pick::Action(Action::ToggleBoard)),
    ("View", "Toggle Agent Sessions", "j", Pick::Action(Action::ToggleAgents)),
    ("View", "Toggle Keep Awake", "K", Pick::Action(Action::ToggleAwake)),
    ("View", "New Board Note", "n", Pick::Action(Action::NewNote)),
    ("View", "Fit Board", "0", Pick::Action(Action::FitBoard)),
    ("View", "Toggle Tree", "b", Pick::Action(Action::ToggleTree)),
    ("View", "Focus Tree", "\u{f703}", Pick::Key(Key::ArrowRight)),
    ("View", "Unfocus Tree", "\u{f702}", Pick::Key(Key::ArrowLeft)),
    ("Editor", "Save", "s", Pick::Action(Action::SaveFile)),
    ("Editor", "Toggle Markdown Source", "e", Pick::Action(Action::ToggleMarkdown)),
    ("Editor", "Add Note", "'", Pick::Action(Action::AddNote)),
    ("Editor", "Send Notes", "\r", Pick::Action(Action::SendNotes)),
    ("Tab", "Tab 1", "1", Pick::Key(Key::Num1)),
    ("Tab", "Tab 2", "2", Pick::Key(Key::Num2)),
    ("Tab", "Tab 3", "3", Pick::Key(Key::Num3)),
    ("Tab", "Tab 4", "4", Pick::Key(Key::Num4)),
    ("Tab", "Tab 5", "5", Pick::Key(Key::Num5)),
    ("Tab", "Tab 6", "6", Pick::Key(Key::Num6)),
    ("Tab", "Tab 7", "7", Pick::Key(Key::Num7)),
    ("Tab", "Tab 8", "8", Pick::Key(Key::Num8)),
    ("Tab", "Tab 9", "9", Pick::Key(Key::Num9)),
];

// Menu items for actions, kept so their key equivalents can follow rebinding.
thread_local! {
    static ACTION_ITEMS: RefCell<Vec<(Action, Retained<NSMenuItem>)>> = const { RefCell::new(Vec::new()) };
}

static PENDING: Mutex<Vec<Pick>> = Mutex::new(Vec::new());
static PATHS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static CTX: OnceLock<egui::Context> = OnceLock::new();

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Target;

    impl Target {
        #[unsafe(method(openInTermi:userData:error:))]
        fn open_in_termi(&self, pasteboard: &NSPasteboard, _data: Option<&NSString>, error: *mut *mut NSString) {
            match pasteboard_directories(pasteboard) {
                Ok(paths) => {
                    PATHS.lock().unwrap().extend(paths);
                    if let Some(ctx) = CTX.get() {
                        ctx.request_repaint();
                    }
                }
                Err(e) => {
                    if !error.is_null() {
                        unsafe { *error = Retained::autorelease_return(NSString::from_str(&format!("Termi: {e}"))) };
                    }
                }
            }
        }

        #[unsafe(method(fire:))]
        fn fire(&self, item: &NSMenuItem) {
            PENDING.lock().unwrap().push(ITEMS[item.tag() as usize].3);
            if let Some(ctx) = CTX.get() {
                ctx.request_repaint();
            }
        }
    }
);

const CMD_FLAG: usize = 1 << 20;

/// Key equivalent and modifier mask for a menu item under this keymap.
fn equivalent(pick: Pick, fallback: &str, keys: &Keymap) -> (String, NSEventModifierFlags) {
    match pick {
        Pick::Action(a) => {
            let (key, mask) = keys.primary(a).equivalent();
            (key, NSEventModifierFlags(mask))
        }
        Pick::Key(_) => (fallback.into(), NSEventModifierFlags(CMD_FLAG)),
    }
}

/// Re-points the action menu items at the current bindings. Call after the keymap changes.
pub fn sync(keys: &Keymap) {
    ACTION_ITEMS.with(|items| {
        for (action, item) in items.borrow().iter() {
            let (key, mask) = equivalent(Pick::Action(*action), "", keys);
            item.setKeyEquivalent(&NSString::from_str(&key));
            item.setKeyEquivalentModifierMask(mask);
        }
    });
}

/// Adds the items to winit's default menu bar. Call once the app has launched.
pub fn install(ctx: &egui::Context, keys: &Keymap) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(bar) = NSApplication::sharedApplication(mtm).mainMenu() else { return };
    let _ = CTX.set(ctx.clone());
    let target: Retained<Target> = unsafe { msg_send![Target::alloc(mtm), init] };
    let mut menus: Vec<(&str, Retained<NSMenu>)> = Vec::new();
    for (i, &(menu, title, fallback, pick)) in ITEMS.iter().enumerate() {
        let (key, mask) = equivalent(pick, fallback, keys);
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm), &NSString::from_str(title), Some(sel!(fire:)), &NSString::from_str(&key),
            )
        };
        item.setKeyEquivalentModifierMask(mask);
        if let Pick::Action(action) = pick {
            ACTION_ITEMS.with(|items| items.borrow_mut().push((action, item.clone())));
        }
        unsafe { item.setTarget(Some(&target)) };
        item.setTag(i as isize);
        if menu.is_empty() {
            // after About + separator
            let Some(app_menu) = bar.itemAtIndex(0).and_then(|m| m.submenu()) else { continue };
            app_menu.insertItem_atIndex(&item, 2);
            app_menu.insertItem_atIndex(&NSMenuItem::separatorItem(mtm), 3);
            continue;
        }
        if !menus.iter().any(|(m, _)| *m == menu) {
            let sub = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(menu));
            let holder = NSMenuItem::new(mtm);
            holder.setSubmenu(Some(&sub));
            bar.addItem(&holder);
            menus.push((menu, sub));
        }
        menus.iter().find(|(m, _)| *m == menu).unwrap().1.addItem(&item);
    }
    // Native selectors via the responder chain; AppKit appends tiling, full screen and the window list.
    let window = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Window"));
    for entry in [Some(("Minimize", sel!(performMiniaturize:), "m")), Some(("Zoom", sel!(performZoom:), "")), None, Some(("Bring All to Front", sel!(arrangeInFront:), ""))] {
        let item = match entry {
            Some((title, action, key)) => unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm), &NSString::from_str(title), Some(action), &NSString::from_str(key),
                )
            },
            None => NSMenuItem::separatorItem(mtm),
        };
        window.addItem(&item);
    }
    let holder = NSMenuItem::new(mtm);
    holder.setSubmenu(Some(&window));
    bar.addItem(&holder);
    NSApplication::sharedApplication(mtm).setWindowsMenu(Some(&window));
    unsafe { NSApplication::sharedApplication(mtm).setServicesProvider(Some(&target)) };
    if NSBundle::mainBundle().bundleIdentifier().is_some() {
        NSUpdateDynamicServices();
    }
    // Menu items only hold their target weakly.
    std::mem::forget(target);
}

fn pasteboard_directories(pasteboard: &NSPasteboard) -> std::io::Result<Vec<PathBuf>> {
    let classes = NSArray::from_slice(&[NSURL::class()]);
    let objects = unsafe { pasteboard.readObjectsForClasses_options(&classes, None) }
        .ok_or_else(|| std::io::Error::other("select a file or folder in Finder"))?;
    let paths = objects.iter().map(|object| {
        let url = object.downcast::<NSURL>().map_err(|_| std::io::Error::other("invalid Finder URL"))?;
        if !url.isFileURL() {
            return Err(std::io::Error::other("only local files and folders can be opened"));
        }
        let bytes = unsafe { CStr::from_ptr(url.fileSystemRepresentation().as_ptr()) }.to_bytes();
        Ok(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)))
    }).collect::<std::io::Result<Vec<_>>>()?;
    directories(paths)
}

fn directories(paths: Vec<PathBuf>) -> std::io::Result<Vec<PathBuf>> {
    let mut result = Vec::new();
    for path in paths {
        let path = path.canonicalize()?;
        let metadata = path.metadata()?;
        let directory = if metadata.is_dir() {
            path
        } else if metadata.is_file() {
            path.parent().ok_or_else(|| std::io::Error::other("file has no parent folder"))?.to_owned()
        } else {
            return Err(std::io::Error::other("select a regular file or folder"));
        };
        if !result.contains(&directory) {
            result.push(directory);
        }
    }
    if result.is_empty() {
        return Err(std::io::Error::other("select a file or folder in Finder"));
    }
    Ok(result)
}

pub fn take_paths() -> Vec<PathBuf> {
    std::mem::take(&mut *PATHS.lock().unwrap())
}

/// Menu picks since last frame, as key press + release. An action replays its current primary binding.
pub fn take(keys: &Keymap) -> Vec<egui::Event> {
    let presses: Vec<(Key, Modifiers)> = PENDING
        .lock()
        .unwrap()
        .drain(..)
        .map(|pick| match pick {
            Pick::Action(a) => {
                let b = keys.primary(a);
                (b.key, b.modifiers())
            }
            Pick::Key(k) => (k, Modifiers { mac_cmd: true, command: true, ..Modifiers::NONE }),
        })
        .collect();
    presses
        .into_iter()
        .flat_map(|(key, modifiers)| {
            [true, false].map(|pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finder_paths_open_folders_and_file_parents_once() {
        let root = std::env::temp_dir().join(format!("termi-finder-{}", std::process::id()));
        let folder = root.join("a ç ' $ ; folder");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("file.txt");
        std::fs::write(&file, "test").unwrap();
        let alias = root.join("alias");
        std::os::unix::fs::symlink(&folder, &alias).unwrap();
        assert_eq!(directories(vec![folder.clone(), file, alias, root.clone()]).unwrap(), [folder.canonicalize().unwrap(), root.canonicalize().unwrap()]);
        assert!(directories(vec![]).is_err());
        assert!(directories(vec![folder, root.join("missing")]).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn finder_pasteboard_accepts_file_urls_and_legacy_file_lists() {
        let root = std::env::temp_dir().join(format!("termi-pasteboard-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let second = root.join("second ç folder");
        std::fs::create_dir_all(&second).unwrap();
        let path = NSString::from_str(root.to_str().unwrap());
        let second_path = NSString::from_str(second.to_str().unwrap());
        let url = NSURL::fileURLWithPath(&path);
        let pasteboard = NSPasteboard::pasteboardWithUniqueName();
        assert!(pasteboard.setString_forType(&url.absoluteString().unwrap(), &NSString::from_str("public.file-url")));
        assert_eq!(pasteboard_directories(&pasteboard).unwrap(), [root.canonicalize().unwrap()]);
        pasteboard.clearContents();
        let files = NSArray::from_slice(&[&*path, &*second_path]);
        assert!(unsafe { pasteboard.setPropertyList_forType(&files, &NSString::from_str("NSFilenamesPboardType")) });
        assert_eq!(pasteboard_directories(&pasteboard).unwrap(), [root.canonicalize().unwrap(), second.canonicalize().unwrap()]);
        pasteboard.clearContents();
        assert!(pasteboard.setString_forType(&NSString::from_str("https://example.com"), &NSString::from_str("public.url")));
        assert!(pasteboard_directories(&pasteboard).is_err());
        pasteboard.clearContents();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn take_replays_cmd_key_press_and_release() {
        PENDING.lock().unwrap().extend([Pick::Key(Key::T), Pick::Key(Key::W)]);
        let got: Vec<(Key, bool, bool)> = take(&Keymap::default())
            .into_iter()
            .map(|e| match e {
                egui::Event::Key { key, pressed, modifiers, .. } => (key, pressed, modifiers.command && modifiers.mac_cmd),
                _ => panic!("not a key event"),
            })
            .collect();
        assert_eq!(got, [(Key::T, true, true), (Key::T, false, true), (Key::W, true, true), (Key::W, false, true)]);
        assert!(take(&Keymap::default()).is_empty());
    }

    #[test]
    fn menu_replays_the_rebound_key() {
        let mut keys = Keymap::default();
        keys.load("shortcut.new_tab", "cmd+shift+x");
        PENDING.lock().unwrap().push(Pick::Action(Action::NewTab));
        let got: Vec<(Key, bool, bool)> = take(&keys)
            .into_iter()
            .map(|e| match e {
                egui::Event::Key { key, pressed, modifiers, .. } => (key, pressed, modifiers.shift),
                _ => panic!("not a key event"),
            })
            .collect();
        assert_eq!(got, [(Key::X, true, true), (Key::X, false, true)]);
    }

    #[test]
    fn items_have_unique_shortcuts() {
        let keys = Keymap::default();
        let mut seen: Vec<(String, usize)> = Vec::new();
        for &(_, title, fallback, pick) in ITEMS {
            let shortcut = equivalent(pick, fallback, &keys);
            let shortcut = (shortcut.0, shortcut.1.0);
            assert!(!seen.contains(&shortcut), "{title} shares a shortcut");
            seen.push(shortcut);
        }
    }
}
