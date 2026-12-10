use super::*;

#[component]
pub(super) fn ModeGlyph(mode: WorkspaceMode) -> Element {
    match mode {
        WorkspaceMode::Writing => rsx! {
            svg { class: "glyph", view_box: "0 0 16 16",
                path { d: "M2.5 1.5h6.2L13.5 6v8.5h-11z", fill: "none", stroke: "currentColor", stroke_width: "1.2" }
                path { d: "M8.5 1.8V6H13.2", fill: "none", stroke: "currentColor", stroke_width: "1.2" }
            }
        },
        WorkspaceMode::MindMap => rsx! {
            svg { class: "glyph", view_box: "0 0 16 16",
                circle { cx: "8", cy: "8", r: "2.2", fill: "none", stroke: "currentColor", stroke_width: "1.2" }
                path { d: "M10 7l3-3M10 9l3 3M6 7L3 4M6 9l-3 3", fill: "none", stroke: "currentColor", stroke_width: "1.2", stroke_linecap: "round" }
            }
        },
        WorkspaceMode::Outliner => rsx! {
            svg { class: "glyph", view_box: "0 0 16 16",
                path { d: "M2 3.5h12M2 8h12M2 12.5h12", fill: "none", stroke: "currentColor", stroke_width: "1.2" }
            }
        },
        WorkspaceMode::History => rsx! {
            svg { class: "glyph", view_box: "0 0 16 16",
                path { d: "M8 2.5a5.5 5.5 0 1 1-4.8 2.8", fill: "none", stroke: "currentColor", stroke_width: "1.2" }
                path { d: "M2.2 2.5v3.2h3.2M8 5.2V8l2 1.4", fill: "none", stroke: "currentColor", stroke_width: "1.2" }
            }
        },
    }
}

pub(super) fn mode_shortcut(mode: WorkspaceMode) -> &'static str {
    match mode {
        WorkspaceMode::Writing => "Ctrl+1",
        WorkspaceMode::MindMap => "Ctrl+2",
        WorkspaceMode::Outliner => "Ctrl+3",
        WorkspaceMode::History => "Ctrl+4",
    }
}

pub(super) fn apply_shortcut(
    mut state: Signal<StudioState>,
    chrome: Signal<PanelChrome>,
    widths: Signal<PanelWidths>,
    fold: Fold,
    action: AppShortcut,
) -> bool {
    let open = state.read().is_open();
    match action {
        AppShortcut::Save => {
            if open {
                state.write().save_all();
            }
        }
        AppShortcut::Undo => state.write().undo(),
        AppShortcut::SourceMode => state.write().toggle_source_mode(),
        AppShortcut::Redo => state.write().redo(),
        AppShortcut::Snapshot => {
            if !open {
                return false;
            }
            state.write().snapshot();
        }
        AppShortcut::Find => focus_find(state, chrome, fold),
        AppShortcut::ToggleFocus => {
            if !open {
                return false;
            }
            let next = !state.read().focus_mode;
            state.write().focus_mode = next;
        }
        AppShortcut::Writing => return set_mode(state, WorkspaceMode::Writing),
        AppShortcut::MindMap => return set_mode(state, WorkspaceMode::MindMap),
        AppShortcut::Outliner => return set_mode(state, WorkspaceMode::Outliner),
        AppShortcut::History => return set_mode(state, WorkspaceMode::History),
        AppShortcut::NewScene => {
            if open {
                state.write().add_node(NodeKind::Scene);
            } else {
                create_project(state, chrome, widths);
            }
        }
        AppShortcut::NewChapter => {
            if !open {
                return false;
            }
            state.write().add_node(NodeKind::Chapter);
        }
        AppShortcut::OpenProject => open_project(state, chrome, widths),
        AppShortcut::ClearOrExitFocus => return clear_or_exit_focus(state),
        AppShortcut::ToggleSidebar => {
            if !open {
                return false;
            }
            toggle_binder(state, chrome, fold);
        }
        AppShortcut::ShowShortcuts => {
            let next = !state.read().show_shortcuts;
            let mut current = state.write();
            current.open_menu = None;
            current.show_shortcuts = next;
        }
        AppShortcut::ToggleInspector => {
            if !open {
                return false;
            }
            toggle_inspector_panel(state, chrome, fold);
        }
        AppShortcut::Commands => state.write().toggle_command_list(),
        AppShortcut::QuickOpen => {
            if !open {
                return false;
            }
            state.write().toggle_quick_open();
        }
        AppShortcut::SplitScene => {
            if !open || state.read().mode != WorkspaceMode::Writing {
                return false;
            }
            split_at_caret(state);
        }
        AppShortcut::MergeScene => {
            if !open || state.read().mode != WorkspaceMode::Writing {
                return false;
            }
            state.write().merge_with_next();
        }
    }
    true
}

/// Run a command chosen in the command list, the box closed first so that
/// what it opens comes to the front. Returns whether it ran.
pub(super) fn run_command(
    mut state: Signal<StudioState>,
    chrome: Signal<PanelChrome>,
    widths: Signal<PanelWidths>,
    fold: Fold,
    action: CommandAction,
) -> bool {
    state.write().command_list = false;
    let open = state.read().is_open();
    match action {
        CommandAction::Shortcut(AppShortcut::Commands) => return false,
        CommandAction::Shortcut(shortcut) => return apply_shortcut(state, chrome, widths, fold, shortcut),
        CommandAction::Format(_) | CommandAction::ReviewMarks | CommandAction::Backup | CommandAction::Compile | CommandAction::UpdateConnections
            if !open =>
        {
            return false
        }
        CommandAction::Format(name) => format_command(name, ""),
        CommandAction::ReviewMarks => {
            let on = state.read().review_marks();
            state.write().set_review_marks(!on);
        }
        CommandAction::Backup => state.write().backup(),
        CommandAction::Compile => state.write().compile_open = true,
        CommandAction::UpdateConnections => state.write().update_connections(),
    }
    true
}

/// The command list (Ctrl+Shift+P): type part of a command's name, then
/// Enter or a click runs it. The arrow keys move through what was found;
/// Escape closes the box.
#[component]
pub(super) fn CommandDialog() -> Element {
    let mut state = use_context::<Signal<StudioState>>();
    let chrome = use_context::<Signal<PanelChrome>>();
    let widths = use_context::<Signal<PanelWidths>>();
    let mut query = use_signal(String::new);
    let mut chosen = use_signal(|| 0usize);
    let found: Vec<Command> = find_commands(&query());
    let at = chosen().min(found.len().saturating_sub(1));
    let actions: Vec<CommandAction> = found.iter().map(|command| command.action).collect();
    let window_width = use_context::<Signal<WindowWidth>>();
    let fold = fold_for(window_width.peek().0, *widths.peek());
    rsx! {
        div { class: "dialog-backdrop", onclick: move |_| state.write().command_list = false }
        div { class: "dialog quick-open", role: "dialog", aria_modal: "true", aria_label: "Find a command",
            input {
                class: "quick-field",
                placeholder: "Find a command",
                aria_label: "Find a command",
                role: "combobox",
                aria_expanded: "true",
                aria_controls: "command-results",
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
                        if at + 1 < actions.len() {
                            chosen.set(at + 1);
                        }
                    }
                    Key::ArrowUp => {
                        event.prevent_default();
                        chosen.set(at.saturating_sub(1));
                    }
                    Key::Enter => {
                        event.prevent_default();
                        event.stop_propagation();
                        if let Some(action) = actions.get(at) {
                            run_command(state, chrome, widths, fold, *action);
                        }
                    }
                    _ => {}
                },
            }
            ul { id: "command-results", class: "quick-results", role: "listbox",
                if found.is_empty() {
                    li { class: "quick-empty", "No command has that name." }
                }
                for (index, command) in found.into_iter().enumerate() {
                    li {
                        key: "{command.name}",
                        role: "option",
                        aria_selected: "{index == at}",
                        class: if index == at { "quick-item active" } else { "quick-item" },
                        onmouseenter: move |_| chosen.set(index),
                        onclick: move |_| {
                            run_command(state, chrome, widths, fold, command.action);
                        },
                        span { class: "quick-title", "{command.name}" }
                        if !command.chord.is_empty() {
                            span { class: "quick-place", "{command.chord}" }
                        }
                    }
                }
            }
        }
    }
}

pub(super) fn set_mode(mut state: Signal<StudioState>, mode: WorkspaceMode) -> bool {
    if !state.read().is_open() {
        return false;
    }
    state.write().choose_mode(mode);
    true
}

pub(super) fn clear_or_exit_focus(mut state: Signal<StudioState>) -> bool {
    if state.write().close_popup() {
        return true;
    }
    if state.write().cancel_confirmation() {
        return true;
    }
    if state.write().clear_picked() {
        state.write().status = "Scenes let go.".into();
        return true;
    }
    if state.read().focus_mode {
        state.write().focus_mode = false;
        return true;
    }
    if state.read().mode == WorkspaceMode::MindMap && !state.read().map_query.is_empty() {
        state.write().map_query.clear();
        return true;
    }
    if !state.read().library_search().is_empty() {
        state.write().library_search_mut().clear();
        return true;
    }
    if state.write().clear_keyword_filter() {
        return true;
    }
    false
}

pub(super) fn focus_find(mut state: Signal<StudioState>, chrome: Signal<PanelChrome>, fold: Fold) {
    if !state.read().is_open() {
        return;
    }
    if state.read().mode == WorkspaceMode::MindMap {
        focus_dom("map-filter", false);
        return;
    }
    // Search is in the binder, and modes without one have nothing to search.
    if !state.read().mode.shows_binder() {
        return;
    }
    let mut wait = false;
    if state.read().focus_mode {
        state.write().focus_mode = false;
        wait = true;
    }
    if fold.binder {
        if state.read().overlay != Some(FoldedPanel::Binder) {
            state.write().overlay = Some(FoldedPanel::Binder);
            wait = true;
        }
    } else if reveal_sidebar(state, chrome) {
        wait = true;
    }
    focus_dom("binder-search", wait);
}

pub(super) fn focus_dom(id: &'static str, wait_for_layout: bool) {
    spawn(async move {
        if wait_for_layout {
            tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        }
        let script = format!("document.getElementById('{id}')?.focus(); dioxus.send(true);");
        let mut eval = document::eval(&script);
        let _ = eval.recv::<bool>().await;
    });
}
