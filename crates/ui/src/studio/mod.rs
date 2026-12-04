//! The window. Each area is its own module; they share names through
//! `use super::*`, so an item one area uses from another is `pub(super)`.


use dioxus::prelude::*;
use homestead_core::Id;
use homestead_document::{
    DiffOp, Highlight, NavItem, NavKind, NoteKind, ParagraphChange, ReviewItem, ReviewKind, ReviewTarget,
    TrackedChange,
};
use homestead_editor::EditorSession;
use homestead_manuscript::{outline_rows, row_word_count};
use homestead_project::{
    binder_color_hex, drag_width, format_elapsed, same_keyword, tidy_keyword, BinderNode, KeywordQuery, KeywordSort, DropPlace, NodeKind, PanelChrome, PanelLayout,
    Fade, FixedScroll, KeepPlace, MarkdownOptions, Pace, PageStyle, SavedFilter, PanelWidths, ProseFont, Theme, TrashSide, BINDER_COLORS, FIRST_LINE_INDENT_RANGE, LINE_HEIGHT_RANGE,
    LINE_LENGTH_RANGE, PARAGRAPH_SPACING_RANGE, INSPECTOR_WIDTH_DEFAULT, INSPECTOR_WIDTH_MAX,
    INSPECTOR_WIDTH_MIN, SIDEBAR_WIDTH_DEFAULT, SIDEBAR_WIDTH_MAX, SIDEBAR_WIDTH_MIN,
};
use homestead_diagnostics::{BookContext, SceneFacts};
use homestead_spellcheck::UnknownWord;

use crate::shortcuts::{app_shortcut, find_commands, AppShortcut, Command, CommandAction, IN_THE_MANUSCRIPT, LISTED};
use crate::state::{binder_matches, pasted_markdown,
    Backlink, UnlinkedMention, CheckFinding, CompileCheck, Earlier, FoldedPanel, FrameMenu, LibrarySection, LibraryTab, QuickMatch, ReviewTab, BinderRow,
    StudioState, WorkspaceMode,
};

mod layout;
mod binder;
mod inspector;
mod editor;
mod commands;
mod history;
mod dialogs;
mod shared;
mod mindmap;
mod outliner;
mod library;
mod compile;

use layout::*;
use binder::*;
use inspector::*;
use editor::*;
use commands::*;
use history::*;
use dialogs::*;
use shared::*;
use mindmap::*;
use outliner::*;
use library::*;
use compile::*;

const STYLES: &str = include_str!("../../assets/style.css");
/// The Markdown editor, CodeMirror 6 bundled into one file
/// (`crates/ui/codemirror` builds it). Loaded once, as `window.wsEditor`.
const CODEMIRROR_JS: &str = include_str!("../../assets/codemirror.js");
/// Unknown words shown as buttons before the rest are counted as "more".
const SPELL_WORDS_SHOWN: usize = 60;

#[component]
pub fn App() -> Element {
    use_context_provider(|| Signal::new(StudioState::default()));
    use_context_provider(|| Signal::new(PanelChrome::default()));
    use_context_provider(|| Signal::new(PanelWidths::default()));
    use_context_provider(|| Signal::new(None::<ResizeDrag>));
    use_context_provider(|| Signal::new(initial_window_width()));
    // After the first render, so the page is there to run it.
    use_effect(|| {
        let _ = document::eval(&format!("if (!window.wsEditor) {{\n{CODEMIRROR_JS}\n}}"));
        // The page's scroll bar shows while it scrolls, or under the
        // pointer, and fades a moment after (`.desk.scrolling`).
        let _ = document::eval(
            r#"if (!window.wsScrollFade) {
                window.wsScrollFade = true;
                const timers = new WeakMap();
                document.addEventListener('scroll', (event) => {
                    const el = event.target;
                    if (!el || !el.classList || !el.classList.contains('desk')) return;
                    el.classList.add('scrolling');
                    clearTimeout(timers.get(el));
                    timers.set(el, setTimeout(() => el.classList.remove('scrolling'), 900));
                }, { capture: true, passive: true });
            }"#,
        );
    });
    rsx! {
        // The page's own title, which assistive tools read, is the window's.
        document::Title { "Homestead" }
        style { "{STYLES}" }
        Studio {}
    }
}

#[component]
fn Studio() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let chrome = use_context::<Signal<PanelChrome>>();
    let widths = use_context::<Signal<PanelWidths>>();
    let resize = use_context::<Signal<Option<ResizeDrag>>>();
    let window_width = use_context::<Signal<WindowWidth>>();
    // Coming back to the window is when files changed by a text editor or by
    // git are read again, before the writer types over them.
    dioxus::desktop::use_wry_event_handler(move |event, _| {
        match event {
            dioxus::desktop::tao::event::Event::WindowEvent {
                event: dioxus::desktop::WindowEvent::Focused(true),
                ..
            } => state.write().check_files_on_disk(),
            // Closing commits for the next sync, without the network.
            dioxus::desktop::tao::event::Event::WindowEvent {
                event: dioxus::desktop::WindowEvent::CloseRequested,
                ..
            } => state.write().commit_on_close(),
            dioxus::desktop::tao::event::Event::WindowEvent {
                event: dioxus::desktop::WindowEvent::Resized(size),
                ..
            } => track_window_width(window_width, *size),
            _ => {}
        }
    });
    use_future(move || async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            let (save, roll, label) = {
                let current = state.peek();
                (
                    current.autosave_ready(),
                    current.writing_day_needs_roll(),
                    current.session_label_due(),
                )
            };
            if !(save || roll || label) {
                continue;
            }
            let mut current = state.write();
            if save {
                current.autosave_tick();
            }
            if roll {
                current.writing_clock_tick();
            }
            if label {
                current.note_session_label();
            }
        }
    });
    let open = state.read().is_open();
    let show_shortcuts = state.read().show_shortcuts;
    let theme = state.read().theme();
    let font = state.read().prose_font();
    let page = page_variables(state.read().page_style());

    rsx! {
        div {
            class: "shell theme-{theme.as_str()} prose-{font.as_str()}",
            style: "{page}",
            // Focusable by a click, so keys reach the handler, but not a stop for Tab.
            tabindex: -1,
            onmousemove: move |event| {
                let Some(drag) = *resize.peek() else {
                    return;
                };
                let delta = (event.client_coordinates().x - drag.origin_x).round() as i32;
                let (min, max) = resize_limits(drag.kind);
                let width = drag_width(drag.origin_width, delta, drag.positive, min, max);
                let mut next = *widths.peek();
                let unchanged = match drag.kind {
                    ResizeKind::Sidebar => next.sidebar == width,
                    ResizeKind::Inspector => next.inspector == width,
                };
                if unchanged {
                    return;
                }
                match drag.kind {
                    ResizeKind::Sidebar => next.sidebar = width,
                    ResizeKind::Inspector => next.inspector = width,
                }
                let mut widths = widths;
                widths.set(next);
            },
            onmouseup: move |_| finish_resize(state, widths, resize),
            onmouseleave: move |_| finish_resize(state, widths, resize),
            onkeydown: move |event| {
                let key = match event.key() {
                    Key::Character(value) => value,
                    Key::Escape => "escape".into(),
                    _ => return,
                };
                let ctrl = event.modifiers().ctrl() || event.modifiers().meta();
                let Some(action) = app_shortcut(
                    &key,
                    ctrl,
                    event.modifiers().shift(),
                    event.modifiers().alt(),
                ) else {
                    return;
                };
                let fold = fold_for(window_width.peek().0, *widths.peek());
                if apply_shortcut(state, chrome, widths, fold, action) {
                    event.prevent_default();
                }
            },
            if open { Workspace {} } else { Welcome {} }
            if show_shortcuts { ShortcutsDialog {} }
            if open && state.read().quick_open { QuickOpenDialog {} }
            if state.read().command_list { CommandDialog {} }
            if open && state.read().compile_open { CompileDialog {} }
        }
    }
}

#[component]
fn Welcome() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let chrome = use_context::<Signal<PanelChrome>>();
    let widths = use_context::<Signal<PanelWidths>>();
    let title = state.read().new_title.clone();
    // The sample book the installer brought, copied to Documents at start.
    let sample = use_hook(crate::sample::documents_sample);
    rsx! {
        div { class: "welcome",
            div { class: "welcome-card",
                p { class: "eyebrow", "Your book and its notes, on your own computer" }
                h1 { "Homestead" }
                p { class: "lede",
                    "Organize a manuscript the way Scrivener does, then write scenes without needing an account or the cloud."
                }
                label { "Project title" }
                input {
                    value: "{title}",
                    oninput: move |event| state.write().new_title = event.value(),
                }
                div { class: "welcome-actions",
                    button { class: "primary", onclick: move |_| create_project(state, chrome, widths), "New project" }
                    button { onclick: move |_| open_project(state, chrome, widths), "Open project" }
                    if let Some(sample) = sample {
                        button {
                            title: "The Tide Keeper, a short book with a guide to the program, kept in the Homestead folder in Documents",
                            onclick: move |_| open_sample(state, chrome, widths, sample.clone()),
                            "Open the sample"
                        }
                    }
                }
                p { class: "hint", "A project is a folder of plain files that any browser can open. Everything works offline." }
            }
        }
    }
}

#[component]
fn Workspace() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let mode = state.read().mode;
    let focus = state.read().focus_mode;
    let overlay = state.read().overlay;
    let menu_open = state.read().open_menu.is_some();
    let chrome = use_context::<Signal<PanelChrome>>();
    let arrangement = *chrome.read();
    let fold = current_fold();
    let inspector_mode = state.read().context_shown();
    // The binder is on screen in every mode, and Context on the right where
    // there is something to say about what is chosen. In a narrow window
    // Context folds away first, then the binder.
    let show_library = !focus && arrangement.sidebar_visible && !fold.binder;
    let show_inspector =
        !focus && arrangement.inspector_visible && inspector_mode && !fold.inspector;
    let overlay_library = !focus && fold.binder && overlay == Some(FoldedPanel::Binder);
    let overlay_inspector =
        !focus && fold.inspector && inspector_mode && overlay == Some(FoldedPanel::Inspector);
    let library_on = if fold.binder { overlay_library } else { arrangement.sidebar_visible };
    let inspector_on = inspector_mode && if fold.inspector { overlay_inspector } else { arrangement.inspector_visible };
    // Each side panel slides in and out: its slot's width moves, and what is
    // in it stays a moment after it closes, so it slides shut whole. The two
    // widths are animated values (`--left-slot`, `--right-slot`), and the
    // page's offset is worked out from them on every frame, so it stays in
    // the middle of the window while they move.
    let widths = use_context::<Signal<PanelWidths>>();
    let resizing = use_context::<Signal<Option<ResizeDrag>>>().read().is_some();
    let (left_width, right_width) = (widths.read().sidebar, widths.read().inspector);
    let library_slot = if show_library { left_width + SASH_WIDTH } else { 0 };
    let context_slot = if show_inspector { right_width + SASH_WIDTH } else { 0 };
    let keep_library = use_lingering(show_library);
    let keep_context = use_lingering(show_inspector);
    let mut bench = String::from("workbench");
    if focus {
        bench.push_str(" focus");
    }
    if resizing {
        bench.push_str(" resizing");
    }
    rsx! {
        if menu_open {
            div { class: "menu-backdrop", onclick: move |_| state.write().open_menu = None }
        }
        div { class: "{bench}", style: "--left-slot: {library_slot}px; --right-slot: {context_slot}px;",
            // A panel over the page comes where it shows, so Tab reaches it
            // in the order it is seen.
            if overlay_library {
                div { class: "overlay-backdrop", onclick: move |_| state.write().overlay = None }
                div { class: "overlay overlay-left",
                    Library {}
                }
            }
            div { class: "panel-slot left",
                if keep_library {
                    Library {}
                    Sash { kind: ResizeKind::Sidebar, positive: true }
                }
            }
            div { class: "editor-group",
                if !focus {
                    header { class: "work-bar",
                        IconButton {
                            name: "Library (Ctrl+Alt+B)",
                            open: library_on,
                            onclick: move |_| toggle_binder(state, chrome, fold),
                            path { d: "M1.5 2.5h13v11h-13zM6 2.5v11", fill: "none", stroke: "currentColor", stroke_width: "1.2" }
                        }
                        div { class: "work-spacer" }
                        IconButton {
                            name: "Focus (Ctrl+Shift+F)",
                            open: false,
                            onclick: move |_| {
                                let next = !state.read().focus_mode;
                                state.write().focus_mode = next;
                            },
                            path { d: "M2 6V2h4M10 2h4v4M14 10v4h-4M6 14H2v-4", fill: "none", stroke: "currentColor", stroke_width: "1.2" }
                        }
                        if inspector_mode {
                            IconButton {
                                name: "Context (Ctrl+Alt+I)",
                                open: inspector_on,
                                onclick: move |_| toggle_inspector_panel(state, chrome, fold),
                                path { d: "M1.5 2.5h13v11h-13zM10 2.5v11", fill: "none", stroke: "currentColor", stroke_width: "1.2" }
                            }
                        }
                    }
                }
                main { class: "center",
                    {match mode {
                        WorkspaceMode::Writing => rsx! { EditorPane {} },
                        WorkspaceMode::MindMap => rsx! { MindMapPane {} },
                        WorkspaceMode::Outliner => rsx! { OutlinerPane {} },
                        WorkspaceMode::History => rsx! { HistoryPane {} },
                    }}
                }
            }
            // Context is on the right of the page, as the inspector was.
            div { class: "panel-slot right",
                if keep_context {
                    Sash { kind: ResizeKind::Inspector, positive: false }
                    ContextPane {}
                }
            }
            if overlay_inspector {
                div { class: "overlay-backdrop", onclick: move |_| state.write().overlay = None }
                div { class: "overlay overlay-right", ContextPane {} }
            }
        }
        if focus {
            // Focus mode keeps only the page and how many words are on it.
            div { class: "focus-count", aria_live: "polite", "{state.read().word_count()} words" }
        } else {
            StatusNotice {}
        }
        ItemMenuView {}
    }
}

/// Every shortcut, and what the program is, from Help or Ctrl+/. Escape or
/// Close puts it away.
#[component]
fn ShortcutsDialog() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    rsx! {
        div { class: "dialog-backdrop", onclick: move |_| state.write().show_shortcuts = false }
        div { class: "dialog", role: "dialog", aria_modal: "true", aria_labelledby: "shortcuts-title",
            div { class: "dialog-head",
                h2 { id: "shortcuts-title", "Keyboard shortcuts" }
                button {
                    onmounted: move |event| async move {
                        let _ = event.set_focus(true).await;
                    },
                    onclick: move |_| state.write().show_shortcuts = false,
                    "Close"
                }
            }
            table { class: "shortcut-table",
                tbody {
                    for item in LISTED {
                        tr {
                            td { "{item.what}" }
                            td { kbd { "{item.chord()}" } }
                        }
                    }
                    tr {
                        td { "Close a menu or a panel, cancel a waiting delete, leave focus mode, clear a search, or let go of a keyword" }
                        td { kbd { "Escape" } }
                    }
                }
            }
            h3 { "In the manuscript" }
            table { class: "shortcut-table",
                tbody {
                    for (what, chord) in IN_THE_MANUSCRIPT {
                        tr {
                            td { "{what}" }
                            td { kbd { "{chord}" } }
                        }
                    }
                }
            }
            About {}
        }
    }
}

/// The program's version, its license, and what it carries from others.
/// Text only: a link would open inside the window, not in a browser.
#[component]
fn About() -> Element {
    rsx! {
        section { class: "about", aria_labelledby: "about-title",
            h3 { id: "about-title", "About Homestead" }
            p { "Version {VERSION}. All rights reserved." }
            p { "Source and releases: github.com/jjdias/homestead" }
            p {
                "Spelling uses the spellbook library (MPL-2.0) and the Hunspell English (US) dictionary, "
                "which keeps its own license. The Markdown editor is CodeMirror 6 (MIT). The licenses of every library the program is built from "
                "are in THIRD-PARTY-NOTICES.html, in {LICENSES_FOLDER}."
            }
        }
    }
}

/// Where the packages install the licenses: the Linux package puts the
/// program in /usr/bin and its files in /usr/lib/Homestead.
const LICENSES_FOLDER: &str = if cfg!(target_os = "linux") {
    "/usr/lib/Homestead/licenses"
} else {
    "the licenses folder beside the program"
};

/// The version of this build, from the workspace's `Cargo.toml`.
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[component]
fn ProjectMenu() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let book_title = state.read().compile_book_title();
    // Each item closes the menu before it acts, so a file dialog does not
    // open with the menu still showing behind it.
    rsx! {
        div { class: "menu", role: "menu", aria_label: "Project",
            button {
                class: "menu-item",
                role: "menuitem",
                onclick: move |_| {
                    state.write().open_menu = None;
                    state.write().save_all();
                },
                span { "Save" }
                span { class: "menu-hint", "Ctrl+S" }
            }
            button {
                class: "menu-item",
                role: "menuitem",
                onclick: move |_| {
                    state.write().open_menu = None;
                    state.write().backup();
                },
                "Backup"
            }
            button {
                class: "menu-item",
                role: "menuitem",
                title: "Snapshots, backups, syncs, and files kept or repaired, to get work back",
                onclick: move |_| {
                    let mut current = state.write();
                    current.open_menu = None;
                    current.choose_mode(WorkspaceMode::History);
                },
                span { "History" }
                span { class: "menu-hint", "Ctrl+4" }
            }
            div { class: "menu-rule" }
            button {
                class: "menu-item",
                role: "menuitem",
                title: "Bring Markdown files in as new scenes",
                onclick: move |_| {
                    state.write().open_menu = None;
                    let files = pick_markdown_files();
                    if !files.is_empty() {
                        state.write().import_markdown_files(files);
                    }
                },
                "Import Markdown files…"
            }
            div { class: "menu-rule" }
            button {
                class: "menu-item",
                role: "menuitem",
                title: "Compile {book_title} with a profile",
                onclick: move |_| {
                    let mut current = state.write();
                    current.open_menu = None;
                    current.compile_open = true;
                },
                "Compile…"
            }
            div { class: "menu-label", "Export the whole project" }
            button {
                class: "menu-item",
                role: "menuitem",
                title: "A folder of Markdown files, one for each scene and note, for another writing program",
                onclick: move |_| {
                    state.write().open_menu = None;
                    if let Some(parent) = pick_folder("Choose where to put the Markdown folder") {
                        state.write().export_markdown_folder(parent);
                    }
                },
                "Markdown folder…"
            }
            div { class: "menu-rule" }
            button {
                class: "menu-item",
                role: "menuitem",
                title: "Writes the top of every file whose context and keyword list are out of date, so an AI reading the project sees every connection",
                onclick: move |_| {
                    state.write().open_menu = None;
                    state.write().update_connections();
                },
                "Update connections"
            }
        }
    }
}

#[component]
fn SettingsPanel() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let one_list = state.read().library_one_list();
    let theme = state.read().theme();
    let font = state.read().prose_font();
    let spelling_value = state.read().spelling_language().unwrap_or_default();
    let spelling_choices = state.read().spelling_choices();
    rsx! {
        div { class: "menu popover", role: "dialog", aria_label: "Settings",
            label { r#for: "setting-font", "Manuscript font" }
            select {
                id: "setting-font",
                title: "The typeface the manuscript is set in, saved for this computer",
                value: "{font.as_str()}",
                onchange: move |event| {
                    if let Some(next) = ProseFont::from_id(&event.value()) {
                        state.write().set_prose_font(next);
                    }
                },
                for item in ProseFont::ALL {
                    option { value: "{item.as_str()}", selected: item == font, "{item.label()}" }
                }
            }
            MarkdownSettings {}
            PageSettings {}
            KeepPlaceSettings {}
            ReviewSettings {}
            label { class: "check-label",
                input {
                    r#type: "checkbox",
                    checked: one_list,
                    onchange: move |event| state.write().set_library_one_list(event.checked()),
                }
                "Show the book and the notes in one list"
            }
            label { r#for: "setting-theme", "Theme" }
            select {
                id: "setting-theme",
                title: "Color theme, saved in this project",
                value: "{theme.as_str()}",
                onchange: move |event| {
                    if let Some(next) = Theme::from_id(&event.value()) {
                        state.write().set_theme(next);
                    }
                },
                for item in [Theme::Dark, Theme::Light, Theme::Paper] {
                    option { value: "{item.as_str()}", selected: item == theme, "{item.label()}" }
                }
            }
            label { r#for: "setting-spelling", "Spelling" }
            select {
                id: "setting-spelling",
                title: "Spellcheck dictionary, saved in this project. More dictionaries can go in the project's dictionaries folder.",
                value: "{spelling_value}",
                onchange: move |event| {
                    let value = event.value();
                    state.write().set_spelling((!value.is_empty()).then_some(value));
                },
                option { value: "", selected: spelling_value.is_empty(), "Off" }
                for item in spelling_choices {
                    option { value: "{item.id}", selected: item.id == spelling_value, "{item.label}" }
                }
            }
        }
    }
}

/// Quiet counts, in order of use, then the save state. The bar never wraps:
/// a count that does not fit drops out whole, and the save state stays.
/// The width of a side panel's sash, in pixels, beside the panel in its slot.
const SASH_WIDTH: u32 = 4;
/// How long a closing panel keeps what is in it, to slide shut whole: the
/// slot's transition in `style.css`, and a little more.
const PANEL_SLIDE_MS: u64 = 300;

/// Whether to keep a panel's contents: while it is shown, and for the slide
/// after it is hidden.
fn use_lingering(shown: bool) -> bool {
    let mut kept = use_signal(|| shown);
    use_effect(use_reactive((&shown,), move |(shown,)| {
        if shown {
            kept.set(true);
        } else {
            spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(PANEL_SLIDE_MS)).await;
                kept.set(false);
            });
        }
    }));
    shown || kept()
}

/// Saves the program does by itself, which need no word: anything else the
/// status says shows for a moment at the foot of the window.
fn is_routine(status: &str) -> bool {
    matches!(status, "" | "Saved" | "Autosaved locally." | "All changes saved locally.")
}

/// What the program last said, at the foot of the window, in place of a
/// status bar: it shows when there is something new to say, with Undo when
/// it can be taken back, and fades a few seconds after.
#[component]
fn StatusNotice() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let status = state.read().status.clone();
    let undo_offered = state.read().undo_offered();
    let keep_name = state.read().keep_name_offered();
    let mut shown = use_signal(|| false);
    let mut said = use_signal(|| 0u64);
    use_effect(use_reactive((&status,), move |(status,)| {
        if is_routine(&status) {
            return;
        }
        let now = *said.peek() + 1;
        said.set(now);
        shown.set(true);
        spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(4500)).await;
            if *said.peek() == now {
                shown.set(false);
            }
        });
    }));
    let visible = (shown() || undo_offered || keep_name.is_some()) && !is_routine(&status);
    rsx! {
        div {
            class: if visible { "status-notice shown" } else { "status-notice" },
            role: "status",
            aria_live: "polite",
            span { class: "status-notice-text", "{status}" }
            if undo_offered {
                button {
                    class: "status-undo",
                    title: "Undo what this says",
                    onmousedown: move |event| event.prevent_default(),
                    onclick: move |_| state.write().take_undo_offer(),
                    "Undo"
                }
            }
            if let Some(old) = keep_name {
                button {
                    class: "status-undo",
                    title: "Texts that still use the old title keep finding this note",
                    onmousedown: move |event| event.prevent_default(),
                    onclick: move |_| state.write().keep_old_name(),
                    "Keep “{old}” as another name"
                }
            }
        }
    }
}

#[component]
fn GoalsPanel() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let goal = state.read().goal();
    let daily_goal = state.read().daily_goal();
    let book_title = state.read().compile_book_title();
    let deadline = state.read().compile_book_deadline().unwrap_or_default();
    let pace = state.read().compile_book_pace();
    rsx! {
        div { class: "menu popover", role: "dialog", aria_label: "Word targets",
            label { r#for: "goal-daily", "Words a day" }
            input {
                id: "goal-daily",
                r#type: "number",
                min: "0",
                value: "{daily_goal}",
                oninput: move |event| apply_goal(state, event.value(), true),
                onblur: move |_| state.write().save_all(),
            }
            label { r#for: "goal-book", "Words for {book_title}" }
            input {
                id: "goal-book",
                r#type: "number",
                min: "0",
                value: "{goal}",
                oninput: move |event| apply_goal(state, event.value(), false),
                onblur: move |_| state.write().save_all(),
            }
            label { r#for: "goal-deadline", "Finish by" }
            div { class: "deadline-row",
                input {
                    id: "goal-deadline",
                    r#type: "date",
                    value: "{deadline}",
                    onchange: move |event| {
                        let day = event.value();
                        state.write().set_compile_book_deadline((!day.is_empty()).then_some(day));
                        state.write().save_all();
                    },
                }
                if !deadline.is_empty() {
                    button {
                        title: "Take the deadline off",
                        onclick: move |_| {
                            state.write().set_compile_book_deadline(None);
                            state.write().save_all();
                        },
                        "Clear"
                    }
                }
            }
            if let Some(pace) = pace {
                p { class: "hint deadline-pace", "{pace_text(pace)}" }
            }
        }
    }
}

fn apply_goal(mut state: Signal<StudioState>, value: String, daily: bool) {
    let Ok(goal) = value.parse::<u32>() else {
        return;
    };
    let unchanged = if daily {
        state.read().daily_goal() == goal
    } else {
        state.read().goal() == goal
    };
    if unchanged {
        return;
    }
    if daily {
        state.write().set_daily_goal(goal);
    } else {
        state.write().set_compile_book_goal(goal);
    }
}


/// The width given to one character of the page's line length: about what
/// the default serif's average is at the page's 17px.
const CHARACTER_PX: u32 = 9;

/// The page style as CSS variables on the shell, which the page's rules
/// read. Line length is in characters of the page's 17px type, at
/// `CHARACTER_PX` each, not in `ch`, which is the width of a "0" in the
/// chosen font: so the page keeps its width when the font changes. Spacing
/// is in lines, indent in em.
fn page_variables(style: PageStyle) -> String {
    format!(
        "--line-length: {}px; --line-height: {}; --para-space: {}; --indent: {}em;",
        style.line_length * CHARACTER_PX,
        style.line_height as f64 / 100.0,
        style.paragraph_spacing as f64 / 10.0,
        style.first_line_indent as f64 / 10.0,
    )
}

/// One slider of the page settings.
#[derive(Clone, Copy, PartialEq)]
enum PageKnob {
    LineLength,
    LineHeight,
    ParagraphSpacing,
    FirstLineIndent,
}

impl PageKnob {
    const ALL: [PageKnob; 4] = [
        PageKnob::LineLength,
        PageKnob::LineHeight,
        PageKnob::ParagraphSpacing,
        PageKnob::FirstLineIndent,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::LineLength => "Line length",
            Self::LineHeight => "Line height",
            Self::ParagraphSpacing => "Space between paragraphs",
            Self::FirstLineIndent => "First-line indent",
        }
    }

    fn range(self) -> (u32, u32) {
        match self {
            Self::LineLength => LINE_LENGTH_RANGE,
            Self::LineHeight => LINE_HEIGHT_RANGE,
            Self::ParagraphSpacing => PARAGRAPH_SPACING_RANGE,
            Self::FirstLineIndent => FIRST_LINE_INDENT_RANGE,
        }
    }

    fn get(self, style: PageStyle) -> u32 {
        match self {
            Self::LineLength => style.line_length,
            Self::LineHeight => style.line_height,
            Self::ParagraphSpacing => style.paragraph_spacing,
            Self::FirstLineIndent => style.first_line_indent,
        }
    }

    fn set(self, mut style: PageStyle, value: u32) -> PageStyle {
        match self {
            Self::LineLength => style.line_length = value,
            Self::LineHeight => style.line_height = value,
            Self::ParagraphSpacing => style.paragraph_spacing = value,
            Self::FirstLineIndent => style.first_line_indent = value,
        }
        style
    }

    /// The value as it reads: "70 characters", "1.65", "0.7 lines", "1.5 em".
    fn shown(self, value: u32) -> String {
        match self {
            Self::LineLength => format!("{value} characters"),
            Self::LineHeight => format!("{:.2}", value as f64 / 100.0),
            Self::ParagraphSpacing if value == 0 => "None".to_string(),
            Self::ParagraphSpacing => format!("{:.1} lines", value as f64 / 10.0),
            Self::FirstLineIndent if value == 0 => "None".to_string(),
            Self::FirstLineIndent => format!("{:.1} em", value as f64 / 10.0),
        }
    }
}

/// Line length, line height, paragraph spacing, and indent, set while
/// looking at the page. They do not change compile.
#[component]
fn PageSettings() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let style = state.read().page_style();
    rsx! {
        for knob in PageKnob::ALL {
            {
                let (low, high) = knob.range();
                let value = knob.get(style);
                let id = format!("setting-page-{}", knob as u8);
                rsx! {
                    label { class: "range-label", r#for: "{id}",
                        span { "{knob.label()}" }
                        span { class: "range-value", "{knob.shown(value)}" }
                    }
                    input {
                        id: "{id}",
                        r#type: "range",
                        min: "{low}",
                        max: "{high}",
                        value: "{value}",
                        oninput: move |event| {
                            if let Ok(next) = event.value().parse::<u32>() {
                                let current = state.read().page_style();
                                state.write().set_page_style(knob.set(current, next));
                            }
                        },
                    }
                }
            }
        }
        if style != PageStyle::default() {
            button {
                class: "range-reset",
                onclick: move |_| state.write().set_page_style(PageStyle::default()),
                "Reset the page"
            }
        }
    }
}

/// Fixed scrolling, the line marker, and fading, under the page settings.
/// How the Markdown page shows and takes text, saved in the project.
#[component]
fn MarkdownSettings() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let options = state.read().markdown_options();
    let mut set = move |change: fn(&mut MarkdownOptions, bool), on: bool| {
        let mut next = state.read().markdown_options();
        change(&mut next, on);
        state.write().set_markdown_options(next);
    };
    rsx! {
        label { class: "check-label", title: "Ctrl+E. Off, the marks show only where the caret is.",
            input {
                r#type: "checkbox",
                checked: options.source_mode,
                onchange: move |event| set(|options, on| options.source_mode = on, event.checked()),
            }
            "Show every Markdown mark"
        }
        label { class: "check-label", title: "Curly quotes, an em dash for --, and an ellipsis for ..., as you type",
            input {
                r#type: "checkbox",
                checked: options.smart_typography,
                onchange: move |event| set(|options, on| options.smart_typography = on, event.checked()),
            }
            "Smart quotes and dashes"
        }
        label { class: "check-label", title: "A typed bracket, quotation mark, *, _, or ` gets its closing pair",
            input {
                r#type: "checkbox",
                checked: options.pair_marks,
                onchange: move |event| set(|options, on| options.pair_marks = on, event.checked()),
            }
            "Close brackets and marks"
        }
    }
}

#[component]
fn KeepPlaceSettings() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let keep = state.read().keep_place();
    let mut set = move |next: KeepPlace| state.write().set_keep_place(next);
    rsx! {
        label { r#for: "setting-scroll", "Keep the line I type" }
        select {
            id: "setting-scroll",
            onchange: move |event| {
                if let Some(scroll) = FixedScroll::from_id(&event.value()) {
                    let current = state.read().keep_place();
                    set(KeepPlace { scroll, ..current });
                }
            },
            for item in FixedScroll::ALL {
                option { value: "{item.as_str()}", selected: item == keep.scroll, "{item.label()}" }
            }
        }
        label { r#for: "setting-fade", "Fade the rest of the page" }
        select {
            id: "setting-fade",
            onchange: move |event| {
                if let Some(fade) = Fade::from_id(&event.value()) {
                    let current = state.read().keep_place();
                    set(KeepPlace { fade, ..current });
                }
            },
            for item in Fade::ALL {
                option { value: "{item.as_str()}", selected: item == keep.fade, "{item.label()}" }
            }
        }
        label { class: "check-label",
            input {
                r#type: "checkbox",
                checked: keep.line_marker,
                onchange: move |event| {
                    let current = state.read().keep_place();
                    set(KeepPlace { line_marker: event.checked(), ..current });
                },
            }
            "Mark the line I am on"
        }
        label { class: "check-label",
            input {
                r#type: "checkbox",
                checked: keep.hide_while_typing,
                onchange: move |event| {
                    let current = state.read().keep_place();
                    set(KeepPlace { hide_while_typing: event.checked(), ..current });
                },
            }
            "Hide everything but the page while I type"
        }
    }
}

/// The filler words the Review marks show, one to a line, shared with the
/// project.
#[component]
fn ReviewSettings() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let list = state.read().filler_words().join("
");
    rsx! {
        label { r#for: "setting-filler", "Filler words, for review marks" }
        textarea {
            id: "setting-filler",
            class: "filler-words",
            title: "One word or phrase to a line, saved in the project. Take one away to stop marking it.",
            rows: "6",
            spellcheck: "false",
            value: "{list}",
            onchange: move |event| state.write().set_filler_words(&event.value()),
        }
    }
}

/// A pace in words, as the targets panel and the status bar say it.
pub(super) fn pace_text(pace: Pace) -> String {
    match pace {
        Pace::Reached => "Target reached".to_string(),
        Pace::Due { days: 1, per_day } => format!("{per_day} words today to finish"),
        Pace::Due { days, per_day } => format!("{per_day} words a day for {days} days"),
        Pace::Passed { days_late, left } => {
            let days = if days_late == 1 { "1 day".to_string() } else { format!("{days_late} days") };
            format!("{left} words left, {days} past the deadline")
        }
    }
}

/// Time to a deadline the short way, as the library shows it: "1y 4mo",
/// "5mo", "12d", "today".
pub(super) fn time_left(days: u32) -> String {
    match days {
        0 | 1 => "today".to_string(),
        days if days >= 365 => {
            let (years, months) = (days / 365, (days % 365) / 30);
            if months == 0 { format!("{years}y") } else { format!("{years}y {months}mo") }
        }
        days if days >= 30 => format!("{}mo", days / 30),
        days => format!("{}d", days - 1),
    }
}

#[cfg(test)]
mod pace_tests {
    use super::*;

    #[test]
    fn a_pace_and_the_time_left_read_plainly() {
        assert_eq!(pace_text(Pace::Due { days: 3, per_day: 200 }), "200 words a day for 3 days");
        assert_eq!(pace_text(Pace::Due { days: 1, per_day: 600 }), "600 words today to finish");
        assert_eq!(pace_text(Pace::Passed { days_late: 1, left: 600 }), "600 words left, 1 day past the deadline");
        assert_eq!(time_left(1), "today");
        assert_eq!(time_left(13), "12d");
        assert_eq!(time_left(150), "5mo");
        assert_eq!(time_left(500), "1y 4mo");
    }
}
