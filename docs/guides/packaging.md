# Windows 编译与打包

需要 Windows x64、PowerShell 7、Node.js 22、Rust 1.88、Visual Studio 2022 C++ 构建工具与 Windows SDK。

| 模式 | 命令 | 默认产物 |
|---|---|---|
| Dev | `./scripts/build.ps1 -Mode Dev` | `target/debug/bax-app.exe` |
| Portable | `./scripts/build.ps1 -Mode Portable` | `target/release/bundle/portable/BAX_<版本>_x64-portable.zip` |
| Installer | `./scripts/build.ps1 -Mode Installer` | `target/release/bundle/nsis/BAX_<版本>_x64-setup.exe` |

默认构建 Dev。独立 Debug 程序内置前端，复制时请一并复制同目录的 `bax-game-watch.exe`。可用 `CARGO_TARGET_DIR` 指定构建目录。脚本默认执行 `npm ci`，依赖与锁文件一致时可加 `-SkipNpmInstall`。

`scripts/build-installer.ps1` 也可构建安装包。签名发布使用 `-Mode Installer -SignUpdate`，详见[发布指南](releases.md)。

## Portable 使用方法

ZIP 内有一层版本目录，包含 `bax-app.exe`、`bax-game-watch.exe`、`start.cmd`、使用说明和许可证。解压到可写目录后，通过 **bax-app.exe** 或 **start.cmd** 启动，BAX 的数据库、设置和诊断日志写入启动器旁边的 `data/`。支持从其他工作目录启动，也支持包含空格、中文的解压路径。

便携包以 `bax.portable` 标记首次启动的数据目录。单独替换 EXE 后也会识别相邻的 `data/bax.db`。将数据库放在其他位置时，可显式设置 `BAX_DATA_DIR` 为该目录的绝对路径。ZIP 不包含已有用户数据；更新时退出 BAX，保留旧 `data/` 并复制到新版本目录。构建仅打包程序与资源，不扫描或覆盖用户解压后的目录。

目标电脑需要已安装 WebView2 Runtime，便携包不会自动补装；WebView2 自身缓存不保证随 `data/` 搬迁。便携版与安装版共用应用身份，切换前退出已运行的 BAX。

## 热更新开发

运行 `npx tauri dev` 可连接 Vite 开发服务器。需要双击运行的独立 Debug 程序时，执行 `./scripts/build.ps1 -Mode Dev`，将前端资源嵌入 EXE。

## 验证

```powershell
cargo test --workspace --locked --features bax-app/installed-updater
cargo clippy --workspace --all-targets --locked --features bax-app/installed-updater -- -D warnings
npm run test:ui
npm run build
```
