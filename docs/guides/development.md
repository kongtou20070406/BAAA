# 开发指南

状态：生效 · 更新：2026-12-03

本文说明如何在本机构建、测试和运行 BAX。分支与提交约定见 [CONTRIBUTING.md](../../CONTRIBUTING.md)。

## 环境

| 工具 | 要求 | 说明 |
|---|---|---|
| Windows | 10 或 11 | 目标平台 |
| Rust | 1.88 或更新，`x86_64-pc-windows-msvc` | 工作区声明了 `rust-version = "1.88"` |
| MSVC 生成工具 | Visual Studio 2022 或 Build Tools，含“使用 C++ 的桌面开发” | 编译内置的 SQLite |
| rustfmt、clippy | `rustup component add rustfmt clippy` | 提交前检查 |

TLS 使用 Windows 自带的 SChannel，不需要安装 CMake、NASM 或 OpenSSL。

桌面应用另外需要：

| 工具 | 要求 | 说明 |
|---|---|---|
| Node.js | 22.12 或更新 | 前端构建（Vite 7 的要求） |
| npm | 随 Node.js 安装 | 依赖锁定在 `package-lock.json` |
| WebView2 运行时 | Windows 11 自带 | Windows 10 上安装包会自动下载 |

### 已知问题：全局的 CC 环境变量

如果系统里设置了 `CC`（例如直接指向 `cl.exe`），`cc` crate 会原样使用它，跳过 MSVC 环境探测，编译 SQLite 时报 `stdarg.h: no include path set`。仓库的 `.cargo/config.toml` 已经把 `CC` 置空，在仓库里构建不受影响；其他 Rust 项目遇到同样的错误时，删除这个全局变量即可。

### 依赖版本

本机工具链是 Rust 1.88，几个依赖因此停在旧一点的版本，升级工具链后可以一起放开（见 [ADR-0006](../adr/0006-frontend-stack.md)）：

- `rusqlite` 固定在 0.40：0.41 起要求 Rust 1.89。
- `tauri` 停在 2.11：2.12 起要求 Rust 1.90。前端的 `@tauri-apps/api` 与 `@tauri-apps/cli` 也要停在 2.11，Tauri 要求两边的次版本一致。
- TypeScript 停在 5.9，`vue-tsc` 对 7.0 的支持还没有验证。

## 常用命令

```powershell
cargo test --workspace                          # 全部测试
cargo clippy --workspace --all-targets          # 静态检查，提交前应当没有警告
cargo fmt --all                                 # 格式化
cargo build --release -p bax-cli                # 构建命令行工具 target\release\bax.exe
```

测试不访问网络，也不读本机的游戏日志。引擎的端到端测试在临时目录里写日志、用本地模拟服务器代替 BATrace。

## 桌面应用

```powershell
npm install                       # 第一次
npm run tauri dev                 # 开发：启动 Vite 并运行调试版，前端改动即时生效
pwsh -File scripts/build.ps1 -Mode Dev       # 独立 Debug EXE
pwsh -File scripts/build.ps1 -Mode Portable  # 便携 ZIP
pwsh -File scripts/build.ps1 -Mode Installer # NSIS 安装包
npm run typecheck                 # 前端类型检查
npm run bindings                  # Rust 一侧改了快照类型之后，重新生成 src/shared/bindings
```

`bax-app.exe --hidden` 启动时不显示悬浮窗，只有托盘图标。数据目录与命令行工具相同，也可以用 `BAX_DATA_DIR` 指定。

“设置 → 随游戏启动与退出”提供两个独立选项。自动启动会将同目录的 `bax-game-watch.exe` 注册到当前用户的 Windows 登录启动项，沿用当前数据目录。监听程序每两秒检查当前会话，每次游戏启动最多打开一次 BAX。自动退出会在观测到游戏进程结束时退出 BAX。

提供给用户直接运行的 Debug 版必须通过 `scripts/build.ps1 -Mode Dev` 构建。直接 `cargo build -p bax-app` 会生成依赖 `localhost:1420` 的开发程序；前端资源和独立启动要求见[打包指南](packaging.md#热更新开发)。

### 诊断日志

桌面应用把运行过程写进 `%LOCALAPPDATA%\BAX\diag\`，每次启动一个文件，开发版同时输出到终端。格式、档位和隐私规则见 [ADR-0007](../adr/0007-diagnostic-logging.md)。

| 想要 | 做法 |
|---|---|
| 停止记录 | 在设置的“诊断”中选“关闭”。下次启动也生效，已有日志仍可导出。 |
| 看请求、事件等细节 | 主窗口“设置·诊断”选“详细”，立即生效；或者用 `bax-app.exe --verbose` 启动 |
| 只看某个模块，或者开到 trace | `$env:BAX_LOG = "warn,bax_engine::session=trace"`，再启动；设了这个变量后界面上的档位不能改 |
| 跟踪正在写的文件 | `Get-Content -Wait -Encoding utf8 <文件>` |
| 只看一场比赛 | 在文件里搜索 `match_id=<比赛 ID>` |
| 发给别人 | 设置页“导出诊断包”，或 `bax diag export`；不要直接发送 `.log` 文件，里面有玩家 ID |

新增埋点时遵守这几条：玩家 ID 只放在 `player` 或 `self_player` 字段，比赛 ID 只放在 `match_id` 字段；不写玩家名称、卡组名、请求 URL 和游戏日志原文；字符串字段用 `%` 写出。引擎的 `diag_privacy` 测试会检查这些约定。

### 不开桌面应用预览界面

`dev/` 下的页面用 Tauri 官方的 `mockIPC` 冒充 Rust 一侧，喂给界面一份虚构的快照（`src/dev/fixture.ts`），用普通浏览器就能看：

```powershell
npx vite                          # 然后打开下面的地址
# http://localhost:1420/dev/overlay.html           悬浮窗（加 ?locked 看锁定状态，?collapsed 看收起状态）
# http://localhost:1420/dev/main.html?tab=reminders 主窗口，tab 可为 match、history、players、reminders、settings
# http://localhost:1420/dev/main.html?tab=history&match=8999927 战后分析（虚构战报）
# http://localhost:1420/dev/replay.html            回放画面与单位模型，见下
```

`dev/replay.html` 只预览回放渲染器（[回放画面](../reference/replay-visuals.md)），不接 `mockIPC`。地址参数：`?tab=models` 打开单位与射弹图鉴；`?scenario=lineup` 或 `stress` 换场景；`?theme=thermal` 换主题；`?t=42&paused` 停在第 42 秒；`?map=airbase` 读取本机 `.local/replay-maps/airbase/` 的导出地形，没有这份文件时退回程序地形。补充单位模型或建筑模型的流程和要准备的信息见[回放建模指南](replay-modeling.md)。

「实际对局」场景（`?match=<比赛号>`，可加 `&observer=<玩家 ID>` 换观察者）读取本机 `.local/replay-scenes/` 里导出的一场真实对局。这些文件含真实玩家名，只放在 `.local/`。用命令行工具导出，整理规则与应用里相同（`bax-engine` 的 `replay_scene`）：

```powershell
.\target\debug\bax.exe replay-scene <回放.zip>              # 默认写到 .local/replay-scenes/，并登记进其中的 index.json
```

地图从 `public/replay-maps/` 读取，`?map=<目录名>` 只看地图（如 `?map=airbase`）。

主窗口预览也能看嵌在比赛记录里的回放：`/dev/main.html?tab=history&localReplay` 用虚构对局（`src/dev/replay-demo-scene.ts`），再加 `&replayScene=<比赛号>` 改读 `.local/replay-scenes/` 里导出的那一场。

### 回放的地图资源与数据表

`public/replay-maps/` 和 `crates/bax-engine/src/replay-tables.json` 都是生成的，随代码入库。游戏更新了地图或单位时重新生成：

```powershell
$python = '.local/replay-map-env/Scripts/python.exe'   # 依赖见 tools/replay-maps/requirements.txt
$game = 'C:\Program Files (x86)\Steam\steamapps\common\broken_arrow'
& $python tools/replay-maps/export_maps.py --game $game --ba-units <BA-Units 目录> --out .local/replay-maps   # 底图、目标区、开局布局
& $python tools/replay-maps/export_terrain.py --game $game --out .local/replay-maps   # 地表分类与高度网格
& $python tools/replay-maps/export_airbase.py --game $game --out .local/replay-maps/airbase   # Airbase 的三维地形与建筑
& $python tools/replay-maps/export_buildings.py --game $game --out .local/replay-maps   # 其余正式地图的建筑和地物
& $python tools/replay-maps/pack_maps.py                                              # 打包成 public/replay-maps/
node scripts/import-replay-tables.mjs <BA-Units 的 output 目录>                       # 单位与弹药表
```

导出前确认游戏没有在运行。打包结果约 18.2 MB，进安装包；每张图的内容见[回放场景一致性实测](../validation/replay-scene-parity.md#地图资源包)。

单独导出 22 张分层 SVG 时，在 Python 环境安装 `rasterio shapely pillow`，运行 `tools/replay-maps/export_svg.py --maps public/replay-maps --out .local/map-svg`。这些文件用于制图与编辑，回放按每像素 3 米直接采样地表分类。

独立查看器 [BA-Replay](https://github.com/JohnJinHM/BA-Replay) 用同一份渲染器、地图和数据表。改完 `src/replay/`、`public/replay-maps/` 或数据表，并在这里验过之后，到 BA-Replay 里运行 `npm run sync` 同步过去（ADR-0019）。

这些页面不进发布包。改了快照结构时，`npm run typecheck` 会检查虚构快照是否还对得上。

## 命令行工具 bax

`bax` 直接使用各个库，用来在真实日志和真实接口上检查行为。它的输出里有其他玩家的名字和 ID，只在本机查看，不要贴到公开的地方。

| 命令 | 作用 |
|---|---|
| `bax logs find` | 显示自动找到的日志目录和全部候选位置 |
| `bax logs replay [文件] [--events]` | 回放一份日志（默认最新的一份），列出每场比赛的识别结果 |
| `bax logs replay --all [--tsv]` | 回放目录里全部日志，输出汇总；`--tsv` 每场比赛一行，用于和战报核对 |
| `bax logs watch` | 实时打印日志事件与对局状态变化 |
| `bax logs pregame [文件] [--all]` | 对照加载前玩家线索、跟踪器接收结果与正式名单，定位缺人来自日志还是状态合并 |
| `bax logs import [--recent N]` | 把历史日志里的比赛导入长期库，用于统计以前同场的次数 |
| `bax run [--json]` | 无界面运行引擎，打印每次状态变化（Ctrl+C 结束） |
| `bax api player <ID>` / `match <ID>` / `units` | 通过主源与 BATrace 查询，`--raw` 输出兼容响应（主源会进行字段转换） |
| `bax api sources` | 查询主源玩家资料、战报及 BATrace 补充接口的状态 |
| `bax api check-cache <原型缓存>` | 用原型 `elo_cache.sqlite` 里的真实响应检查数据模型，不联网 |
| `bax reports [--limit N]` | 最近比赛的战报获取情况：比赛结束后多久取到、试了几次、还在等的下一次时刻（验证 3）；只读，不升级长期库 |
| `bax diag path` | 显示诊断日志目录和其中的文件 |
| `bax diag export [--runs N] [--out 文件]` | 导出最近 N 次运行（默认 2）的诊断包，玩家 ID、比赛 ID 和用户名已替换 |
| `bax replay-scene <回放.zip> [--out 目录]` | 把一场回放整理成回放查看器的场景 JSON（默认 `.local/replay-scenes/`），并登记进目录里的 `index.json`；输出含真实玩家名 |

全局参数 `--data-dir` 指定数据目录；不指定时使用环境变量 `BAX_DATA_DIR`，再不指定则是 `%LOCALAPPDATA%\BAX`，与桌面应用相同。试验时建议指向一个临时目录，免得把试验数据混进日常使用的数据：

```powershell
.\target\release\bax.exe --data-dir .local\data logs import
.\target\release\bax.exe --data-dir .local\data run
```

`.local/` 不入库。库里的警告写到标准错误，用 `BAX_LOG` 或 `RUST_LOG` 调整详细程度，例如 `$env:BAX_LOG = "bax_engine=debug"`。全局参数 `--diag-file` 另外写一份与桌面应用相同格式的诊断日志，例如用 `bax run --diag-file` 复现问题时保留记录。

## 测试数据

- 测试和 `fixtures/` 只用虚构的玩家名、ID、卡组名和比赛编号。真实日志里抄出来的片段要先替换。
- 需要真实数据的检查（全量回放、原型缓存解析）通过命令行工具手动运行，结论写进 [validation/](../validation/README.md) 的记录，不进自动测试。
- `fixtures/` 下的文件按原始字节保存（见 `.gitattributes`），不要用会改写换行或编码的编辑器处理。

默认构建模式是 Dev。增量构建、数据目录、热更新和产物位置见 [打包指南](packaging.md)。Dev 只构建独立 Debug EXE，不会启动开发服务器。
