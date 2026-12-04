//! Shared primitives used by every Homestead crate.
//!
//! The UI must never own these types. Persistence, sync, and export all speak
//! this language so manuscript data stays independent of the interface.

mod autosave;
mod error;
mod event;
mod id;
mod image;
mod time;

pub use autosave::{autosave_due, autosave_wait};
pub use error::{Error, Result};
pub use event::StudioEvent;
pub use id::{Id, NodeId};
pub use image::ImageKind;
pub use time::{days_between, local_day, local_year, Timestamp};

/// Current on-disk project format. A change to it is described in
/// `documentation/PROJECT_FORMAT.md`; an older format is refused, not converted.
pub const PROJECT_FORMAT_VERSION: u32 = 5;

/// Marker filename stored beside the SQLite database.
pub const PROJECT_FORMAT_FILE: &str = "FORMAT";

/// SQLite database filename of a format 1 project. A format 2 project keeps
/// its files as the project and a SQLite cache under `.local/`.
pub const PROJECT_DB_FILE: &str = "project.sqlite";

/// Human-readable product name.
pub const PRODUCT_NAME: &str = "Homestead";
