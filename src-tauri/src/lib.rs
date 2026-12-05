mod air;
mod app;
mod battle;
mod commands;
#[cfg(windows)]
pub mod game_watch;
mod hotkeys;
mod overlay;
mod placement;
mod snap;
mod tray;
mod updater;
#[cfg(windows)]
mod win32;

pub use app::run;
