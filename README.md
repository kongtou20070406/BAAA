# BAAA

《Broken Arrow／断箭》增强桌面助手与 3D 战术简报回放工具，基于上游开源项目 [JohnJinHM/BAX](https://github.com/JohnJinHM/BAX)（MIT）演进而来。

BAAA 使用独立的应用标识（`com.kongtou.baaa`）、独立数据目录（`%LOCALAPPDATA%\BAAA`）与独立启动监听项，可与上游 BAX 在同一台 Windows 电脑上并存安装、互不覆盖数据库。

## 核心特性

### 1. 严格 1:1 真实高程的 3D 战术简报回放
- **裸地 DTM 与严格 1× 真实高程**：从游戏高度场剥离建筑烘焙隆起，保留真实海岸线、沙丘与山地起伏；`384×384` Catmull-Rom 平滑地形网面叠加 `768×768` 斜射光微地形细节、建筑越界裁切与透视近裁面修正，拒绝垂直夸大失真。
- **双简报视觉主题**：支持在 **简略简报风格（`briefing`）** 与 **3D 写实简报风格（`satellite`）** 间一键切换，并完整保留热成像（`thermal`）皮肤适配；内置贴边单位徽章条（docked badge strips）、31 种高辨识度低多边形剪影模型（含 `2S40 Floks` 修正）与轻量化无贴图战术核爆特效。
- **真实 3D 视线叠加（LOS Vision Overlay）与无损 `0xd1 0x00` 实时雷达开关解析**：在 Rust 引擎解码回放 `0xd1 0x00` 实时属性流（`propId=0x0a`、`cmd=22`、`0xff` 扩展头），结合 1.3.0 全量 547 单位 / 25 型雷达参数目录，在 3D 地形与建筑遮挡上实时绘制地面/低空/高空视野与雷达开机覆盖范围。
- **100% 真实录制的 CC0 / 公有领域 17 项音效库**：彻底替换游戏解包音频，全部 17 种枪炮、导弹、爆燃、核爆、履带、旋翼与界面提示音均由 CC0 1.0 / 公有领域实录音源混制，零合成器振荡器、零游戏音频版权争议。

### 2. 100% EAC 安全的局内战术辅助与赛后自检
- **1.3.0 全兵种光学/隐蔽/雷达速查与双向互见距离计算器（`Ctrl+Alt+U`）**：直查 547 单位 / 25 型雷达参数（对地/低空/高空光学、隐蔽、雷达、前动能装甲、速度），并按游戏 `FowOfWarConfig` 实时计算任意两单位在开阔/树林/建筑、开火与防空雷达开关下的双向先敌发现距离优势。
- **赛前敌方专精威胁画像与己方全 7 类卡组速查**：根据对手历史专精自动从目录推导重防空、重甲、隐身/重空、武直、远炮/导弹与高隐蔽侦察威胁，对照己方完整 7 类 `.dek` 卡组标注反制缺口与可开关雷达 SEAD 暴露清单；固定翼冷却使用 1.3.0 精确目录，地面/直升机冷却严格按目录版本（`1.2.2.1`）门控标注，绝不将旧版数值伪装为当前版本精确值。
- **内置 22 张地图点位与地形速查（`Ctrl+Alt+M`）**：展示排位 `matchmaking` 目标区布局、高程起伏与制高点排序、点位间转点走廊距离/耗时，以及显式标注「地图边缘估算下界」的轮式/履带/直升机/战机到点下界 ETA。
- **排位三阶段预设提醒 + 被动防 SEAD 雷达节拍器（`Ctrl+Alt+R`）与手动冷却芯片**：提醒页支持一键载入 45 分钟排位三阶段预设；悬浮窗内置被动防 SEAD 雷达节拍器（15 秒警告 / 25 秒高危视觉脉冲，零按键注入）与反炮移位/SEAD 窗口手动快捷倒计时，所有交互区域均注册到悬浮窗热点（锁定时也可直接点击）。
- **战况条兵力换算预算与终局 120 秒星差姿态**：基于现有战况数据将击杀余量/缺口直观折算为单位换算预算，并在阶段最后 120 秒提示「守分防掉星 / 补点抢星 / 稳住勿送 / 强攻夺星」。
- **战后「雷达微操与视野自检」与一键回放定位**：在战报页客观统计防空雷达开机占比、切换频率、开雷达阵亡事件、视野盲区阵亡与侦察覆盖率，一键跳转回放至 `t − 5s`、选中涉事单位并自动开启己方 3D 视野层。

### 3. 完整桌面辅助与默认全局快捷键
- 继承上游 BAX 全部对局辅助能力：本机日志自动识别对局与回放、置顶/穿透悬浮窗、ELO 与玩家档案、战后出兵与补给分析、计时提醒、空军冷却提示与四套界面皮肤（断箭、经典、热成像、轨道）。
- 默认全局快捷键（均可在设置页自定义，留空禁用）：
  - `Ctrl+Alt+B`：显示 / 隐藏悬浮窗
  - `Ctrl+Alt+L`：锁定 / 解锁悬浮窗（鼠标穿透）
  - `Ctrl+Alt+U`：开关 1.3.0 兵种光学 / 互见速查抽屉
  - `Ctrl+Alt+M`：开关 22 图点位与地形速查抽屉
  - `Ctrl+Alt+R`：启停被动防 SEAD 雷达节拍器（纯视觉脉冲，零 `SendInput`）

## 100% EAC 安全承诺

BAAA 与 Easy Anti-Cheat（EAC）完全隔离：
- **绝不**读取、写入或注入《Broken Arrow》进程内存，不挂钩任何游戏 DLL 或图形 API。
- 仅通过只读方式监听本机 `GameLogs` 文本日志、解析本地回放文件，以及访问公开战绩 API（`api.brokenarrowgame.tech`、`s3.brokenarrowgame.tech`、BATrace）。
- 回放模块不含任何反作弊判定或玩家视角偷窥逻辑（遵循上游 ADR-0002）。

## 本地开发与验证

前置环境：Rust 1.88+、MSVC 生成工具、Node.js 22+。

```powershell
# 安装前端依赖
npm ci

# 类型检查、UI 单元测试与前端构建
npm run typecheck
npm run test:ui
npm run build

# Rust 工作区测试与静态检查
cargo test --workspace
cargo clippy --workspace --all-targets

# 如修改了带 ts-rs 导出的 Rust 结构，重新生成前端 TypeScript 类型绑定
npm run bindings
```

桌面端打包脚本与上游一致：

```powershell
pwsh -File scripts/build.ps1 -Mode Dev       # 本地调试版
pwsh -File scripts/build.ps1 -Mode Portable  # 便携 ZIP
pwsh -File scripts/build.ps1 -Mode Installer # NSIS 安装包
```

默认数据目录为 `%LOCALAPPDATA%\BAAA`；便携模式可将 `baaa.portable` 空文件或已有 `data/` 目录置于可执行文件旁，或通过环境变量 `BAAA_DATA_DIR` 指定路径。

## 致谢与许可边界

- **上游致谢**：感谢 [JohnJinHM/BAX](https://github.com/JohnJinHM/BAX)（MIT）、[BA-ELO-Overlay](https://space.bilibili.com/501523106)（MIT）与 [BATrace](https://bot.batrace.top/) 社区为《断箭》工具生态打下的坚实基础。
- **代码许可**：BAAA 原创与衍生代码采用 **MIT 许可**，完整保留上游 BAX 与 BA-ELO-Overlay 的版权声明，详见 [LICENSE](LICENSE)。
- **资源权利边界**：字体（SIL OFL 1.1）、Mediabunny（MPL-2.0）、17 项实录音效（CC0 1.0 / 公有领域）以及《Broken Arrow》游戏衍生图标、地图与数据表（权利归 **Steel Balalaika / Slitherine** 所有，不属于 MIT 许可范围）的逐项来源与许可均详列于 [NOTICE.md](NOTICE.md)。
