# macOS 开发指南

本机开发需要 macOS 14 或更高版本、Xcode 16 或更高版本（Swift 6 工具链）和 Python 3。客户端使用 SwiftUI 和 Swift 5 语言模式。[SwiftPM](../apps/macos/Package.swift) 已固定 Sparkle 的版本，无需单独安装。

从仓库根目录执行一次 `cd apps/macos`。除[采集卡顿信息](#采集卡顿信息)外，以下命令都在这个目录运行。

## 运行测试

| 验证范围 | 命令 |
| --- | --- |
| 一组用例，以常用语分配为例 | `swift test --filter PhraseAssignmentTests` |
| 全部 Swift 测试 | `swift test` |
| 完整检查 | `scripts/test_all.sh` |

[完整检查脚本](../apps/macos/scripts/test_all.sh)在后台测试构建和发布脚本，同时依次运行 Swift 测试、虚拟麦克风 HAL 驱动的 ASan/UBSan 测试和音频探针。缺少录音权限或回环设备时会跳过探针。任一组测试失败，脚本都会返回非零退出码。

## 构建并运行

先运行 `security find-identity -v -p codesigning`，从列表中选定有效的 Apple 签名证书。将下方占位文字替换为证书指纹，构建时始终使用同一身份。变量不能留空或设为 `-`。若已在 `~/.zshrc` 中导出该变量，非交互终端可通过 `zsh -ic` 加载配置。

```bash
export RC_HARNESS_LOCAL_SIGNING_IDENTITY='替换为证书指纹'
scripts/build_app.sh .build/RcHarness.app
```

确认应用和随包驱动的 `Authority` 均与所选证书一致，并分别验证签名。

```bash
codesign -dv --verbose=2 .build/RcHarness.app
codesign -dv --verbose=2 .build/RcHarness.app/Contents/PlugIns/RcHarnessMicrophone.driver
codesign --verify --deep --strict .build/RcHarness.app
codesign --verify --deep --strict .build/RcHarness.app/Contents/PlugIns/RcHarnessMicrophone.driver
```

从菜单栏退出正在运行的 RcHarness，再执行 `open .build/RcHarness.app`。应用只允许一个实例运行，旧实例仍在时会直接显示旧窗口。要替换「应用程序」里的版本，请按[本机编译与安装](../apps/macos/AGENTS.md#本机编译与安装)操作。

### 分别构建 Apple Silicon 和 Intel 版本

[构建脚本](../apps/macos/scripts/build_app.sh)默认使用当前进程的架构。交叉编译时可分别指定目标架构和输出目录，保留两个版本。

```bash
RC_HARNESS_ARCH=arm64 scripts/build_app.sh .build/apps/arm64/RcHarness.app
RC_HARNESS_ARCH=x86_64 scripts/build_app.sh .build/apps/x86_64/RcHarness.app
```

打包时会检查主程序、HAL 驱动、Sparkle 框架和辅助进程的架构及最低系统版本。Intel 上的蓝牙连接、HID 按键和 HAL 驱动加载仍需用 Intel Mac 验收，Rosetta 无法覆盖这些硬件场景。

## 导出界面截图

构建后用 `--render-settings` 导出预览。截图使用临时配置，不连接遥控器。用 `--dark` 和 `--narrow` 检查深色外观及最窄窗口。强调色可选 `graphite`（默认）、`cobalt`、`teal` 或 `iris`。

```bash
.build/RcHarness.app/Contents/MacOS/RcHarness --render-settings /tmp/rcharness-pages
.build/RcHarness.app/Contents/MacOS/RcHarness --render-settings /tmp/rcharness-pages-dark --dark --narrow --color-mode cobalt
```

用 `--remote-profile` 选择遥控器，用 `--harness` 指定应用方案（默认 `chatgpt`）。以下示例分别预览小米 RC001-MS 的 Claude 方案和 G10S PRO BT 的 ChatGPT 方案。

```bash
.build/RcHarness.app/Contents/MacOS/RcHarness --render-settings /tmp/rcharness-claude --remote-profile xiaomi-rc001 --harness claude
.build/RcHarness.app/Contents/MacOS/RcHarness --render-settings /tmp/rcharness-g10s --remote-profile g10s-pro-bt
```

导出流程会演示如何改键。最后生成的 `shortcut-overview.png` 含演示改动。更新 README 时，请用同一遥控器和同一套默认方案分别截取「按键映射」和「查看快捷键」，核对两张图上的单击、双击和长按动作。

核对布局和设备差异时可参阅[界面与运行时行为](behavior.md)、[小米 RC001-MS 适配](xiaomi-rc001.md)和[Google G9N9N 适配](google-g9n9n.md)。

## 采集卡顿信息

窗口或菜单无响应时，先保留进程。脚本只识别从 `/Applications/RcHarness.app` 启动的主程序，无法采集 `.build` 下的开发版。在**仓库根目录**运行以下命令。

```bash
apps/macos/scripts/capture_hang.sh
```

等终端显示「采集完成」后再强制退出。脚本会将线程采样、系统版本、签名和最近 5 分钟的应用日志写入 `apps/macos/.build/diagnostics/hang-*`，如有本地音频诊断日志也会一并复制。公开反馈前请先检查文件，移除不想公开的信息。

## 测量音频时延

在 `apps/macos` 下按场景选择命令。

- `scripts/test_audio_output.sh --latency` 测量健康查询、调度、清空缓冲、停止播放和设备枚举的耗时。需要录音权限和已安装的回环设备。
- `scripts/capture_audio_latency.sh 30` 用 Instruments 记录 30 秒的操作区间和等待线程。默认采集「应用程序」中的 RcHarness。测试开发版时，将主进程 PID 作为第二个参数传入。等 `xctrace` 提示开始录制后再复现问题。

测量结果与异常场景见[音频主线程时延记录](audio-main-thread-latency.md)。

## 发布与更新

[持续集成](../.github/workflows/ci-macos.yml)和[发布工作流](../.github/workflows/release.yml)分别在两种架构的机器上运行原生测试和构建。Apple Silicon 使用 Xcode 27.1，Intel 使用 `macos-15-intel` 自带的工具链。

推送 `v1.9.0` 这类标签会触发正式版发布。预发布标签可追加 `-alpha.N`、`-beta.N` 或 `-rc.N`，序号从 1 开始，例如 `v1.9.0-beta.1`。发布后核对首页[支持的遥控器](../README.md#支持的遥控器)和[下载表](../README.md#下载与安装)中的版本号与下载链接。正式版链接使用 `releases/latest`，预发布版链接指定具体标签。

两种架构均完成签名、公证和校验后，工作流才会一起发布 DMG、校验和及各自的更新源 `appcast-arm64.xml` 和 `appcast-x86_64.xml`。旧版 Universal 用户需手动安装一次对应架构的版本，后续由 Sparkle 沿用该架构的更新源。

维护发布时请核对[签名与更新源](app-updates.md#更新源与签名)和[版本发布步骤](app-updates.md#每次发布)。修改驱动或共享协议时还需按[虚拟麦克风同步更新](app-updates.md#虚拟麦克风同步更新)递增驱动构建号。
