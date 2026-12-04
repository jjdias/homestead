//! The open project's pictures, served to the page by the window's own
//! scheme, and its PDF files, for the page beside. Only a file inside the
//! project folder, and only a PNG or JPEG picture or a PDF, by what is in it
//! rather than by its name.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The window's scheme for the project's pictures.
pub const PICTURE_SCHEME: &str = "wsimage";

/// The address the page puts a picture's path after. WebView2 on Windows
/// serves a custom scheme as `http://<scheme>.<host>/`; WebKitGTK as is.
pub const PICTURE_BASE: &str = if cfg!(windows) { "http://wsimage.pictures/" } else { "wsimage://pictures/" };

/// The open project's folder, for the window's scheme, which the program
/// sets as a project opens.
static ROOT: Mutex<Option<PathBuf>> = Mutex::new(None);

pub(crate) fn set_root(root: Option<PathBuf>) {
    if let Ok(mut held) = ROOT.lock() {
        *held = root;
    }
}

/// The picture the page asks for, by the path of its address, with its
/// media type, from the open project.
pub fn picture(uri_path: &str) -> Option<(Vec<u8>, &'static str)> {
    let root = ROOT.lock().ok()?.clone()?;
    picture_in(&root, uri_path)
}

fn picture_in(root: &Path, uri_path: &str) -> Option<(Vec<u8>, &'static str)> {
    // Decoded first, so that an encoded `..` is checked as one.
    let path = percent_decoded(uri_path.trim_start_matches('/'))?;
    // The web view resolved `../` against the project's root, so what it
    // asks for holds no `..` at all; one that does is a way out.
    if path.split(['/', '\\']).any(|part| part == "..") {
        return None;
    }
    let path = homestead_document::project_path(&path)?;
    let bytes = std::fs::read(root.join(path)).ok()?;
    let kind = match homestead_core::ImageKind::of(&bytes) {
        Some(kind) => kind.media_type(),
        None if bytes.starts_with(b"%PDF-") => "application/pdf",
        None => return None,
    };
    Some((bytes, kind))
}

/// The bytes of base64 text, as the page sends a picture, or none when it
/// is not base64.
pub(crate) fn from_base64(text: &str) -> Option<Vec<u8>> {
    let value = |ch: u8| match ch {
        b'A'..=b'Z' => Some(ch - b'A'),
        b'a'..=b'z' => Some(ch - b'a' + 26),
        b'0'..=b'9' => Some(ch - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let text = text.trim().trim_end_matches('=');
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut bits: u32 = 0;
    let mut held = 0;
    for ch in text.bytes() {
        bits = (bits << 6) | u32::from(value(ch)?);
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
        }
    }
    Some(out)
}

/// An address's path with its `%xx` escapes undone, or none when one is
/// broken or the result is not text.
fn percent_decoded(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = std::str::from_utf8(bytes.get(at + 1..at + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture inside the project is served, by its address with spaces
    /// encoded; nothing outside it, and nothing that is not a picture
    /// whatever its name says.
    #[test]
    fn only_the_projects_pictures_are_served() {
        let root = std::env::temp_dir().join(format!("ws-pictures-{}", homestead_core::Id::new()));
        std::fs::create_dir_all(root.join("attachments")).unwrap();
        std::fs::write(root.join("attachments").join("the quay.png"), b"\x89PNG\r\n\x1a\nquay").unwrap();
        std::fs::write(root.join("attachments").join("loft.jpg"), [0xFF, 0xD8, 0xFF, 0xE0, 1]).unwrap();
        std::fs::write(root.join("attachments").join("fake.png"), b"<svg onload=alert(1)>").unwrap();
        std::fs::write(root.with_extension("png"), b"\x89PNG\r\n\x1a\noutside").unwrap();

        let (bytes, kind) = picture_in(&root, "/attachments/the%20quay.png").expect("a picture in the project");
        assert!(bytes.ends_with(b"quay") && kind == "image/png");
        assert_eq!(picture_in(&root, "/attachments/loft.jpg").map(|(_, kind)| kind), Some("image/jpeg"));
        assert!(picture_in(&root, "/attachments/fake.png").is_none(), "named a picture, but not one");
        let outside = format!("/../{}", root.with_extension("png").file_name().unwrap().to_string_lossy());
        assert!(picture_in(&root, &outside).is_none(), "outside the project");
        assert!(picture_in(&root, "/attachments/%2e%2e/%2e%2e/x.png").is_none(), "nor by an encoded way out");
        assert!(picture_in(&root, "/attachments/missing.png").is_none());
        std::fs::write(root.join("attachments").join("log.pdf"), b"%PDF-1.7\nlog").unwrap();
        std::fs::write(root.join("attachments").join("notes.txt"), b"plain").unwrap();
        assert_eq!(picture_in(&root, "/attachments/log.pdf").map(|(_, kind)| kind), Some("application/pdf"), "a PDF, for the page beside");
        assert!(picture_in(&root, "/attachments/notes.txt").is_none(), "nothing else");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_file(root.with_extension("png"));
    }
}
