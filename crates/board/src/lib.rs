//! The board itself: state, the model's operations, layout, pen strokes and the layout check.
//! Pure logic with no UI, audio or network, so every other crate can build on it.

pub mod board_layout;
pub mod check;
pub mod compose;
pub mod follow;
pub mod formula;
pub mod glyphs;
pub mod graph;
pub mod hand;
pub mod hands;
pub mod identity;
pub mod spoken;
pub mod speaker_head;
pub mod icons;
pub mod names;
pub mod pen;
pub mod spans;
pub mod speakers;
pub mod steps;
pub mod sugiyama;
pub mod tidy;
pub mod trace;
