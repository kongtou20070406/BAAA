# 0.3.3 发布验收

附注标签 `v0.3.3` 指向 `9667613`。2026-11-28 18:36（洛杉矶时间）公开发布为 GitHub Latest。[GitHub Release](https://github.com/JohnJinHM/BAX/releases/tag/v0.3.3) · [Windows 签名构建](https://github.com/JohnJinHM/BAX/actions/runs/46215013496)

## 功能验证

- 维护者确认 Debug 版验证通过。此前的设置页交互检查覆盖了两个游戏联动开关、诊断档位和重新打开设置后的状态。
- 在独立应用标识和临时数据库中，使用模拟游戏进程验证了自动退出、单独关闭自动退出，以及诊断关闭时冷启动和退出均不产生新日志。
- 发布提交通过 Full 和 Lite 两项 Windows CI 检查，覆盖 Rust 工作区测试、Clippy、rustfmt、前端测试和生产构建。

## 分发验证

- 从草稿下载全部八项资产，与 GitHub 返回的大小和 SHA-256 逐项核对。随包清单中的六项摘要均匹配，Full 和 Lite 安装包均通过客户端内置公钥验签。
- 解包检查了两个安装包和两个便携 ZIP。四个包都包含 0.3.3 版主程序和游戏监听程序。两份 Full 的 OCR 模型摘要匹配且原生自检通过，两份 Lite 均未包含 OCR 运行时。便携启动器沿用同目录的 `data`。本次未在已有安装上执行覆盖升级。
- 发布后匿名请求四个下载地址，均返回 HTTP 200。公开 `latest.json` 与草稿一致，两版的更新目标、安装包地址和签名均匹配。清单的 SHA-256 为 `5eabeb30b1c8c073b3f4fe3a3c1e71b79efb4e954b3e9e5c9d74b01bafbfa2c9`。
