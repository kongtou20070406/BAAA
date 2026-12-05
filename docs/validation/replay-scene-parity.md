# 回放场景：三份实现的一致性与地图资源包

状态：通过 · 更新：2026-12-03

## 要回答的问题

[ADR-0019](../adr/0019-replay-in-app-and-ba-replay.md) 把回放场景的整理从 Python 导出脚本移进引擎（Rust），独立查看器 BA-Replay 又在浏览器里用 TypeScript 实现了一遍。这次确认四件事：

1. Rust 实现对真实对局的输出与原来的 Python 脚本一致，差异都有说得清的原因。
2. TypeScript 实现与 Rust 实现的输出完全相同。
3. 地图资源包里给高度场用的高度网格与 Airbase 的三维地形吻合。
4. 应用的 CSP 放开之后查看器能载入地图和 GLB 地形，打包结果的大小可以接受。

## 环境

| 项目 | 值 |
|---|---|
| 日期 | 2026-12-02 至 2026-12-03 |
| 游戏版本 | 回放版本 1.3.0 |
| 样本 | 4 场真实对局：Airbase（45:00，5 对 5）、Baltiisk（22:13）、Ignalina Powerplant、Central Village |
| 系统 | Windows 11，Edge（ANGLE D3D11），Node.js 22.16 |
| 验证代码 | 分支 `wip/replay-development`；BA-Replay 首个提交 |

比赛编号、玩家名和导出的场景只留在本机（`.local/` 与临时目录），下文只写数量。

## 方法

1. 用 `bax replay-scene`（Debug 构建）导出四场回放，与原 `export_match.py` 对 Airbase 那场的导出逐字段比较。
2. 用 esbuild 把 BA-Replay 的 `src/import/archive.ts` 打成 Node 脚本，读取同一批回放文件，与 Rust 的 JSON 逐字段比较：表头、玩家、开火、击毁、目标区、弹药，以及每个单位和导弹的全部字段和轨迹的每个数值。
3. 在 `export_terrain.py` 里把高度网格按 Airbase 的 GLB 地形网格的顶点逐点取样，统计高差。
4. 构建应用前端，用 Playwright 在页面里注入与 `tauri.conf.json` 相同的 CSP，载入 Airbase 的回放，看控制台有没有违规。BA-Replay 用 `vite preview --base /BA-Replay/` 模拟 Pages 的子路径，导入真实回放、拖动中键、导入坏文件。

## 结果

### Rust 与 Python

| 项目 | 两边 |
|---|---|
| 单位 | 783 |
| 导弹 | 829 |
| 开火 | 12,457 |
| 击毁 | 501 |
| 目标区易手 | 56 |
| 搭载时段 | 288 |

开火、击毁、目标区和弹药表逐项相同。差异只有两类：

- **轨迹坐标差 0.1 米以内。** 都出在恰好落在 .x5 上的值：Python 的 `round` 是银行家舍入，Rust 的 `f64::round` 远离零取整。
- **单位名称。** Rust 按战报的改型选项取名（如 BMP-3 带选项后为 “BMP-3M Epokha”），Python 只用基础单位名。

Debug 构建整理这场 45 分钟的对局约 1 秒，场景 JSON 约 10 MB。

### TypeScript 与 Rust

| 地图 | 单位 | 导弹 | 开火 | 击毁 | 易手 | 搭载 | Node 用时 |
|---|---|---|---|---|---|---|---|
| Airbase | 783 | 829 | 12,457 | 501 | 56 | 288 | 688 ms |
| Baltiisk | 424 | 469 | 4,234 | 195 | 14 | 142 | 379 ms |
| Ignalina Powerplant | 922 | 838 | 17,989 | 549 | 68 | 412 | 824 ms |
| Central Village | 755 | 664 | 9,357 | 446 | 28 | 284 | 638 ms |

四场的输出逐字段相同，轨迹的最大差值为 0。

第一次比较时有 33 个单位的名称不同：游戏的名称表里有几个名字带尾随空格（如几种特种步兵和 MC-130H），Rust 在查不到改型时直接用了表里的名字。两边改为最后统一去掉首尾空白，再比较时没有差异。

TypeScript 的取整按 Rust 的规则写成远离零取整，所以 .x5 上也一致。BA-Replay 的测试与 Rust 的测试用同一场虚构对局，期望值相同。

### 高度网格

高度网格间距 30 米，按 int16 分米存储。拿它与 Airbase 的 GLB 地形逐顶点比较：中位高差 0 米，95% 分位 2.15 米，最大 30 米。

### CSP 与载入

| 项目 | 结果 |
|---|---|
| 原 CSP（`connect-src` 只有 IPC，`img-src` 没有 `blob:`） | 读取地图文件和 GLTFLoader 取内嵌贴图的 blob URL 都被拒，查看器停在 “正在载入对局…” |
| 新 CSP（`connect-src` 加 `'self' blob:`，`img-src` 加 `blob:`） | 载入完成，控制台没有 CSP 违规 |
| BA-Replay，Pages 子路径 | Baltiisk 导入后 312 ms 整理完（Web Worker），Airbase 607 ms；8 个、10 个目标区；中键拖动画面平移；坏文件提示 “无法打开回放 ZIP，文件可能不完整” |

### 地图资源包

`pack_maps.py` 打包 22 张联机地图，共 14.6 MB：

| 内容 | 大小 |
|---|---|
| 灰度底图 `minimap.jpg` | 3.5 MB |
| 高度网格 `terrain-heights.bin` | 3.7 MB |
| 地表分类 `terrain-classes.png` | 6.0 MB |
| Airbase 三维地形与建筑 `terrain.glb` | 1.4 MB |
| `map.json` 与其他 | 0.1 MB |

查看器的前端分块 747 KB（gzip 约 200 KB），只在打开有回放的比赛时加载。BA-Replay 的解析代码和单位表在 Worker 里，Worker 为 127 KB，不进页面主包。

## 结论

- Rust 实现可以取代 Python 脚本。差异只在舍入和单位名称，都是有意为之。
- TypeScript 实现与 Rust 实现一致。今后改规则时两边一起改，用这次的比较脚本对几场真实对局复查。
- 高度网格用来铺高度场足够；个别顶点高差可达 30 米，没有逐处查看出在哪里。
- CSP 的 `connect-src` 要有 `'self'` 才能读地图文件，`img-src` 和 `connect-src` 要有 `blob:` 才能载入带三维地形的地图。

## 未覆盖

- 与游戏内回放画面的逐帧对照（坐标方向、上下车时刻）仍按[真实对局预览](replay-real-match-preview.md)的计划进行。
- 回放格式 2 及以后的版本。
- 在应用的安装版里打开回放。这次只在前端开发预览和注入 CSP 的页面里看过。
