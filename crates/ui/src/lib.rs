#![allow(non_snake_case)]

#[cfg(test)]
mod contrast;
mod fonts;
mod mindmap;
mod pictures;
mod sample;
mod shortcuts;
mod state;
mod studio;

pub use pictures::{picture, PICTURE_SCHEME};
pub use sample::place_sample_on_first_run;
pub use studio::App;
pub use state::{StudioState, WorkspaceMode};
