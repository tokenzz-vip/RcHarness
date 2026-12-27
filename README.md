<p align="center">
  <img src="assets/brand/rcharness-banner-1280x640-transparent.png" alt="RcHarness" width="640">
</p>

# RcHarness

RcHarness 让你通过蓝牙遥控器操作 ChatGPT、Claude、Cursor、DeepSeek、WorkBuddy、OpenCode 等 AI 对话与编程应用。支持自定义按键、应用切换、鼠标控制、常用语和语音输入，无需额外转接硬件。

**按键方案随前台应用自动切换**，同一实体按键可在不同软件中执行不同动作。

**macOS 正式版**支持 Intel 和 Apple Silicon，要求 macOS 14 或更高版本，提供简体中文界面。下文的遥控器接入、语音和设置说明适用于 macOS 菜单栏应用。

**[Windows x64 开发预览](apps/windows/README.md)** 提供分步设置、按键图示、应用绑定、常用语、组合动作和使用统计。Windows 暂不支持 G10S PRO BT 和 Apple Siri Remote。启用映射会向前台应用发送真实输入，Windows 仍可能执行原生按键动作。已在一台 Chromecast G9N9N 上验证点按收音并通过微信输入法出字。预览包不含虚拟麦克风驱动。其他待测项目见[功能支持矩阵](docs/feature-matrix.md)。

[下载 macOS 正式版](https://github.com/tokenzz-vip/RcHarness/releases/latest) · [快速开始](#快速开始) · [反馈问题](https://github.com/tokenzz-vip/RcHarness/issues)

![按键映射界面：以小米遥控器和 ChatGPT 方案展示单击、双击、长按动作及实体按键对应关系](docs/images/key-mapping.png)

## 核心功能

- **自定义按键**：为单击、双击和长按设置快捷键、系统操作、常用语或组合动作。
- **应用绑定**：管理 ChatGPT、Claude、Cursor、DeepSeek、WorkBuddy、OpenCode 及自定义应用，为不同应用绑定各自的按键方案，切换应用时自动加载对应方案。
- **快速切换**：通过遥控器唤出运行中的应用列表，选择并切换应用。
- **全局按键**：为当前遥控器配置跨应用、跨方案生效的电源键、主页键、TV／输入源键及其他全局按键；语音键独立配置。
- **语音输入**：用遥控器语音键触发输入法或听写工具。默认通过虚拟麦克风传递遥控器音频，也可在语音工具中使用 Mac 内建麦克风或其他麦克风。
- **鼠标模式**　Siri Remote 可在触控面上滑动来移动指针，所有型号都能按住方向键移动。默认按下确认键左击，按住并移动可拖动，按返回键右击。使用 Siri Remote 时，可在「连接与语音 → 鼠标模式设置」分别为鼠标左右键选择中央圆盘、外圈四个方向或全局轻触。具体区域优先，其余位置响应全局轻触。
- **查看快捷键**：从菜单栏右键菜单打开浮窗，查看当前方案、全局按键和语音快捷键。也可将「查看快捷键」绑定到遥控器按键，打开时保留当前应用的键盘焦点。
- **常用语**：保存常用指令，分配至五向按键；单击、双击分别输入两组内容。
- **组合动作**：将多个操作与等待时间编排为可重复执行的动作。
- **系统操作**：可将按键绑定到显示桌面、查看所有窗口、切换应用、原生模式等 macOS 操作。
- **配置与诊断**：支持配置导入导出、替换前恢复、连接诊断、应用内更新和本机使用统计；统计不记录音频或听写内容。

## 界面预览

### 按键映射

“按键映射”页按当前遥控器展示实体按键和连接线，分别配置单击、双击、长按动作；普通动作、组合动作、常用语、系统操作和语音触发都从这里进入。映射开关位于页面标题旁，底部可恢复当前方案的默认映射。

### 应用绑定与键位方案

“应用绑定”页显示内置和手动添加的应用。你可以查看运行状态，为每个应用选择当前遥控器的键位方案，也可以随时启用或停用绑定。当前内置 ChatGPT、Claude、Cursor、DeepSeek、WorkBuddy、OpenCode；自定义应用可继续添加。

“键位方案”页按遥控器型号列出方案。一个方案可以绑定多个应用，修改后同时对所有绑定应用生效；同一应用在不同遥控器上可以使用不同方案。全局按键与语音触发设置独立于方案，在当前遥控器的所有方案和应用间共享。

![在应用绑定页为 ChatGPT、Claude、Cursor、DeepSeek、WorkBuddy、OpenCode 等应用绑定按键方案并管理启用状态](docs/images/harness.png)

### 快速切换应用

默认**单击电源键**唤出运行中的应用列表，使用**左右方向键**选择应用，按**确认 OK**切换。切换后自动应用目标软件绑定的按键方案；按返回或主页键可关闭列表。列表只显示在「应用绑定」中已启用且正在运行的应用。

![快速切换应用浮层中可通过左右方向键选择已运行的应用，确认后切换并加载对应按键方案](docs/images/harness-switcher.png)

### 查看快捷键

![查看快捷键浮窗：ChatGPT 方案的按键映射、全局按键及语音快捷键](docs/images/shortcut-overview.png)

### 连接与语音

「连接与语音」页集中显示当前遥控器、按键连接、语音连接和电量，可选择音频接收设备、调整增益、发送测试音，以及管理全局按键和鼠标模式。虚拟麦克风组件也在这里安装、更新或卸载。组件升级需要管理员授权，并会短暂重启系统音频服务。

![连接与语音界面：遥控器状态、音频接收设备、增益调节与虚拟麦克风组件](docs/images/connection-voice.png)

### 常用语

从侧栏打开「常用语」，可以编辑、排序和分配「继续执行」「检查结果」「解释一下」等指令。每条常用语可保存两组内容。在常用语浮层中，上下左右和 OK 分别对应五个位置，单击输入内容 1，双击输入内容 2。

![常用语界面：五向按键分配、指令列表及两组内容编辑器](docs/images/phrases.png)

### 组合动作、设置与统计

「组合动作」页可把快捷键、系统操作、常用语或其他组合动作编排成多个步骤，设置每步后的等待时间，并用标签筛选。「设置」页提供系统权限、配置导入导出、启动行为、主题与强调色、应用内更新和诊断信息。「使用统计」页按时间范围显示按键次数、语音时长、使用天数、图表和排行，数据只保存在本机。

## 系统与设备

| 遥控器 | 型号 | 使用遥控器麦克风时的语音模式 |
|---|---|---|
| 小米蓝牙遥控器 2 | RC001-MS | 长按 |
| 小米蓝牙遥控器 2 Pro | RC003-MS | 长按 |
| Google Chromecast 遥控器 | G9N9N | 长按或点按（默认） |
| G10S PRO BT 飞鼠遥控器 | G10S PRO BT | 仅适配蓝牙按键，待真机验证 |
| Apple Siri Remote 第 2 代 | A2540 | 按住侧键唤起 Siri 或语音输入，松开结束（实验性） |
| Apple Siri Remote 第 3 代 | A2854 | 按住侧键唤起 Siri 或语音输入，松开结束（实验性） |
| Apple Siri Remote 第 4 代 | A3592 | 按住侧键唤起 Siri 或语音输入，松开结束（实验性） |

> [!CAUTION]
> **兼容性提示**
>
> Google 遥控器仅验证了拼多多店铺「金利达数码科技大全」销售的 G9N9N。**其他店铺、批次或同型号产品尚未验证，兼容性不作保证。**

所有型号均提供实体按键映射和方向键鼠标模式。小米和 Chromecast 关闭「使用遥控器麦克风」后，均可长按或点按触发语音工具。

**G10S PRO BT** 仅支持蓝牙直连。在右上角的遥控器菜单选择该型号，同时长按 OK 和返回键，待指示灯闪烁后，在 Mac 蓝牙设置中连接 `G10_REMOTE`。关闭遥控器自带的飞鼠后，用方向键和 OK 检查按键高亮。开启飞鼠时，指针和鼠标左键由系统处理。语音键、遥控器麦克风和电量暂未适配。详见[按键与验证范围](docs/behavior.md#g10s-pro-bt)。

**Siri Remote** 在设置向导中按[代际](https://support.apple.com/en-za/103233)和[型号](https://appledb.dev/device-selection/Remote.html)选择。靠近 Mac，同时按住[返回和音量加约 5 秒](https://support.apple.com/en-ie/102569)，在系统蓝牙设置中连接新出现的设备。按键连接后，右上角和「连接与语音」会显示 macOS 提供的电量，无需麦克风授权。在「连接与语音 → Siri 键」点「按键设置」可选择「唤起 Siri」或「语音输入」，也可从「按键映射」或设置向导中设置。两种用途共用同一套麦克风设置。

在「连接与语音 → Siri 键」或向导的连接步骤，首次使用时点「安装并启用」，已注册服务时点「启用麦克风」。点击即同意启用蓝牙实时诊断，并在退出 RcHarness 后由后台进程保持已确认的诊断连接。

首次使用时，RcHarness 会先注册语音服务。若自动打开「登录项与扩展」，请允许 RcHarness 在后台运行，返回原页面即可继续，无需再点启用。按 macOS 提示完成管理员验证。只有按住 Siri 键才会收音，松开即停止收音。

- **唤起 Siri**　将 Mac 的声音输入设为同一接收设备。按住侧键说话，松开结束。
- **语音输入**　在听写工具中选择同一接收设备，把“按住说话”快捷键设为「按键映射 → Siri 键」中的长按快捷键。按住侧键说话，松开结束。RcHarness 不另设单次收音时长上限。Siri Remote 全系列禁用点按模式，旧配置会自动切回长按。RcHarness 不会自动改用 Mac 麦克风。

**一次授权，同一会话内可随时更换 Siri Remote。** 显示「实时诊断已启用」后，新连接、重连或切换第 2、3、4 代遥控器都无需再次授权。选中对应型号并开启映射后，应用核对按键来源，只从按住 Siri 键的那只遥控器收音。

**与 SayAll 同时使用时，以已确认的诊断会话为准。** 若 SayAll 先占用蓝牙诊断配置，RcHarness 会提示冲突。启用前会核对系统偏好和配置文件，建连时会识别本次设置的延迟写入。若 RcHarness 已显示「实时诊断已启用」，之后 SayAll 启动、重新打开或重试连接时同时开启文件跟踪并关闭额外鉴权，RcHarness 会逐次核对并尝试恢复这两项保护，保留现有连接。系统诊断配置由整台 Mac 共享，无法保证独占。持续冲突时请只保留一个遥控器语音应用。

**退出 RcHarness 会停止收音并关闭遥控器麦克风。** 已确认的诊断连接由当前用户的普通后台进程保持，没有空闲时限。空闲时不解码、不录音。重新打开应用只会接回仍有效的连接，不会自动收音或申请新授权。启用尚未完成时退出会取消本次请求。

要彻底结束诊断，右键点击菜单栏图标并选择「结束实时诊断」。选中 Siri Remote 时，也可以在「连接与语音 → Siri 键」点「停用麦克风」或「结束实时诊断」。切换品牌或型号、遥控器断连、退出映射或 Mac 休眠只会结束当前收音。注销、切换登录用户、重启 Mac、系统撤销授权或后台进程异常中断都可能使会话失效。失效后需手动重新启用。

停用后，RcHarness 会分别检查遥控器停麦结果和系统设置恢复进度。若提示未能确认停止收音，请断开原遥控器。若提示上次诊断尚未结束，请稍后点「重新检查配置」。重新检查可以接回已有连接或继续上次清理，不会自动申请授权或收音。

建连时会短暂关闭整台 Mac 的蓝牙诊断额外鉴权，其他本机进程也可能获得诊断访问。连接确认或 1 秒计时到期时请求恢复鉴权。实时诊断可能涉及其他蓝牙设备。RcHarness 不开启文件跟踪，也不将授权凭据写入磁盘。详见[配置步骤和限制](docs/behavior.md#siri-remote)。

## 快速开始

1. 下载对应架构的 DMG：Apple Silicon 选 [RcHarness-macos-arm64.dmg](https://github.com/tokenzz-vip/RcHarness/releases/latest/download/RcHarness-macos-arm64.dmg)，Intel 选 [RcHarness-macos-x86_64.dmg](https://github.com/tokenzz-vip/RcHarness/releases/latest/download/RcHarness-macos-x86_64.dmg)（固定链接始终指向最新正式版），打开后将 `RcHarness.app` 拖入“应用程序”。
2. 打开 RcHarness，跟随首次设置向导授予系统权限、选择遥控器型号并完成蓝牙配对。可以从菜单栏的「设置向导」继续未完成的步骤。
3. 在「应用绑定」页启用或添加应用，为当前遥控器选择键位方案，再到「按键映射」点击实体按键卡片配置动作。

### 配置语音输入

1. 使用遥控器麦克风时，按向导提示安装随应用提供的虚拟麦克风组件（需管理员授权），然后在输入法或听写工具中选择同一接收设备。小米和 Chromecast 使用其他麦克风时，关闭「使用遥控器麦克风」，再到语音工具里选择所需设备。
2. 在向导中选择遥控器支持的语音触发方式，并在目标工具中设置相同的快捷键。向导可直接打开本机已安装的微信输入法、豆包输入法和 Chatterfly 的语音快捷键设置。
3. 在目标应用的文本框中按遥控器语音键试用，确认收到听写结果。语音识别由你选择的输入法或听写工具完成。

![首次设置向导的语音快捷键步骤，含微信输入法、豆包输入法和 Chatterfly 设置入口](docs/images/setup-voice.png)

### 默认全局按键

小米与 Chromecast 的默认全局按键对当前遥控器的所有方案和应用生效。

| 按键 | 单击 | 双击 | 长按 |
|---|---|---|---|
| 电源键 | 打开运行中的应用列表 | 未设置 | 停止遥控器映射 |
| 主页键 | 显示桌面 | Escape | 未设置 |
| 小米 TV 键／Chromecast 输入源键 | 切换应用 | 查看所有窗口 | 显示桌面 |

G10S PRO BT 的全局按键可在「连接与按键」中设置。电源键沿用上表操作。长按返回键触发主页，默认显示桌面。播放 / 暂停键单击控制播放，双击切换应用，长按查看所有窗口。

Siri Remote 的电源键单击打开运行中的应用列表。长按电源键可能让 Mac 进入睡眠，因此停止映射改为长按 TV 键。TV 键的单击和双击沿用主页键设置。播放 / 暂停键单击控制播放，双击切换应用，长按查看所有窗口。

这三项固定保留，第一项必选，后两项可留空。可在连接页的「全局按键」中添加其他全局按键，也可从主面板或菜单栏重新启用遥控器映射。

## 常见问题

- **按键无反应或重复触发**：检查“输入监控”“辅助功能”权限和“启用遥控器映射”开关；退出其他遥控器映射软件，再关闭并重新开启映射。
- **语音没有声音**：先确认目标语音工具选中了所需麦克风，并已获得麦克风权限。使用遥控器麦克风时，再到「连接与语音」检查语音连接、接收设备和测试音。
- **Siri Remote 显示「重新检查配置」**　先从菜单栏退出 SayAll（进程名 RemoteMic）等遥控器语音应用，在「连接与语音 → Siri 键」点「重新检查配置」。若仍提示文件跟踪已开启或额外鉴权已关闭，可点「清除冲突配置」。管理员验证后会关闭全机蓝牙诊断文件跟踪、恢复额外鉴权并自动复查，不会开启麦克风。
- **想切换语音触发方式**　在「按键映射」页打开语音键，选择可用的模式及对应快捷键。Siri Remote 只支持长按。小米使用遥控器麦克风时也只支持长按。
- **配置需要迁移到另一台 Mac**：在“设置 → 配置导入与导出”导出配置文件；导入时先查看预览，确认后才替换当前配置。每次替换会保留一份可恢复的替换前配置。
- **需要反馈问题**：打开「设置 → 诊断与支持 → 提交反馈」，描述问题并附上复现步骤。表单会填写版本和遥控器型号，可以预览并勾选诊断信息。也可以通过「复制诊断信息」获取完整状态。音频诊断日志位于 `~/Library/Logs/RcHarness/audio.log`，只记录计数和时延。应用内直提接口见[反馈服务部署](services/feedback/README.md)。
- **窗口和菜单无响应**：强制退出前，在仓库根目录运行 `apps/macos/scripts/capture_hang.sh` 采集线程与日志，结果位于 `apps/macos/.build/diagnostics/`。

## 开发

两个客户端独立构建，行为规范和测试数据共用。详见[仓库架构](docs/architecture.md)和[共享数据说明](shared/README.md)。

| 目录 | 用途 | 从仓库根目录运行 |
| --- | --- | --- |
| [apps/macos](apps/macos) | Swift、SwiftUI、SwiftPM、HAL 驱动 | `apps/macos/scripts/test_all.sh` |
| [apps/windows](apps/windows) | Rust、GPUI Kit、Cargo 工作区 | `cargo test --manifest-path apps/windows/Cargo.toml --workspace --locked` |
| [shared](shared) | 设备目录、内置常用语、手势回放 | 两端原生测试读取相同文件 |

### macOS 构建与验证

以下命令均在 `apps/macos` 下执行。macOS 客户端使用 Swift、SwiftUI 和 Swift Package Manager，通过 Sparkle 2 提供应用内更新（SwiftPM 固定版本及校验和）。ARM CI 与发布使用 **Xcode 27.1 / Swift 6.4**，Intel 使用 `macos-15-intel` runner 自带的 Xcode / Swift 工具链，最低运行系统为 macOS 14。

`scripts/build_app.sh` 默认只构建当前进程架构，可通过 `RC_HARNESS_ARCH=arm64` 或 `RC_HARNESS_ARCH=x86_64` 明确指定。主程序、HAL 驱动及 Sparkle 框架和辅助进程均只保留目标架构，打包时逐一检查架构和最低系统版本。CI 分别在 ARM 与 Intel runner 上执行原生测试和构建；发布流程分别签名、公证，待两种架构都成功后统一发布 DMG 及各自的更新源，安装包仅提供 DMG 格式。Sparkle 更新源使用 DMG。Intel 真机上的蓝牙、HID 和 HAL 加载仍需端到端验收；Rosetta 测试不能替代硬件验收。

本机构建前，将 `RC_HARNESS_LOCAL_SIGNING_IDENTITY` 设置为 `security find-identity -v -p codesigning` 列出的有效 Apple 签名身份，值不能是 `-`。若配置在 `~/.zshrc` 中，非交互构建时通过 `zsh -ic` 加载。

```bash
cd apps/macos
scripts/test_all.sh
scripts/build_app.sh .build/RcHarness.app
open .build/RcHarness.app

# 分别构建（也支持交叉编译）；使用独立输出目录保留两个版本。
RC_HARNESS_ARCH=arm64 scripts/build_app.sh .build/apps/arm64/RcHarness.app
RC_HARNESS_ARCH=x86_64 scripts/build_app.sh .build/apps/x86_64/RcHarness.app
```

日常开发可用 `swift test --filter PhraseAssignmentTests` 只跑一组用例，或用 `swift test` 运行全部 Swift 测试。

`scripts/test_all.sh` 在后台运行构建和更新源脚本测试，同时依次执行 Swift 测试、HAL 驱动 ASan/UBSan 测试和音频探针。缺少权限或回环设备时跳过音频探针。脚本最后汇总发布测试结果，任一组失败都会返回非零退出码。

构建后，应用及随包 HAL 驱动应使用同一签名身份，并通过 `codesign --verify --deep --strict` 校验。

音频主线程时延测量：`scripts/test_audio_output.sh --latency` 输出健康查询、调度、flush、停止及设备枚举的耗时分布；`scripts/capture_audio_latency.sh 30` 采集 Instruments 时间区间和等待线程。基线结果与尚待验证的异常场景见[专项测量记录](docs/audio-main-thread-latency.md)。

界面改动后导出截图检查布局；此模式使用临时配置，不连接遥控器：

```bash
.build/RcHarness.app/Contents/MacOS/RcHarness --render-settings /tmp/rcharness-pages
# 可用 --color-mode 指定 graphite（默认）、cobalt、teal 或 iris
.build/RcHarness.app/Contents/MacOS/RcHarness --render-settings /tmp/rcharness-pages-dark --dark --narrow --color-mode cobalt
# 按当前型号导出指定应用的映射（默认 chatgpt）
.build/RcHarness.app/Contents/MacOS/RcHarness --render-settings /tmp/rcharness-claude --remote-profile xiaomi-rc001 --harness claude
.build/RcHarness.app/Contents/MacOS/RcHarness --render-settings /tmp/rcharness-g10s --remote-profile g10s-pro-bt
```

详细说明：[界面与运行时行为](docs/behavior.md) · [小米 RC001-MS 适配](docs/xiaomi-rc001.md) · [Google G9N9N 适配](docs/google-g9n9n.md)

### macOS 应用内更新与发布

在「设置」点击「检查更新」，可在应用内查看新版本、下载、校验签名并重启安装。默认只检查正式版。勾选「包含预发布版」后，手动和自动检查也会查找 alpha、beta 和 rc 版本。「自动检查更新」独立控制 Sparkle 的定期检查，默认关闭，安装仍需用户确认。

应用升级重启后，若本机已安装的虚拟麦克风组件版本较旧，会自动发起同步更新并请求 macOS 管理员授权；更新会短暂重启系统音频服务。取消或失败时在「连接与语音」重试。未安装组件的用户不会被自动安装。

推送 `v1.9.0` 这样的标签会发布正式版。追加 `-alpha.N`、`-beta.N` 或 `-rc.N` 会发布 GitHub Pre-release，例如 `v1.9.0-beta.1`。序号从 1 开始，首页的固定下载链接仍指向最新正式版。

每个版本都附带 Apple Silicon 的 `appcast-arm64.xml` 和 Intel 的 `appcast-x86_64.xml`。旧版 Universal 应用仍使用 `appcast.xml`，切换时需从版本历史手动下载一次对应架构的新版，之后自动沿用该架构更新源。实现及发布维护步骤见 [更新发布说明](docs/app-updates.md)。

## 赞助商

| 赞助商 | 介绍 |
|---|---|
| <a href="https://tokenzz.vip/"><img src="assets/sponsors/tokenzz.png" alt="TokenZZ 标志" width="96" height="96"></a> | 我们只是 token 的搬运工，官方纯净 token 转发。 |

## 致谢

感谢 [JoyHarness](https://github.com/nixihz/JoyHarness) 与 [无线麦 SayAll](https://github.com/HD838A/remote-mic-app) 提供的遥控器按键、蓝牙语音及虚拟麦克风实现参考。

## 许可证

Copyright (c) 2026 tokenzz-vip。以 [GNU 通用公共许可证 v3.0（GPL-3.0-only）](LICENSE) 发布。

## Star History

<a href="https://www.star-history.com/#tokenzz-vip/RcHarness&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=tokenzz-vip/RcHarness&amp;type=Date&amp;theme=dark">
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=tokenzz-vip/RcHarness&amp;type=Date">
    <img src="https://api.star-history.com/svg?repos=tokenzz-vip/RcHarness&amp;type=Date" alt="RcHarness GitHub Star 数量随时间变化的趋势图" width="800">
  </picture>
</a>
