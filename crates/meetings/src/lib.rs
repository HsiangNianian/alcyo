//! Keeping a meeting: the files on disk, and the live state a window edits.
//! Files stay compatible with the older app, and anything this version does not understand survives
//! a save untouched. Free-edit scenes are kept but cannot be edited, as free editing is gone.

pub mod edit;
mod inbox;
mod live;
mod store;

pub use inbox::{Inbox, Tucked};
pub use edit::{is_gone, is_held, shown, EditKind};
pub use live::{History, LineEdit, Live, Note, Snap, Spoken, ViewOnly, MIN_RECORDING_SECS, UNTITLED};
pub use store::{audio_path_in, decode_data_url, default_dir, new_id, import_failure, noted_sound_secs, speakers_of, Info, Loaded, Origin, PageImage, Store};
