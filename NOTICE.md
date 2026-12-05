# 来源与许可声明

BAAA 的原创及衍生代码采用 MIT 许可（见 [LICENSE](LICENSE)）。下方明确列出的第三方字体、视频封装库、实录音效以及《Broken Arrow》游戏衍生美术资源与数据表分别受各自许可或原权利人权利约束，不属于 MIT 许可范围。

## 上游项目 BAX（MIT）

BAAA 基于上游开源项目 [JohnJinHM/BAX](https://github.com/JohnJinHM/BAX)（基线提交 `647542c076ad3655adc6a777f951877c141d3c46`）构建并扩展。BAX 采用 MIT 许可，版权声明为 `Copyright (c) 2026 BAX contributors`，完整许可条款与本仓库 [LICENSE](LICENSE) 相同。

## BA-ELO-Overlay（MIT）

上游 BAX 以 BA-ELO-Overlay 原型为基础重新实现并已取得原作者同意。原型采用 MIT 许可，版权声明为 `Copyright (c) 2026 BA-ELO-Overlay contributors`。BAAA 继承相关模块并完整保留原版权与许可声明。

### 移植登记

| 文件 | 原型来源（`src/ba_elo_overlay.py`） | 说明 |
|---|---|---|
| `crates/bax-gamelog/src/discovery.rs` | `_steam_library_dirs`、`find_game_logs` | 注册表与 `libraryfolders.vdf` 定位 Steam 库，候选目录与兜底路径 |
| `crates/bax-gamelog/src/parse.rs` | `LogWatcher` 及其正则 `RE_FIGHT`、`RE_CLIENT`、`RE_PLAYER`、`RE_PERSONA` | 改为按记录解析并带时间；保留空名字；增加生命周期、加载、场景就绪、结束与重连 |
| `crates/bax-gamelog/src/tail.rs` | `LogWatcher.run`、`_latest` | 按偏移量增量读取最新日志；改为按字节切行并处理截断与换文件 |
| `crates/bax-batrace/src/client.rs` | `fetch_json` | 接口路径、请求头、默认不走代理、检查返回的是 JSON |
| `crates/bax-engine/src/session.rs`、`config.rs` | `EloService`、`_warm`、`_fill_levels`，常量 `WORKERS`、`INFO_TIMEOUT` | 5 路并发、单人请求 8 秒超时、旧资料兜底、换局后丢弃旧结果、12 秒与 24 秒后重试 |
| `src-tauri/src/snap.rs`、`overlay.rs` | `_drag_end`、`_snap`、`_apply_dock`、`_work_area`，常量 `SNAP_PX` | 拖动松手后离工作区边缘 18 像素内贴边，改变大小时重新贴边；改为各条边分别判断，按显示器工作区与物理像素计算 |

### BA-ELO-Overlay 许可全文

```text
MIT License

Copyright (c) 2026 BA-ELO-Overlay contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## BriefingAtlas-Replay 设计预览

上游 BAX 回放渲染器的几处写法（轨迹截面 `src/replay/trails.ts`、开火星芒与击毁圆环 `src/replay/effects.ts`、目标区亮边 `src/replay/objectives.ts`）与回放格式 1 解码（`crates/bax-engine/src/replay_scene.rs`）最早源自上游作者的设计稿 BriefingAtlas-Replay，并在 BAX 移植时改写登记。

## 回放实录音效库（100% CC0 1.0 / 公有领域）

BAAA **已彻底替换**上游 BAX 中基于游戏解包采样生成的回放音效包。`src/replay-soundbank/combat.ogg` 中的全部 17 条战斗、界面与载具循环音效均由真实物理世界录制音频经剪辑、线性滤波、混音与淡入淡出/无缝循环拼接制成，**不含任何《Broken Arrow》游戏音频采样、合成器振荡器、程序化噪声突发或 CC BY 限制素材**：

| 音效键 (`bank.json`) | 用途 | 真实录制来源与文件名 / 标题 | 许可 |
|---|---|---|---|
| `select` | 界面点选 | Wikimedia Commons `File:Clickick switch.ogg`（实体机械开关） | Public Domain |
| `capture` | 目标区占领 | Wikimedia Commons `File:415061 gsb1039 clock-chime-tubebells-handbells-vibes.wav`（声学管钟/手铃） | CC0 1.0 |
| `rifle` | 步枪单发 | Free Firearm Sound Library `Prepared SFX/AR-15/D_24P.wav`（实弹靶场 AR-15） | CC0 1.0 |
| `machineGun` | 机枪连发 | Free Firearm Sound Library `Prepared SFX/AK-47/C_27P.wav`、`C_28P.wav`、`C_29P.wav`（实弹靶场 AK-47 三连发） | CC0 1.0 |
| `autocannon` | 机炮/重机枪 | Freesound `#160355` `Air Defense Artillery Avenger Training .50cal (tH4YBTw8vk8).flac`（`qubodup`，摘自美军训练公有领域影像） | CC0 1.0 / US Gov PD |
| `mainGun` | 坦克主炮 | Freesound `#189344` `Tanks Shooting.flac`（`qubodup`，美军靶场坦克实弹射击）；Wikimedia Commons `File:01 Salute Cannon Reveille.ogg`（US Army Salute Cannon） | CC0 1.0 / US Gov PD |
| `artillery` | 榴弹炮/重炮 | Freesound `#175430` `Excalibur Howitzer Shot` 与 `#182822` `Artillery Shots.flac`（`qubodup`，摘自美军 155mm 榴弹炮公有领域影像） | CC0 1.0 / US Gov PD |
| `mortar` | 迫击炮发射 | Freesound `#854478` `120mm Mortar Shell Shot 2`（M120 Soltam K6 120mm 迫击炮，Camp Atterbury 美军公有领域影像）与 `#187542` `M-327 Mortar Shots.flac`（`qubodup`） | CC0 1.0 / US Gov PD |
| `launch` | 导弹/火箭发射 | Freesound `#854476` `M142 HIMARS Rocket Launch 8`（`qubodup`，美军 Yakima 演习 M142 HIMARS 实弹发射公有领域影像） | CC0 1.0 / US Gov PD |
| `hit` | 装甲命中 | Freesound `#182263` `Foley bullet hit metal 02.wav`（`martian`，实录金属受击）；Freesound `#67617` `Metal Crash Collision`（`qubodup`，美军公有领域影像重金属撞击） | CC0 1.0 / US Gov PD |
| `ground` | 炮弹触地爆炸 | Wikimedia Commons `File:Explosion-LS100155.ogg`（`Fg2`）；Freesound `#530162` `Light explosion near in forest.flac`（`wyskoj`，野外真实 Tannerite 爆炸） | Public Domain / CC0 1.0 |
| `airburst` | 空中近炸 | Wikimedia Commons `File:Explosions-LS100150.ogg`（`Fg2`）；Free Firearm Sound Library `Prepared SFX/AR-15/D_24P.wav`（破片近炸瞬态） | Public Domain / CC0 1.0 |
| `destroy` | 单位击毁爆燃 | Freesound `#165808` `Explosion with debris - authentic. 4kg TNT`（`sidohzen`，柬埔寨 4kg TNT 排雷实爆 Sony HDR-CX160 实录）；Freesound `#67617` `Metal Crash Collision`（`qubodup`，美军公有领域重金属撞击）；Freesound `#587443` `Scrap metal dropping / crashing`（`SamsterBirdies`，Tascam DR-100mkIII 废钢碎裂实录）；Wikimedia Commons `File:Explosions-LS100152.ogg`（`Fg2`，低频冲击波） | CC0 1.0 / Public Domain |
| `bomb` | 航空重弹 | Freesound `#530163` `Heavy explosion in forest debris tree falling.flac`（`wyskoj`，重型 Tannerite 实爆）；Wikimedia Commons `File:Explosions-LS100152.ogg`（`Fg2`）；Freesound `#240664` `MS_Thunderclap Davos Laret.wav`（`Thomas Bruderer`，瑞士达沃斯 Zoom H2n 户外雷暴实录） | CC0 1.0 / Public Domain |
| `nuclear` | 战术核爆 | Freesound `#165808` `Explosion with debris - authentic. 4kg TNT`（`sidohzen`，首波超压冲击）；Wikimedia Commons `File:Explosions-LS100152.ogg` 与 `File:Explosion-LS100155.ogg`（`Fg2`）；Freesound `#240664` `MS_Thunderclap Davos Laret.wav`（`Thomas Bruderer`，长尾大气雷鸣滚响） | CC0 1.0 / Public Domain |
| `tracks` | 履带装甲行进循环 | Freesound `#675211` `S23-32 Army tank starts drives.wav`（`craigsmith`，USC Cinema 实录陆军坦克履带行驶磁带档案）与 `#187676` `Driving Tank Engine.flac`（`qubodup`，美军沙地坦克行驶公有领域影像），节拍对齐无缝循环 | CC0 1.0 / US Gov PD |
| `rotor` | 直升机旋翼循环 | Wikimedia Commons `File:Chinook helicopter flying over Greenwich in London.ogg`（真实支奴干直升机旋翼桨击声），节拍对齐无缝循环 | CC0 1.0 |

`src/replay-soundbank/bank.json` 中的弹药/武器/底盘分类索引表参考自游戏弹药与底盘预设，仅记录分类键值与偏移量。

## 字体（SIL Open Font License 1.1）

以下随前端打包的字体均采用 SIL Open Font License 1.1（https://openfontlicense.org），不属于 BAAA 的 MIT 许可范围：

- **Inter**：来自 `@fontsource-variable/inter`（5.3.0），`Copyright 2016 The Inter Project Authors (https://github.com/rsms/inter)`，用于“断箭”皮肤。
- **Barlow Semi Condensed**：来自 `@fontsource/barlow-semi-condensed`（5.3.0），`Copyright 2017 The Barlow Project Authors (https://github.com/jpt/barlow)`，用于“热成像”皮肤。
- **Archivo**：来自 `@fontsource-variable/archivo`（5.3.0），`Copyright 2020 The Archivo Project Authors (https://github.com/Omnibus-Type/Archivo)`，用于“轨道”皮肤。
- **IBM Plex Mono**：来自 `@fontsource/ibm-plex-mono`（5.3.0），`Copyright 2017 IBM Corp. All rights reserved.`，用于“轨道”皮肤等宽数字。

## 第三方库

- **Mediabunny 1.66.5**：回放视频 MP4 封装，采用 **MPL-2.0** 许可（[源码与许可](https://www.npmjs.com/package/mediabunny/v/1.66.5)）。
- **three.js**：3D 渲染引擎，采用 MIT 许可。

## 《Broken Arrow》游戏衍生美术资源与数据表（非 MIT）

以下继承自上游或由游戏公开数据表整理而来的美术图标、地图资源与单位/弹药数据表，其知识产权归《Broken Arrow》开发商与发行商 **Steel Balalaika / Slitherine**（原权利人）所有，**严格排除在 BAAA 的 MIT 许可范围之外**，不得视为 MIT 授权素材进行商业或二次分发：

- `public/spec-icons/`、`public/unit-icons/`、`public/ui-icons/back-to-base.png`、`public/ui-icons/types/`、`src/main/unit-icons.json`、`src/replay/caption-icons.webp`：游戏专精、兵种与单位缩略图标（来自本地游戏资源 / BA-DeckEditor / BATV 提取）。
- `public/replay-maps/`：地图底图（`minimap.jpg`）、地形高度场与地表分类（`terrain-heights.bin`、`terrain-classes.png`、`terrain-classes.json`）、目标区轮廓（`map.json`）、建筑模板（`buildings.glb` / `terrain.glb`）与道路网格（`roads.bin.gz`）。
- `src/replay/unit-label-assets/`：1.3.0 单位标签底板、状态图标与单位剪影图集。
- `crates/bax-engine/src/replay-tables.json`、`crates/bax-engine/src/unit-variants.json`、`crates/bax-engine/src/replay_scene/status-limits.json`、`src/replay/unit-specs.json`：由 BA-Units 整理的游戏 1.2.2.1 / 1.3.0 单位、改型、装甲血量、压制上限、光学/雷达探测与弹药数值表。
