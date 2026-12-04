use super::*;

pub(super) fn create_project(
    mut state: Signal<StudioState>,
    chrome: Signal<PanelChrome>,
    widths: Signal<PanelWidths>,
) {
    let Some(folder) = pick_folder("Choose where the project folder goes") else {
        return;
    };
    state.write().create_project_in(folder);
    publish_layout(state, chrome, widths);
}

pub(super) fn open_project(
    mut state: Signal<StudioState>,
    chrome: Signal<PanelChrome>,
    widths: Signal<PanelWidths>,
) {
    let Some(folder) = pick_folder("Open a Homestead project folder") else {
        return;
    };
    state.write().open_project_at(folder);
    publish_layout(state, chrome, widths);
}

/// The sample book, from the writer's Documents.
pub(super) fn open_sample(
    mut state: Signal<StudioState>,
    chrome: Signal<PanelChrome>,
    widths: Signal<PanelWidths>,
    sample: std::path::PathBuf,
) {
    state.write().open_project_at(sample);
    publish_layout(state, chrome, widths);
}

/// Compile the current book with its profile and write the file where the
/// writer chooses. The status line says what was made, and what the check
/// before it found.
pub(super) fn export_project(mut state: Signal<StudioState>) {
    let check = state.write().compile_check.take();
    let profile = state.read().compile_profile().map(|profile| profile.name).unwrap_or_default();
    let Some(export) = state.write().prepare_compile() else {
        return;
    };
    let Some(path) = pick_save_file(export.filter_name, export.extension, export.file_name.clone()) else {
        return;
    };
    match std::fs::write(&path, export.bytes) {
        Ok(()) => {
            let found = match check.map(|check| check.summary()) {
                Some(found) if !found.is_empty() => format!(" The check found {found}."),
                Some(_) => " The check found nothing to look at.".into(),
                None => String::new(),
            };
            state.write().status =
                format!("Compiled {} with “{profile}” to {}: {}.{found}", export.kind_label, path.display(), export.summary);
        }
        Err(err) => state.write().status = format!("Could not write {}: {err}", export.kind_label),
    }
}

pub(super) fn pick_file(title: &str) -> Option<std::path::PathBuf> {
    let title = title.to_string();
    std::thread::spawn(move || rfd::FileDialog::new().set_title(title).pick_file())
        .join()
        .ok()
        .flatten()
}

/// A picture for a book's cover. The name only narrows the list: what is in
/// the file is checked when it is taken.
pub(super) fn pick_picture() -> Option<std::path::PathBuf> {
    std::thread::spawn(|| {
        rfd::FileDialog::new()
            .set_title("Choose a cover picture")
            .add_filter("Pictures", &["png", "jpg", "jpeg"])
            .pick_file()
    })
    .join()
    .ok()
    .flatten()
}

pub(super) fn pick_markdown_files() -> Vec<std::path::PathBuf> {
    std::thread::spawn(|| {
        rfd::FileDialog::new()
            .set_title("Choose Markdown files to bring in as scenes")
            .add_filter("Markdown", &["md", "markdown", "txt"])
            .pick_files()
    })
    .join()
    .ok()
    .flatten()
    .unwrap_or_default()
}

pub(super) fn pick_folder(title: &str) -> Option<std::path::PathBuf> {
    let title = title.to_string();
    // The dialog runs on its own thread so the webview thread is not inside
    // the Windows file-dialog message loop. That loop was freezing the window.
    std::thread::spawn(move || rfd::FileDialog::new().set_title(title).pick_folder())
        .join()
        .ok()
        .flatten()
}

pub(super) fn pick_save_file(filter_name: &str, extension: &str, file_name: String) -> Option<std::path::PathBuf> {
    let filter_name = filter_name.to_string();
    let extension = extension.to_string();
    let title = format!("Compile {filter_name}");
    std::thread::spawn(move || {
        rfd::FileDialog::new()
            .set_title(title)
            .add_filter(filter_name, &[extension])
            .set_file_name(file_name)
            .save_file()
    })
    .join()
    .ok()
    .flatten()
}
