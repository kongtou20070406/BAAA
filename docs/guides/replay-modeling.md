# 回放建模指南

状态：草案 · 更新：2026-12-03

本文写怎么给回放补充单位模型和建筑模型，以及动手前要准备哪些信息。模型长什么样、颜色、尺寸、面数和开销的取值见[回放画面](../reference/replay-visuals.md)；本文只写流程、输入和交付清单。

## 两类模型

| | 单位模型 | 建筑与大型地物模型 |
|---|---|---|
| 来源 | 代码里用简单几何体拼出，[`src/replay/models.ts`](../../src/replay/models.ts) | 地图导出工具从本机游戏资源生成，[`tools/replay-maps/`](../../tools/replay-maps/) |
| 存放 | 随代码进仓库 | 导出在 `.local/replay-maps/<地图>/<地图>-lowpoly.glb`；`pack_maps.py` 打包成 `public/replay-maps/<地图>/terrain.glb` 入库，属于游戏素材（`NOTICE.md`） |
| 外观 | 半透明全息体，玩家色 | 不透明的浅灰体块，受光；有人驻守的建筑染成驻守方颜色并描边 |
| 一个模型对应 | 一个模型种类：兵种（`UnitClass`）或变体（`UnitVariant`） | 地图里的一个建筑或地物模板，按场景里的位置实例化 |
| 现状 | 11 个兵种加 11 种变体，共 22 个 | 22 张正式地图均由游戏场景自动生成 |

## 单位模型

### 先判断要不要新模型

新单位先按[模型怎么选](../reference/replay-visuals.md#模型怎么选)查它会落到哪个模型上，在列阵对照里看一眼是否合适。只有两种情况需要新模型：

- **同一兵种里形态差得远**（例如侦察类里的无人机、侦察坦克）。加一个 `UnitVariant`，按单位表的 `Type` 与 `Role` 分派。这只影响回放，出兵分析和图标照旧按兵种统计。这是常见的情况。
- **全新的兵种**。要在 Rust 一侧的 `UnitClass` 加类别并重新生成 bindings，出兵分析、图标和统计口径都会跟着变，先和这些功能的文档对一遍。

### 要准备的信息

| 信息 | 从哪里来 | 用来做什么 |
|---|---|---|
| 代表单位的名称和单位表编号 | 单位表 `Units.json` 的 `HUDName`、`Id` | 在对局和列阵里找到它 |
| `CategoryType`、`Role`、`Type` | 单位表 | 决定兵种、变体、是否在空中（`Type` 8、16） |
| 能否搭车、进楼 | `Type`（2 为徒步）、`InfantrySlots` | 搭载隐藏和驻守判定只对徒步单位生效 |
| 同一分派条件下还有哪些单位 | 单位表里按同样的 `Type`、`Role`、`CategoryType` 筛 | 确认一个模型能代表它们，避免把别的单位画错 |
| 实物尺寸（长、宽、高，米） | 单位资料 | 最小世界尺寸 `minWorld` 约等于实物长边 |
| 远看最先认出来的一个部件 | 设计决定 | 提亮的识别部件，必须和已有 22 个模型的都不同 |
| 侧视、俯视参考图各一张 | 游戏内截图或公开资料 | 定比例；放在设计稿目录，不进仓库 |

单位名称和单位表编号属于游戏数据（`fixtures/batrace/units.json` 里已有），可以写进文档和测试；玩家名和玩家 ID 仍只用虚构的。

### 建模规则

- **坐标。** X 向右、Y 向上、+Z 为车头或机头。地面单位底面在 y = 0，空中单位以机身中心为原点。长度单位随意：渲染时按俯视最长边缩放到屏幕尺寸，只有比例要紧。
- **部件。** 二到五个部件，用 `models.ts` 里的基本几何体拼：`box`（长方体）、`side`（侧视轮廓拉伸）、`plan`（俯视轮廓拉伸）、`front`（正视轮廓拉伸）、`solid`（凸多面体）、`lozenge`（菱形长体）、`pawn`（菱形人偶）。能复用 `tankParts()`、`ifvParts()`、`periscope()` 这类已有组合就复用，同族模型因此长得像。
- **明暗。** 每个部件一个明暗值：识别部件取正值（向白色提亮，再加 30% 不透明度），底盘和履带取负值，其余为 0。整个模型只有一个识别部件，最多两个。
- **不做的事。** 不加纹理、贴图、描边和动画（旋翼不转），不做圆滑曲面；平面着色。
- **预算。** 三角面和屏幕尺寸的上限见[新增兵种](../reference/replay-visuals.md#新增兵种)；屏幕尺寸在 15～30 像素之间，空中单位大一档，因为它们脚下没有光斑托住外形。
- **命名。** 模型种类的名字不能和射弹弹种重名。

### 步骤

1. 变体：在 [`unit-kinds.ts`](../../src/replay/unit-kinds.ts) 的 `UnitVariant` 和 `modelKindOf` 里加分派，在 `tests/replay-unit-kinds.test.mjs` 补一条。
2. 在 `models.ts` 里写 `modelSpecs` 的一项（名称、识别特征、部件、是否空中、屏幕尺寸、最小尺寸），在 `partsOf` 里给出部件，加进 `unitModelKinds`。
3. 加进列阵对照 [`src/dev/replay-scenario.ts`](../../src/dev/replay-scenario.ts) 的 `lineupKinds`，放在它的母体旁边（侦察坦克挨着坦克）；空中模型在 `lineupAltitude` 给一个展示高度。列阵每组 11 个，超过 22 个会排出第三组，这时检查预览的取景是否还放得下，列阵也不要压到目标区（中心与间距见 `LINEUP`）。
4. 打开 `dev/replay.html?tab=models` 和 `?scenario=lineup` 核对：三种配色下都能和相邻模型分开；转到正侧面、俯视都能认出；全图拉远到最小时仍能认出兵种。有真实对局时用 `?match=` 找一个这种单位看一眼。
5. 更新[回放画面](../reference/replay-visuals.md)的模型表和分派表，以及设计稿目录 `references/visual-language.md` 的模型表。
6. `npm run typecheck`、`npm run test:ui`、`npm run build`。

## 建筑与大型地物

### 现在怎么生成

地图的原始数据、地形和场景实例分别导出。命令见[回放地图资源实测](../validation/replay-map-assets.md#本机复现)：

1. `export_maps.py` 导出全部地图的二维资料：`map.json`、`minimap.png`、地表分类图。
2. `export_airbase.py` 导出 Airbase 的三维地形、建筑和大型地物，写出 `airbase-lowpoly.glb` 和统计文件 `3d.json`，约 9 秒。

3. `export_buildings.py` 按场景读取其余正式地图的建筑和大型地物，在每张图的 `buildings.glb` 中按模板打包实例，`buildings.json` 记录模板、实例数和面数。

这些文件都输出到 `.local/replay-maps/`。`export_terrain.py` 再烘焙地表分类与高度网格，`pack_maps.py` 把结果打包成 `public/replay-maps/`，应用、预览页和 BA-Replay 都读这里。命令见[开发指南](development.md#回放的地图资源与数据表)。

每个模板取游戏的几何 LOD；超过 96 个三角面的模板由 [`building_blocks.py`](../../tools/replay-maps/building_blocks.py) 简化成几个体块：大多是一个长方体，复杂的楼两到四个，塔保留自己的高度，圆形的用八棱柱。地物位置库里只挑出高度不低于 10 米、俯视覆盖面积不低于 100 平方米的大型地物（油罐、球罐、炼油塔等），和建筑同样处理。做法、取值、效果和限制见[建筑与大型地物](../reference/replay-visuals.md#建筑与大型地物)。这一步全自动，不需要手工处理。

导出用到的输入：

| 输入 | 位置 | 内容 |
|---|---|---|
| 游戏安装目录 | `--game`，例如 `C:\Program Files (x86)\Steam\steamapps\common\broken_arrow` | `BrokenArrow_Data/data.unity3d` 里的场景、地形、建筑位置库（`scenecompressor/<地图>/buildings/`）和地物位置库（`scenecompressor/<地图>/decor/`） |
| 建筑与地物预制体 | `BrokenArrow_Data/StreamingAssets/aa/PC/mapresources_assets_all_*.bundle` | 每个模板的 LODGroup；少数没有 LODGroup 的取全部网格 |
| 二维导出 | `.local/replay-maps/<地图>/map.json`、`minimap.png` | 场景名、坐标映射、地形底图 |
| Python 环境 | `.local/replay-map-env`，依赖见 `tools/replay-maps/requirements.txt` | UnityPy、trimesh、SciPy、Pillow |

导出前确认游戏没有在运行。`3d.json` 的 `buildings` 列出每个模板的名称、类别（`building` 或 `prop`）、实例数、原 LOD 面数、导出面数、做法（`blocks` 或 `geometric LOD`），体块另记长方体数（`boxes`）和八棱柱数（`octagons`），地物另有尺寸和俯视覆盖面积；`blocks` 记下体块的全部取值；`propRule.skippedDecor` 列出没挑上的地物模板。核对时从实例多、面数接近上限的模板看起。

### 核对一张图

1. 打开 `dev/replay.html?map=<地图>`（或该图的一场对局 `?match=`），全图看一遍，再逐个目标区拉近。
2. 看三类问题：并排的楼之间被填平；地标性的塔被压平，或屋顶上的小东西被当成了塔；该有的建筑或大型地物不见了，或不该有的挑上了。
3. 有问题时先调取值，对整张图重新导出、重新打包（`pack_maps.py`）后再看。体块的取值都在 `building_blocks.py` 的文件头：去掉多窄、多小的部分（`MIN_WIDTH`、`MIN_PART`），分几层（`TIER_ERROR`、`TIER_SHARE`、`MAX_TIERS`），什么算塔（`MIN_TOWER`、`TOWER_RISE`、`TOWER_SHARE`），一层用几个长方体（`FILL`、`MAX_BOXES`、`MIN_SIDE`），面数上限（`BUDGET`）。地物的挑选门槛是 `export_airbase.py` 的 `PROP_MIN_HEIGHT`、`PROP_MIN_COVER`。只有一两个模板不理想时，留给手工模型。
4. 结果写进[真实对局预览](../validation/replay-real-match-preview.md)的实测记录，三角面总数写进[回放地图资源实测](../validation/replay-map-assets.md)。

### 待实施：手工模型

体块是兜底的做法，适合大多数方盒子建筑。地标性的建筑和地物（机库、塔台、教堂、桥头堡、油罐）以后可以换成手工模型。手工模型接入导出工具的计划：

1. 手工模型放在 `.local/replay-maps/overrides/<地图>/<模板名>.glb`。照着游戏资源画的模型按游戏素材对待，和导出的 GLB 一样只经 `pack_maps.py` 打包进 `public/replay-maps/`，不单独入库；完全原创、不参照游戏资源的才可以单独进仓库，进仓库时在 `NOTICE.md` 登记。
2. `building_model` 先查这个目录，有同名文件就读入、跳过体块简化，`3d.json` 里 `method` 记为 `manual`。前端不用改：GLB 的格式不变。
3. 给导出工具加一个把某个模板的原始几何 LOD 存成 OBJ 的选项，作为画手工模型的底稿。

每个手工模型要满足：

| 要求 | 原因 |
|---|---|
| 模板名与 `3d.json` 的 `name` 相同（例如 `building_Hangar`） | 按名字替换 |
| 坐标与游戏模板一致：Y 向上，单位米，地面在 y = 0，原点和朝向与原 LOD 重合（叠在底稿上对齐） | 导出时同样套场景的位置、旋转、缩放，再统一翻转 Z |
| 外形不超出原模板的包围盒 | 驻守判定用模型的包围矩形；超出会把楼外的步兵算成驻守 |
| 块面、直角，平顶或阶梯顶；不做小于约 5 米的细节（窗、门洞、栏杆、小楼翼） | 与体块建筑和低多边形单位同一种语言，远看不闪 |
| 墙面向下延伸到地基，不画底面 | 放在坡地上不露缝 |
| 不带 UV、贴图和材质 | 预览把带 UV 的网格当成地形；建筑统一用中性浅灰材质 |
| 不超过 160 个三角面，大型地标不超过 240 | 与体块的面数上限一致 |

### 地图 GLB 的格式

高度场地图的 `buildings.glb` 用 `EXT_mesh_gpu_instancing` 按模板保存场景坐标下的位置、四元数和缩放。

不用导出工具、另行制作整图 GLB 时，GLB 要满足预览页的读取约定（[`src/replay/terrain.ts`](../../src/replay/terrain.ts) 的 `glbTerrain`）：

- 一块地形网格：带 UV 和底图贴图，顶点是 (n + 1) × (n + 1) 的规则方格。
- 其余网格都是建筑，不带 UV；共用同一份几何的节点按同一个模板实例化。节点名以 `decor_` 开头的是大型地物：照常画出，但不建占地，不参与驻守判定。
- 坐标为 glTF (x, y, z) = Unity (x, y, −z)，单位米。
- 同目录还要有 `map.json`（目标区轮廓），林地与地物着色另需地表分类图，缺失时照常显示。

## 补充建模时请提供

| 要补什么 | 请提供 |
|---|---|
| 新单位或新变体 | 单位名称与单位表编号；它的 `Type`、`Role`、`CategoryType`；希望远看靠什么认出来；侧视、俯视参考图 |
| 某个建筑看着不对 | 地图名、目标区名或大致位置，最好附预览截图；能认出模板名更好（整图见 `3d.json`，高度场地图见 `buildings.json`） |
| 手工建筑模型 | 按上表要求做好的 GLB，文件名为模板名 |
| 其他地图的三维建筑 | 地图名；先跑一次二维导出，确认 `.local/replay-maps/<地图>/` 已有 `map.json` |
