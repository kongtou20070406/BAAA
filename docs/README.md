# BAX 文档

## 文档地图

| 位置 | 内容 | 回答的问题 |
|---|---|---|
| [planning/project-plan.md](planning/project-plan.md) | 项目规划：范围、数据来源与实测、技术方案、推进顺序 | 要做什么，依据是什么 |
| [planning/next-steps.md](planning/next-steps.md) | 已知问题与下一步要做的功能 | 接下来做什么 |
| [planning/match-replay.md](planning/match-replay.md) | 比赛记录中的回放读取、玩家摧毁明细和分阶段播放需求 | 当前能看什么，后续如何验收 |
| [architecture/overview.md](architecture/overview.md) | 总体架构：模块、数据流、仓库结构、存储与通信 | 系统怎么组成 |
| [adr/](adr/README.md) | 架构决策记录 | 为什么这样定 |
| [validation/](validation/README.md) | 可行性验证的进度与记录 | 实测结果如何，影响了哪些设计 |
| [reference/gamelog.md](reference/gamelog.md) | 游戏日志：文件、记录格式、事件与取值 | 日志里写了什么，怎么读 |
| [reference/batrace-api.md](reference/batrace-api.md) | 主源与 BATrace：路径、字段转换、缓存、回退及状态检查 | 数据从哪里来，哪些功能仍需补充源 |
| [reference/sortie-explorer.md](reference/sortie-explorer.md) | 单位分析的价值与摧毁分散点图、时间筛选、批次与存续 | 图表如何呈现与计算 |
| [reference/battle-analytics.md](reference/battle-analytics.md) | 补给消耗与往来、玩家雷达图和归档偏好 | 查看统计口径与基准值 |
| [reference/strength-rating.md](reference/strength-rating.md) | 实力评级：数据、公式、等级、新号提示与取值依据 | 名字旁的等级怎么算，凭什么 |
| [reference/match-modes.md](reference/match-modes.md) | 自定义人数、旁观者与 PvE | 特殊对局如何显示与识别 |
| [reference/skins.md](reference/skins.md) | 皮肤变量、内置皮肤的取值依据、新增皮肤 | 皮肤能改什么，怎么加一个 |
| [guides/development.md](guides/development.md) | 开发环境、构建、测试与命令行工具 | 怎么在本机把项目跑起来 |
| [guides/packaging.md](guides/packaging.md) | Windows 安装包与便携版 | 怎么一键编译打包 |
| [guides/releases.md](guides/releases.md) | GitHub 签名更新与草稿发布 | 怎么发布可自动更新的版本 |
| [guides/replay-modeling.md](guides/replay-modeling.md) | 回放的单位模型与建筑、大型地物模型：规则、步骤、要准备的信息，以及待实施的其他地图和手工模型 | 要补一个模型，该怎么做、提供什么 |
| [reference/player-specializations.md](reference/player-specializations.md) | 常用专精试运行口径 | 专精倾向如何计算 |
| [reference/replay-format.md](reference/replay-format.md) | 录像解包速查 | 如何读 ZIP、击毁明细与单位轨迹 |
| [reference/replay-visuals.md](reference/replay-visuals.md) | 回放画面：配色、图层、全息体兵种模型、林地与驻守、体块建筑与大型地物、单位位置插值、射弹、轨迹与战斗反馈、开销 | 回放画面怎么画，新增兵种要做什么 |
| [../CONTRIBUTING.md](../CONTRIBUTING.md) | 分支、提交、版本与发布约定 | 怎么提交改动 |
| [../CHANGELOG.md](../CHANGELOG.md) | 变更日志 | 每个版本变了什么 |
| [../NOTICE.md](../NOTICE.md) | 原型、素材与字体的来源与许可声明 | 复用了谁的代码和素材 |

`reference/` 之后还会加入统计口径；`guides/` 之后还会加入构建发布与实机验收清单。`assets/`（文档引用的图片）在有内容时创建。

## 每个事实只写在一处

同一件事只在一份文档里维护，其他地方链接过去。

| 内容 | 归属 |
|---|---|
| 产品范围、推进顺序、数据来源的实测数值 | 项目规划 |
| 模块边界、数据流、目录结构 | 架构文档 |
| 做出某个选择的理由和备选方案 | ADR |
| 验证的环境、方法、原始数据和结论 | 验证记录 |
| 字段含义与统计口径的精确定义 | `reference/` |

验证得出新的数值时写进验证记录。规划里的同一数值改成指向该记录的链接，或者直接更新并注明出处。

## 写作约定

- **语言。** 正文用中文。代码标识符、日志原文和接口路径保持原样。
- **文件名。** 目录和文件名用小写英文加连字符，例如 `project-plan.md`。ADR 用 `NNNN-标题.md`，验证记录用 `NN-标题.md`，编号与验证项对应。
- **文档头。** 标题下一行写状态和更新日期，例如 `状态：草案 · 更新：2026-11-16`。状态取值为草案、生效、归档。ADR 有自己的状态取值，见 [adr/README.md](adr/README.md)。
- **链接。** 仓库内用相对路径。引用代码时链接到文件，不复制大段代码。
- **图。** 流程图、时序图和状态图用 Mermaid 写在 Markdown 里，随文本一起审阅。VS Code 预览需要安装仓库推荐的 Mermaid 扩展。截图放在 `assets/`。
- **数值。** 实测数值写明样本量、日期和取得方式，区分实测结果与推断。
- **隐私。** 文档和样本里不出现其他玩家的真实 ID 与名称。需要举例时使用脱敏后的值。

## 什么时候更新

- 代码改动使文档不再准确时，在同一次提交里更新文档。
- 模块边界或技术选型变化时，新增 ADR，再更新架构文档。
- 完成一项可行性验证时，写验证记录，更新 [validation/README.md](validation/README.md) 的状态，并处理它影响到的 ADR 和架构文档。
- 范围或推进顺序变化时，直接修订项目规划；修订历史由 git 保留。
- 文档不再适用时，把状态改为归档并在开头注明替代文档，不删除文件。
