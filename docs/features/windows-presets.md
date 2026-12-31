# Windows 内置按键方案

首次创建配置时，每款遥控器都有「默认方案」和六套应用方案。「默认方案」起初与 ChatGPT 方案的键位一致，后续可独立修改。应用切换按前台进程文件名匹配，例如 `Cursor.exe`。在浏览器里打开网页时，前台进程通常是浏览器。不会按网站地址切换方案。**未匹配的应用也会收到当前默认方案发送的快捷键。**

## 常用操作

下表适用于桌面应用的默认快捷键。确认键单击为 Enter，长按打开常用语。除 WorkBuddy 外，双击确认键发出 `Ctrl+N` 新建会话。菜单键在 Chromecast 上对应 YouTube。G10 的菜单键默认由全局按键控制，详见[下文](#g10s-pro-bt)。

| 应用与快捷键来源 | 上、右、下、左双击 | 音量＋、－双击 | 菜单单击、双击 |
| --- | --- | --- | --- |
| [ChatGPT](https://learn.chatgpt.com/docs/reference/commands) | 最近聊天 1 至 4 | 最近聊天 5、6 | 打开命令菜单、新建临时聊天 |
| [Claude 的 Code 标签页](https://code.claude.com/docs/en/desktop#keyboard-shortcuts) | 选择环境 1 至 4 | 选择环境 5、6 | 下一个会话、新建环境 |
| [Cursor](https://cursor.com/docs/reference/keyboard-shortcuts) | 侧边面板、下一个会话、命令面板、上一个会话 | 切换模型、切换 Agent 模式 | 切换 Agent 布局、新建会话标签页 |
| [DeepSeek Harness](https://github.com/deepseek-ai/deepseek-harness/blob/22f5e5ba5fe4990824a6d5101e75d752763d9ac0/packages/client/ui-workspace/src/client/shortcuts.ts) | 搜索会话、右侧面板、工作区文件、左侧栏 | 放大、缩小字号 | 搜索会话、分叉会话 |
| [WorkBuddy](https://www.workbuddy.cn/docs/workbuddy/Task-Management) | 定位当前任务、下一个任务、全局搜索、上一个任务 | 未设置 | 查看快捷键、切换鼠标模式 |
| [OpenCode Desktop](https://github.com/anomalyco/opencode/blob/d5ff58d5cd2b14b7208761a1ce52c7397d0264b3/packages/desktop/crates/opencode-ui/src/keymap/mod.rs) | 会话标签页 1 至 4 | 会话标签页 5、6 | 切换侧边栏、新建窗口 |

- Claude 选择和新建环境只在新建会话页面生效。Cursor 的模式和消息导航取决于聊天输入框焦点。
- WorkBuddy 未确认 Windows 的新建任务快捷键，双击确认键保持未设置。可在应用的快捷键设置中核对后自行绑定。
- 小米 RC001-MS 的 ChatGPT 方案还支持长按上、下切换相邻会话或标签页，长按菜单查看快捷键。

### 避免误触微信点按听写

ChatGPT 最近聊天 1 至 6 和 DeepSeek 的分叉会话、右侧面板、面板全屏共用 `Ctrl+Alt` 前缀。例如双击下键时，ChatGPT 方案发送 `Ctrl+Alt+3`。如果微信用左 Ctrl 和左 Alt 启动点按听写，两个修饰键就可能触发录音。

输入法可能同时保留长按和点按热键。逍遥控会检查所有型号保存的两套听写快捷键，包括当前未启用的模式。只要其中一套是左 Ctrl 和左 Alt（含 `Ctrl+Alt`），且所有听写快捷键都未占用右 Alt，在标准简体中文和美式键盘布局下，普通含主键的 `Ctrl+Alt` 组合就会改用左 Ctrl 和右 Alt。按下时选定的左右侧一直保留到释放。语音键和只含修饰键的动作按原配置发送。其他键盘布局可能使用 AltGr，维持原有发送方式。

RC001 样机在修复前的两次单击「下」后均未启动微信录音。随后一次双击中，第一次松手到第二次按下间隔 88 毫秒，第二次松手后约 96 毫秒观察到微信录音会话启动。四次均收到方向下，期间未观察到 F5 或右 Ctrl。修复后用相同时序回放，内存接收器记录到左 Ctrl、右 Alt、3 依次按下并反序释放。微信弹框和各应用实际响应仍需实机复测。

### G10S PRO BT

电源、返回和菜单三颗键默认对所有方案生效。单击电源打开运行中的应用列表，长按停止映射。短按返回发送 Esc，双击留空，长按显示桌面。短按菜单播放或暂停，双击切换应用，长按由遥控器切换背光。解除菜单的全局绑定后，短按执行上表的菜单单击动作，双击默认留空。

上一页和下一页分别发送 Page Up 和 Page Down。DEL 单击退格，长按连续退格。独立的播放键默认播放或暂停。

### Chromecast

内置应用方案中，静音、Netflix 单击未设置。双击分别切换到上一个、下一个会话或任务。DeepSeek 改为分割面板和切换面板全屏，需要先聚焦右侧面板。

- Claude 双击上、右、下、左分别切换视图、浏览器、终端和差异面板，双击音量＋、－打开模型和努力程度菜单，双击 YouTube 打开侧边聊天。
- Cursor 双击右切换到下一条消息，双击左打开模式菜单。
- DeepSeek 双击上添加工作区。其余键位依据桌面端[右侧面板](https://github.com/deepseek-ai/deepseek-harness/blob/22f5e5ba5fe4990824a6d5101e75d752763d9ac0/packages/client/ui-sidebar-right/src/client/shortcuts.ts)、[左侧栏](https://github.com/deepseek-ai/deepseek-harness/blob/22f5e5ba5fe4990824a6d5101e75d752763d9ac0/packages/client/ui-layout/src/client/index.ts)、[文件](https://github.com/deepseek-ai/deepseek-harness/blob/22f5e5ba5fe4990824a6d5101e75d752763d9ac0/packages/client/ui-sidebar-files/src/client/index.ts)和[字号](https://github.com/deepseek-ai/deepseek-harness/blob/22f5e5ba5fe4990824a6d5101e75d752763d9ac0/packages/client/ui-theme/src/client/index.ts)的命令定义。

## 编辑和恢复

在「组合动作」按应用标签筛选，可查看或更改实际发送的按键。多个方案引用同一动作时，编辑步骤会同时影响这些方案。应用版本、键盘布局、焦点和自定义快捷键都可能影响结果，仍需在 Windows 实机核对。

恢复默认只重建当前型号下正在编辑的方案。内置方案改名后仍按原方案恢复，「默认方案」恢复 ChatGPT 键位，自建方案恢复通用键位。全局按键、语音设置和动作库保持原样。恢复时优先按动作 ID 找回重命名的动作，再查找原名相同的替代动作。两者都找不到时保持未设置。读取或导入已有配置不会重建动作或覆盖已有映射。
