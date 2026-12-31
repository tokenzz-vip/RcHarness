# RcHarness 开发指南

仓库内有两个独立构建的客户端。上层目录的 Wails 约定不适用。先读 [架构](docs/architecture.md) 与[功能支持矩阵](docs/feature-matrix.md)，再按变更范围读取平台规则。

| 变更范围 | 必读规则和验证 |
| --- | --- |
| `apps/macos/`、Mac 打包资源或 macOS 工作流 | [macOS 规则](apps/macos/AGENTS.md)。在 `apps/macos` 中测试、构建，按规则签名并安装 |
| `apps/windows/` 或 Windows 工作流 | [Windows 规则](apps/windows/AGENTS.md)。每次修改 Windows 客户端后，主动运行 Cargo 检查、编译并在本机安装。安装前先停止正在运行的旧版。无需构建或安装 Mac 应用 |
| `shared/` 或两端共用资源 | 阅读两端规则，验证两个客户端。影响 Windows 客户端时同样按 Windows 规则编译安装。涉及 Mac 构建产物时执行本机签名安装 |
| 仅文档或反馈服务 | 检查相应链接或服务，跳过客户端安装 |

- 单端任务只修改相应平台及相关文档。通用行为变更先更新 `docs/features/` 中的规则和 `shared/fixtures/` 中的样例，再分别验证两端实现。
- 对外可用范围以 `docs/feature-matrix.md` 为准。区分代码实现、测试覆盖和真机验证。更新用户可见行为时同步相应文档。
- 设备和内置常用语目录由 Swift 定义导出，更新方式见 [共享数据](shared/README.md)。禁止在客户端各自维护两份设备身份常量。
- 新增第三方依赖前说明理由并征得同意。保留各自的依赖锁文件。
- 测试使用虚拟时钟与注入的事件接收器，不向真实会话发按键。发布工作流、签名密钥和系统驱动只在对应任务中处理。
- AI 在本项目创建提交时使用 `git -c user.name=tokenzz commit`，确保新提交的作者和提交者显示名均为 `tokenzz`。沿用已配置的 Git 邮箱，未配置时通过 `-c user.email=...` 指定当前 GitHub 账号的 noreply 邮箱。推送前核对本次 AI 创建的提交。
