#[cfg(feature = "account-sync")]
pub mod account_session;
#[cfg(feature = "ai")]
pub mod ai;
mod attachments;
pub mod backup;
pub mod bibliography;
mod library;
mod local_files;
pub mod metadata_sync;
pub mod metadata_transport;
mod model;
mod reader;
#[cfg(feature = "remote-sync")]
pub mod remote_profile;
pub mod research_matrix;
pub mod sync_devices;
pub mod zotero;

pub use library::{Library, LibraryError};
pub use model::*;
pub use reader::{Annotation, ReaderState, ReadingOffset};

#[cfg(feature = "desktop")]
mod desktop;
#[cfg(feature = "desktop")]
pub use desktop::run;
