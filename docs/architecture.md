# RcHarness 仓库架构

两个原生客户端各自编译、测试和发布。共享规范定义同一输入在两端应产生的逻辑动作。[功能支持矩阵](feature-matrix.md) 标出尚未实现或待实测的能力。

| 目录 | 职责 |
| --- | --- |
| [apps/macos](../apps/macos) | SwiftPM 工程、SwiftUI、IOHID、CoreBluetooth、Siri Remote 进程、CoreAudio HAL 驱动与签名脚本 |
| [apps/windows](../apps/windows) | Rust 与 GPUI Kit。Cargo 工作区分为应用入口、界面、业务逻辑和系统适配四个 crate |
| [shared](../shared/README.md) | 两端读取的测试输入、预期输出和从 Swift 内置数据导出的目录 |
| [assets](../assets) | 品牌和遥控器图片。使用时遵守[各图片的授权说明](../assets/remotes/README.md) |
| [services/feedback](../services/feedback) | 独立部署的反馈服务 |

## 从输入到动作

各平台将原始输入转成逻辑按键及按下、松开、取消事件。手势识别器只需要事件顺序、时间和当前绑定。系统快捷键、应用激活、设备权限、音频输出和虚拟麦克风驱动由各平台独立处理。

- [手势时序](features/gestures.md)由 Swift 的 `RemoteGestureController` 和 Rust 的 `GestureRecognizer` 分别实现，测试回放[同一组数据](../shared/fixtures/gestures.json)。
- [按键映射](features/key-mapping.md)与[应用绑定](features/application-binding.md)定义通用优先级和验收场景。应用标识、按键码和文件路径由平台解释，现有 Mac 备份只供 Mac 使用。

## Windows 客户端

| 模块 | 边界 |
| --- | --- |
| [app](../apps/windows/crates/app/src/main.rs) | 单实例检查、初始化 GPUI Kit 和打开窗口 |
| [ui](../apps/windows/crates/ui/src/lib.rs) | 视图和交互。[运行时](../apps/windows/crates/ui/src/runtime.rs)在 UI 线程处理输入队列、前台应用、计时器和浮层，调用系统适配层执行动作 |
| [core](../apps/windows/crates/core/src) | [模型](../apps/windows/crates/core/src/model.rs)读取编译时嵌入的设备与常用语目录。[引擎](../apps/windows/crates/core/src/engine.rs)按调用方传入的时间推进手势、鼠标移动和组合动作。配置校验和本地持久化在 `settings.rs` |
| [platform](../apps/windows/crates/platform/src) | Windows Raw Input、蓝牙 GATT、WinMM、SendInput、窗口激活、托盘、登录启动与更新检查。非 Windows 构建提供界面开发所需的替代实现 |

[输入适配器](../apps/windows/crates/platform/src/input)只读取已确认来源的按键报告，按设备和报告去重。断连时取消失去来源的按键。窗口内的手势测试使用独立的识别器实例，模拟结果只显示为计数。实体遥控器的映射仍可在后台运行。

[语音适配器](../apps/windows/crates/platform/src/voice)在独立线程验证蓝牙设备、读取语音通知并解码，音频经 WinMM 发送到用户选择的播放端。UI 只接收按键、状态和电量等事件。让第三方听写工具收到这一路音频需要现有回环设备。后续计划提供自有 Windows 虚拟麦克风驱动，当前包不含驱动。

## 构建与发布

从仓库根目录执行 `cd apps/macos` 或 `cd apps/windows`，分别按[Mac 构建说明](../README.md#macos-构建与验证)和[Windows 构建说明](../apps/windows/README.md)操作。SwiftPM 和 Cargo 各自维护锁文件、缓存和产物。历史测量记录中没有前缀的 Swift 路径和命令以 `apps/macos` 为工作目录。

- `ci-macos.yml` 与 `ci-windows.yml` 按路径触发。修改共享数据、图片或许可证时两端都运行。
- [macOS 发布](../.github/workflows/release.yml)沿用 `v*` 标签和原工作流文件名，保持 Sparkle 构建号的连续性。手动重试发布旧标签时，工作流会检查该标签的 SwiftPM 工程位置。签名和更新源详见[发布说明](app-updates.md)。
- [Windows 预览](../.github/workflows/release-windows.yml)使用 `windows-vX.Y.Z-preview.N` 标签，复用 [Windows CI](../.github/workflows/ci-windows.yml) 的构建产物。仅标签构建向 Cargo 传入 `RC_HARNESS_WINDOWS_VERSION`。更新检查按数字版本筛选已上传非空 x64 ZIP 的 Windows 预览标签，忽略 Mac 版本。预发布不占用 Latest，避免影响已安装 Mac 客户端的更新源。
