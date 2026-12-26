# AGENTS.md

本目录是 **Swift / SwiftPM 原生 macOS 应用**（菜单栏 + SwiftUI + IOHID + CoreBluetooth + CoreAudio HAL 驱动），不是 Wails 项目。上层目录中关于 Wails v3 的约定不适用于这里。

## 环境

- Apple Silicon、macOS 14+、Xcode 16+（Swift 6 工具链，语言模式 v5）。
- SwiftPM 已锁定 Sparkle。新增依赖前先说明理由并征得同意。

## 常用命令

以下命令均在 `apps/macos` 中执行。

```bash
scripts/test_all.sh            # swift test + HAL 驱动 ASan/UBSan 测试 + 音频探针（无权限时跳过）
swift test                     # 仅单元测试
scripts/build_app.sh .build/RcHarness.app
.build/RcHarness.app/Contents/MacOS/RcHarness --render-settings /tmp/pages   # 导出所有页面截图
```

改动 UI 后，用 `--render-settings`（可加 `--dark --narrow`）导出截图检查布局。

## 本机编译与安装

每轮 macOS 相关修改完成后，在回复用户前自动执行以下编译和安装步骤。

1. 使用 `RC_HARNESS_LOCAL_SIGNING_IDENTITY` 指定的固定 Apple 证书。非交互命令未继承该变量时，通过 `zsh -ic` 加载 `~/.zshrc`。确认变量非空、值不是 `-`，且与 `security find-identity -v -p codesigning` 列出的有效身份匹配。身份不可用时停止并报告原因。
2. 运行 `scripts/build_app.sh .build/RcHarness.app`。核对应用及随包 HAL 驱动的签名证书均与固定证书一致，并分别执行 `codesign --verify --deep --strict`。
3. 替换前确认现有目标是 RcHarness（Bundle ID `vip.tokenzz.rcharness`）。如果 RcHarness 正在运行，正常退出并确认旧主进程及 `--remote-volume-guard` 子进程均已结束。退出失败时保留原安装和构建产物，报告仍在运行的进程。
4. 将通过校验的新应用包整体安装到 `/Applications/RcHarness.app`。保留旧包直到已安装的新包通过 `codesign --verify --deep --strict`，并确认主程序与构建产物一致。安装或校验失败时保留构建产物、恢复旧包（若已移开），并报告失败步骤和系统错误。
5. 若安装前 RcHarness 正在运行，从 `/Applications/RcHarness.app` 重新启动。用 `lsof -a -p <新主进程 PID> -d txt` 核对实际加载的主程序位于新包内。启动或进程路径校验失败时报告失败步骤和系统错误。

## 约定

- 主线程类型标注 `@MainActor`；HID、CoreBluetooth、音频输出状态机都只在主队列运行。`AudioDeviceCatalog` 和 `CoreAudioRemoteMicrophonePlayback` 是仅有的跨线程类型。
- 偏好设置键只在 `SettingsKeys.swift` 定义；JSON 值通过 `SettingsStorage` 读写。
- 设备身份（VID/PID、BLE 型号与名称）只在 `RemoteProfile` 定义，不在其他文件写死。
- 合成事件统一走 `SystemEventSender` 的注入点，测试不得向真实会话发送事件。
- 定时逻辑通过 `RemoteVoiceSessionController.Scheduler` 注入，测试使用 `TestClock`，不要用真实等待。
- 日志用 `Log`（os.Logger），语音元数据用 `AudioDiagnostics`；不要用 `print`。
- 驱动与应用共享的常量（如 flush 属性 `'jhfl'`）修改时两边同步，`RefactorTests` 会校验。
- 签名和发布配置（`scripts/sign_macos_code.sh`、`scripts/RcHarness.entitlements`）不要在普通功能任务中改动。

## 文档

- [项目说明](../../README.md) 包含构建、签名和排查方法。
- 用户可见行为变化时，同步更新 [macOS 行为说明](../../docs/behavior.md)。
