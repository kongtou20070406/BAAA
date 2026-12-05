# BAAA 地图简报

主窗口与悬浮窗共用 `src/shared/MapBriefCard.vue`。自动视角跟随本局 `selfTeam`，回放悬浮窗优先读同场名单。未知阵营从 Alpha 开始，可手选任一方或切到敌方。

```mermaid
flowchart LR
    G["游戏地图 v2 缓存与双方出生点"] --> F["每方节点 N×30，边 E×6"]
    F --> M["训练集标准化，加 N 条自环，CPU 推理关闭梯度"]
    W["FP16 权重转 FP32"] --> M
    M --> L["N×4 原始分数，局部分支 + tanh 门控图分支"]
    L --> P["侦察与防空各取 5 点，同角色间隔至少 160 wu"]
    P --> J["gnn-anchors.json"]
    J --> V["简报按地图和视角取点"]
    H["M4 几何点位与底图"] --> V
```

- 离线复现入口为 `python -E -s -X utf8 -B scripts/bake-gnn-anchors.py <ba_gnn_dataset>`。使用 ai2025 环境，追加 `--check` 可逐字节核对已有 JSON。
- 烘焙复用 `terrain_graph.py`、`probe_strong_inference.py` 和 `train_eval_gatv2.py` 的特征、前向、自环与 NMS。每行依次存游戏世界 x、z、角色原始分数、最近排位目标名和地形标签。分数供同图同阵营同角色排序。
- 21 图的阵营朝向取自 100 场样本的出生点中位数。Tallinn Harbour 用同版两场公开回放补齐朝向，这两场只提供出生点。[回放 10038956](https://pub-a42fc71ab912452e8518924f70e2d5b4.r2.dev/ru/replays/fight_10038956.replay.zip) · [回放 10037551](https://pub-a42fc71ab912452e8518924f70e2d5b4.r2.dev/ru/replays/fight_10037551.replay.zip)
- 几何侦察以最近排位目标区的轮廓顶点均值为圆心，距离为 180–420 wu，贴路加分。样本中 2,533 个侦察落点的中位数为 345.8 wu。补给与装甲继续使用 M4 几何评分。
- 阵营切换、地图边界、最近目标、NMS 与道路对照由 `tests/map-brief-priors.test.mjs` 核验。

## 阶段点位与地面叠加

- 顶栏圆点按归属分组。战况线程读双方点数和阶段时间，用地图布局识别全同色行，混色行再对照已配准小地图的目标轮廓。`objectiveStates` 以地图 UID 为键，省略无法确认的点。1024×576 的暗色部署画面另有 45:00、四项零分的字形样本。
- `dynamic-hotspots.ts` 根据阶段、地形、双方先验和点位归属选点。抢占评分按预计到点时间推演阶段末净星差。2D 简报和 AR 窗口共用此函数，训练和回放按两队人数选取在场目标。
- 游戏画面 → 小地图纹理配准 → 绿色镜头梯形 → 地形高度上的目标轮廓拟合 → 透视投影。细轮廓总分至少 0.55，且至少两个目标各有 14/24 个可见采样点、均分至少 0.30，才允许显示。
- 在设置中确认离线训练或回放用途，再按 `Ctrl+Alt+G` 显示地面标记。图形由 `src/ar/ArOverlayApp.vue` 渲染（`capture_priority` 引线抬高 `+16 px` 避让占领区字母，`enemy_aa` 虚线环加强描边对比度）。
