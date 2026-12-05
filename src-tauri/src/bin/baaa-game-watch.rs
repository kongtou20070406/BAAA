//! 登录时运行的轻量进程，只负责检测游戏并启动同目录的 BAX。
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    if let Some(dir) = std::env::args_os().nth(1) {
        let _ = bax_app::game_watch::watch(std::path::Path::new(&dir));
    }
}
