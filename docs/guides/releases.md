# GitHub 发布与应用更新

更新于 2026-12-02

## 使用者

正式安装版默认开启「设置 → 应用更新 → 自动更新」。启动后立即在后台检查公开 Release，驻留托盘时每六小时再查。网络失败后按一分钟、五分钟、十五分钟、一小时重试。发现新版后下载并验签，将完整安装包缓存在数据目录的 `updates` 中。

从托盘退出 BAX 或随游戏退出时，如果游戏已关闭且新版已就绪，BAX 再次核对签名和版本，静默安装并保持关闭。关主窗口会继续驻留托盘。如果下载还在进行，退出照常完成，下次启动会重新尝试下载。设置页可以立即安装并重启。等待室、加载、部署、对局和实时回放期间会暂缓。关闭自动更新会停止后台检查和退出安装，仍可手动检查、下载和安装。选项和缓存独立于玩家数据库，正式安装版遇到数据库结构过新时也能检查恢复更新。

旧安装版可按已有流程确认一次，随后使用新版逻辑。Full、Lite 和统一安装版共用现有更新清单及签名公钥。开发版和便携版启动时只检查版本，设置页标明构建类型并提供发布页入口。便携版更新保留原 `data` 目录。没有内置更新器的旧版需手动安装一次。

## Windows 升级验证

2026-12-02 使用独立应用标识、临时签名密钥、回环更新源和独立数据目录，在 Windows 上从测试安装包 0.3.7 覆盖升级到测试安装包 0.3.8。验证了断网后的缓存安装、失败后一分钟自动重试、开关跨重启保存、关闭主窗口继续驻留以及手动更新后重新启动。通过游戏监听器的启动参数模拟游戏已退出，更新完成后 BAX 保持关闭，原有测试战绩和设置均可读取。另用高于模拟客户端支持范围的数据库版本验证了恢复更新，安装后原结构版本和测试记录仍在。

## 签名配置

当前稳定版见 [GitHub Latest](https://github.com/JohnJinHM/BAX/releases/latest)。[0.3.4 发布验收](../validation/release-0.3.4.md)记录开局标签、玩家档案、分发包和公开更新入口的验证结果。历史记录见 [0.3.3](../validation/release-0.3.3.md)、[0.3.2](../validation/release-0.3.2.md)、[0.3.1](../validation/release-0.3.1.md)、[0.3.0](../validation/release-0.3.0.md)、[0.2.6](../validation/release-0.2.6.md)、[0.2.5](../validation/release-0.2.5.md)、[0.2.4](../validation/release-0.2.4.md)、[0.2.3](../validation/release-0.2.3.md)、[0.2.2](../validation/release-0.2.2.md)、[0.2.1](../validation/release-0.2.1.md) 与 [0.2.0](../validation/release-0.2.0.md)。

公钥已写入 `src-tauri/tauri.conf.json`。对应私钥在维护者本机仓库外的 `$HOME/.tauri/bax-updater.key`，不要提交到 Git。备份该文件；后续发布必须使用同一私钥，否则已有安装无法验证更新。

在仓库 Settings → Secrets and variables → Actions 配置：

| Secret | 内容 |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | 私钥文件完整内容，不是本机路径 |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | 私钥密码；本次私钥无密码，可不设 |

2026-11-19 已通过 GitHub CLI 配置签名 Secret，并在维护者本机仓库外备份现有密钥。无密码密钥不需要配置密码 Secret。

## 发布

1. 验收并合入 `main`。同步 Cargo workspace、Tauri 配置、package.json 和两份 lock 文件的版本号，整理 CHANGELOG。
2. 在该提交创建并推送附注标签 `vX.Y.Z`。工作流测试并构建 签名安装包及便携 ZIP。
3. 工作流用客户端内置公钥验证安装包，再生成 `latest.json`、SHA256SUMS 和**草稿** Release。构建或签名验证失败，都不进入草稿阶段。
4. 从草稿下载资产，核对校验和与更新清单；按当次约定的本机验收范围检查版本、运行资源与用户数据保留，并记录实际结果。0.2.1 的本机验收使用 Full，Lite 由 CI 完成测试、构建与签名验证。公开 Release 并设为最新后，客户端才会从 `/releases/latest/download/latest.json` 发现更新。预发布不用于稳定更新通道。

工作流也可手动运行，但必须选择与配置版本匹配的 tag。草稿已存在时创建步骤会报错；重试前先在 GitHub 处理旧草稿。不要覆盖已公开资产，应发布新版本。

## 本机签名构建

```powershell
$env:TAURI_SIGNING_PRIVATE_KEY = Join-Path $HOME '.tauri/bax-updater.key'
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ''
./scripts/build.ps1 -Mode Installer -SignUpdate -SkipNpmInstall
```

普通构建不需要私钥。`-SignUpdate` 只接受 Installer，缺少密钥或 `.sig` 则失败。将安装包及同名 `.sig` 放入暂存目录后：

```powershell
cargo run -p bax-app --example verify-update -- <安装包>
node scripts/release-manifest.mjs <暂存目录> <X.Y.Z> [版本说明文本文件]
```

清单使用 `windows-x86_64`。旧客户端使用的 `windows-x86_64-full`、`windows-x86_64-lite` 也指向同一安装包，内嵌签名内容，下载链接固定到对应 tag。依据 [Tauri updater](https://v2.tauri.app/plugin/updater/)，设计见 [ADR-0012](../adr/0012-signed-github-updates.md)。
