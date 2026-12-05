//! Windows 登录启动项是自动启动选项的唯一来源。它同时记录所选程序和数据目录。
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, ErrorKind};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE};

use crate::win32;

pub const GAME_STARTED: &str = "--game-started";
pub const POLL: Duration = Duration::from_secs(2);
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "BAAA.GameWatch";

#[derive(Debug)]
pub struct Registration {
    watcher: PathBuf,
    dir: PathBuf,
}

impl Registration {
    pub fn new(dir: &Path) -> io::Result<Self> {
        Ok(Self {
            watcher: std::env::current_exe()?.with_file_name("baaa-game-watch.exe"),
            dir: std::path::absolute(dir)?,
        })
    }

    fn command(&self) -> String {
        // 根目录等以反斜杠结尾的参数，结束引号前需要将反斜杠加倍。
        let dir = self.dir.display().to_string();
        let trailing = dir.len() - dir.trim_end_matches('\\').len();
        format!(
            "\"{}\" \"{}{}\"",
            self.watcher.display(),
            dir,
            "\\".repeat(trailing)
        )
    }

    fn registered_command(&self) -> io::Result<Option<String>> {
        let current = RegKey::predef(HKEY_CURRENT_USER);
        match current
            .open_subkey_with_flags(RUN_KEY, KEY_QUERY_VALUE)
            .and_then(|key| key.get_value(VALUE))
        {
            Ok(value) => Ok(Some(value)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn enabled(&self) -> io::Result<bool> {
        Ok(self.registered_command()?.as_deref() == Some(&self.command()))
    }

    pub fn launch_watcher(&self) -> io::Result<()> {
        Command::new(&self.watcher)
            .arg(&self.dir)
            .spawn()
            .map(|_| ())
    }

    pub fn set_enabled(&self, enabled: bool) -> io::Result<()> {
        let previous = self.registered_command()?;
        let command = self.command();
        let current = RegKey::predef(HKEY_CURRENT_USER);
        if !enabled {
            if previous.as_ref() == Some(&command) {
                current
                    .open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)?
                    .delete_value(VALUE)?;
            }
            return Ok(());
        }
        // Windows 注册表 Run 值支持远超 MAX_PATH 的命令行；这里按 2048 UTF-16 字符设安全上限，避免误伤中文目录与便携路径。
        if command.encode_utf16().count() >= 2048 {
            return Err(io::Error::other(
                "登录启动项命令行过长，请缩短程序或数据目录路径",
            ));
        }
        let (key, _) = current.create_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)?;
        key.set_value(VALUE, &command)?;
        if let Err(error) = self.launch_watcher() {
            match previous {
                Some(previous) => key.set_value(VALUE, &previous)?,
                None => key.delete_value(VALUE)?,
            }
            return Err(error);
        }
        Ok(())
    }
}

pub fn watch(dir: &Path) -> io::Result<()> {
    let registration = Registration::new(dir)?;
    let mut hash = DefaultHasher::new();
    registration.command().hash(&mut hash);
    let Some(_unique) =
        win32::single_watcher(&format!(r"Local\BAAA.GameWatch.{:016x}", hash.finish()))?
    else {
        return Ok(());
    };
    let app = registration.watcher.with_file_name("baaa-app.exe");
    let mut handled = false;
    while registration.enabled()? {
        if let Ok(running) = win32::running_apps() {
            handled = handle_launch(running, handled, || {
                Command::new(&app)
                    .arg(GAME_STARTED)
                    .env("BAAA_DATA_DIR", &registration.dir)
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()
                    .is_ok()
            });
        }
        std::thread::sleep(POLL);
    }
    Ok(())
}

/// 已经处理过本次游戏启动后，即使用户手动退出 BAX，也等下次游戏启动。
fn handle_launch(
    running: win32::RunningApps,
    handled: bool,
    launch: impl FnOnce() -> bool,
) -> bool {
    running.game && (handled || running.bax || launch())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win32::RunningApps;

    #[test]
    fn launches_once_per_game_and_retries_a_failed_spawn() {
        let mut handled = false;
        let mut attempts = 0;
        for (game, bax, launch_ok, expected_attempts) in [
            (false, false, true, 0),
            (true, true, true, 0),
            (true, false, true, 0),
            (false, false, true, 0),
            (true, false, false, 1),
            (true, false, true, 2),
            (true, false, true, 2),
            (false, false, true, 2),
            (true, false, true, 3),
        ] {
            handled = handle_launch(RunningApps { game, bax }, handled, || {
                attempts += 1;
                launch_ok
            });
            assert_eq!(attempts, expected_attempts);
        }
    }
}
