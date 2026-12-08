use super::*;

/// The library row height, as `.library-row` sets it in `style.css`.
const LIBRARY_ROW_HEIGHT: f64 = 30.0;

/// The left column: the project and its goal, the manuscript's books,
/// parts, chapters, and folders, the views of the manuscript, then the
/// other modes under "Extras". The middle of the window has no switch of
/// its own: the page opens from a scene, the rest from here.
#[component]
pub(super) fn Library() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let title = state.read().project_title();
    let mode = state.read().mode;
    let menu = state.read().open_menu;
    let book_words = state.read().compile_book_word_count();
    let goal = state.read().goal();
    let connected = state.read().sync_connected();
    let syncing = state.read().syncing;
    let selected = state.read().selected;
    let rows = state.read().binder_rows();
    let note_rows = state.read().note_rows();
    // Above the folders while the notes are not narrowed.
    let (pinned_rows, recent_rows) = if !state.read().notes_narrowed() {
        (state.read().pinned_note_rows(), state.read().recent_note_rows())
    } else {
        (Vec::new(), Vec::new())
    };
    let notes_order = state.read().notes_order();
    let search = state.read().library_search().to_string();
    let notes_narrowed = state.read().notes_narrowed();
    let tab = state.read().library_tab;
    // One list shows both; otherwise the tab says which.
    let one_list = state.read().library_one_list();
    let sections = tab.sections(one_list);
    let shows = |section: LibrarySection| sections.contains(&section);
    let show_book = shows(LibrarySection::Manuscript);
    let show_notes = shows(LibrarySection::Notes);
    let narrowed = state.read().shown_scenes().is_some();
    // Each trash, as a row of its own, and what is in it when it is open.
    // They are one trash root, told apart by where each item came from.
    let trash = state.read().binder.trash_root().map(|node| node.id);
    let trash_side = state.read().trash_side;
    let trash_collapsed = trash.is_some_and(|id| state.read().is_collapsed(id));
    let trash_of = |side: TrashSide| {
        let inside = state.read().trash_rows(side);
        let row = trash.map(|id| BinderRow {
            id,
            depth: 0,
            kind: NodeKind::TrashRoot,
            title: "Trash".into(),
            has_children: !inside.is_empty(),
            collapsed: trash_collapsed,
            status: String::new(),
            keywords: Vec::new(),
            left_out: false,
            scenes: 0,
            finished: 0,
            words: 0,
            characters: 0,
            open_tasks: 0,
            compiles: None,
            color: String::new(),
        });
        (row, inside, trash.is_some() && selected == trash && trash_side == side)
    };
    let book_trash = trash_of(TrashSide::Book);
    let notes_trash = trash_of(TrashSide::Notes);
    let widths = use_context::<Signal<PanelWidths>>();
    let width = widths.read().sidebar;
    let fraction = if goal > 0 { (book_words as f64 / goal as f64).min(1.0) } else { 0.0 };
    let daily_goal = state.read().daily_goal();
    let today_words = state.read().current_book_words_today();
    let today_line = if daily_goal > 0 { format!("Today {today_words} of {daily_goal}") } else { format!("Today {today_words}") };
    let session_words = state.read().current_book_words_this_session();
    let session_time = homestead_project::format_elapsed(state.read().session_shown_secs);
    let pace_line = state.read().compile_book_pace().map(pace_text).unwrap_or_else(|| "Words added to this book today and in this sitting".into());
    let deadline = state.read().compile_book_deadline();
    let days_left = match state.read().compile_book_pace() {
        Some(Pace::Due { days, .. }) => Some(time_left(days)),
        Some(Pace::Passed { .. }) => Some("past".to_string()),
        _ => None,
    };
    let add_open = menu == Some(FrameMenu::Add);
    let add = move |kind: NodeKind| {
        move |_| {
            state.write().open_menu = None;
            state.write().add_node(kind);
        }
    };
    rsx! {
        aside { class: "library", aria_label: "Library", style: "width: {width}px; flex: 0 0 {width}px;",
            div { class: "library-head",
                h1 { class: "library-title", title: "{title}", "{title}" }
                div { class: "menu-anchor",
                    button {
                        class: "library-goal",
                        title: "Word targets",
                        aria_haspopup: "dialog",
                        aria_expanded: "{menu == Some(FrameMenu::Goals)}",
                        onclick: move |_| state.write().toggle_menu(FrameMenu::Goals),
                        Ring { fraction }
                        if goal > 0 { "{book_words} of {goal} words" } else { "{book_words} words" }
                    }
                    if menu == Some(FrameMenu::Goals) { GoalsPanel {} }
                }
                // Today's words and this sitting's, which the status bar
                // showed, with the pace a deadline asks for.
                div { class: "library-today", title: "{pace_line}",
                    "{today_line} · this sitting {session_words}, {session_time}"
                }
                if let Some(day) = deadline.clone() {
                    div { class: "library-deadline", title: "The day to reach the target by",
                        svg { class: "glyph", view_box: "0 0 16 16", "aria-hidden": "true",
                            path { d: "M2.5 3.5h11v10h-11zM2.5 6.5h11M5.5 2v3M10.5 2v3", fill: "none", stroke: "currentColor", stroke_width: "1.2" }
                        }
                        span { "{day}" }
                        if let Some(left) = days_left.clone() {
                            span { class: "library-deadline-left", "{left}" }
                        }
                    }
                }
                div { class: "library-tools", role: "menubar", aria_label: "Project, settings, and help",
                    div { class: "menu-anchor",
                        MenuTrigger { name: "Project", menu: FrameMenu::Project, open: menu == Some(FrameMenu::Project) }
                        if menu == Some(FrameMenu::Project) { ProjectMenu {} }
                    }
                    div { class: "menu-anchor",
                        MenuTrigger { name: "Settings", menu: FrameMenu::Settings, open: menu == Some(FrameMenu::Settings) }
                        if menu == Some(FrameMenu::Settings) { SettingsPanel {} }
                    }
                    div { class: "menu-anchor",
                        MenuTrigger { name: "Help", menu: FrameMenu::Help, open: menu == Some(FrameMenu::Help) }
                        if menu == Some(FrameMenu::Help) {
                            div { class: "menu", role: "menu", aria_label: "Help",
                                button {
                                    class: "menu-item",
                                    role: "menuitem",
                                    onclick: move |_| {
                                        let mut current = state.write();
                                        current.open_menu = None;
                                        current.show_shortcuts = true;
                                    },
                                    span { "Keyboard shortcuts and about" }
                                    span { class: "menu-hint", "Ctrl+/" }
                                }
                            }
                        }
                    }
                    if connected {
                        button {
                            class: "library-sync",
                            title: "Send this machine's changes and bring in the others', through git",
                            disabled: syncing,
                            onclick: move |_| run_sync(state),
                            if syncing { "Syncing…" } else { "Sync" }
                        }
                    }
                }
            }
            input {
                id: "binder-search",
                class: "search library-search",
                placeholder: "Search titles and text",
                title: "Ctrl+F. #plot for a keyword, -#plot to leave it out.",
                aria_label: "Search the binder",
                value: "{search}",
                oninput: move |event| *state.write().library_search_mut() = event.value(),
            }
            if !one_list {
                div { class: "review-tabs library-tabs", role: "tablist", aria_label: "Library",
                    for (candidate, label) in [(LibraryTab::Book, "Book"), (LibraryTab::Notes, "Notes")] {
                        button {
                            class: if tab == candidate { "review-tab active" } else { "review-tab" },
                            role: "tab",
                            aria_selected: "{tab == candidate}",
                            onclick: move |_| state.write().library_tab = candidate,
                            "{label}"
                        }
                    }
                }
            }
            nav { class: "library-list", aria_label: if show_book { "Manuscript" } else { "Notes" },
                if show_book {
                    if narrowed && rows.is_empty() {
                        p { class: "hint library-empty", "Nothing matches." }
                    }
                    for row in rows {
                        LibraryRow { key: "{row.id}", active: selected == Some(row.id), row: row.clone() }
                    }
                    div { class: "menu-anchor library-add",
                        button {
                            class: if add_open { "library-add-btn open" } else { "library-add-btn" },
                            aria_haspopup: "menu",
                            aria_expanded: "{add_open}",
                            onclick: move |_| state.write().toggle_menu(FrameMenu::Add),
                            "+ Add"
                        }
                        if add_open {
                            div { class: "menu", role: "menu", aria_label: "Add",
                                button { class: "menu-item", role: "menuitem", onclick: add(NodeKind::Scene), span { "Scene" } span { class: "menu-hint", "Ctrl+N" } }
                                button { class: "menu-item", role: "menuitem", onclick: add(NodeKind::Chapter), span { "Chapter" } span { class: "menu-hint", "Ctrl+Shift+N" } }
                                button { class: "menu-item", role: "menuitem", onclick: add(NodeKind::Part), "Part" }
                                button { class: "menu-item", role: "menuitem", title: "Another novel under the manuscript", onclick: add(NodeKind::Book), "Book" }
                                button { class: "menu-item", role: "menuitem", onclick: add(NodeKind::Folder), "Folder" }
                            }
                        }
                    }
                }
                if shows(LibrarySection::Filters) {
                    FilterSection {}
                }
                if shows(LibrarySection::BookTrash) {
                    TrashSection { side: TrashSide::Book, row: book_trash.0, inside: book_trash.1, active: book_trash.2 }
                }
                if show_notes {
                    if !pinned_rows.is_empty() {
                        div { class: "library-heading", "Pinned" }
                        for row in pinned_rows {
                            LibraryRow { key: "p-{row.id}", active: selected == Some(row.id), row: row.clone() }
                        }
                    }
                    if !recent_rows.is_empty() {
                        div { class: "library-heading", "Recent" }
                        for row in recent_rows {
                            LibraryRow { key: "r-{row.id}", active: selected == Some(row.id), row: row.clone() }
                        }
                    }
                    div { class: "library-heading library-notes-head",
                        span { "Notes" }
                        button {
                            class: "library-add-btn",
                            title: "A new note, in the chosen folder of notes",
                            onclick: move |_| { state.write().add_in_notes(NodeKind::Note); },
                            "+ Note"
                        }
                        button {
                            class: "library-add-btn",
                            title: "A new folder of notes, in the chosen one",
                            onclick: move |_| { state.write().add_in_notes(NodeKind::Folder); },
                            "+ Folder"
                        }
                    }
                    select {
                        class: "notes-order",
                        aria_label: "Order the notes in each folder",
                        title: "Order the notes in each folder; folders stay as arranged",
                        onchange: move |event| {
                            if let Some(order) = homestead_project::NotesOrder::from_id(&event.value()) {
                                state.write().set_notes_order(order);
                            }
                        },
                        for order in homestead_project::NotesOrder::ALL {
                            option { value: "{order.as_str()}", selected: order == notes_order, "{order.label()}" }
                        }
                    }
                    if !show_book && notes_narrowed && note_rows.is_empty() {
                        p { class: "hint library-empty", "Nothing matches." }
                    }
                    for row in note_rows {
                        LibraryRow { key: "{row.id}", active: selected == Some(row.id), row: row.clone() }
                    }
                }
                if shows(LibrarySection::Views) {
                    div { class: "library-heading", "Views" }
                    for candidate in WorkspaceMode::LIBRARY_VIEWS {
                        ModeRow { key: "{candidate.label()}", candidate, active: mode == candidate }
                    }
                }
                if shows(LibrarySection::Keywords) {
                    KeywordSection {}
                }
                if shows(LibrarySection::Trash) {
                    TrashSection { side: TrashSide::Notes, row: notes_trash.0, inside: notes_trash.1, active: notes_trash.2 }
                }
            }
        }
    }
}

/// One of the two trashes, at the end of its tab: apart from the rows
/// above, so it is not taken for one of them, and what is in it when open.
#[component]
fn TrashSection(side: TrashSide, row: Option<BinderRow>, inside: Vec<BinderRow>, active: bool) -> Element {
    let selected = use_context::<Signal<StudioState>>().read().selected;
    rsx! {
        div { class: "library-gap", role: "presentation" }
        if let Some(row) = row {
            LibraryRow { active, trash: side, row: row.clone() }
            if !row.collapsed {
                for item in inside {
                    LibraryRow { key: "{item.id}", active: selected == Some(item.id), row: item.clone() }
                }
            }
        }
    }
}

/// A library row that switches what the middle of the window shows. It
/// keeps the column the other rows fold from, so that every row in the
/// library starts at the same place, and the Keywords and the Trash below
/// it do not look nested under it.
#[component]
fn ModeRow(candidate: WorkspaceMode, active: bool) -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    rsx! {
        div { class: "library-item",
            span { class: "fold-spacer" }
            button {
                class: if active { "library-row active" } else { "library-row" },
                title: "{candidate.label()} ({mode_shortcut(candidate)})",
                aria_current: if active { "page" } else { "false" },
                onclick: move |_| {
                    state.write().choose_mode(candidate);
                },
                ModeGlyph { mode: candidate }
                span { class: "library-name", "{candidate.label()}" }
            }
        }
    }
}

/// A manuscript container in the library. Chosen, it fills the scene
/// list; it takes chapters, scenes, and folders dropped on it.
/// A row of the binder: a book, part, chapter, folder, or scene, or the
/// trash and what is in it. A scene opens on the page (Ctrl+click and
/// Shift+click pick several); anything else is chosen, and shows in
/// Context. Rows are dragged anywhere they can go.
#[component]
fn LibraryRow(row: BinderRow, active: bool, trash: Option<TrashSide>) -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let id = row.id;
    let kind = row.kind;
    let name = if row.title.trim().is_empty() && kind == NodeKind::Scene { "Untitled scene".to_string() } else { row.title.clone() };
    let dragging = state.read().dragging == Some(id);
    let target = state.read().drop_target == Some(id);
    let place = state.read().drop_place;
    let ok = state
        .read()
        .dragging
        .is_some_and(|dragged| state.read().binder.drop_allowed_at(dragged, id, place));
    let in_trash = state.read().binder.is_in_trash(id);
    let mut class = String::from("library-row");
    if kind == NodeKind::Scene {
        class.push_str(" scene-row");
    }
    if active {
        class.push_str(" active");
    }
    if row.left_out {
        class.push_str(" left-out");
    }
    if state.read().picked.contains(&id) {
        class.push_str(" picked");
    }
    if dragging {
        class.push_str(" dragging");
    }
    if target {
        class.push_str(match (ok, place) {
            (false, _) => " drop-invalid",
            (true, DropPlace::Before) => " drop-before",
            (true, DropPlace::After) => " drop-after",
            (true, DropPlace::Inside) => " drop-target",
        });
    }
    let indent = row.depth * 14;
    let collapsed = row.collapsed;
    let fold_label = if collapsed { format!("Show what is in {name}") } else { format!("Fold {name}") };
    let editing = state.read().renaming == Some(id);
    let can_change = !kind.is_root() && !in_trash;
    let start_rename = move || {
        if can_change {
            state.write().start_rename(id);
            select_field(format!("rename-{id}"));
        }
    };
    if editing {
        return rsx! {
            div { class: "library-item", style: "padding-left: {indent}px",
                span { class: "fold-spacer" }
                RenameField { id, name: name.clone() }
            }
        };
    }
    let fraction = if row.scenes == 0 { 0.0 } else { row.finished as f64 / row.scenes as f64 };
    rsx! {
        div { class: "library-item", style: "padding-left: {indent}px",
        if row.has_children {
            button {
                class: if collapsed { "fold-btn folded" } else { "fold-btn" },
                title: "{fold_label}",
                aria_label: "{fold_label}",
                aria_expanded: "{!collapsed}",
                onclick: move |_| state.write().toggle_collapsed(id),
                svg { class: "fold-glyph", view_box: "0 0 16 16", "aria-hidden": "true",
                    path { d: "M5 6l3 3 3-3", fill: "none", stroke: "currentColor", stroke_width: "1.6", stroke_linecap: "round", stroke_linejoin: "round" }
                }
            }
        } else {
            span { class: "fold-spacer" }
        }
        button {
            class: "{class}",
            aria_current: if active { "true" } else { "false" },
            draggable: !kind.is_root(),
            title: if can_change { "Double-click or press F2 to rename" } else { "" },
            onclick: move |event: MouseEvent| match trash {
                Some(side) => state.write().choose_trash(side),
                None => choose_row(state, id, kind, &event),
            },
            oncontextmenu: move |event: MouseEvent| {
                event.prevent_default();
                let point = event.client_coordinates();
                state.write().open_item_menu(id, point.x, point.y);
            },
            ondoubleclick: move |_| {
                if kind != NodeKind::Scene {
                    let mut start = start_rename;
                    start();
                }
            },
            onkeydown: move |event: KeyboardEvent| {
                if event.key() == Key::F2 {
                    event.prevent_default();
                    let mut start = start_rename;
                    start();
                } else if let Some(step) = arrow_step(&event) {
                    event.prevent_default();
                    step_focus(".library button.library-row", step);
                }
            },
            ondragstart: move |event| {
                event.stop_propagation();
                state.write().begin_drag(id);
            },
            ondragover: move |event| {
                event.prevent_default();
                event.stop_propagation();
                let y = event.element_coordinates().y;
                let place = DropPlace::at(y, LIBRARY_ROW_HEIGHT, state.peek().drag_fits_inside(id));
                let current = state.peek();
                let changed = current.drop_target != Some(id) || current.drop_place != place;
                drop(current);
                if changed {
                    state.write().set_binder_drop(id, place);
                }
            },
            ondrop: move |event| {
                event.prevent_default();
                event.stop_propagation();
                state.write().drop_in_binder(id);
            },
            ondragend: move |_| state.write().end_drag(),
            KindGlyph { kind }
            span { class: "library-name", "{name}" }
            if let Some(compiles) = row.compiles {
                span {
                    class: if compiles { "compile-dot on" } else { "compile-dot" },
                    title: if compiles { "Compiles with book" } else { "Won't compile with book" },
                    aria_label: if compiles { "Compiles with book" } else { "Won't compile with book" },
                    role: "img",
                }
            }
            // Under Notes, one dot in the note's own color, none without one.
            if row.compiles.is_some() {
                if !row.color.is_empty() {
                    span { class: "card-keywords",
                        span { class: "keyword-dot small", style: "background: {row.color}", title: "Its color" }
                    }
                }
            // A scene shows its ring alone; its keywords are in Context.
            } else if kind != NodeKind::Scene && !row.keywords.is_empty() {
                span { class: "card-keywords",
                    for (word, hex) in row.keywords.iter() {
                        span {
                            class: "keyword-dot small",
                            style: if hex.is_empty() { String::new() } else { format!("background: {hex}") },
                            title: "{word}",
                        }
                    }
                }
            }
            // A note's open tasks, as a box and a count.
            if row.open_tasks > 0 {
                span {
                    class: "row-tasks",
                    title: if row.open_tasks == 1 { "1 open task".to_string() } else { format!("{} open tasks", row.open_tasks) },
                    "\u{2610} {row.open_tasks}"
                }
            }
            // After the keyword dots, at the row's end, as a chapter's ring.
            if kind == NodeKind::Scene {
                span { class: "row-progress tone-{status_tone(&row.status)}", title: "{scene_progress(&row)}", Ring { fraction: status_fraction(&row.status) } }
            }
            if row.scenes > 0 {
                span { class: "row-progress", title: "{row.finished} of {row.scenes} scenes final", Ring { fraction } }
            }
        }
        if can_change {
            DeleteButton { id, name: name.clone() }
        }
        }
    }
}

/// What a click on a binder row does: a scene opens on the page, or is
/// picked with Ctrl or Shift; anything else is chosen and shows in Context.
fn choose_row(mut state: Signal<StudioState>, id: Id, kind: NodeKind, event: &MouseEvent) {
    let keys = event.modifiers();
    if kind == NodeKind::Scene && (keys.ctrl() || keys.meta()) {
        state.write().toggle_pick(id);
        return;
    }
    if kind == NodeKind::Scene && keys.shift() {
        state.write().pick_range(id);
        return;
    }
    let mut current = state.write();
    current.clear_picked();
    // A scene, a note, or a folder of notes opens in the page.
    let page = kind == NodeKind::Scene || current.binder.is_in_notes(id);
    if page || current.binder.is_in_trash(id) && kind != NodeKind::TrashRoot {
        current.select_node(id);
        if page {
            current.mode = WorkspaceMode::Writing;
        }
    } else {
        current.choose_library(id);
        current.select_node(id);
    }
}

/// The × at the right of a row or card: it moves the item to the trash,
/// where it can be restored until the trash is emptied.
#[component]
fn DeleteButton(id: Id, name: String) -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let label = format!("Move “{name}” to the trash");
    rsx! {
        button {
            class: "item-delete",
            title: "{label}",
            aria_label: "{label}",
            onclick: move |event| {
                event.stop_propagation();
                state.write().trash_item(id);
            },
            svg { class: "glyph", view_box: "0 0 16 16", "aria-hidden": "true",
                path { d: "M4.5 4.5l7 7M11.5 4.5l-7 7", fill: "none", stroke: "currentColor", stroke_width: "1.5", stroke_linecap: "round" }
            }
        }
    }
}

/// The name of a book, part, chapter, or folder, edited in its row. Enter
/// or leaving the field keeps it; Escape leaves the name as it was.
#[component]
pub(super) fn RenameField(id: Id, name: String) -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let mut draft = use_signal(|| name.clone());
    let mut finish = move |keep: bool| {
        if state.peek().renaming != Some(id) {
            return;
        }
        state.write().renaming = None;
        if keep {
            state.write().rename_item(id, &draft());
        }
    };
    rsx! {
        input {
            id: "rename-{id}",
            class: "rename-field",
            aria_label: "Name of “{name}”",
            value: "{draft}",
            oninput: move |event| draft.set(event.value()),
            onkeydown: move |event| match event.key() {
                Key::Enter => {
                    event.prevent_default();
                    finish(true);
                }
                Key::Escape => {
                    event.stop_propagation();
                    finish(false);
                }
                _ => {}
            },
            onblur: move |_| finish(true),
        }
    }
}

/// Focus a field once it is on screen and select its text, so typing
/// replaces the old name.
pub(super) fn select_field(id: String) {
    spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        let script = format!(
            "const field = document.getElementById({}); if (field) {{ field.focus(); field.select(); }} dioxus.send(true);",
            serde_json::to_string(&id).unwrap_or_else(|_| "\"\"".into())
        );
        let mut eval = document::eval(&script);
        let _ = eval.recv::<bool>().await;
    });
}

/// How far a scene is, by its status, for its ring: to do none, a draft a
/// third, in revision two thirds, done all of it.
pub(super) fn status_fraction(status: &str) -> f64 {
    match status_tone(status) {
        "final" => 1.0,
        "revise" => 2.0 / 3.0,
        "draft" => 1.0 / 3.0,
        _ => 0.0,
    }
}

/// A scene's ring's tooltip: its status, size, and reading time.
fn scene_progress(row: &BinderRow) -> String {
    let status = if row.status.trim().is_empty() { "No status".to_string() } else { row.status.trim().to_string() };
    let words = if row.words == 1 { "1 word".to_string() } else { format!("{} words", row.words) };
    format!("{status} · {words} · {} characters · {} to read", row.characters, reading_time(row.words))
}

pub(super) fn status_tone(status: &str) -> &'static str {
    let lower = status.trim().to_lowercase();
    if lower.contains("final") || lower.contains("done") {
        return "final";
    }
    if lower.contains("revis") || lower.contains("edit") {
        return "revise";
    }
    if lower.contains("draft") {
        return "draft";
    }
    if lower.contains("to do") || lower.contains("todo") {
        return "blue";
    }
    if lower.contains("hold") {
        return "grey";
    }
    let sum = lower.bytes().fold(0u32, |sum, byte| sum.wrapping_mul(31).wrapping_add(byte as u32));
    ["blue", "violet", "grey"][(sum % 3) as usize]
}

/// Progress as a small ring, filled from the top clockwise.
#[component]
pub(super) fn Ring(fraction: f64) -> Element {
    let circumference = 2.0 * std::f64::consts::PI * 6.0;
    let filled = circumference * fraction.clamp(0.0, 1.0);
    let rest = circumference - filled;
    rsx! {
        svg { class: "ring", view_box: "0 0 16 16", "aria-hidden": "true",
            circle { class: "ring-track", cx: "8", cy: "8", r: "6", fill: "none", stroke_width: "2" }
            circle {
                cx: "8", cy: "8", r: "6", fill: "none", stroke: "currentColor", stroke_width: "2",
                stroke_dasharray: "{filled} {rest}",
                transform: "rotate(-90 8 8)",
                stroke_linecap: "round",
            }
        }
    }
}

/// A word that opens one of the binder's top menus, with a caret.
#[component]
fn MenuTrigger(name: String, menu: FrameMenu, open: bool) -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    rsx! {
        button {
            class: if open { "menu-trigger open" } else { "menu-trigger" },
            role: "menuitem",
            aria_haspopup: "true",
            aria_expanded: "{open}",
            onclick: move |_| state.write().toggle_menu(menu),
            "{name}"
            svg { class: "menu-caret", view_box: "0 0 10 10", "aria-hidden": "true",
                path { d: "M2.5 4l2.5 2.5L7.5 4", fill: "none", stroke: "currentColor", stroke_width: "1.2", stroke_linecap: "round", stroke_linejoin: "round" }
            }
        }
    }
}

/// An icon-only button with its name, for the quiet bars.
#[component]
pub(super) fn IconButton(name: String, open: bool, onclick: EventHandler<MouseEvent>, children: Element) -> Element {
    rsx! {
        button {
            class: if open { "icon-btn open" } else { "icon-btn" },
            title: "{name}",
            aria_label: "{name}",
            onclick: move |event| onclick.call(event),
            svg { class: "glyph", view_box: "0 0 16 16", "aria-hidden": "true", {children} }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The library's slot clips what is wider than the library, for its
    /// slide; the Settings panel is wider than a narrow library. The menus
    /// at its head are fixed, with no offsets, so they open where they are
    /// and are not cut off at the library's edge.
    #[test]
    fn the_menus_at_the_head_of_the_library_are_not_clipped_by_its_slot() {
        let styles = include_str!("../../assets/style.css");
        let start = styles.find(".library-head .menu {").expect("a rule for the head's menus");
        let rule = &styles[start..start + styles[start..].find('}').unwrap()];
        for declaration in ["position: fixed", "top: auto", "left: auto", "max-height:", "overflow-y: auto", "overflow-x: hidden"] {
            assert!(rule.contains(declaration), "{declaration} in {rule}");
        }
        assert!(styles.contains(".panel-slot {") && styles.contains("overflow: hidden"), "the slot still clips its slide");
    }

    /// A scene's ring fills with its status, as a chapter's with its scenes.
    #[test]
    fn a_scenes_ring_fills_with_its_status() {
        assert_eq!(status_fraction("To do"), 0.0);
        assert_eq!(status_fraction("Draft"), 1.0 / 3.0);
        assert_eq!(status_fraction("Revise"), 2.0 / 3.0);
        assert_eq!(status_fraction("Done"), 1.0);
        assert_eq!(status_fraction("On hold"), 0.0);
    }

    #[test]
    fn known_statuses_have_their_own_colors_and_others_keep_one() {
        assert_eq!(status_tone("Draft"), "draft");
        assert_eq!(status_tone("First draft"), "draft");
        assert_eq!(status_tone("Revise"), "revise");
        assert_eq!(status_tone("Final Draft"), "final");
        assert_eq!(status_tone("Done"), "final");
        assert_eq!(status_tone("To do"), "blue");
        assert_eq!(status_tone("On hold"), "grey");
        assert_eq!(status_name("draft"), "Draft");
        assert_eq!(status_name("Waiting on notes"), "Waiting on notes");
        assert_eq!(status_name("almost"), "Almost");
        let other = status_tone("Waiting on notes");
        assert_eq!(status_tone("waiting on notes"), other);
        assert!(["blue", "violet", "grey"].contains(&other));
    }
}

/// Saved filters as library rows, with the form for a new one.
#[component]
fn FilterSection() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let filters = state.read().binder.filters.clone();
    let chosen = state.read().shown_filter().map(|filter| filter.id);
    let open = state.read().open_menu == Some(FrameMenu::Filter);
    let editing = state.read().editing_filter.and_then(|id| filters.iter().find(|filter| filter.id == id).cloned());
    let form_key = editing.as_ref().map(|filter| filter.id.to_string()).unwrap_or_else(|| "new".into());
    rsx! {
        div { class: "library-heading", "Filters" }
        for filter in filters {
            div { class: "library-item", key: "{filter.id}",
                span { class: "fold-spacer" }
                button {
                    class: if chosen == Some(filter.id) { "library-row active" } else { "library-row" },
                    aria_current: if chosen == Some(filter.id) { "true" } else { "false" },
                    title: "{filter_summary(&state.read(), &filter)}",
                    onclick: move |_| state.write().choose_filter(filter.id),
                    svg { class: "glyph", view_box: "0 0 16 16", "aria-hidden": "true",
                        path { d: "M2.5 3.5h11l-4.2 5v4l-2.6 1.2V8.5z", fill: "none", stroke: "currentColor", stroke_width: "1.2", stroke_linejoin: "round" }
                    }
                    span { class: "library-name", "{filter.name}" }
                }
                button {
                    class: "item-delete item-edit",
                    title: "Change the filter “{filter.name}”",
                    aria_label: "Change the filter {filter.name}",
                    onclick: move |event| {
                        event.stop_propagation();
                        state.write().edit_filter(filter.id);
                    },
                    svg { class: "glyph", view_box: "0 0 16 16", "aria-hidden": "true",
                        path { d: "M3 13l1-3.5 6.5-6.5 2.5 2.5-6.5 6.5z", fill: "none", stroke: "currentColor", stroke_width: "1.2", stroke_linejoin: "round" }
                    }
                }
                button {
                    class: "item-delete",
                    title: "Remove the filter “{filter.name}”. The scenes stay as they are.",
                    aria_label: "Remove the filter {filter.name}",
                    onclick: move |event| {
                        event.stop_propagation();
                        state.write().remove_filter(filter.id);
                    },
                    svg { class: "glyph", view_box: "0 0 16 16", "aria-hidden": "true",
                        path { d: "M4.5 4.5l7 7M11.5 4.5l-7 7", fill: "none", stroke: "currentColor", stroke_width: "1.5", stroke_linecap: "round" }
                    }
                }
            }
        }
        div { class: "menu-anchor library-add",
            button {
                class: if open { "library-add-btn open" } else { "library-add-btn" },
                aria_haspopup: "dialog",
                aria_expanded: "{open}",
                onclick: move |_| state.write().toggle_new_filter(),
                "+ Filter"
            }
            if open {
                FilterForm { key: "{form_key}", editing: editing.clone() }
            }
        }
    }
}

/// Every keyword as a tree with how many items carry it. A click narrows
/// the notes to it and what is nested under it, and leaves the book's list
/// as it is; a second click, or Escape, lets it go.
#[component]
fn KeywordSection() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let rows = state.read().keyword_list();
    if rows.is_empty() {
        return rsx! {};
    }
    let chosen = state.read().notes_keyword.clone();
    let sort = state.read().keyword_sort;
    let (sort_label, next_sort) = match sort {
        KeywordSort::Name => ("By name", KeywordSort::Count),
        KeywordSort::Count => ("By use", KeywordSort::Name),
    };
    rsx! {
        div { class: "library-heading keyword-heading",
            span { "Keywords" }
            button {
                class: "keyword-sort",
                title: "Order the keywords by name or by how many items carry them",
                onclick: move |_| state.write().keyword_sort = next_sort,
                "{sort_label}"
            }
        }
        for row in rows {
            {
                let name = row.name.clone();
                let active = chosen.as_deref().is_some_and(|kept| same_keyword(kept, &name));
                let folded = state.read().folded_keywords.iter().any(|kept| same_keyword(kept, &name));
                let hex = binder_color_hex(state.read().binder.keyword_color(&name)).to_string();
                let indent = row.depth * 14;
                let fold_label = if folded { format!("Show what is under {name}") } else { format!("Fold {name}") };
                let (fold_name, pick_name, key_name, edit_name) = (name.clone(), name.clone(), name.clone(), name.clone());
                let renaming = state.read().renaming_keyword.as_deref().is_some_and(|kept| same_keyword(kept, &name));
                rsx! {
                    div { class: "library-item", key: "{name}", style: "padding-left: {indent}px",
                        if row.has_children {
                            button {
                                class: if folded { "fold-btn folded" } else { "fold-btn" },
                                title: "{fold_label}",
                                aria_label: "{fold_label}",
                                aria_expanded: "{!folded}",
                                onclick: move |_| state.write().toggle_keyword_fold(&fold_name),
                                svg { class: "fold-glyph", view_box: "0 0 16 16", "aria-hidden": "true",
                                    path { d: "M5 6l3 3 3-3", fill: "none", stroke: "currentColor", stroke_width: "1.6", stroke_linecap: "round", stroke_linejoin: "round" }
                                }
                            }
                        } else {
                            span { class: "fold-spacer" }
                        }
                        if renaming {
                            KeywordRenameField { name: name.clone() }
                        } else {
                        button {
                            class: if active { "library-row active" } else { "library-row" },
                            aria_current: if active { "true" } else { "false" },
                            title: if active { "Show every scene again (Escape). F2 renames it." } else { "Show only what carries “{name}” or a keyword under it. F2 renames it." },
                            onclick: move |_| state.write().choose_keyword(&pick_name),
                            onkeydown: move |event: KeyboardEvent| {
                                if event.key() == Key::F2 {
                                    event.prevent_default();
                                    state.write().renaming_keyword = Some(key_name.clone());
                                    select_field("rename-keyword".into());
                                }
                            },
                            span {
                                class: "keyword-dot small",
                                style: if hex.is_empty() { "background: transparent; box-shadow: inset 0 0 0 1px var(--muted)".to_string() } else { format!("background: {hex}") },
                            }
                            span { class: "library-name", "{row.leaf}" }
                            span { class: "library-count", "{row.count}" }
                        }
                        button {
                            class: "item-delete item-edit",
                            title: "Rename “{name}” everywhere, with what is under it",
                            aria_label: "Rename the keyword {name}",
                            onclick: move |event| {
                                event.stop_propagation();
                                state.write().renaming_keyword = Some(edit_name.clone());
                                select_field("rename-keyword".into());
                            },
                            svg { class: "glyph", view_box: "0 0 16 16", "aria-hidden": "true",
                                path { d: "M3 13l1-3.5 6.5-6.5 2.5 2.5-6.5 6.5z", fill: "none", stroke: "currentColor", stroke_width: "1.2", stroke_linejoin: "round" }
                            }
                        }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn KeywordRenameField(name: String) -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let mut draft = use_signal(|| name.clone());
    let old = name.clone();
    rsx! {
        input {
            id: "rename-keyword",
            class: "rename-field",
            aria_label: "New name for the keyword “{name}”",
            value: "{draft}",
            oninput: move |event| draft.set(event.value()),
            onkeydown: move |event| match event.key() {
                Key::Enter => {
                    event.prevent_default();
                    state.write().rename_keyword(&old, &draft());
                }
                Key::Escape => {
                    event.stop_propagation();
                    let mut current = state.write();
                    current.renaming_keyword = None;
                    current.cancel_confirmation();
                }
                _ => {}
            },
        }
    }
}

/// What a filter looks for, in a line: "Keyword Flashback · status Revise".
fn filter_summary(state: &StudioState, filter: &SavedFilter) -> String {
    let parts = state.filter_parts(filter);
    if parts.is_empty() {
        "Every scene".to_string()
    } else {
        format!("Scenes with {}", parts.join(", "))
    }
}

/// A new filter: a name, and what scenes must have. Every field may be left
/// empty; an empty one matches anything.
#[component]
fn FilterForm(editing: Option<SavedFilter>) -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let known: Vec<String> = state.read().binder.keyword_choices();
    let start = editing.clone().unwrap_or_else(|| SavedFilter {
        id: Id::new(),
        name: String::new(),
        keywords: Vec::new(),
        any: false,
        without: Vec::new(),
        entries: Vec::new(),
        status: String::new(),
        text: String::new(),
    });
    let id = start.id;
    let mut name = use_signal(|| start.name.clone());
    let keywords = use_signal(|| start.keywords.clone());
    let mut any = use_signal(|| start.any);
    let without = use_signal(|| start.without.clone());
    let entries = use_signal(|| start.entries.clone());
    let mut status = use_signal(|| start.status.clone());
    let mut text = use_signal(|| start.text.clone());
    let title = if editing.is_some() { "Change filter" } else { "New filter" };
    rsx! {
        div { class: "menu popover", role: "dialog", aria_label: "{title}",
            label { r#for: "filter-name", "Name" }
            input { id: "filter-name", placeholder: "Flashbacks to revise", value: "{name}", oninput: move |event| name.set(event.value()) }
            KeywordPicks { id: "filter-keywords", label: "Keywords", empty: "Any", known: known.clone(), picked: keywords }
            if keywords().len() > 1 {
                label { class: "check-label",
                    input { r#type: "checkbox", checked: any(), onchange: move |event| any.set(event.checked()) }
                    "Any of them, not all"
                }
            }
            KeywordPicks { id: "filter-without", label: "Leave out", empty: "Nothing", known, picked: without }
            EntryPicks { picked: entries }
            label { r#for: "filter-status", "Status" }
            StatusSelect { id: "filter-status", current: status(), any: true, onchange: move |value: String| status.set(value) }
            label { r#for: "filter-text", "Words in the text" }
            input { id: "filter-text", placeholder: "Any", value: "{text}", oninput: move |event| text.set(event.value()) }
            button {
                class: "primary filter-save",
                onclick: move |_| {
                    let filter = SavedFilter {
                        id,
                        name: name().trim().to_string(),
                        keywords: keywords(),
                        any: any() && keywords().len() > 1,
                        without: without(),
                        entries: entries(),
                        status: status().trim().to_string(),
                        text: text().trim().to_string(),
                    };
                    state.write().add_filter(filter);
                },
                "Save filter"
            }
        }
    }
}

/// Characters, places, and notes a filter's scenes must be linked to,
/// directly or through their chapter, as chips and a menu that adds one.
/// The notes a filter's scenes must be reached by, as chips that come off
/// with ×, and a menu that adds one.
#[component]
fn EntryPicks(picked: Signal<Vec<Id>>) -> Element {
    let state = use_context::<Signal<StudioState>>();
    let mut picked = picked;
    let notes: Vec<(Id, String, String)> = {
        let current = state.read();
        current
            .binder
            .nodes
            .iter()
            .filter(|node| current.note_of(node.id).is_some())
            .map(|node| {
                let folder = node.parent_id.and_then(|parent| current.binder.get(parent)).map(|parent| parent.title.clone()).unwrap_or_default();
                (node.id, node.title.clone(), folder)
            })
            .collect()
    };
    let chosen: Vec<_> = picked().iter().filter_map(|id| notes.iter().find(|note| note.0 == *id).cloned()).collect();
    let offered: Vec<_> = notes.iter().filter(|note| !picked().contains(&note.0)).cloned().collect();
    if notes.is_empty() {
        return rsx! {};
    }
    rsx! {
        label { r#for: "filter-entries", "With" }
        if !chosen.is_empty() {
            div { class: "keyword-chips",
                for (id, title, folder) in chosen {
                    span { class: "keyword-chip story-chip", key: "{id}",
                        span { "{title}" }
                        span { class: "story-kind", "{folder}" }
                        button {
                            class: "keyword-remove",
                            title: "Take “{title}” out of the filter",
                            aria_label: "Remove {title}",
                            onclick: move |_| picked.write().retain(|kept| *kept != id),
                            "×"
                        }
                    }
                }
            }
        }
        select {
            id: "filter-entries",
            onchange: move |event| {
                if let Some(id) = parse_scene_id(&event.value()) {
                    picked.write().push(id);
                }
            },
            option { value: "", selected: true, if picked().is_empty() { "Any note" } else { "Add one…" } }
            for (id, title, folder) in offered {
                option { value: "{id}", "{title} · {folder}" }
            }
        }
    }
}

/// Keywords chosen for a filter, as chips that come off with ×, and a menu
/// that adds one. A keyword takes in what is nested under it.
#[component]
fn KeywordPicks(id: String, label: String, empty: String, known: Vec<String>, picked: Signal<Vec<String>>) -> Element {
    let mut picked = picked;
    let chosen = picked();
    let offered: Vec<String> = known.into_iter().filter(|word| !chosen.iter().any(|kept| same_keyword(kept, word))).collect();
    rsx! {
        label { r#for: "{id}", "{label}" }
        if !chosen.is_empty() {
            div { class: "keyword-chips",
                for word in chosen.clone() {
                    span { class: "keyword-chip", key: "{word}",
                        span { "{word}" }
                        button {
                            class: "keyword-remove",
                            title: "Take “{word}” out of the filter",
                            aria_label: "Remove {word}",
                            onclick: {
                                let word = word.clone();
                                move |_| picked.write().retain(|kept| !same_keyword(kept, &word))
                            },
                            "×"
                        }
                    }
                }
            }
        }
        select {
            id: "{id}",
            onchange: move |event| {
                let word = event.value();
                if !word.is_empty() {
                    picked.write().push(word);
                }
            },
            option { value: "", selected: true, if chosen.is_empty() { "{empty}" } else { "Add a keyword…" } }
            for word in offered {
                option { value: "{word}", "{word}" }
            }
        }
    }
}

/// The menu a right-click opens on a library row or a scene card: what can
/// be done to that item without going to the dashboard. Its buttons keep the
/// focus off themselves, so Split still finds the caret in the page.
#[component]
pub(super) fn ItemMenuView() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let Some(menu) = state.read().item_menu else {
        return rsx! {};
    };
    let id = menu.id;
    let Some(node) = state.read().binder.get(id).cloned() else {
        return rsx! {};
    };
    let in_trash = state.read().binder.is_in_trash(id);
    let in_research = state.read().binder.is_in_notes(id);
    let many = state.read().picked_with(id).len();
    let scene = node.kind == NodeKind::Scene;
    let open_here = scene && state.read().selected == Some(id) && state.read().mode == WorkspaceMode::Writing;
    let note_open = node.kind == NodeKind::Note
        && state.read().mode == WorkspaceMode::Writing
        && state.read().session.as_ref().is_some_and(|session| Some(session.document_id()) == node.document_id);
    let has_next = scene && state.read().binder.scene_after(id).is_some();
    let pinned = state.read().is_pinned(id);
    let current = status_name(&node.status);
    let close = move |_| state.write().item_menu = None;
    // The menu opens at the pointer and moves back inside the window when it
    // would not fit there.
    let style = format!(
        "left: {x}px; top: {y}px; transform: translate(min(0px, calc(100vw - 100% - {x}px - 8px)), min(0px, calc(100vh - 100% - {y}px - 8px)));",
        x = menu.x,
        y = menu.y
    );
    rsx! {
        div { class: "menu-backdrop", onclick: close, oncontextmenu: move |event: MouseEvent| {
            event.prevent_default();
            state.write().item_menu = None;
        } }
        div { class: "menu item-menu", role: "menu", aria_label: "{node.title}", style: "{style}",
            onmousedown: move |event| event.prevent_default(),
            if many > 1 {
                div { class: "menu-label", "{many} scenes" }
                for status in STATUSES {
                    button {
                        role: "menuitem",
                        class: "menu-item",
                        onclick: move |_| state.write().set_picked_status(status.to_string()),
                        "Mark as {status}"
                    }
                }
                div { class: "menu-rule" }
                button { role: "menuitem", class: "menu-item", onclick: move |_| state.write().merge_picked(), "Merge {many} scenes" }
                div { class: "menu-rule" }
                button {
                    role: "menuitem",
                    class: "menu-item danger-item",
                    onclick: move |_| state.write().trash_picked(),
                    "Move {many} scenes to trash"
                }
            } else if in_trash {
                button { role: "menuitem", class: "menu-item", onclick: move |_| state.write().restore_item(id), "Restore from trash" }
            } else {
                if scene {
                    button {
                        role: "menuitem",
                        class: "menu-item",
                        onclick: move |_| {
                            let mut current = state.write();
                            current.item_menu = None;
                            current.select_node(id);
                            current.mode = WorkspaceMode::Writing;
                        },
                        "Open"
                    }
                } else {
                    button {
                        role: "menuitem",
                        class: "menu-item",
                        onclick: move |_| {
                            let mut current = state.write();
                            current.item_menu = None;
                            current.choose_library(id);
                        },
                        "Show its scenes"
                    }
                    button {
                        role: "menuitem",
                        class: "menu-item",
                        onclick: move |_| {
                            state.write().start_rename(id);
                            select_field(format!("rename-{id}"));
                        },
                        "Rename"
                    }
                }
                // A scene or a note beside the one that is open.
                if matches!(node.kind, NodeKind::Scene | NodeKind::Note) && node.document_id.is_some() && state.read().selected != Some(id) {
                    button {
                        role: "menuitem",
                        class: "menu-item",
                        onclick: move |_| {
                            let mut current = state.write();
                            current.item_menu = None;
                            current.open_beside(id);
                            current.mode = WorkspaceMode::Writing;
                        },
                        "Open beside"
                    }
                }
                if node.kind == NodeKind::Folder && in_research {
                    div { class: "menu-rule" }
                    div { class: "menu-label", "New note from template" }
                    for (name, title) in state.read().note_templates() {
                        button {
                            role: "menuitem",
                            class: "menu-item",
                            key: "{name}",
                            title: "templates/{name}",
                            onclick: {
                                // The key and title read the name too, so the
                                // click gets its own copy.
                                let name = name.clone();
                                move |_| {
                                    state.write().item_menu = None;
                                    state.write().new_note_from_template(id, &name);
                                }
                            },
                            "{title}"
                        }
                    }
                    button {
                        role: "menuitem",
                        class: "menu-item",
                        onclick: move |_| {
                            state.write().item_menu = None;
                            state.write().select_node(id);
                            state.write().add_node(NodeKind::Note);
                        },
                        "Empty note"
                    }
                }
                if node.kind == NodeKind::Note && in_research {
                    div { class: "menu-rule" }
                    button {
                        role: "menuitem",
                        class: "menu-item",
                        title: "Keep this note at the top of the Notes tab",
                        onclick: move |_| {
                            state.write().item_menu = None;
                            state.write().toggle_pin(id);
                        },
                        if pinned { "Unpin" } else { "Pin to the top" }
                    }
                    if note_open {
                        button {
                            role: "menuitem",
                            class: "menu-item",
                            title: "Copy a file into the project and link to it where the caret is in this note",
                            onclick: move |_| {
                                state.write().item_menu = None;
                                let Some(path) = pick_file("Add a file to this note") else { return };
                                if let Some(link) = state.write().attach_file_to_note(id, path) {
                                    let link = serde_json::to_string(&link).unwrap_or_else(|_| "\"\"".into());
                                    page_call(format!("wsEditor.insertText({link})"));
                                }
                            },
                            "Add a file\u{2026}"
                        }
                    }
                    button {
                        role: "menuitem",
                        class: "menu-item",
                        title: "Keep this note's title, keywords, and text in templates/, for new notes to start from",
                        onclick: move |_| {
                            state.write().item_menu = None;
                            state.write().save_note_as_template(id);
                        },
                        "Save as template"
                    }
                }
                if scene {
                    div { class: "menu-rule" }
                    div { class: "menu-label", "Status" }
                    for status in STATUSES {
                        button {
                            role: "menuitemradio",
                            aria_checked: "{current == status}",
                            class: if current == status { "menu-item checked" } else { "menu-item" },
                            onclick: move |_| state.write().set_item_status(id, status.to_string()),
                            "{status}"
                        }
                    }
                    div { class: "menu-rule" }
                    if open_here {
                        button {
                            role: "menuitem",
                            class: "menu-item",
                            onclick: move |_| {
                                state.write().item_menu = None;
                                split_at_caret(state);
                            },
                            "Split at the caret"
                        }
                    }
                    button {
                        role: "menuitem",
                        class: "menu-item",
                        disabled: !has_next,
                        onclick: move |_| state.write().merge_item_with_next(id),
                        "Merge with next scene"
                    }
                }
                if in_research && !node.kind.is_root() {
                    div { class: "menu-rule" }
                    div { class: "menu-label", "Color" }
                    div { class: "menu-swatches", role: "group", aria_label: "Color",
                        for swatch in BINDER_COLORS {
                            button {
                                role: "menuitemradio",
                                aria_checked: "{node.color == swatch.id}",
                                class: if node.color == swatch.id { "swatch-btn active" } else { "swatch-btn" },
                                title: "{swatch.name}",
                                style: if swatch.hex.is_empty() { String::new() } else { format!("background: {}; color: #1c1915", swatch.hex) },
                                onclick: move |_| {
                                    let mut current = state.write();
                                    current.item_menu = None;
                                    current.set_item_color(id, swatch.id);
                                },
                                "{swatch.name}"
                            }
                        }
                    }
                    div { class: "menu-rule" }
                    button {
                        role: "menuitemcheckbox",
                        aria_checked: "{node.footnotes}",
                        class: if node.footnotes { "menu-item checked" } else { "menu-item" },
                        title: if node.kind == NodeKind::Folder {
                            "A link in the text to a note in this folder becomes a numbered footnote with the note's text when the book is compiled. Sets every note in it."
                        } else {
                            "A link in the text to this note becomes a numbered footnote with its text when the book is compiled"
                        },
                        onclick: move |_| {
                            let next = !node.footnotes;
                            let mut current = state.write();
                            current.item_menu = None;
                            current.set_footnotes(id, next);
                        },
                        "Compile as footnotes"
                    }
                }
                if !in_research {
                    div { class: "menu-rule" }
                    button {
                        role: "menuitemcheckbox",
                        aria_checked: "{!node.left_out}",
                        class: if node.left_out { "menu-item" } else { "menu-item checked" },
                        onclick: move |_| {
                            let next = !state.read().binder.get(id).is_some_and(|node| node.left_out);
                            let mut current = state.write();
                            current.item_menu = None;
                            current.set_left_out(id, next);
                        },
                        "Include in compile"
                    }
                }
                div { class: "menu-rule" }
                button {
                    role: "menuitem",
                    class: "menu-item danger-item",
                    onclick: move |_| {
                        state.write().item_menu = None;
                        state.write().trash_item(id);
                    },
                    "Move to trash"
                }
            }
        }
    }
}

/// The Go to box (Ctrl+P): type part of a name, then Enter or a click opens
/// it. The arrow keys move through what was found; Escape closes the box.
#[component]
pub(super) fn QuickOpenDialog() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let mut query = use_signal(String::new);
    let mut chosen = use_signal(|| 0usize);
    let found: Vec<QuickMatch> = state.read().quick_matches(&query()).into_iter().take(30).collect();
    let at = chosen().min(found.len().saturating_sub(1));
    let ids: Vec<Id> = found.iter().map(|item| item.id).collect();
    rsx! {
        div { class: "dialog-backdrop", onclick: move |_| state.write().quick_open = false }
        div { class: "dialog quick-open", role: "dialog", aria_modal: "true", aria_label: "Go to",
            input {
                class: "quick-field",
                placeholder: "Go to a scene, chapter, or note",
                aria_label: "Go to a scene, chapter, or note",
                role: "combobox",
                aria_expanded: "true",
                aria_controls: "quick-results",
                value: "{query}",
                onmounted: move |event| async move {
                    let _ = event.set_focus(true).await;
                },
                oninput: move |event| {
                    query.set(event.value());
                    chosen.set(0);
                },
                onkeydown: move |event| match event.key() {
                    Key::ArrowDown => {
                        event.prevent_default();
                        if at + 1 < ids.len() {
                            chosen.set(at + 1);
                        }
                    }
                    Key::ArrowUp => {
                        event.prevent_default();
                        chosen.set(at.saturating_sub(1));
                    }
                    Key::Enter => {
                        event.prevent_default();
                        if let Some(id) = ids.get(at) {
                            state.write().go_to(*id);
                        }
                    }
                    _ => {}
                },
            }
            ul { id: "quick-results", class: "quick-results", role: "listbox",
                if found.is_empty() {
                    li { class: "quick-empty", "Nothing has that name." }
                }
                for (index, item) in found.into_iter().enumerate() {
                    li {
                        key: "{item.id}",
                        role: "option",
                        aria_selected: "{index == at}",
                        class: if index == at { "quick-item active" } else { "quick-item" },
                        onmouseenter: move |_| chosen.set(index),
                        onclick: move |_| state.write().go_to(item.id),
                        KindGlyph { kind: item.kind }
                        span { class: "quick-title", "{item.title}" }
                        if !item.place.is_empty() {
                            span { class: "quick-place", "{item.place}" }
                        }
                    }
                }
            }
        }
    }
}

/// How far the arrow keys move the focus in a list: one row for Up and Down,
/// to the ends for Home and End.
fn arrow_step(event: &KeyboardEvent) -> Option<i32> {
    match event.key() {
        Key::ArrowDown => Some(1),
        Key::ArrowUp => Some(-1),
        Key::Home => Some(i32::MIN),
        Key::End => Some(i32::MAX),
        _ => None,
    }
}

/// Move the focus `step` rows through the buttons `selector` finds, from the
/// one that has it, and bring that row into view. Enter or Space on a row
/// then opens it, as a click does.
fn step_focus(selector: &'static str, step: i32) {
    spawn(async move {
        let script = format!(
            r#"
            const rows = [...document.querySelectorAll({selector})];
            const at = rows.indexOf(document.activeElement);
            if (at >= 0 && rows.length) {{
                const step = {step};
                const next = step <= -1000000 ? 0 : step >= 1000000 ? rows.length - 1 : Math.min(rows.length - 1, Math.max(0, at + step));
                rows[next].focus();
                rows[next].scrollIntoView({{ block: 'nearest' }});
            }}
            dioxus.send(true);
            "#,
            selector = serde_json::to_string(selector).unwrap_or_else(|_| "\"\"".into()),
        );
        let mut eval = document::eval(&script);
        let _ = eval.recv::<bool>().await;
    });
}
