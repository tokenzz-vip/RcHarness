# 逍遥控（RcHarness）仓库架构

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
- [按键映射](features/key-mapping.md)与[应用绑定](features/application-binding.md)定义通用优先级和验收场景。应用标识、按键码和文件路径由平台解释，现有 Mac 备份只供 Mac 使用。两端用[共享场景](../shared/fixtures/application-binding.json)验证编辑选择与运行方案互相独立。Mac 的[前台路由](../apps/macos/Sources/RcHarness/ForegroundInputRouter.swift)和 Windows 的[前台监听](../apps/windows/crates/platform/src/foreground.rs)配合输入和定时器复查实际前台，按进程变化清理旧手势。

## Windows 客户端

| 模块 | 边界 |
| --- | --- |
| [app](../apps/windows/crates/app/src/main.rs) | 单实例检查、初始化 GPUI Kit 和打开窗口 |
| [ui](../apps/windows/crates/ui/src/lib.rs) | [主面板](../apps/windows/crates/ui/src/dashboard.rs)的导航、外观和交互。[向导](../apps/windows/crates/ui/src/guide.rs)根据型号和实时检测结果推进步骤，试用语音使用独立配置。[运行时](../apps/windows/crates/ui/src/runtime.rs)在 UI 线程处理输入队列、前台应用、计时器和浮层，调用系统适配层执行动作 |
| [core](../apps/windows/crates/core/src) | [模型](../apps/windows/crates/core/src/model.rs)读取编译时嵌入的设备与常用语目录。[引擎](../apps/windows/crates/core/src/engine.rs)按调用方传入的时间推进手势、鼠标移动和组合动作。[首次设置](../apps/windows/crates/core/src/setup.rs)只保存进度提示，不复用设备检测结果。配置校验和本地持久化在 `settings.rs` |
| [platform](../apps/windows/crates/platform/src) | Windows Raw Input、蓝牙 GATT、WASAPI、SendInput、窗口激活、[浮层](../apps/windows/crates/platform/src/popup.rs)、托盘、登录启动、[反馈](../apps/windows/crates/platform/src/feedback.rs)与更新检查。非 Windows 构建提供界面开发所需的替代实现 |

[输入适配器](../apps/windows/crates/platform/src/input)只读取已确认来源的按键报告，按设备和报告去重。断连时取消失去来源的按键。自动化测试通过虚拟时钟回放输入，在发送给系统前比对动作。实体遥控器的映射仍可在后台运行。

G10S PRO BT 通过蓝牙直连。[按键适配器](../apps/windows/crates/platform/src/input/device.rs)核对低功耗蓝牙来源、共享目录的硬件编号和完整设备名，单独读取配件电量。关闭遥控器麦克风时，语音键只使用 HID 的 AC Search 信号。开启后，[语音适配器](../apps/windows/crates/platform/src/voice/gatt/g10.rs)核对唯一的已连接设备、按键接口的蓝牙地址和 PnP 身份。向导可先检查蓝牙连接，只有用户选定接收设备后才能试用。开麦时等待上次关闭完成并核对输出端，再触发听写。[开头的音频](../apps/windows/crates/platform/src/voice/receiver.rs)保留到检测到配对录音端由空闲转为微信输入法单独录音，或触发后满 350 毫秒。

部分 Chromecast 声明 3 字节输入报告，实际读回的是报告 ID 和 8 字节数据。Windows 端先用设备自身的 HID 描述符确认 OK 和方向上键的索引，再按[遥控搭子的 G9N9N 报告格式](https://github.com/zfdang/remote-buddy-windows/blob/v26-12-27.598/docs/g9n9n-buttons.md)解析带 ID 1 的 1、2 或 8 字节载荷。三个长度共用同一按键状态。8 字节载荷只接受单索引加七个零。无效索引和未写满的报告不能触发松手动作。

[兼容读取](../apps/windows/crates/platform/src/input/google.rs)在收到同一蓝牙地址的 ATVV `00 02` 通知时查询已核验的 HID 接口。通知本身无法区分按键。按住时复查松手状态，失去响应时取消。收到同一报告 ID 的原生按下后，该连接改用 Raw Input。若 Windows 未投递按键报告且补读一直为空，客户端无法恢复键位。

[语音适配器](../apps/windows/crates/platform/src/voice)在独立线程验证蓝牙设备、读取语音通知并解码，通过 WASAPI 共享模式写入用户选定的播放端。UI 只接收按键、状态和电量等事件。播放端按设备 ID 定位，旧配置中的 WinMM 名称仅在唯一匹配时生效。设备失效时停止输出，不切换到默认扬声器。

小米 2 和 2 Pro 的按住听写由已核验的 HID 按键触发。[Windows 收音处理](../apps/windows/crates/platform/src/voice/codec.rs)允许蓝牙音频开始通知和按键按下先后到达。遥控器主动收音时，客户端等待它在松手时发送停止通知。只有收到 `START_SEARCH` 且本次按键已获准收音，才向遥控器发送一次 `MIC_OPEN`。等待新一段音频开始时，迟到的停止通知不会取消这次按键。

小米遥控器麦克风输出启动后的前 400 毫秒内，[播放会话检查](../apps/windows/crates/platform/src/voice/audio/startup.rs)跟踪逍遥控自身的静音状态。只有从未静音变成静音，且异步确认配对的 VB-CABLE 录音端只有微信输入法正在使用时，才尝试恢复一次。预先静音、无法确认录音来源、松手、取消或超时均不处理。检查不改动端点、音量或其他应用。

第三方听写工具通过已有的虚拟声卡接收音频，Windows 包不含驱动。[端点检测](../apps/windows/crates/platform/src/voice/endpoints.rs)按设备容器配对 VB-CABLE 的播放端和录音端。[测试音回读](../apps/windows/crates/platform/src/voice/audio/probe.rs)仅打开配对明确的虚拟录音端。[微信输入法权限检查](../apps/windows/crates/platform/src/voice/permission.rs)只查询当前用户会话中 `wetype_server.exe` 的麦克风访问状态。

微信点按同步独立于权限检查。[平台层](../apps/windows/crates/platform/src/voice/wechat.rs)在独立 MTA 线程查询配对录音端的 WASAPI 会话，核对当前登录会话、用户和微信输入法安装路径，识别 `wetype_update.exe` 或 `wetype_server.exe`。查询不打开音频流。[运行时](../apps/windows/crates/ui/src/runtime/tap_sync.rs)只过滤引擎标记的听写点按，成对保留或跳过按下与释放。空闲时不轮询，结束、取消或重连时丢弃未完成的查询。详见[实测与验收](windows-remote-microphone-comparison-2026-12-27.md#验收场景)。

## 构建与发布

从仓库根目录开始，按 [macOS 开发指南](macos-development.md)或 [Windows 构建说明](../apps/windows/README.md#从源码构建)进入相应目录。SwiftPM 和 Cargo 各自维护锁文件、缓存和产物。历史测量记录中没有前缀的 Swift 路径和命令以 `apps/macos` 为工作目录。

- `ci-macos.yml` 与 `ci-windows.yml` 按路径触发。修改共享数据、图片或许可证时两端都运行。
- [macOS 发布](../.github/workflows/release.yml)沿用 `v*` 标签和原工作流文件名，保持 Sparkle 构建号的连续性。手动重试发布旧标签时，工作流会检查该标签的 SwiftPM 工程位置。签名和更新源详见[发布说明](app-updates.md)。
- [Windows 预览](../.github/workflows/release-windows.yml)使用 `windows-vX.Y.Z-preview.N` 标签，复用 [Windows CI](../.github/workflows/ci-windows.yml) 的构建产物。仅标签构建向 Cargo 传入 `RC_HARNESS_WINDOWS_VERSION`。更新检查默认只接受 `windows-vX.Y.Z` 正式标签，勾选「包含预发布版」后也接受预览标签。候选的预发布标记须与标签一致，且须有已上传的非空 x64 ZIP。按数字版本比较，同一版本的正式版高于预览版。预发布不占用 Latest，避免影响已安装 Mac 客户端的更新源。
