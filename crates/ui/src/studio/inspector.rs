use super::*;

/// Context: what is said about the chosen item, on the right. Never
/// the work itself, which is on the page, the map, or the outline.
#[component]
pub(super) fn ContextPane() -> Element {
    let widths = use_context::<Signal<PanelWidths>>();
    let width = widths.read().inspector;
    let state = use_context::<Signal<StudioState>>();
    let trash = state.read().binder.trash_root().map(|node| node.id);
    let trash_chosen = trash.is_some() && state.read().selected == trash;
    let from = match state.read().trash_side {
        TrashSide::Book => "the book",
        TrashSide::Notes => "the notes",
    };
    rsx! {
        aside {
            class: "secondary dashboard context",
            aria_label: "Context",
            style: "width: {width}px; flex: 0 0 {width}px;",
            if trash_chosen {
                div { class: "dash-heading", "Trash" }
                p { class: "hint", "What was moved here from {from}. Choose an item to restore it." }
                TrashActions {}
            } else {
                SideTabs {}
            }
        }
    }
}

/// The right panel's tabs: Context, what is said about the chosen item,
/// then the review tabs of the open page, each only while it has something.
/// A note has no Context tab: its details are on its page.
#[component]
fn SideTabs() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let tabs = state.read().review_tabs();
    let context = state.read().has_context_tab();
    let available: Vec<ReviewTab> = tabs.iter().map(|(tab, _)| *tab).collect();
    let shown = ReviewTab::side_shown(state.read().review_tab, &available, context);
    rsx! {
        if !tabs.is_empty() {
            div { class: "review-tabs side-tabs", role: "tablist",
                if context {
                    button {
                        class: if shown.is_none() { "review-tab active" } else { "review-tab" },
                        role: "tab",
                        aria_selected: "{shown.is_none()}",
                        onmousedown: keep_focus,
                        onclick: move |_| state.write().review_tab = None,
                        "Context"
                    }
                }
                for (tab, count) in tabs {
                    button {
                        class: if shown == Some(tab) { "review-tab active" } else { "review-tab" },
                        role: "tab",
                        aria_selected: "{shown == Some(tab)}",
                        onmousedown: keep_focus,
                        onclick: move |_| state.write().review_tab = Some(tab),
                        "{tab.label()}"
                        span { class: "review-count", "{count}" }
                    }
                }
            }
        }
        {match shown {
            Some(tab) => rsx! {
                div { class: "review-body", role: "tabpanel", ReviewBody { tab } }
            },
            None if context => rsx! { Inspector {} },
            None => rsx! { p { class: "hint", "Nothing to review in this note." } },
        }}
    }
}

#[component]
pub(super) fn Inspector() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let node: Option<BinderNode> = state.read().selected_node().cloned();
    rsx! {
        if let Some(node) = node {
            // The title is the heading on the page, so it is renamed there.
            div { class: "dash-heading", "{node.kind.icon_label()}" }
            if matches!(node.kind, NodeKind::Scene | NodeKind::Chapter | NodeKind::Part | NodeKind::Book) {
                label { r#for: "item-context", "Context" }
                textarea {
                    id: "item-context",
                    class: "synopsis context-box",
                    title: "What this is about, as you like: written at the top of its file, where an AI reads first. Its first paragraph is its summary. Never compiled or counted.",
                    value: "{node.context}",
                    oninput: move |event| state.write().update_selected_context(event.value()),
                    onblur: move |_| state.write().save_all(),
                }
                ConnectedChips { id: node.id }
            }
            label { r#for: "scene-status", "Status" }
            StatusSelect {
                id: "scene-status",
                current: node.status.clone(),
                any: false,
                onchange: move |status: String| {
                    state.write().update_selected_status(status);
                    state.write().save_all();
                },
            }
            if !node.kind.is_root() {
                Keywords { id: node.id }
            }
            if matches!(node.kind, NodeKind::Scene | NodeKind::Chapter | NodeKind::Part | NodeKind::Book)
                && state.read().binder.in_manuscript(node.id)
            {
                NotesHere { id: node.id, kind: node.kind }
            }
            if node.kind == NodeKind::Scene && state.read().binder.in_manuscript(node.id) {
                SceneContextView { id: node.id }
            }
            if matches!(node.kind, NodeKind::Chapter | NodeKind::Part | NodeKind::Book | NodeKind::Folder)
                && state.read().binder.in_manuscript(node.id)
            {
                LevelContextView { id: node.id }
            }
            if !node.kind.is_root() && !state.read().binder.is_in_notes(node.id) && !state.read().binder.is_in_trash(node.id) {
                label { class: "check-label compile-check",
                    input {
                        r#type: "checkbox",
                        checked: !node.left_out,
                        onchange: move |event| state.write().set_left_out(node.id, !event.checked()),
                    }
                    "Include in compile"
                }
            }
            if !node.kind.is_root() {
                label { "Color" }
                div { class: "swatch-row",
                    for swatch in BINDER_COLORS {
                        button {
                            class: if node.color == swatch.id { "swatch-btn active" } else { "swatch-btn" },
                            style: if swatch.hex.is_empty() { String::new() } else { format!("background: {}; color: #1c1915", swatch.hex) },
                            onclick: move |_| {
                                state.write().update_selected_color(swatch.id.to_string());
                                state.write().save_all();
                            },
                            "{swatch.name}"
                        }
                    }
                }
            }
            if state.read().has_scene_diagnostics(node.id) {
                details { class: "inspector-section", open: true,
                    summary { "Diagnostics" }
                    SceneDiagnostics { node_id: node.id }
                }
            }
            details { class: "inspector-section", open: true,
                summary { "Snapshots" }
                button { onclick: move |_| state.write().snapshot(), "Snapshot this document" }
                SnapshotList {}
            }
            if node.kind == NodeKind::Scene && !state.read().binder.is_in_trash(node.id) {
                div { class: "scene-actions",
                    // The buttons keep the focus off themselves, so the
                    // caret is still in the manuscript when Split reads it.
                    button {
                        title: "Make a new scene from the caret to the end of this one",
                        onmousedown: move |event| event.prevent_default(),
                        onclick: move |_| split_at_caret(state),
                        "Split at the caret"
                    }
                    button {
                        title: "Join the next scene onto the end of this one",
                        disabled: !state.read().can_merge_with_next(),
                        onmousedown: move |event| event.prevent_default(),
                        onclick: move |_| state.write().merge_with_next(),
                        "Merge with next scene"
                    }
                }
            }
            // Set apart from the fields, at the bottom.
            if state.read().binder.is_in_trash(node.id) && node.kind != NodeKind::TrashRoot {
                div { class: "inspector-end",
                    button { class: "primary", onclick: move |_| state.write().restore_selected(), "Restore from trash" }
                }
            } else if !node.kind.is_root() {
                div { class: "inspector-end",
                    button { class: "danger", onclick: move |_| state.write().trash_selected(), "Move to trash" }
                }
            }
        } else {
            p { class: "hint", "Select a binder item to edit metadata." }
        }
    }
}

/// "Mara ×5, Rose ×2", for at most three characters.
pub(super) fn cast_summary(facts: &SceneFacts) -> String {
    let mut parts: Vec<String> = facts
        .characters
        .iter()
        .take(3)
        .map(|mention| format!("{} ×{}", mention.name, mention.count))
        .collect();
    if facts.characters.len() > 3 {
        parts.push(format!("and {} more", facts.characters.len() - 3));
    }
    parts.join(", ")
}

/// What the item is connected to, as the top of its file lists it for
/// whoever reads it: its keywords, then the notes it is tied to. A keyword
/// narrows the binder to it; a note opens.
#[component]
fn ConnectedChips(id: Id) -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let ties = state.read().connected_of(id);
    rsx! {
        div { class: "connected",
            span { class: "connected-label", title: "Written at the top of its file, for whoever reads it", "Connected" }
            if ties.is_empty() {
                span { class: "hint", "Its keywords, and the notes it links to or that are linked to it, show here." }
            }
            for tie in ties {
                {
                    match tie {
                        homestead_storage::Tie::Keyword(word) => rsx! {
                            button {
                                class: "keyword-chip connected-chip",
                                key: "k-{word}",
                                title: "Show the scenes with this keyword",
                                // The key and the label read the word too, so
                                // the click gets its own copy (a release build
                                // reads them after the click takes it).
                                onclick: {
                                    let word = word.clone();
                                    move |_| state.write().show_keyword_in_book(&word)
                                },
                                "{word}"
                            }
                        },
                        homestead_storage::Tie::Note(title) => rsx! {
                            button {
                                class: "keyword-chip connected-chip note",
                                key: "n-{title}",
                                title: "Open this note",
                                onclick: {
                                    let title = title.clone();
                                    move |_| state.write().open_note_titled(&title)
                                },
                                "[[{title}]]"
                            }
                        },
                        homestead_storage::Tie::Item(caption) => rsx! {
                            span { class: "keyword-chip connected-chip", key: "i-{caption}", "{caption}" }
                        },
                    }
                }
            }
        }
    }
}

/// What the checks found in the selected scene's text.
#[component]
pub(super) fn SceneDiagnostics(node_id: Id) -> Element {
    let state = use_context::<Signal<StudioState>>();
    let Some(report) = state.read().scene_report(node_id) else {
        return rsx! {};
    };
    let facts = report.facts.clone();
    let cast = cast_summary(&facts);
    rsx! {
        if facts.words > 0 {
            p { class: "hint diag-facts",
                "{facts.words} words · {facts.dialogue_percent}% dialogue · {facts.average_sentence} words in an average sentence"
                if !cast.is_empty() {
                    " · {cast}"
                }
            }
        }
        if report.findings.is_empty() {
            p { class: "hint", "Nothing to flag in this scene." }
        } else {
            ul { class: "diag-list",
                for finding in report.findings.iter() {
                    li { "{finding.message()}" }
                }
            }
        }
    }
}

#[component]
pub(super) fn SnapshotList() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let snapshots = state.read().snapshots_for_selected();
    rsx! {

        if snapshots.is_empty() {
            p { class: "hint", "No snapshots yet. Capture one to keep a local copy of this document." }
        } else {
            ul { class: "history-list",
                for item in snapshots {
                    li { class: "history-item",
                        div {
                            strong { "{item.label}" }
                            span { class: "card-meta", "{item.created_label()} · {item.word_count} words" }
                            p { class: "preview", "{item.preview}" }
                        }
                        div { class: "history-actions",
                            button {
                                title: "Show what changed since this snapshot, in History",
                                onclick: move |_| {
                                    let mut state = state.write();
                                    if state.compare_snapshot != Some(item.id) {
                                        state.compare_snapshot(item.id);
                                    }
                                    state.mode = WorkspaceMode::History;
                                },
                                "Compare"
                            }
                            button {
                                onclick: move |_| state.write().restore_snapshot(item.id),
                                "Restore"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub(super) fn SnapshotCompare() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let Some(result) = state.read().snapshot_comparison() else {
        return rsx! {};
    };
    let chosen = state.read().compare_snapshot;
    let against = state.read().compare_against;
    let changes_only = state.read().compare_changes_only;
    let others: Vec<_> = state
        .read()
        .snapshots_for_selected()
        .into_iter()
        .filter(|item| Some(item.id) != chosen)
        .collect();
    let against_value = against.map(|id| id.to_string()).unwrap_or_default();
    rsx! {
        div { class: "compare",
            div { class: "compare-bar",
                label { "Compare with" }
                select {
                    class: "compile-select",
                    title: "The other side of the comparison",
                    value: "{against_value}",
                    onchange: move |event| {
                        state.write().set_compare_against(event.value().parse::<Id>().ok());
                    },
                    option { value: "", selected: against.is_none(), "Current text" }
                    for item in others {
                        option { value: "{item.id}", selected: against == Some(item.id), "{item.label} · {item.created_label()}" }
                    }
                }
                label { class: "compare-toggle",
                    input {
                        r#type: "checkbox",
                        checked: changes_only,
                        onchange: move |event| state.write().compare_changes_only = event.checked(),
                    }
                    "Changed paragraphs only"
                }
                button { onclick: move |_| state.write().close_comparison(), "Close" }
            }
            match result {
                Err(err) => rsx! { p { class: "hint", "Could not compare: {err}" } },
                Ok(comparison) => rsx! {
                    p { class: "compare-summary",
                        strong { "{comparison.older}" }
                        " → "
                        strong { "{comparison.newer}" }
                        if comparison.diff.is_unchanged() {
                            " · The text is the same."
                        } else {
                            " · "
                            span { class: "diff-added", "+{comparison.diff.words_added} words" }
                            " "
                            span { class: "diff-removed", "−{comparison.diff.words_removed} words" }
                            " · {comparison.diff.changed_paragraphs()} paragraphs changed"
                        }
                    }
                    if !(changes_only && comparison.diff.is_unchanged()) {
                        div { class: "compare-body",
                            for paragraph in comparison.diff.paragraphs.iter().filter(|p| !changes_only || p.change != ParagraphChange::Same) {
                                p {
                                    class: match paragraph.change {
                                        ParagraphChange::Same => "diff-para",
                                        ParagraphChange::Changed => "diff-para changed",
                                        ParagraphChange::Added => "diff-para added",
                                        ParagraphChange::Removed => "diff-para removed",
                                    },
                                    for span in paragraph.spans.iter() {
                                        match span.op {
                                            DiffOp::Same => rsx! { "{span.text}" },
                                            DiffOp::Added => rsx! { ins { class: "diff-added", "{span.text}" } },
                                            DiffOp::Removed => rsx! { del { class: "diff-removed", "{span.text}" } },
                                        }
                                    }
                                }
                            }
                        }
                    }
                    p { class: "hint", "Text only. Formatting, links, and inline notes are not compared." }
                },
            }
        }
    }
}

/// Words a reader gets through in a minute, for the reading time.
const READING_WORDS_PER_MINUTE: u32 = 230;

/// "1 min 18 sec", or "18 sec" under a minute.
pub(super) fn reading_time(words: u32) -> String {
    let seconds = words * 60 / READING_WORDS_PER_MINUTE;
    match (seconds / 60, seconds % 60) {
        (0, seconds) => format!("{seconds} sec"),
        (minutes, 0) => format!("{minutes} min"),
        (minutes, seconds) => format!("{minutes} min {seconds} sec"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_time_is_in_minutes_and_seconds() {
        assert_eq!(reading_time(0), "0 sec");
        assert_eq!(reading_time(115), "30 sec");
        assert_eq!(reading_time(230), "1 min");
        assert_eq!(reading_time(313), "1 min 21 sec");
    }
}

/// The item's keywords as colored chips. Clicking a chip's dot gives the
/// keyword the next color, everywhere; × takes it off this item. Enter in
/// the field adds one.
#[component]
fn Keywords(id: Id) -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let words: Vec<(String, String)> = {
        let current = state.read();
        current
            .binder
            .get(id)
            .map(|node| current.keyword_colors_of(node))
            .unwrap_or_default()
    };
    let known: Vec<String> = state.read().binder.keywords.iter().map(|keyword| keyword.name.clone()).collect();
    let mut draft = use_signal(String::new);
    rsx! {
        div { class: "dash-heading", "Keywords" }
        div { class: "keyword-chips",
            for (word, hex) in words {
                span { class: "keyword-chip", key: "{word}",
                    button {
                        class: "keyword-dot",
                        style: if hex.is_empty() { String::new() } else { format!("background: {hex}") },
                        title: "Give “{word}” the next color",
                        aria_label: "Change the color of {word}",
                        onclick: {
                            let word = word.clone();
                            move |_| state.write().cycle_keyword_color(&word)
                        },
                    }
                    span { "{word}" }
                    button {
                        class: "keyword-remove",
                        title: "Take “{word}” off this item",
                        aria_label: "Remove {word}",
                        onclick: {
                            let word = word.clone();
                            move |_| state.write().remove_keyword(id, &word)
                        },
                        "×"
                    }
                }
            }
        }
        // Enter submits the form. A key handler on the field would also get
        // the event the page sends when a suggestion is picked, which is not
        // a key press and which Dioxus cannot read.
        form {
            class: "keyword-form",
            onsubmit: move |event| {
                event.prevent_default();
                let word = draft();
                state.write().add_keyword(id, &word);
                // A refused keyword stays in the field, to be corrected.
                if word.trim().is_empty() || tidy_keyword(&word).is_some() {
                    draft.set(String::new());
                }
            },
            input {
                class: "keyword-field",
                list: "known-keywords",
                placeholder: "Add a keyword",
                aria_label: "Add a keyword",
                value: "{draft}",
                oninput: move |event| draft.set(event.value()),
            }
        }
        datalist { id: "known-keywords",
            for word in known {
                option { value: "{word}" }
            }
        }
    }
}

/// Split the open scene where the caret is. The page's text is taken in the
/// same read, so the split cuts exactly what is on the page. The place is
/// counted in characters, as the document counts them, not in the page's
/// UTF-16 units.
/// The notes that reach an item, as chips that open them: those linked to
/// it or mentioned in its text, and apart, those linked to what it is in.
/// For the open scene, the notes its text names without linking them, to link
/// with one click. A typed title links another.
#[component]
fn NotesHere(id: Id, kind: NodeKind) -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let (own, through) = state.read().notes_reaching(id);

    let heading = format!("Notes in this {}", kind.icon_label().to_lowercase());
    // Found when the scene was opened or last saved, for the open scene only.
    let named: Vec<(Id, String)> = if state.read().selected == Some(id) {
        state
            .read()
            .named_here
            .iter()
            .filter_map(|note| state.read().binder.get(*note).map(|node| (*note, node.title.clone())))
            .collect()
    } else {
        Vec::new()
    };
    rsx! {
        div { class: "dash-heading", "{heading}" }
        if !own.is_empty() {
            div { class: "keyword-chips",
                for (note, title, linked) in own {
                    span { class: "keyword-chip story-chip", key: "{note}",
                        button {
                            class: "story-open",
                            title: if linked { "Open “{title}”, linked here" } else { "Open “{title}”, mentioned in the text" },
                            onclick: move |_| state.write().select_node(note),
                            "{title}"
                        }
                        if linked {
                            button {
                                class: "keyword-remove",
                                title: "Take the link to “{title}” away",
                                aria_label: "Unlink {title}",
                                onclick: move |_| state.write().set_note_link(note, id, false),
                                "×"
                            }
                        }
                    }
                }
            }
        }
        if !through.is_empty() {
            div { class: "keyword-chips",
                for (note, title, from) in through {
                    span { class: "keyword-chip story-chip from", key: "{note}", title: "Linked to {from}, which holds this",
                        button { class: "story-open", onclick: move |_| state.write().select_node(note), "{title}" }
                        span { class: "story-kind", "from {from}" }
                    }
                }
            }
        }
        if !named.is_empty() {
            div { class: "story-named",
                span { class: "hint", "Named here:" }
                for (note, title) in named {
                    span { class: "keyword-chip story-chip named", key: "{note}",
                        button {
                            class: "story-open",
                            title: "Link “{title}” to this scene",
                            onclick: move |_| state.write().link_named(note),
                            "+ {title}"
                        }
                        button {
                            class: "keyword-remove",
                            title: "Stop suggesting “{title}” for this scene",
                            aria_label: "Hide {title}",
                            onclick: move |_| state.write().hide_named(note),
                            "×"
                        }
                    }
                }
            }
        }
        NotePicker { id }
    }
}

/// Every note in the project not yet linked to the item, to choose from: a
/// field narrows them by title or folder as it is typed, the list under it
/// shows them, and a click, or Enter for the first, links one.
#[component]
fn NotePicker(id: Id) -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let mut query = use_signal(String::new);
    let mut open = use_signal(|| false);
    let choices: Vec<(Id, String, String)> = {
        let current = state.read();
        let (own, _) = current.notes_reaching(id);
        let wanted = query().trim().to_lowercase();
        let mut found: Vec<(Id, String, String)> = current
            .binder
            .nodes
            .iter()
            .filter(|node| current.note_of(node.id).is_some() && !node.links.contains(&id))
            .filter(|node| !own.iter().any(|(note, _, linked)| *note == node.id && *linked))
            .map(|node| {
                let folder = node.parent_id.and_then(|parent| current.binder.get(parent)).map(|parent| parent.title.clone()).unwrap_or_default();
                (node.id, node.title.clone(), folder)
            })
            .filter(|(_, title, folder)| wanted.is_empty() || title.to_lowercase().contains(&wanted) || folder.to_lowercase().contains(&wanted))
            .collect();
        found.sort_by_key(|(_, title, folder)| (folder.to_lowercase(), title.to_lowercase()));
        found
    };
    let first = choices.first().map(|(note, _, _)| *note);
    let shown = open() || !query().is_empty();
    rsx! {
        div { class: "note-picker",
            input {
                class: "keyword-field",
                placeholder: "Link a note…",
                aria_label: "Find a note to link",
                value: "{query}",
                onfocus: move |_| open.set(true),
                onblur: move |_| open.set(false),
                oninput: move |event| query.set(event.value()),
                onkeydown: move |event: KeyboardEvent| match event.key() {
                    Key::Enter => {
                        event.prevent_default();
                        if let Some(note) = first {
                            state.write().set_note_link(note, id, true);
                            query.set(String::new());
                        }
                    }
                    Key::Escape => {
                        query.set(String::new());
                        open.set(false);
                    }
                    _ => {}
                },
            }
            if shown {
                div { class: "note-picker-list", role: "listbox",
                    if choices.is_empty() {
                        p { class: "hint", if query().is_empty() { "Every note is linked here already, or there are none yet." } else { "No note matches." } }
                    }
                    for (note, title, folder) in choices {
                        button {
                            key: "{note}",
                            class: "note-picker-item",
                            role: "option",
                            // Chosen before the field loses the focus.
                            onmousedown: move |event| {
                                event.prevent_default();
                                state.write().set_note_link(note, id, true);
                                query.set(String::new());
                            },
                            span { class: "note-picker-title", "{title}" }
                            if !folder.is_empty() {
                                span { class: "note-picker-folder", "{folder}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The longest context "Copy context" writes, in characters: room for a
/// scene's whole cast without crowding out what an assistant writes back.
const CONTEXT_LIMIT: usize = 16_000;

/// The entries that reach the scene, each opening a short summary of its
/// text in place, and a button that copies the whole context as Markdown.
#[component]
fn SceneContextView(id: Id) -> Element {
    let state = use_context::<Signal<StudioState>>();
    let Some(context) = state.read().scene_context(id) else {
        return rsx! {};
    };
    let markdown = context.to_markdown(CONTEXT_LIMIT);
    rsx! {
        details { class: "inspector-section context",
            summary { "Context" }
            if context.entries.is_empty() {
                p { class: "hint", "No note reaches this scene yet. Write [[its title]] in the text, or link one to the scene or its chapter." }
            }
            for entry in context.entries.clone() {
                details { class: "context-entry", key: "{entry.id}",
                    summary {
                        span { "{entry.name}" }
                        span { class: "story-kind",
                            if let Some(from) = &entry.through { "{entry.folder}, from {from}" } else { "{entry.folder}" }
                        }
                    }
                    if entry.text.is_empty() {
                        p { class: "hint", "Nothing written about it yet." }
                    } else {
                        p { class: "context-text", "{short_summary(&entry.text)}" }
                    }
                }
            }
            button {
                title: "The scene, where it sits, and everything linked to it, as Markdown",
                onclick: move |_| copy_to_clipboard(state, markdown.clone(), "Context copied."),
                "Copy context"
            }
        }
    }
}

/// A chapter's, part's, book's, or folder's context: what it holds, each
/// with its synopsis, and the entries in it, with how many of its scenes each
/// is in. **Copy context** gives the whole of it as Markdown.
#[component]
fn LevelContextView(id: Id) -> Element {
    let state = use_context::<Signal<StudioState>>();
    let Some(context) = state.read().level_context(id) else {
        return rsx! {};
    };
    let markdown = context.to_markdown(CONTEXT_LIMIT);
    let noun = context.kind.icon_label().to_lowercase();
    rsx! {
        details { class: "inspector-section context",
            summary { "Context" }
            if !context.about.is_empty() {
                p { class: "context-text", "{short_summary(&context.about)}" }
            }
            if context.outline.is_empty() {
                p { class: "hint", "Nothing in this {noun} yet." }
            } else {
                ul { class: "context-outline",
                    for (index, item) in context.outline.iter().enumerate() {
                        li { key: "{index}", class: if item.depth == 0 { "outline-top" } else { "outline-inner" },
                            span { class: "outline-title", "{item.title}" }
                            if !item.summary.is_empty() {
                                span { class: "context-text", " — {short_summary(&item.summary)}" }
                            }
                        }
                    }
                }
            }
            for (index, entry) in context.entries.iter().enumerate() {
                details { class: "context-entry", key: "{index}",
                    summary {
                        span { "{entry.name}" }
                        span { class: "story-kind",
                            match entry.scenes {
                                0 => format!("{}, linked here", entry.folder),
                                1 => format!("{}, in 1 scene", entry.folder),
                                many => format!("{}, in {many} scenes", entry.folder),
                            }
                        }
                    }
                    if entry.text.is_empty() {
                        p { class: "hint", "Nothing written about it yet." }
                    } else {
                        p { class: "context-text", "{short_summary(&entry.text)}" }
                    }
                }
            }
            button {
                title: "This {noun}, what it holds with each synopsis, and everything in it, as Markdown",
                onclick: move |_| copy_to_clipboard(state, markdown.clone(), "Context copied."),
                "Copy context"
            }
        }
    }
}

/// The start of an entry's text, up to a sentence or two.
fn short_summary(text: &str) -> String {
    const LONGEST: usize = 280;
    let first = text.split("\n\n").next().unwrap_or(text).trim();
    if first.chars().count() <= LONGEST {
        return first.to_string();
    }
    let cut: String = first.chars().take(LONGEST).collect();
    let at = cut.rfind(' ').unwrap_or(cut.len());
    format!("{}…", cut[..at].trim_end())
}

/// Put text on the clipboard through the page, and say how it went.
fn copy_to_clipboard(mut state: Signal<StudioState>, text: String, done: &'static str) {
    spawn(async move {
        let script = format!(
            "navigator.clipboard.writeText({}).then(() => dioxus.send(true), () => dioxus.send(false));",
            serde_json::to_string(&text).unwrap_or_else(|_| "\"\"".into())
        );
        let mut eval = document::eval(&script);
        let copied = eval.recv::<bool>().await.unwrap_or(false);
        state.write().status = if copied { done.into() } else { "Could not copy to the clipboard.".into() };
    });
}

pub(super) fn split_at_caret(mut state: Signal<StudioState>) {
    spawn(async move {
        let mut eval = document::eval("dioxus.send(window.wsEditor ? wsEditor.textBeforeCaret() : null);");
        match eval.recv::<Option<String>>().await {
            Ok(Some(before)) => state.write().split_at_markdown(&before),
            _ => state.write().status = "Click in the scene where the new scene should start, then Split.".into(),
        }
    });
}
