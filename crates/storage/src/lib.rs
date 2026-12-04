//! Local project store.
//!
//! A Homestead project is a folder containing `FORMAT` and `project.sqlite`.
//! SQLite WAL mode plus transactional writes are the crash-safety foundation.
//! Backups copy the database into `backups/` without touching the live file
//! until the copy succeeds.

mod connected;
mod files;
mod markdown;
mod mirror;
mod recovery;

pub use mirror::{SetAside, PROJECT_EXTENSION};
mod schema;

pub use files::{
    project_path, read_project_files, repair_binder, scene_document, write_atomic, write_format_marker,
    write_project_files, Extras, Problem, ProjectContent, FILES_FORMAT_VERSION,
};
pub use recovery::{BackupInfo, SnapshotInfo};
pub use connected::{connected, links_in, Tie};

use homestead_format::SceneFile;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use homestead_core::{
    Error, Id, ImageKind, Result, Timestamp,
};
use homestead_document::Document;
use homestead_project::{BinderNode, BinderTree, NodeKind, ProjectMeta, ProjectSettings};

/// The largest picture a book's cover can be.
pub const COVER_LIMIT: u64 = 20 * 1024 * 1024;

pub struct ProjectStore {
    pub root: PathBuf,
    pub(crate) conn: Connection,
    pub(crate) mirror: mirror::Mirror,
}

impl ProjectStore {
    pub fn load_meta(&self) -> Result<ProjectMeta> {
        self.conn
            .query_row(
                "SELECT id, format_version, title, created_at, updated_at, settings_json FROM project_meta LIMIT 1",
                [],
                |row| {
                    let settings_json: String = row.get(5)?;
                    let settings: ProjectSettings =
                        serde_json::from_str(&settings_json).unwrap_or_default();
                    Ok(ProjectMeta {
                        id: parse_id(&row.get::<_, String>(0)?),
                        format_version: row.get(1)?,
                        title: row.get(2)?,
                        created_at: parse_ts(&row.get::<_, String>(3)?),
                        updated_at: parse_ts(&row.get::<_, String>(4)?),
                        settings,
                    })
                },
            )
            .map_err(sqlite)
    }

    pub(crate) fn persist_meta_cached(&self, meta: &ProjectMeta) -> Result<()> {
        let settings = serde_json::to_string(&meta.settings).map_err(|err| Error::message(err.to_string()))?;
        self.conn
            .execute(
                "INSERT INTO project_meta (id, format_version, title, created_at, updated_at, settings_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(id) DO UPDATE SET
                    title=excluded.title,
                    updated_at=excluded.updated_at,
                    settings_json=excluded.settings_json",
                params![
                    meta.id.to_string(),
                    meta.format_version as i64,
                    meta.title,
                    meta.created_at.to_rfc3339(),
                    meta.updated_at.to_rfc3339(),
                    settings
                ],
            )
            .map_err(sqlite)?;
        Ok(())
    }

    pub fn load_binder(&self) -> Result<BinderTree> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, parent_id, kind, title, sort_index, document_id, context, label, status, color,
                        deleted_at, created_at, updated_at, restore_parent_id, keywords, left_out, footnotes, links, aliases
                 FROM binder_nodes",
            )
            .map_err(sqlite)?;
        let nodes = stmt
            .query_map([], |row| Ok(row_to_node(row)))
            .map_err(sqlite)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(sqlite)?;
        let mut tree = BinderTree::new(nodes);
        tree.keywords = self
            .load_binder_list("keywords")?
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        tree.filters = self
            .load_binder_list("filters")?
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        Ok(tree)
    }

    /// One of the binder's lists (keyword colors, saved filters) from the
    /// cache, or none when it was never stored.
    pub(crate) fn load_binder_list(&self, name: &str) -> Result<Option<String>> {
        self
            .conn
            .query_row("SELECT json FROM binder_lists WHERE name = ?1", params![name], |row| row.get(0))
            .optional()
            .map_err(sqlite)
    }

    pub(crate) fn store_binder_list(&self, name: &str, json: String) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO binder_lists (name, json) VALUES (?1, ?2)
                 ON CONFLICT(name) DO UPDATE SET json = excluded.json",
                params![name, json],
            )
            .map_err(sqlite)?;
        Ok(())
    }

    pub(crate) fn upsert_node_cached(&self, node: &BinderNode) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO binder_nodes (
                    id, parent_id, kind, title, sort_index, document_id, context, label, status, color,
                    deleted_at, created_at, updated_at, restore_parent_id, keywords, left_out, footnotes, links, aliases
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)
                 ON CONFLICT(id) DO UPDATE SET
                    keywords=excluded.keywords,
                    footnotes=excluded.footnotes,
                    links=excluded.links,
                    aliases=excluded.aliases,
                    left_out=excluded.left_out,
                    parent_id=excluded.parent_id,
                    title=excluded.title,
                    sort_index=excluded.sort_index,
                    document_id=excluded.document_id,
                    context=excluded.context,
                    label=excluded.label,
                    status=excluded.status,
                    color=excluded.color,
                    deleted_at=excluded.deleted_at,
                    updated_at=excluded.updated_at,
                    restore_parent_id=excluded.restore_parent_id",
                params![
                    node.id.to_string(),
                    node.parent_id.map(|id| id.to_string()),
                    node.kind.as_str(),
                    node.title,
                    node.sort_index,
                    node.document_id.map(|id| id.to_string()),
                    node.context,
                    node.label,
                    node.status,
                    node.color,
                    node.deleted_at.map(|ts| ts.to_rfc3339()),
                    node.created_at.to_rfc3339(),
                    node.updated_at.to_rfc3339(),
                    node.restore_parent_id.map(|id| id.to_string()),
                    serde_json::to_string(&node.keywords).unwrap_or_else(|_| "[]".into()),
                    node.left_out,
                    node.footnotes,
                    serde_json::to_string(&node.links).unwrap_or_else(|_| "[]".into()),
                    serde_json::to_string(&node.aliases).unwrap_or_else(|_| "[]".into()),
                ],
            )
            .map_err(sqlite)?;
        Ok(())
    }

    pub(crate) fn persist_binder_cached(&self, tree: &BinderTree) -> Result<()> {
        for node in &tree.nodes {
            self.upsert_node_cached(node)?;
        }
        let json = |value: serde_json::Result<String>| value.map_err(|err| Error::message(err.to_string()));
        self.store_binder_list("keywords", json(serde_json::to_string(&tree.keywords))?)?;
        self.store_binder_list("filters", json(serde_json::to_string(&tree.filters))?)?;
        Ok(())
    }

    fn attachment_path(&self, stored_name: &str) -> Result<PathBuf> {
        let mut parts = stored_name.split('/');
        let item = parts.next().unwrap_or("");
        let file = parts.next().unwrap_or("");
        if parts.next().is_some()
            || item.is_empty()
            || file.is_empty()
            || item.contains('.')
            || file.contains('/')
            || stored_name.contains('\\')
            || stored_name.contains("..")
        {
            return Err(Error::message("attachment path is not inside attachments/"));
        }
        files::inside(&self.root, "research file", &format!("attachments/{item}/{file}"))
    }

    /// The note templates in `templates/`: each file's name and what it holds,
    /// by name. A file whose front matter cannot be read is left out.
    pub fn note_templates(&self) -> Vec<(String, SceneFile)> {
        let Ok(folder) = files::inside(&self.root, "templates", TEMPLATES_DIR) else {
            return Vec::new();
        };
        let Ok(entries) = fs::read_dir(folder) else {
            return Vec::new();
        };
        let mut found: Vec<(String, SceneFile)> = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.ends_with(".md") || name.starts_with('.') {
                    return None;
                }
                let text = fs::read_to_string(entry.path()).ok()?;
                SceneFile::parse_markdown(&text).ok().map(|file| (name, file))
            })
            .collect();
        found.sort_by(|a, b| a.1.header.title.to_lowercase().cmp(&b.1.header.title.to_lowercase()).then(a.0.cmp(&b.0)));
        found
    }

    /// Keep `file` as a new template in `templates/`, named from its title,
    /// and say its file's name. A template of that name already there is not
    /// written over.
    pub fn save_note_template(&self, file: &SceneFile) -> Result<String> {
        let folder = files::inside(&self.root, "templates", TEMPLATES_DIR)?;
        fs::create_dir_all(&folder)?;
        let stem = homestead_format::slug(&file.header.title);
        let mut name = format!("{stem}.md");
        let mut count = 2;
        while folder.join(&name).exists() {
            name = format!("{stem}-{count}.md");
            count += 1;
        }
        files::write_atomic(&folder.join(&name), file.to_markdown().as_bytes())?;
        Ok(name)
    }

    /// Copy a file into `attachments/`, for the binder item `owner`, and say
    /// where it went, from the project folder: `attachments/<owner>/<id>.ext`.
    pub fn attach_file(&self, owner: Id, source: &Path) -> Result<String> {
        if !source.is_file() {
            return Err(Error::message("choose a file to attach"));
        }
        let original = source.file_name().and_then(|name| name.to_str()).unwrap_or("file");
        // `<owner>/<id>.ext`: the id keeps two files of one name apart, and
        // only a plain extension is kept from the file's own name.
        let extension = Path::new(original)
            .extension()
            .and_then(|ext| ext.to_str())
            .filter(|ext| !ext.is_empty() && ext.len() <= 8 && ext.chars().all(|ch| ch.is_ascii_alphanumeric()))
            .map(|ext| format!(".{ext}"))
            .unwrap_or_default();
        let stored_name = format!("{owner}/{}{extension}", Id::new());
        let destination = self.attachment_path(&stored_name)?;
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, &destination)?;
        Ok(format!("attachments/{stored_name}"))
    }

    /// Copy a picture into the project as a book's cover, in place of the
    /// one it had. Only a PNG or JPEG of at most `COVER_LIMIT` bytes is
    /// taken, judged by what is in the file rather than its name.
    /// A picture a text shows, by its path as written, for an item whose file
    /// is in `folder` (`manuscript`, `notes`): its bytes, when the file is
    /// there, stays in the project, and is a PNG or JPEG picture of at most
    /// 20 MB.
    pub fn read_picture(&self, src: &str, folder: &str) -> Option<Vec<u8>> {
        let path = homestead_document::picture_file(src, folder)?;
        let path = self.root.join(path);
        if fs::metadata(&path).ok()?.len() > COVER_LIMIT {
            return None;
        }
        let bytes = fs::read(path).ok()?;
        ImageKind::of(&bytes).map(|_| bytes)
    }

    /// A picture dropped or pasted on the page, kept with the item it is in:
    /// `attachments/<owner>/<id>.png`, as a file attached to it is. Only a
    /// PNG or JPEG picture, by what is in it, of at most 20 MB.
    pub fn attach_picture(&self, owner: Id, bytes: &[u8]) -> Result<String> {
        if bytes.len() as u64 > COVER_LIMIT {
            return Err(Error::message("a picture can be at most 20 MB"));
        }
        let Some(kind) = ImageKind::of(bytes) else {
            return Err(Error::message("a picture has to be a PNG or JPEG picture"));
        };
        let stored_name = format!("{owner}/{}.{}", Id::new(), kind.extension());
        let destination = self.attachment_path(&stored_name)?;
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        files::write_atomic(&destination, bytes)?;
        Ok(format!("attachments/{stored_name}"))
    }

    pub fn set_book_cover(&self, book_id: Id, source: &Path) -> Result<ImageKind> {
        let size = fs::metadata(source).map_err(|_| Error::message("choose a picture for the cover"))?.len();
        if size > COVER_LIMIT {
            return Err(Error::message("a cover can be at most 20 MB"));
        }
        let bytes = fs::read(source)?;
        let Some(kind) = ImageKind::of(&bytes) else {
            return Err(Error::message("a cover has to be a PNG or JPEG picture"));
        };
        files::write_atomic(&self.cover_path(book_id, kind)?, &bytes)?;
        for other in [ImageKind::Png, ImageKind::Jpeg].into_iter().filter(|other| *other != kind) {
            let old = self.cover_path(book_id, other)?;
            if old.is_file() {
                fs::remove_file(old)?;
            }
        }
        Ok(kind)
    }

    /// A book's cover, when it has one. The file came with the project, so it
    /// is checked as a new one is: a picture of a kind a cover can be, and
    /// not too large.
    pub fn book_cover(&self, book_id: Id) -> Result<Option<Vec<u8>>> {
        for kind in [ImageKind::Png, ImageKind::Jpeg] {
            let path = self.cover_path(book_id, kind)?;
            let Ok(metadata) = fs::metadata(&path) else {
                continue;
            };
            if !metadata.is_file() || metadata.len() > COVER_LIMIT {
                continue;
            }
            let bytes = fs::read(&path)?;
            if ImageKind::of(&bytes) == Some(kind) {
                return Ok(Some(bytes));
            }
        }
        Ok(None)
    }

    /// Whether a book has a cover file, without reading it: for showing so.
    pub fn has_book_cover(&self, book_id: Id) -> bool {
        [ImageKind::Png, ImageKind::Jpeg]
            .into_iter()
            .any(|kind| self.cover_path(book_id, kind).is_ok_and(|path| path.is_file()))
    }

    pub fn remove_book_cover(&self, book_id: Id) -> Result<()> {
        for kind in [ImageKind::Png, ImageKind::Jpeg] {
            let path = self.cover_path(book_id, kind)?;
            if path.is_file() {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }

    /// Covers are kept beside research files, where git keeps files as they
    /// are, named after the book so a series has one each.
    fn cover_path(&self, book_id: Id, kind: ImageKind) -> Result<PathBuf> {
        files::inside(&self.root, "book cover", &format!("attachments/covers/{book_id}.{}", kind.extension()))
    }

    pub fn delete_node(&self, id: Id) -> Result<()> {
        self.conn
            .execute(
                "DELETE FROM binder_nodes WHERE id = ?1",
                params![id.to_string()],
            )
            .map_err(sqlite)?;
        Ok(())
    }

    pub(crate) fn delete_document_cached(&self, id: Id) -> Result<()> {
        self.conn
            .execute(
                "DELETE FROM snapshots WHERE document_id = ?1",
                params![id.to_string()],
            )
            .map_err(sqlite)?;
        self.conn
            .execute(
                "DELETE FROM tracking_baselines WHERE document_id = ?1",
                params![id.to_string()],
            )
            .map_err(sqlite)?;
        self.conn
            .execute(
                "DELETE FROM documents WHERE id = ?1",
                params![id.to_string()],
            )
            .map_err(sqlite)?;
        Ok(())
    }

    pub fn load_document(&self, id: Id) -> Result<Document> {
        let json: Option<String> = self
            .conn
            .query_row(
                "SELECT content_json FROM documents WHERE id = ?1",
                params![id.to_string()],
                |row| row.get(0),
            )
            .optional()
            .map_err(sqlite)?;
        match json {
            Some(json) => Document::from_json(&json).map_err(|err| Error::message(err.to_string())),
            None => Err(Error::DocumentNotFound(id.to_string())),
        }
    }

    pub fn load_all_documents(&self) -> Result<Vec<Document>> {
        let mut stmt = self
            .conn
            .prepare("SELECT content_json FROM documents")
            .map_err(sqlite)?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(sqlite)?;
        let mut documents = Vec::new();
        for json in rows {
            let json = json.map_err(sqlite)?;
            documents.push(Document::from_json(&json).map_err(|err| Error::message(err.to_string()))?);
        }
        Ok(documents)
    }

    pub fn load_or_create_document(&self, id: Id) -> Result<Document> {
        match self.load_document(id) {
            Ok(doc) => Ok(doc),
            Err(Error::DocumentNotFound(_)) => {
                let doc = Document::new(id);
                self.save_document(&doc)?;
                Ok(doc)
            }
            Err(err) => Err(err),
        }
    }

    pub(crate) fn save_document_cached(&self, document: &Document) -> Result<()> {
        let json = document
            .to_json()
            .map_err(|err| Error::message(err.to_string()))?;
        let tx = self.conn.unchecked_transaction().map_err(sqlite)?;
        tx.execute(
            "INSERT INTO documents (id, content_json, word_count, char_count, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
                content_json=excluded.content_json,
                word_count=excluded.word_count,
                char_count=excluded.char_count,
                updated_at=excluded.updated_at",
            params![
                document.id.to_string(),
                json,
                document.word_count() as i64,
                document.char_count() as i64,
                document.updated_at.to_rfc3339(),
                document.updated_at.to_rfc3339(),
            ],
        )
        .map_err(sqlite)?;
        tx.commit().map_err(sqlite)?;
        Ok(())
    }

    pub fn snapshot_document(&self, document: &Document, label: &str) -> Result<Id> {
        let id = Id::new();
        let json = document
            .to_json()
            .map_err(|err| Error::message(err.to_string()))?;
        self.conn
            .execute(
                "INSERT INTO snapshots (id, document_id, content_json, created_at, label)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    id.to_string(),
                    document.id.to_string(),
                    json,
                    Timestamp::now().to_rfc3339(),
                    label
                ],
            )
            .map_err(sqlite)?;
        Ok(id)
    }

    pub fn backup(&self) -> Result<PathBuf> {
        let stamp = Timestamp::now()
            .to_rfc3339()
            .replace(':', "-")
            .replace('+', "_");
        let folder = self.backups_dir();
        fs::create_dir_all(&folder)?;
        let dest = folder.join(format!("project-{stamp}.sqlite"));
        let mut dest_conn = Connection::open(&dest).map_err(sqlite)?;
        let backup = rusqlite::backup::Backup::new(&self.conn, &mut dest_conn).map_err(sqlite)?;
        backup
            .run_to_completion(5, std::time::Duration::from_millis(25), None)
            .map_err(sqlite)?;
        Ok(dest)
    }

    /// Every document's word count, in one query, for a count that sums
    /// many of them.
    pub fn document_word_counts(&self) -> HashMap<Id, u32> {
        let mut counts = HashMap::new();
        let Ok(mut statement) = self.conn.prepare("SELECT id, word_count FROM documents") else {
            return counts;
        };
        let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)));
        if let Ok(rows) = rows {
            for (id, words) in rows.flatten() {
                if let Ok(id) = id.parse() {
                    counts.insert(id, words.max(0) as u32);
                }
            }
        }
        counts
    }

    pub fn document_word_count(&self, id: Id) -> u32 {
        self.conn
            .query_row(
                "SELECT word_count FROM documents WHERE id = ?1",
                params![id.to_string()],
                |row| row.get::<_, i64>(0),
            )
            .ok()
            .unwrap_or(0) as u32
    }
}

pub(crate) fn open_connection(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path).map_err(sqlite)?;
    conn.pragma_update(None, "journal_mode", "WAL").map_err(sqlite)?;
    conn.pragma_update(None, "synchronous", "NORMAL").map_err(sqlite)?;
    conn.pragma_update(None, "foreign_keys", "ON").map_err(sqlite)?;
    Ok(conn)
}

/// The folder of note templates, in the project.
pub const TEMPLATES_DIR: &str = "templates";

pub(crate) fn row_to_node(row: &rusqlite::Row<'_>) -> BinderNode {
    let parent: Option<String> = row.get(1).unwrap_or(None);
    let document: Option<String> = row.get(5).unwrap_or(None);
    let deleted: Option<String> = row.get(10).unwrap_or(None);
    let kind_raw: String = row.get(2).unwrap_or_else(|_| "note".into());
    BinderNode {
        id: parse_id(&row.get::<_, String>(0).unwrap_or_default()),
        parent_id: parent.as_deref().map(parse_id),
        kind: NodeKind::parse(&kind_raw).unwrap_or(NodeKind::Note),
        title: row.get(3).unwrap_or_default(),
        sort_index: row.get(4).unwrap_or(0),
        document_id: document.as_deref().map(parse_id),
        context: row.get(6).unwrap_or_default(),
        label: row.get(7).unwrap_or_default(),
        status: row.get(8).unwrap_or_default(),
        color: row.get(9).unwrap_or_default(),
        // Older caches have no keywords column, and read as none.
        keywords: row
            .get::<_, String>(14)
            .ok()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default(),
        // Older caches have no such column either, and compile everything.
        left_out: row.get(15).unwrap_or(false),
        footnotes: row.get(16).unwrap_or(false),
        links: row
            .get::<_, String>(17)
            .ok()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default(),
        aliases: row
            .get::<_, String>(18)
            .ok()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default(),
        deleted_at: deleted.as_deref().and_then(|value| Timestamp::parse(value).ok()),
        restore_parent_id: row
            .get::<_, Option<String>>(13)
            .ok()
            .flatten()
            .as_deref()
            .map(parse_id),
        created_at: parse_ts(&row.get::<_, String>(11).unwrap_or_default()),
        updated_at: parse_ts(&row.get::<_, String>(12).unwrap_or_default()),
    }
}

fn parse_id(value: &str) -> Id {
    value.parse().unwrap_or_else(|_| Id::nil())
}

fn parse_ts(value: &str) -> Timestamp {
    Timestamp::parse(value).unwrap_or_else(|_| Timestamp::now())
}

pub(crate) fn sqlite(err: rusqlite::Error) -> Error {
    Error::message(err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn create_open_and_round_trip_scene() {
        let dir = env::temp_dir().join(format!("ws-test-{}", Id::new()));
        let store = ProjectStore::create(&dir, "Test Novel").unwrap();
        let tree = store.load_binder().unwrap();
        let scene = tree
            .nodes
            .iter()
            .find(|node| node.kind == NodeKind::Scene)
            .unwrap();
        let doc_id = scene.document_id.unwrap();
        let mut document = store.load_document(doc_id).unwrap();
        document.replace_plain_text("She opened the door.");
        store.save_document(&document).unwrap();

        let reopened = ProjectStore::open(&dir).unwrap();
        let loaded = reopened.load_document(doc_id).unwrap();
        assert_eq!(loaded.to_plain_text(), "She opened the door.");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn snapshot_restore_replaces_document_and_keeps_pre_restore_copy() {
        let dir = env::temp_dir().join(format!("ws-snap-{}", Id::new()));
        let store = ProjectStore::create(&dir, "Snap Novel").unwrap();
        let tree = store.load_binder().unwrap();
        let doc_id = tree
            .nodes
            .iter()
            .find(|node| node.kind == NodeKind::Scene)
            .and_then(|node| node.document_id)
            .unwrap();

        let mut document = store.load_document(doc_id).unwrap();
        document.replace_plain_text("Original scene.");
        store.save_document(&document).unwrap();
        let snap = store.snapshot_document(&document, "keep").unwrap();

        document.replace_plain_text("Changed scene.");
        store.save_document(&document).unwrap();

        let restored = store.restore_snapshot(snap).unwrap();
        assert_eq!(restored.to_plain_text(), "Original scene.");
        assert_eq!(
            store.load_document(doc_id).unwrap().to_plain_text(),
            "Original scene."
        );
        let snaps = store.list_snapshots(doc_id).unwrap();
        assert!(snaps.iter().any(|item| item.label == "pre-restore"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn loading_a_snapshot_leaves_the_live_document_alone() {
        let dir = env::temp_dir().join(format!("ws-snapload-{}", Id::new()));
        let store = ProjectStore::create(&dir, "Compare Novel").unwrap();
        let tree = store.load_binder().unwrap();
        let doc_id = tree
            .nodes
            .iter()
            .find(|node| node.kind == NodeKind::Scene)
            .and_then(|node| node.document_id)
            .unwrap();

        let mut document = store.load_document(doc_id).unwrap();
        document.replace_plain_text("Original scene.");
        store.save_document(&document).unwrap();
        let snap = store.snapshot_document(&document, "keep").unwrap();
        document.replace_plain_text("Changed scene.");
        store.save_document(&document).unwrap();

        let held = store.load_snapshot(snap).unwrap();
        assert_eq!(held.id, doc_id);
        assert_eq!(held.to_plain_text(), "Original scene.");
        assert_eq!(
            store.load_document(doc_id).unwrap().to_plain_text(),
            "Changed scene."
        );
        assert_eq!(store.list_snapshots(doc_id).unwrap().len(), 1);
        assert!(store.load_snapshot(Id::new()).is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn tracking_baseline_is_kept_replaced_and_dropped_with_its_document() {
        let dir = env::temp_dir().join(format!("ws-track-{}", Id::new()));
        let store = ProjectStore::create(&dir, "Tracked Novel").unwrap();
        let doc_id = store
            .load_binder()
            .unwrap()
            .nodes
            .iter()
            .find(|node| node.kind == NodeKind::Scene)
            .and_then(|node| node.document_id)
            .unwrap();
        assert!(store.load_tracking_baseline(doc_id).unwrap().is_none());

        let mut document = store.load_document(doc_id).unwrap();
        document.replace_plain_text("First draft.");
        store.save_tracking_baseline(&document).unwrap();
        let (baseline, started) = store.load_tracking_baseline(doc_id).unwrap().unwrap();
        assert_eq!(baseline.to_plain_text(), "First draft.");

        document.replace_plain_text("Second draft.");
        store.save_tracking_baseline(&document).unwrap();
        let reopened = ProjectStore::open(&dir).unwrap();
        let (baseline, kept) = reopened.load_tracking_baseline(doc_id).unwrap().unwrap();
        assert_eq!(baseline.to_plain_text(), "Second draft.");
        assert_eq!(kept, started);

        reopened.stop_tracking(doc_id).unwrap();
        assert!(reopened.load_tracking_baseline(doc_id).unwrap().is_none());
        reopened.save_tracking_baseline(&document).unwrap();
        reopened.delete_document(doc_id).unwrap();
        assert!(reopened.load_tracking_baseline(doc_id).unwrap().is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn backup_restore_reloads_earlier_project_state() {
        let dir = env::temp_dir().join(format!("ws-bak-{}", Id::new()));
        let mut store = ProjectStore::create(&dir, "Backup Novel").unwrap();
        let tree = store.load_binder().unwrap();
        let doc_id = tree
            .nodes
            .iter()
            .find(|node| node.kind == NodeKind::Scene)
            .and_then(|node| node.document_id)
            .unwrap();

        let mut document = store.load_document(doc_id).unwrap();
        document.replace_plain_text("Version one.");
        store.save_document(&document).unwrap();
        let backup = store.backup().unwrap();

        document.replace_plain_text("Version two.");
        store.save_document(&document).unwrap();
        assert_eq!(
            store.load_document(doc_id).unwrap().to_plain_text(),
            "Version two."
        );

        store.restore_backup(&backup).unwrap();
        assert_eq!(
            store.load_document(doc_id).unwrap().to_plain_text(),
            "Version one."
        );
        assert!(!store.list_backups().unwrap().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_book_cover_is_a_picture_kept_in_the_project_one_to_a_book() {
        let dir = env::temp_dir().join(format!("ws-cover-{}", Id::new()));
        let store = ProjectStore::create(&dir, "Covered Novel").unwrap();
        let book = Id::new();
        let other_book = Id::new();
        let picture = |name: &str, bytes: &[u8]| {
            let path = env::temp_dir().join(format!("ws-{name}-{}", Id::new()));
            fs::write(&path, bytes).unwrap();
            path
        };
        let png = picture("cover.png", b"\x89PNG\r\n\x1a\npicture");
        let jpeg = picture("cover.jpg", &[0xFF, 0xD8, 0xFF, 0xE0, 1, 2]);
        let named_png = picture("fake.png", b"<svg onload=alert(1)>");

        assert_eq!(store.book_cover(book).unwrap(), None);
        assert_eq!(store.set_book_cover(book, &png).unwrap(), ImageKind::Png);
        assert!(dir.join("attachments").join("covers").join(format!("{book}.png")).is_file());
        assert_eq!(store.book_cover(other_book).unwrap(), None, "a cover is one book's");
        // A JPEG in its place leaves one cover, not two.
        store.set_book_cover(book, &jpeg).unwrap();
        assert_eq!(store.book_cover(book).unwrap().unwrap()[..3], [0xFF, 0xD8, 0xFF]);
        assert!(!dir.join("attachments").join("covers").join(format!("{book}.png")).exists());
        // A file named like a picture that is not one is refused, and the cover stays.
        let refused = store.set_book_cover(book, &named_png).unwrap_err().to_string();
        assert!(refused.contains("PNG or JPEG"), "{refused}");
        assert!(store.book_cover(book).unwrap().is_some());
        // A file that came with the project as a cover but is not a picture is not used.
        fs::write(dir.join("attachments").join("covers").join(format!("{other_book}.png")), b"<html>").unwrap();
        assert_eq!(store.book_cover(other_book).unwrap(), None);
        store.remove_book_cover(book).unwrap();
        assert_eq!(store.book_cover(book).unwrap(), None);
        for path in [png, jpeg, named_png] {
            let _ = fs::remove_file(path);
        }
        let _ = fs::remove_dir_all(dir);
    }

}
