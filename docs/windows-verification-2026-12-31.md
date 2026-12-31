# Windows 近期功能验证记录 · 2026-12-31

覆盖 G10S PRO BT 适配、映射与鼠标模式、更新偏好、品牌与中英文界面、应用菜单、小米听写、按键冲突和前台跟随。对照范围从 `789d59e` 到 `d26faa0`，结果包含本次 Windows 工作区修正。对照依据为 [macOS 行为说明](behavior.md)和对应 Swift 实现。本次没有构建或运行 Mac 客户端。

## 验证结果

在 Windows 11 企业版 10.0.26300、Rust 1.99.1 MSVC 下，修改前 358 项常规测试通过，修改后 382 项通过。另行运行的 5 项本机检查全部通过。格式检查、Clippy 和 Release 构建通过。安装后主窗口正常响应，安装文件与构建产物的 SHA-256 一致，安装前后的 7 个配置及备份文件内容一致。

### 窗口和交互

界面复测使用临时配置和独立测试进程，停用遥控器按键及蓝牙语音监听，使用鼠标操作窗口。分别检查了 1120 × 820 默认窗口和 1020 × 772 最小窗口，覆盖中英文和深浅色。安装版另行确认了启动及向导恢复。下表区分窗口操作、菜单命令测试和事件回放。

| 功能 | 操作与观察 |
| --- | --- |
| 前台和编辑目标 | 在两个实际 Windows 进程上分别关联 Cursor 和 WorkBuddy 方案。打开 Claude 的按键编辑弹窗后往返切换，生效方案随前台变化，弹窗保留在 Claude。两个进程是测试窗口，未在 Cursor 或 WorkBuddy 内执行快捷键 |
| 应用绑定与恢复 | 从编辑 DeepSeek 切换到 Claude，核对生效方案仍是默认方案。打开恢复确认，检查目标后取消。编辑和生效相同时只显示「当前生效」 |
| 按键页与连接页 | 检查四款遥控器的图示及按键卡片。G10 的返回与主页共用一键，菜单长按背光锁定。切换鼠标模式、暂停映射后模式按钮隐藏，重新开启回到按键模式。全局按键入口跳到连接页相应位置 |
| 语言与尺寸 | 逐页检查按键、应用绑定、键位方案、组合动作、常用语、连接、设置和统计。修正最小窗口下英文遥控器麦克风说明被截断的问题，复测通过。检查了组合动作步骤、常用语分配、统计空状态与连接页设备提示 |
| 应用菜单 | 用 Win32 创建菜单并检查命令文字、选中及禁用状态。测试进程把菜单命令交给实际处理函数，确认重复打开关于窗口只保留一个，切换语言同步刷新。打开反馈后连续请求设置和向导，表单未丢失。取消后返回原编辑页。没有发送反馈 |
| 检查更新 | 勾选预发布版后重启，预发布仍开启，自动检查仍关闭。使用本地发布列表测试分页、版本选择和过滤。用空的候选列表复测手动检查结果在反馈弹窗上方显示，底层按键提示不再穿过弹窗。未下载或安装远端版本 |
| 小米 2 和 2 Pro | 电脑麦克风可选择点按，切换遥控器麦克风后只能启用长按，仍可预设点按键。保存前切回电脑麦克风会还原点按。2 Pro 保存并重启后仍为点按，未影响小米 2 |
| Chromecast 快捷键 | 旧配置中的 `Ctrl+Alt` 在点按选择器中高亮左 Ctrl、左 Alt，显示已选 2/2。确认、保存并读回临时文件后仍为 `Ctrl+Alt`，长按独立保留 `RCtrl` |
| 重新启动 | 正式安装版恢复到原先未完成的第 2 步「系统权限」，输入监听已就绪，显示微信输入法引擎已获权限。向导内普通按键仅用于检测 |

### 自动回放和配置测试

| 路径 | 核对的边界 |
| --- | --- |
| [前台切换](../apps/windows/crates/core/tests/foreground_edges.rs)和[运行时](../apps/windows/crates/ui/src/runtime.rs) | 切换进程停止连删、释放输出、取消普通手势。打开目标应用后，即使目标原来就在前台、下一步延迟为零，也要等待新的前台确认。被拒、超时或切错应用不继续发送 |
| [按键输出](../apps/windows/crates/platform/src/desktop.rs) | 重放第一次松手至第二次按下间隔 88 毫秒的双击下键。已保存的点按热键为左 Ctrl 和左 Alt 时，即使切回长按右 Ctrl，仍会按条件改用右 Alt 发送普通组合，再反序释放。其他型号的备用听写键占用右 Alt 时不替换。详见[布局限制](features/windows-presets.md#避免误触微信点按听写) |
| [快捷键录制](../apps/windows/crates/ui/src/shortcut/recording.rs)与[语音选键](../apps/windows/crates/ui/src/mapping/voice/picker.rs) | 松开录制前按住的其他键不会提前提交。检查 Shift 加符号、重复按键、多主键重试、左右修饰键、未改动时保留原始顺序和拼写。`Ctrl+,` 以界面键盘事件测试，排除连发、其他修饰键及字符输入 |
| [小米触发](../apps/windows/crates/ui/src/runtime/voice_key.rs)和[尾音排空](../apps/windows/crates/core/tests/voice_drain.rs) | 电脑麦克风点按在 HID 松手后等待 50 毫秒，快速连续点按配对，按其他键结束时消费该键。验证 F5 连发过滤和取消，首个原生 F5 仍可能生效 |
| [蓝牙语音](../apps/windows/crates/platform/src/voice/codec.rs)与[G10](../apps/windows/crates/platform/src/voice/codec/g10/tests.rs) | Chromecast 开麦拒绝、首帧超过 1 秒、连续 2 秒无音频、单段 120 秒时结束并排空本次收音，正常连接可重用。检查 G10 超时关闭后立即重试和旧停止通知迟到 |
| [微信录音同步](../apps/windows/crates/ui/src/runtime/tap_sync.rs) | 已在录音、手动关闭、启动未响应、录音查询未返回和断线。冷启动期间尚未完成的查询不会无限延后结束操作 |
| [导入与恢复](../apps/windows/crates/core/tests/configuration_import.rs)和[七步向导](../apps/windows/crates/core/tests/setup_flow.rs) | 小米两种麦克风的模式校验、两套快捷键、导入预览、连续恢复、写入失败保护、向导中按键隔离、重启及断连后重新检测 |

### 本机设备检查

| 检查 | 结果与限制 |
| --- | --- |
| G9N9N 描述符 | Windows 显示 Chromecast Remote 已连接。使用本机设备描述符回放 14 个普通键和 OK 长按通过。此前的[实体键报告缺失](windows-g9n9n-buttons.md)仍需在真实按压时验证 |
| 音频端点 | 标准 VB-CABLE 就绪，推荐播放端为 CABLE Input，配对录音端和默认输入均为 CABLE Output |
| VB-CABLE 实际回读 | 仅向配对虚拟线发送测试信号并从录音端回读，比对通过。没有采集遥控器说话音频 |
| 微信输入法权限 | 当前用户引擎连续三次返回允许 |
| 微信输入法录音会话 | 连续三次查询均为空闲。覆盖会话识别和查询，未触发微信听写 |

## 复测方法

在 `apps/windows` 按 [Windows 构建规则](../apps/windows/AGENTS.md)运行以下命令。最后一条依赖本机的 G9N9N、微信输入法和 VB-CABLE，会在已核实的虚拟线中发送测试信号。运行前确认没有正在使用这条线的录音任务。

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked --bin RcHarness
cargo test --locked -p rcharness-platform --lib -- --ignored --nocapture --test-threads=1
```

## 待真机验收

1. 小米 2 检查单击、双击下键时目标应用响应和微信是否误启动，复测长按右 Ctrl 出字与松手停止。小米 2、2 Pro 分别检查电脑麦克风点按开始和结束。本次检查时小米未连接。
2. Chromecast 重新采集实体普通键报告，在同一条语音连接上试验开麦失败后再次点按、实际出字和结束录音。
3. G10 本次未检测到设备。仍需实测按键、背光、飞鼠与拖动、电量、听写及断连重连。
4. 实测 Windows 通知区域右键菜单、物理键盘录制、不同缩放比例的多屏切换，以及七步向导从连接实体设备到语音试用的完整流程。各型号对外支持范围见[功能支持矩阵](feature-matrix.md)。
