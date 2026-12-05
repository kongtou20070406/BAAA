# ADR-0019：回放场景由引擎整理，查看器同时用于比赛记录和独立的 BA-Replay

- 状态：已采纳
- 日期：2026-12-03
- 相关：[ADR-0003](0003-workspace-layout.md)、[ADR-0004](0004-state-ownership.md)、[ADR-0018](0018-replay-renderer.md)、[比赛记录中的对局回放](../planning/match-replay.md)、[回放场景一致性实测](../validation/replay-scene-parity.md)

## 背景

ADR-0018 的渲染器此前只在预览页里运行。预览页读取的场景文件由 Python 脚本 `tools/replay-maps/export_match.py` 从回放压缩包导出，地图资源由另一组 Python 脚本导出到 `.local/`。两者都不随应用分发。

这一轮有两个目标：

- 比赛记录页已经有「对局回放」的位置，要在这里直接播放本场回放，页面其余部分不变。
- 回放查看器另外做成一个公开的网页，玩家不装 BAX 也能看自己下载的回放。

## 决定

- **场景在 Rust 一侧整理。** 新增 `bax-engine::replay_scene`，把回放压缩包整理成查看器的场景文件（`ReplaySceneFile`，类型由 ts-rs 生成）。规则从 `export_match.py` 移植：时钟对齐、轨迹压缩、导弹与开火、搭载时段、目标区易手。单位名按战报的改型选项取（`variants.rs`）。应用通过 `replay_scene` 命令按比赛号读取已归档的回放。命令行 `bax replay-scene` 用同一份代码导出 JSON，供预览页和真实数据检查使用。`export_match.py` 删除。前端只持有播放位置、镜头和选中项（ADR-0004）。
- **查看器是一个不依赖框架的类。** `src/replay/viewer.ts` 的 `ReplayViewer` 建出画面、画面上的读数和时间轴，侧栏由调用方自己做。比赛记录页用 `MatchReplayView.vue` 包一层，不带侧栏，观察者跟随战报的当前视角，按需加载。
- **地图资源打进安装包。** `tools/replay-maps/pack_maps.py` 把导出的地图整理成 `public/replay-maps/`，共 22 张图、约 14.6 MB。每张图有底图、30 米间距的高度网格、地表分类和目标区布局；Airbase 另有建筑与地物的 GLB。没有 GLB 的地图用高度网格和底图生成高度场。资源随前端静态文件分发，打开回放时才读取。
- **单位与弹药表内置在引擎里。** `scripts/import-replay-tables.mjs` 由 BA-Units 生成 `crates/bax-engine/src/replay-tables.json`，约 41 KB，弹种分类在生成时算好。
- **独立查看器是另一个仓库。** BA-Replay（`JohnJinHM/BA-Replay`）是部署在 GitHub Pages 的静态页面，右侧栏导入回放压缩包。它的渲染器、地图资源和数据表由同步脚本从 BAX 整目录复制，BAX 是唯一来源。浏览器里没有 Rust，所以导入在 Web Worker 里用 TypeScript 实现，规则与 `replay_scene.rs` 逐条对应，两边的测试共用同一份虚构对局和期望值。
- **CSP 允许读取地图资源。** 地图文件用 fetch 读取，`connect-src` 加 `'self'`。读取 GLB 时 three.js 把内嵌贴图转成 blob URL 再取回，所以 `img-src` 和 `connect-src` 还要加 `blob:`。

## 后果

- 安装包增加约 15 MB 地图资源。查看器的前端分块约 747 KB（gzip 约 200 KB），只在打开有回放的比赛时加载。
- 回放格式 1 的解码有 Rust、TypeScript 两份实现，改规则时两边一起改。对四场真实对局，两边的输出逐字节相同，见[一致性实测](../validation/replay-scene-parity.md)。
- 渲染器的改动先在 BAX 里做，在应用和预览页里验过，再同步到 BA-Replay。BA-Replay 不直接改 `src/replay/`。`src/replay/` 里不能引用 BAX 的其他前端代码，兵种类型除外：同步脚本会把它替换成 BA-Replay 自己的定义。
- 地图资源和数据表取自游戏文件，权利归原权利人，不在 MIT 许可范围内（NOTICE.md）。BA-Replay 公开发布时同样适用。
- 预览页改读 `public/replay-maps/` 的打包资源，不再依赖本机 `.local/replay-maps/`。真实对局的场景仍只放在 `.local/replay-scenes/`。

## 备选方案

- **在前端解析回放。** 应用里也用 TypeScript 解码，只维护一份实现。但回放解析是业务数据，ADR-0004 要求放在 Rust 一侧。应用已经能在 Rust 里打开、校验和归档回放，再把文件交给前端解码，等于两边各读一遍。
- **BA-Replay 用 git 子模块或 npm 包引用渲染器。** 子模块让两个仓库的提交互相牵连。npm 包要单独发布和定版本，而渲染器只有这两个使用方。整目录复制加同步脚本最简单，BA-Replay 里看到的就是部署的代码。
- **应用从网上按需下载地图。** 安装包变小，但离线时看不了回放，还要给 CSP 和更新流程加一个外部来源。
- **保留 Python 导出脚本给预览页用。** 那样会有三份解码实现。命令行工具复用引擎代码，导出的场景与应用里看到的完全一致。
