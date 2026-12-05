mod air;
mod app;
mod ar;
mod battle;
mod commands;
#[cfg(windows)]
pub mod game_watch;
mod hotkeys;
mod map_assets;
mod overlay;
mod placement;
mod snap;
mod tray;
mod updater;
#[cfg(windows)]
mod win32;

pub use app::run;
