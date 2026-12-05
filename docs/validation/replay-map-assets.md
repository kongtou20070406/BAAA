# 回放地图资源实测

2026-12-02，Steam 正式版 build 27034064，回放版本 1.3.0，Unity 6000.3.24f1。本机输出在 `.local/replay-maps/`，入口为 `index.json`。本次覆盖安装目录 `StreamingAssets/SharedMissions/*_network` 的 22 张正式联机地图及单独的 Test_map。

## 二维地图与目标区

| 输出 | 用途 |
| --- | --- |
| `minimap.png` | 22 张正式地图使用 MapSettings 的 MinimapImageColored，保留原始透明度。Test_map 的该引用为空，单独用 BakeTexture 的地表分类生成示意图。 |
| `objectives.png` | 深色背景上的全图预览。金线为任务中定义的目标范围，灰线为初始可玩区域。 |
| `map.json` | 场景名、资源包、投影矩阵、可玩区域、目标 UID、标记、中心、完整尺寸、旋转四元数、世界和平面图轮廓，以及不同开局布局。 |
| `scenario-graph.json` | 从该任务的 nodes.bam 读取的原始节点和连接，可追溯目标显隐和可玩区域切换。 |

按回放 `metadata.json → mapSceneName` 查索引，再按该场比赛的布局选取 `startupLayouts` 中的 UID。22 张正式图共 214 个目标，163 个 Box、51 个 Circle。矩形保留四个角。圆形保留原始 X、Z 两轴及四元数，另给出 64 个绘制顶点。其中 7 个圆形对象的两轴尺寸不同，预览按任务中配置的缩放绘制椭圆。引擎还会筛选可计入占领的单位，本次没有用单位压线测定这 7 个区域的实际占领边界。

`worldXZToPixelRows` 的两行分别乘以 `[worldX, worldZ, 1]`，得到从 PNG 左上角起算的列、行。先把有父实体的回放位置还原到世界坐标。1200 像素的贴图按全场景世界尺寸等比映射，矩形地图上下留白。Airbase 为 9000 × 9000，使用 `u = x / 7.5`、`v = 1200 - z / 7.5`。Coast 为 9000 × 6000，有效图面的上下边界位于像素坐标 200 和 1000。任务可玩区域可以偏离全图中心，它在同一坐标系内单独绘制。

各图的房间规模枚举值单独从任务读取。开局布局通过任务脚本的匹配分支、队伍人数和显隐节点求得。显式规模使用 `large`、`medium`、`small` 中该图实际提供的选项，自动模式使用 `autoByAlphaBravoPlayers`。例如 Airbase 匹配和大型房间有 10 点，中型隐藏 India、Juliet，小型再隐藏 Bravo、Charlie。River 的自动分支两次读取 Alpha 人数，Ruda 和 Tallinn Harbour 的手动小型判断缺少启动连线，导出保留这版脚本的结果。自定义房间各规模的实机对照仍待验证。

## 对照结果

- AssetRipper 1.3.12 从当前 Airbase 资源包导出的彩色贴图与批量导出 PNG 的 1200 × 1200 RGBA 像素逐值相同。
- 将每张正式图的彩色底图与其独立的 BakeTexture 地表分类做图像配准。在比较的 X/Z 镜像和矩形图拉伸方案中，22 张图均以 X 向右、Z 向上、等比居中的映射得分最高。
- 四场本机排位回放中，按场景名选取匹配布局后，点数与 `FightStatistic.TotalObjectiveZonesCount` 一致。Airbase 10006081 为 10 点，Baltiisk 10006357 为 8 点，Ignalina Powerplant 10006891 为 8 点，Central Village 10007718 为 10 点。该字段只校验总数。
- 对 Airbase 10006081，选取 62 个地面车辆实例的 28,323 条父实体号为零且位于图内的位置记录。以 X/Z 查询原始 RGBAFloat BakeTexture，用 `Y = 1000 × R - 100` 解码，和回放 Y 的绝对差 95 分位为 0.00061 个游戏坐标单位。这项校验针对游戏烘焙高度，低多边形网格的误差另列如下。

## Airbase 三维样例

`airbase/airbase-lowpoly.glb` 包含地形、建筑和大型地物。`airbase/airbase-3d.jpg` 为 Blender 4.2 直接导入该文件后的跑道区域渲染（2026-12-02 早些时候的凸包版本）。`airbase/3d.json` 记录体块的取值、大型地物的挑选规则和没挑上的模板，以及每个模板的类别、实例数、原 LOD 面数、建模方式、导出面数和体块里的长方体、八棱柱数，地物另有尺寸和俯视覆盖面积。

| 部件 | 数据与结果 |
| --- | --- |
| 地形 | 通过 BuildSettings 找到 level6，沿 Terrain 组件的外部引用读取 sharedassets6.assets 的 9 块 TerrainData，每块 2049 × 2049 样本。按场景变换拼接，以 64 个网格间隔采样。原高度网格完全三角化为 75,497,472 面，导出为 18,432 面、9,409 个顶点。 |
| 高度保真度 | 在九块地形的 589,824 个原始采样位置比较简化三角面插值，绝对差 95 分位约 3.02、最大约 33.19 个游戏坐标单位。适合俯视回放，陡坡上的贴地运动需要更精细的高度采样。 |
| 建筑 | ResourceManager 的 Airbase 建筑表含 58 个模板、3,253 个实例，保留原始位置、旋转和缩放。原 LOD 超过 96 面的 56 个模板简化成体块（10～96 面，平均约 17；38 个模板是一个长方体，其余两到六个长方体或八棱柱，见[建筑与大型地物](../reference/replay-visuals.md#建筑与大型地物)），另外 2 个施工架沿用原 LOD。建筑共用中性色材质。之前先后用过凸包加减面（Hotel 的拱顶机库残缺、L 形楼和天井被填平）、细体素（小房子的轮廓过碎）和 5 米像素块（大厅仍是台阶和锯齿），见[真实对局预览第三轮](replay-real-match-preview.md#第三轮林冠闪烁轨迹与建筑)、[第四轮](replay-real-match-preview.md#第四轮去掉柔光像素块建筑大型地物与插值)和[第五轮](replay-real-match-preview.md#第五轮体块建筑)。 |
| 大型地物 | 地物位置库（`scenecompressor/airbase/decor/`，与建筑表同在 resources.assets）有 61 个模板。按高 ≥ 10 米、俯视覆盖 ≥ 100 平方米挑出 6 个模板、66 个实例：大油罐、球形储气罐、炼油塔各 2，农场筒仓组 4，集装箱堆 53，纪念碑 3，每个 10～30 面，大油罐和球罐是八棱柱。用和建筑相同的体块；GLB 节点名以 `decor_` 开头，预览不把它们当作可驻守的建筑。 |
| 全图 | GLB 为 1,404,976 字节，共 65 份几何、3,320 个节点。按场景实例展开为 61,325 个三角面：建筑 42,105 个、大型地物 788 个、地形 18,432 个（5 米像素块版本为 1,488,240 字节、170,711 个三角面；细体素版本为 1,503,872 字节、378,429 个；凸包版本为 1,473,220 字节、329,203 个）。重新解析 GLB 后逐实例计算面数，与导出统计一致。导出约 9 秒。 |

GLB 坐标为 `(Unity X, Unity Y, -Unity Z)`。模型覆盖静态地形与建筑外形，道路和林地通过底图表现。可破坏建筑状态、独立树木、大型地物以外的装饰、桥面碰撞、动态水面和比赛中的单位属于后续场景层。

## 全图房区与地表（2026-12-03）

22 张正式地图共 51,719 个建筑实例、6,470 个大型地物。21 份独立建筑 GLB 合计约 3.67 MB，Airbase 继续使用整图 GLB。两种施工楼跳过远景的平面 `TightMesh`，改由立体 LOD 生成体块。上节的 Airbase 面数为此前的导出记录。

游戏地图配置引用的彩色与灰度小地图均为 1200 × 1200。地表分类每像素 3 米，方图为 3000 × 3000，长方形图为 3000 × 2000 或 4000 × 2000。7 张长方形图按实际地图边界对齐西北角。

逐实例核对了游戏位置表与 GLB 的位置、旋转和缩放。BA-Briefing 与 BAX 的浏览器加载检查覆盖 22 张图，逐图检查了建筑数量、大型地物数量、驻守高亮和分类纹理尺寸。

## 道路与建筑摧毁

22 张正式地图使用游戏中的道路、机场和桥面网格。导出工具将地表分类中缺少网格的路面轮廓补齐，再沿地形三角面切分并保存为 `roads.bin.gz`。回放仅在收到建筑摧毁记录（`00 54`）后将对应实例变暗，保留 60% 不透明度、原有高度和驻守判定。拖动时间轴会重新取样该状态。

## 本机复现

在 BAX 根目录运行。二维导出复用相邻 BA-Units 项目的任务数据读取函数。两个脚本只读取游戏安装，二进制资源保存在本机导出目录。

```powershell
$game = 'C:\Program Files (x86)\Steam\steamapps\common\broken_arrow'
python -m venv .local/replay-map-env
$python = '.local/replay-map-env/Scripts/python.exe'
& $python -m pip install -r tools/replay-maps/requirements.txt
& $python tools/replay-maps/export_maps.py --game $game --ba-units C:\Projects\BA-Units --out .local/replay-maps
& $python tools/replay-maps/export_airbase.py --game $game --out .local/replay-maps/airbase
& $python tools/replay-maps/export_terrain.py --game $game --out .local/replay-maps
& $python tools/replay-maps/export_buildings.py --game $game --out .local/replay-maps
& $python tools/replay-maps/pack_maps.py --maps .local/replay-maps --out public/replay-maps
& $python tools/replay-maps/export_roads.py --game $game --maps public/replay-maps
```
