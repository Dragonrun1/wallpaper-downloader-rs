//! Changing the desktop wallpaper: which picture, how often, on which screens.
//!
//! Nothing in here knows about the UI. `changer_tab` connects it to the
//! Changer tab, the same way `providers_tab` does for `providers`.

mod config;
mod engine;
mod images;
mod state;

pub use config::{ChangeOrder, ChangerConfig, IntervalUnit, MonitorMode};
pub use engine::{Engine, Outcome};
pub use state::State;

