//! App-level keyboard chords. Editor formatting (bold, italic, underline)
//! stays with the manuscript field.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppShortcut {
    Save,
    Undo,
    Redo,
    Snapshot,
    Find,
    ToggleFocus,
    Writing,
    MindMap,
    Outliner,
    History,
    NewScene,
    NewChapter,
    OpenProject,
    ClearOrExitFocus,
    ToggleSidebar,
    ToggleInspector,
    ShowShortcuts,
    QuickOpen,
    SplitScene,
    MergeScene,
    /// Every Markdown mark shown, or only where the caret is.
    SourceMode,
    /// The box that finds a command by its name.
    Commands,
}

/// One line of the shortcuts window: what it does and the chord for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listed {
    pub what: &'static str,
    pub key: &'static str,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Listed {
    const fn ctrl(what: &'static str, key: &'static str) -> Self {
        Self { what, key, ctrl: true, shift: false, alt: false }
    }

    const fn ctrl_shift(what: &'static str, key: &'static str) -> Self {
        Self { what, key, ctrl: true, shift: true, alt: false }
    }

    const fn ctrl_alt(what: &'static str, key: &'static str) -> Self {
        Self { what, key, ctrl: true, shift: false, alt: true }
    }

    /// The chord as it is written: "Ctrl+Shift+S".
    pub fn chord(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        parts.push(match self.key {
            "escape" => "Escape".to_string(),
            key => key.to_ascii_uppercase(),
        });
        parts.join("+")
    }
}

/// Every app chord, in the order the shortcuts window lists them. A test
/// checks each one against `app_shortcut`, so the window cannot list a
/// chord that does nothing.
pub const LISTED: [Listed; 23] = [
    Listed::ctrl("Save", "s"),
    Listed::ctrl_shift("Snapshot this document", "s"),
    Listed::ctrl("Undo", "z"),
    Listed::ctrl("Redo", "y"),
    Listed::ctrl_shift("Redo", "z"),
    Listed::ctrl("Search the binder, or filter the mind map", "f"),
    Listed::ctrl_shift("Focus mode", "f"),
    Listed::ctrl("Focus mode", "\\"),
    Listed::ctrl("Writing", "1"),
    Listed::ctrl("Mind map", "2"),
    Listed::ctrl("Outline", "3"),
    Listed::ctrl("History", "4"),
    Listed::ctrl("New scene", "n"),
    Listed::ctrl_shift("New chapter", "n"),
    Listed::ctrl("Go to a scene, chapter, or note", "p"),
    Listed::ctrl_shift("Find a command", "p"),
    Listed::ctrl_shift("Split the scene at the caret", "k"),
    Listed::ctrl_shift("Merge the scene with the next one", "m"),
    Listed::ctrl("Show every Markdown mark (Source mode)", "e"),
    Listed::ctrl("Open a project", "o"),
    Listed::ctrl_alt("Show or hide the binder", "b"),
    Listed::ctrl_alt("Show or hide the inspector", "i"),
    Listed::ctrl("This list of shortcuts", "/"),
];

/// Chords the manuscript handles itself, listed for the writer.
pub const IN_THE_MANUSCRIPT: [(&str, &str); 12] = [
    ("Bold", "Ctrl+B"),
    ("Italic", "Ctrl+I"),
    ("Underline", "Ctrl+U"),
    ("Strikethrough", "Ctrl+Shift+X"),
    ("Link", "Ctrl+K"),
    ("Heading 1 to 6", "Ctrl+Alt+1 to 6"),
    ("Body text", "Ctrl+Alt+0"),
    ("New paragraph", "Enter"),
    ("Line break in a paragraph", "Shift+Enter"),
    ("Next cell of a table, or the cell before", "Tab, Shift+Tab"),
    ("Add a row to a table", "Alt+Enter"),
    ("Add a column to a table", "Alt+Shift+Enter"),
];

/// What a command in the list does: an app chord's action, a format on the
/// page, or one of the menus' commands that has no chord.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandAction {
    Shortcut(AppShortcut),
    /// A page command, by the name `wsEditor.command` takes.
    Format(&'static str),
    ReviewMarks,
    Backup,
    Compile,
    UpdateConnections,
}

/// One line of the command list: its name, its chord or chords (empty for
/// none), and what it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub name: &'static str,
    pub chord: String,
    pub action: CommandAction,
}

/// The page's formats in the list, with the chords the page has for them.
const FORMATS: [(&str, &str, &str); 4] = [
    ("Bold", "Ctrl+B", "bold"),
    ("Italic", "Ctrl+I", "italic"),
    ("Underline", "Ctrl+U", "underline"),
    ("Strikethrough", "Ctrl+Shift+X", "strikeThrough"),
];

/// The menus' commands that have no chord.
const WITHOUT_CHORDS: [(&str, CommandAction); 4] = [
    ("Review marks: filler words, repeats, and adverbs", CommandAction::ReviewMarks),
    ("Backup", CommandAction::Backup),
    ("Compile…", CommandAction::Compile),
    ("Update connections", CommandAction::UpdateConnections),
];

/// Every command, in the shortcuts window's order, then the formats, then
/// those without a chord. An action listed under two chords is one line,
/// with both: "Ctrl+Y, Ctrl+Shift+Z".
pub fn all_commands() -> Vec<Command> {
    let mut out: Vec<Command> = Vec::new();
    for item in LISTED {
        let Some(action) = app_shortcut(item.key, item.ctrl, item.shift, item.alt) else { continue };
        let action = CommandAction::Shortcut(action);
        match out.iter_mut().find(|command| command.action == action) {
            Some(command) => command.chord = format!("{}, {}", command.chord, item.chord()),
            None => out.push(Command { name: item.what, chord: item.chord(), action }),
        }
    }
    out.extend(FORMATS.map(|(name, chord, format)| Command { name, chord: chord.into(), action: CommandAction::Format(format) }));
    out.extend(WITHOUT_CHORDS.map(|(name, action)| Command { name, chord: String::new(), action }));
    out
}

/// The commands whose name has every word typed: those whose name starts
/// with it first, then the rest, each in the list's order. Nothing typed
/// gives every command.
pub fn find_commands(query: &str) -> Vec<Command> {
    let query = query.trim().to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut found: Vec<(bool, Command)> = all_commands()
        .into_iter()
        .filter_map(|command| {
            let name = command.name.to_lowercase();
            words.iter().all(|word| name.contains(word)).then(|| (!name.starts_with(&query), command))
        })
        .collect();
    found.sort_by_key(|(later, _)| *later);
    found.into_iter().map(|(_, command)| command).collect()
}

pub fn app_shortcut(key: &str, ctrl: bool, shift: bool, alt: bool) -> Option<AppShortcut> {
    let key = key.to_ascii_lowercase();
    if key == "escape" && !ctrl && !shift && !alt {
        return Some(AppShortcut::ClearOrExitFocus);
    }
    if !ctrl {
        return None;
    }
    if alt && !shift {
        return match key.as_str() {
            "b" => Some(AppShortcut::ToggleSidebar),
            "i" => Some(AppShortcut::ToggleInspector),
            _ => None,
        };
    }
    if alt {
        return None;
    }
    Some(match (key.as_str(), shift) {
        ("s", false) => AppShortcut::Save,
        ("s", true) => AppShortcut::Snapshot,
        ("z", false) => AppShortcut::Undo,
        ("z", true) | ("y", false) => AppShortcut::Redo,
        ("f", false) => AppShortcut::Find,
        ("f", true) | ("\\", false) => AppShortcut::ToggleFocus,
        ("1", false) => AppShortcut::Writing,
        ("2", false) => AppShortcut::MindMap,
        ("3", false) => AppShortcut::Outliner,
        ("4", false) => AppShortcut::History,
        ("n", false) => AppShortcut::NewScene,
        ("n", true) => AppShortcut::NewChapter,
        ("o", false) => AppShortcut::OpenProject,
        ("/", false) => AppShortcut::ShowShortcuts,
        ("p", false) => AppShortcut::QuickOpen,
        ("p", true) => AppShortcut::Commands,
        ("k", true) => AppShortcut::SplitScene,
        ("m", true) => AppShortcut::MergeScene,
        ("e", false) => AppShortcut::SourceMode,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_undo_and_redo() {
        assert_eq!(app_shortcut("s", true, false, false), Some(AppShortcut::Save));
        assert_eq!(app_shortcut("S", true, false, false), Some(AppShortcut::Save));
        assert_eq!(app_shortcut("z", true, false, false), Some(AppShortcut::Undo));
        assert_eq!(app_shortcut("y", true, false, false), Some(AppShortcut::Redo));
        assert_eq!(app_shortcut("z", true, true, false), Some(AppShortcut::Redo));
        assert_eq!(app_shortcut("s", false, false, false), None);
    }

    #[test]
    fn navigation_and_editing_chords() {
        assert_eq!(app_shortcut("f", true, false, false), Some(AppShortcut::Find));
        assert_eq!(app_shortcut("f", true, true, false), Some(AppShortcut::ToggleFocus));
        assert_eq!(app_shortcut("\\", true, false, false), Some(AppShortcut::ToggleFocus));
        assert_eq!(app_shortcut("1", true, false, false), Some(AppShortcut::Writing));
        assert_eq!(app_shortcut("2", true, false, false), Some(AppShortcut::MindMap));
        assert_eq!(app_shortcut("3", true, false, false), Some(AppShortcut::Outliner));
        assert_eq!(app_shortcut("4", true, false, false), Some(AppShortcut::History));
        assert_eq!(app_shortcut("5", true, false, false), None);
        assert_eq!(app_shortcut("n", true, false, false), Some(AppShortcut::NewScene));
        assert_eq!(app_shortcut("n", true, true, false), Some(AppShortcut::NewChapter));
        assert_eq!(app_shortcut("o", true, false, false), Some(AppShortcut::OpenProject));
        assert_eq!(app_shortcut("s", true, true, false), Some(AppShortcut::Snapshot));
        assert_eq!(app_shortcut("p", true, false, false), Some(AppShortcut::QuickOpen));
        assert_eq!(app_shortcut("P", true, true, false), Some(AppShortcut::Commands));
        assert_eq!(app_shortcut("K", true, true, false), Some(AppShortcut::SplitScene));
        assert_eq!(app_shortcut("M", true, true, false), Some(AppShortcut::MergeScene));
        assert_eq!(
            app_shortcut("escape", false, false, false),
            Some(AppShortcut::ClearOrExitFocus)
        );
        assert_eq!(app_shortcut("b", true, false, false), None);
        assert_eq!(app_shortcut("b", true, false, true), Some(AppShortcut::ToggleSidebar));
        assert_eq!(
            app_shortcut("i", true, false, true),
            Some(AppShortcut::ToggleInspector)
        );
        assert_eq!(app_shortcut("b", true, true, true), None);
        assert_eq!(app_shortcut("escape", true, false, false), None);
    }

    #[test]
    fn every_listed_chord_is_a_command_with_its_chord() {
        let commands = all_commands();
        for item in LISTED {
            let action = CommandAction::Shortcut(app_shortcut(item.key, item.ctrl, item.shift, item.alt).unwrap());
            let command = commands.iter().find(|command| command.action == action).unwrap();
            assert!(command.chord.contains(&item.chord()), "{} lacks {}", command.name, item.chord());
        }
        let redo = commands.iter().find(|command| command.action == CommandAction::Shortcut(AppShortcut::Redo)).unwrap();
        assert_eq!(redo.chord, "Ctrl+Y, Ctrl+Shift+Z", "one line for two chords");
        let mut names: Vec<&str> = commands.iter().map(|command| command.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), commands.len(), "no name twice");
        assert!(commands.iter().any(|command| command.action == CommandAction::Format("bold") && command.chord == "Ctrl+B"));
        assert!(commands.iter().any(|command| command.action == CommandAction::Compile && command.chord.is_empty()));
    }

    #[test]
    fn a_command_is_found_by_part_of_its_name() {
        assert_eq!(find_commands("").len(), all_commands().len());
        let names = |query: &str| find_commands(query).into_iter().map(|command| command.name).collect::<Vec<_>>();
        assert_eq!(names("  COMPILE "), ["Compile…"]);
        assert_eq!(names("scene split"), ["Split the scene at the caret"]);
        let focus = names("focus");
        assert_eq!(focus, ["Focus mode"], "two chords, one line");
        // A name that starts with what is typed comes first.
        let found = names("re");
        assert_eq!(found[0], "Redo");
        assert!(found.contains(&"Review marks: filler words, repeats, and adverbs"));
        assert!(names("nothing like this").is_empty());
    }

    #[test]
    fn every_listed_chord_does_something_and_none_is_listed_twice() {
        for item in LISTED {
            assert!(
                app_shortcut(item.key, item.ctrl, item.shift, item.alt).is_some(),
                "{} is listed but does nothing",
                item.chord()
            );
        }
        let mut chords: Vec<String> = LISTED.iter().map(Listed::chord).collect();
        chords.sort();
        chords.dedup();
        assert_eq!(chords.len(), LISTED.len());
        assert_eq!(LISTED[1].chord(), "Ctrl+Shift+S");
        assert_eq!(
            app_shortcut("/", true, false, false),
            Some(AppShortcut::ShowShortcuts)
        );
    }
}
