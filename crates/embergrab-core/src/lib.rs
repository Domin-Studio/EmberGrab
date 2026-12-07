//! EmberGrab core: pure, synchronous, fully unit-tested logic shared by the
//! download engine and the desktop UI. No I/O lives here.

pub mod errors;
pub mod filename;
pub mod media;
pub mod planner;
pub mod settings;
pub mod sources;
pub mod units;
pub mod url_policy;
pub mod version;
pub mod ytdlp;
