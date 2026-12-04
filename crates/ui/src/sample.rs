//! The sample book the packages carry, and the writer's own copy of it in
//! Documents, made the first time the program runs.

use std::io;
use std::path::{Path, PathBuf};

/// The sample's folder, in the packages and in Documents.
pub const SAMPLE_NAME: &str = "The-Tide-Keeper.homestead";
/// The program's folder in Documents, made with the sample in it.
const DOCUMENTS_FOLDER: &str = "Homestead";

/// The sample a package carries: in `sample` beside the program (the
/// Windows installer and the portable zip), or in
/// `/usr/lib/Homestead/sample` (the .deb, whose program is in
/// `/usr/bin`). A build from source carries none.
fn bundled_in(program_folder: &Path) -> Option<PathBuf> {
    [program_folder.join("sample"), program_folder.join("../lib/Homestead/sample")]
        .into_iter()
        .map(|folder| folder.join(SAMPLE_NAME))
        .find(|sample| is_project(sample))
}

fn is_project(folder: &Path) -> bool {
    folder.join("project.json").is_file()
}

/// Copies the sample into `Documents/Homestead` when that folder does
/// not exist yet: the first time the program runs. Once it exists, nothing
/// is copied again, so a sample the writer changed, moved, or deleted stays
/// as they left it. The copy is made beside it and then renamed, so one that
/// fails halfway leaves no folder and is tried again at the next start.
fn place_sample(bundled: &Path, documents: &Path) -> io::Result<Option<PathBuf>> {
    let folder = documents.join(DOCUMENTS_FOLDER);
    if folder.exists() {
        return Ok(None);
    }
    let partial = documents.join(format!(".{DOCUMENTS_FOLDER}.partial"));
    if partial.exists() {
        std::fs::remove_dir_all(&partial)?;
    }
    let copied = copy_folder(bundled, &partial.join(SAMPLE_NAME))
        .and_then(|()| std::fs::rename(&partial, &folder));
    if let Err(err) = copied {
        let _ = std::fs::remove_dir_all(&partial);
        return Err(err);
    }
    Ok(Some(folder.join(SAMPLE_NAME)))
}

fn copy_folder(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// The writer's copy of the sample, while it is where it was put.
fn sample_in(documents: &Path) -> Option<PathBuf> {
    let sample = documents.join(DOCUMENTS_FOLDER).join(SAMPLE_NAME);
    is_project(&sample).then_some(sample)
}

/// At start: the first time, copy the sample the package carries into the
/// writer's Documents.
pub fn place_sample_on_first_run() {
    let program_folder = std::env::current_exe()
        .ok()
        .and_then(|program| program.parent().map(Path::to_path_buf));
    let (Some(program_folder), Some(documents)) = (program_folder, dirs::document_dir()) else {
        return;
    };
    let Some(bundled) = bundled_in(&program_folder) else {
        return;
    };
    match place_sample(&bundled, &documents) {
        Ok(Some(sample)) => tracing::info!("copied the sample book to {}", sample.display()),
        Ok(None) => {}
        Err(err) => tracing::warn!("could not copy the sample book to Documents: {err}"),
    }
}

/// The sample in the writer's Documents, for the Welcome screen.
pub(crate) fn documents_sample() -> Option<PathBuf> {
    dirs::document_dir().and_then(|documents| sample_in(&documents))
}

#[cfg(test)]
mod tests {
    use super::*;
    use homestead_core::Id;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ws-sample-{tag}-{}", Id::new()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The sample in the repository, which the Package workflow copies.
    fn repository_sample() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../documentation/sample").join(SAMPLE_NAME)
    }

    fn files_under(folder: &Path) -> Vec<PathBuf> {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files.extend(files_under(&path).into_iter().map(|file| Path::new(path.file_name().unwrap()).join(file)));
            } else {
                files.push(PathBuf::from(path.file_name().unwrap()));
            }
        }
        files.sort();
        files
    }

    #[test]
    fn the_first_run_copies_the_whole_sample_into_documents() {
        let documents = scratch("first");
        let placed = place_sample(&repository_sample(), &documents).unwrap();
        let expected = documents.join("Homestead").join("The-Tide-Keeper.homestead");
        assert_eq!(placed.as_deref(), Some(expected.as_path()));
        assert_eq!(files_under(&expected), files_under(&repository_sample()));
        assert_eq!(sample_in(&documents), Some(expected));
        assert!(!documents.join(".Homestead.partial").exists(), "nothing is left half made");
        std::fs::remove_dir_all(documents).unwrap();
    }

    #[test]
    fn a_sample_already_in_documents_is_left_as_the_writer_left_it() {
        let documents = scratch("again");
        let first = place_sample(&repository_sample(), &documents).unwrap().unwrap();
        std::fs::write(first.join("project.json"), "{ changed }").unwrap();
        assert_eq!(place_sample(&repository_sample(), &documents).unwrap(), None);
        assert_eq!(std::fs::read_to_string(first.join("project.json")).unwrap(), "{ changed }");

        // A deleted sample stays deleted while the program's folder is there.
        std::fs::remove_dir_all(&first).unwrap();
        assert_eq!(place_sample(&repository_sample(), &documents).unwrap(), None);
        assert_eq!(sample_in(&documents), None);
        std::fs::remove_dir_all(documents).unwrap();
    }

    #[test]
    fn a_copy_that_fails_leaves_nothing_and_is_tried_again() {
        let documents = scratch("fails");
        let missing = documents.join("no such sample");
        assert!(place_sample(&missing, &documents).is_err());
        assert!(!documents.join("Homestead").exists());
        assert!(!documents.join(".Homestead.partial").exists());
        assert!(place_sample(&repository_sample(), &documents).unwrap().is_some());
        std::fs::remove_dir_all(documents).unwrap();
    }

    #[test]
    fn the_sample_is_found_beside_the_program_or_in_the_debs_lib_folder() {
        let root = scratch("bundled");
        assert_eq!(bundled_in(&root), None, "a build from source carries none");

        let beside = root.join("windows");
        copy_folder(&repository_sample(), &beside.join("sample").join(SAMPLE_NAME)).unwrap();
        assert_eq!(bundled_in(&beside), Some(beside.join("sample").join(SAMPLE_NAME)));

        let usr = root.join("usr");
        let lib_sample = usr.join("lib/Homestead/sample").join(SAMPLE_NAME);
        copy_folder(&repository_sample(), &lib_sample).unwrap();
        std::fs::create_dir_all(usr.join("bin")).unwrap();
        let found = bundled_in(&usr.join("bin")).unwrap();
        assert!(is_project(&found));
        assert_eq!(found.file_name(), lib_sample.file_name());
        std::fs::remove_dir_all(root).unwrap();
    }
}
