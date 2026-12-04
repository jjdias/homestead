//! Project structure: binder tree, settings, and node kinds.
//!
//! The binder is the source of truth for manuscript organization. Documents
//! are referenced by id and stored separately.

mod binder;
mod compile;
mod mindmap;
mod review;
mod settings;
mod writing;

pub use binder::{
    binder_color_hex, first_paragraph, keyword_covers, with_summary, normalize_binder_color, same_keyword, tidy_keyword, BinderColor, BinderNode,
    BinderTree, DropPlace, Keyword, KeywordQuery, KeywordRow, KeywordSort, NodeKind, SavedFilter, TrashSide, BINDER_COLORS,
};
pub use mindmap::{Idea, MapLine, MapPosition, MindMap};
pub use review::{tidy_filler, ReviewWords, FILLER, NOT_ADVERBS, REPEAT_SPAN, SMALL_WORDS};
pub use compile::{
    built_in_profile, built_in_profiles, BookProfile, CompileFormat, CompileProfile, HeadingStyle, LineSpacing, PageSetup, PageSize,
    BookLanguage, Matter, SceneSeparator,
    FONT_SIZE_RANGE, MARGIN_RANGE, PROFILE_LIMIT,
};
pub use settings::{
    drag_width, pace, BookSubtitle, BookWordGoal, Fade, FixedScroll, KeepPlace, MapShow, MarkdownOptions, NotesOrder, OpenPages, PageStyle, PanelChrome, PanelLayout, PanelWidths, ProjectSettings, ProseFont, SidebarSide,
    Pace, FIRST_LINE_INDENT_RANGE, LINE_HEIGHT_RANGE, LINE_LENGTH_RANGE, PARAGRAPH_SPACING_RANGE,
    SpellingSettings, Theme,
    INSPECTOR_WIDTH_DEFAULT, INSPECTOR_WIDTH_MAX, INSPECTOR_WIDTH_MIN, SIDEBAR_WIDTH_DEFAULT,
    SIDEBAR_WIDTH_MAX, SIDEBAR_WIDTH_MIN,
};
pub use writing::{format_elapsed, StoredSession, WritingLog};
pub use homestead_core::PROJECT_FORMAT_VERSION;

use serde::{Deserialize, Serialize};
use homestead_core::{Id, Timestamp};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectMeta {
    pub id: Id,
    pub format_version: u32,
    pub title: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub settings: ProjectSettings,
}

impl ProjectMeta {
    pub fn new(title: impl Into<String>) -> Self {
        let now = Timestamp::now();
        Self {
            id: Id::new(),
            format_version: PROJECT_FORMAT_VERSION,
            title: title.into(),
            created_at: now,
            updated_at: now,
            settings: ProjectSettings::default(),
        }
    }

    pub fn touch(&mut self) {
        self.updated_at = Timestamp::now();
    }
}
