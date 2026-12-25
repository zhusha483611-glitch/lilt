//! Reusable presentation pieces for the Netease pages.
//!
//! These components deliberately receive domain snapshots and callbacks.  The
//! page layer never performs an HTTP request itself; the route owner can wire
//! the callbacks to `NeteaseAuth`/`NeteaseDomain` on native targets and expose
//! the same state contract on Web.

mod fm_controls;
mod login_modal;
mod mv_modal;
mod playlist_editor;

pub use fm_controls::FmControls;
pub use login_modal::{LoginGate, LoginModal, QrLoginPhase, QrLoginState, QrScannedUser};
pub use mv_modal::{MvModal, MvPlaybackState};
pub use playlist_editor::{PlaylistEditForm, PlaylistEditor};
