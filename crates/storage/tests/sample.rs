//! The sample project in `documentation/sample` opens cleanly: nothing is
//! repaired, set aside, or written back, so what a reader finds in it is what
//! the program would write.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use homestead_storage::ProjectStore;

const SAMPLE: &str = "../../documentation/sample/The-Tide-Keeper.homestead";

/// Every file under `root`, by its path with forward slashes, leaving out
/// `.local/`, which is this machine's.
fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if name == ".local" {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                out.insert(name, fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn copy(from: &BTreeMap<String, Vec<u8>>, to: &Path) {
    for (name, bytes) in from {
        let path = to.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
}

#[test]
fn the_sample_project_opens_without_a_change() {
    let sample = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(SAMPLE);
    let before = files(&sample);
    assert!(before.contains_key("binder.json"), "no sample at {}", sample.display());
    let dir = std::env::temp_dir().join(format!("ws-sample-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    copy(&before, &dir);

    let store = ProjectStore::open(&dir).unwrap();
    assert!(store.problems().is_empty(), "problems: {:?}", store.problems());
    assert!(store.take_set_aside().is_empty());
    store.persist_binder(&store.load_binder().unwrap()).unwrap();
    store.persist_meta(&store.load_meta().unwrap()).unwrap();
    store.persist_mindmap(&store.load_mindmap().unwrap()).unwrap();
    drop(store);

    let after = files(&dir);
    let changed: Vec<&String> = after.keys().filter(|name| before.get(*name) != after.get(*name)).collect();
    let gone: Vec<&String> = before.keys().filter(|name| !after.contains_key(*name)).collect();
    assert!(
        changed.is_empty() && gone.is_empty(),
        "the program rewrote {changed:?} and took away {gone:?}; its versions are in {}",
        dir.display()
    );
    let _ = fs::remove_dir_all(&dir);
}
