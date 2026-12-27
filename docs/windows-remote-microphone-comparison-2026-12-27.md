# Windows 遥控器收音方案对照

2026-12-27，核对 [SayAll Windows v2.0.5 预览版](https://github.com/GetSayAll/remote-mic-app-windows/releases/tag/v2.0.5) 和 [遥控搭子 Windows v26-12-26.588](https://github.com/zfdang/remote-buddy-windows/releases/tag/v26-12-26.588) 的发布文档及源码。未运行这两个应用。RcHarness 当前能力见[功能支持矩阵](feature-matrix.md)。

**RcHarness Windows 版使用现有虚拟声卡，不随包安装驱动。** 两个参考项目在 Windows 上都使用 VB-CABLE。遥控器提供蓝牙音频，客户端解码后写到虚拟声卡的播放端，输入法从对应的录音端取音。只用遥控器触发快捷键、由电脑麦克风收音时，可以跳过虚拟声卡。

## 两个项目如何处理同一条虚拟线

| 环节 | SayAll Windows | 遥控搭子 Windows |
| --- | --- | --- |
| 安装 | [缺少 VB-CABLE 时引导至官网下载](https://github.com/GetSayAll/remote-mic-app-windows/blob/v2.0.5/docs/installation-and-configuration.md#L45-L57)，单一候选可自动选中 | [向导提供安装入口](https://github.com/zfdang/remote-buddy-windows/blob/v26-12-26.588/docs/virtual-audio-and-driver.md#L14-L49)，安装后重新检测 |
| 播放端 | 支持 `CABLE Input` 和 `CABLE In 16 Ch`。[共享模式输出](https://github.com/GetSayAll/remote-mic-app-windows/blob/v2.0.5/crates/sayall-windows/src/audio.rs#L1360-L1430)遇到占用会重试，还会[按设备描述限制备选端口](https://github.com/GetSayAll/remote-mic-app-windows/blob/v2.0.5/crates/sayall-windows/src/audio.rs#L135-L156) | [优先标准端，排除标为 16ch 的辅助端](https://github.com/zfdang/remote-buddy-windows/blob/v26-12-26.588/src/RemoteBuddy.Platform.Windows/Audio/VirtualAudioAuditor.cs#L369-L445)。用设备容器标识配对播放端与录音端，检查两端是否启用 |
| 录音端与验收 | [检查默认录音端](https://github.com/GetSayAll/remote-mic-app-windows/blob/v2.0.5/crates/sayall-windows/src/audio.rs#L731-L766)，分别提示[没有语音样本、投递失败、未出字等情况](https://github.com/GetSayAll/remote-mic-app-windows/blob/v2.0.5/src/onboarding/voice-failure-text.ts#L14-L28) | [播放已知测试音并从配对的录音端读回比对](https://github.com/zfdang/remote-buddy-windows/blob/v26-12-26.588/src/RemoteBuddy.Platform.Windows/Audio/VbCableLoopbackProbe.cs#L87-L165)，另用[目标工具确认实际转写](https://github.com/zfdang/remote-buddy-windows/blob/v26-12-26.588/README.md#L67-L79) |

[VB-Audio 手册第 6–7 页](https://vb-audio.com/Cable/VBCABLE_ReferenceManual.pdf#page=6)说明两个播放端都能传音，同一时间只能使用一个。无需把电脑的默认播放设备改为虚拟线，否则其他应用的声音也可能进入输入法。

## 在 RcHarness 中配置微信输入法

1. 在[连接与语音](../apps/windows/crates/ui/src/connection/diagnostics.rs)或[首次设置向导](../apps/windows/crates/ui/src/guide.rs)查看检测结果。缺少 VB-CABLE 时点击「前往官网安装」，安装后刷新设备。
2. 点击「使用推荐设备」，优先选择标准 `CABLE Input`。也可手选 `CABLE In 16ch` 或其他回环设备。更换接收设备后需重新勾选「使用遥控器麦克风」。
3. 选用 VB-CABLE 时，RcHarness 仅在[同一设备容器内找到唯一可用的录音端](../apps/windows/crates/platform/src/voice/endpoints.rs)时确认配对。点击「测试虚拟麦克风」，通过 WASAPI 播放测试信号，从配对的 `CABLE Output` [读回并在内存中比对](../apps/windows/crates/platform/src/voice/audio/probe.rs)。其他回环设备仅支持发送测试音。
4. 让微信输入法使用对应的 `CABLE Output`，核对听写快捷键和[麦克风访问状态](https://learn.microsoft.com/en-us/uwp/api/windows.security.authorization.appcapabilityaccess.appcapabilityaccessstatus?view=winrt-26100)。RcHarness [只读查询微信输入法引擎的权限](../apps/windows/crates/platform/src/voice/permission.rs)。若权限被拒绝，请在 Windows 麦克风隐私设置中检查。最后用遥控器说话，确认目标输入框出字。

## 微信输入法点按同步

[SayAll 的录音探测](https://github.com/GetSayAll/remote-mic-app-windows/blob/509ac26e06a6990600544a972ab14ea479cc7422/crates/sayall-windows/src/ime_capture_probe.rs#L12-L34)对比快捷键触发前后的录音会话，并考虑[输入法冷启动延迟](https://github.com/GetSayAll/remote-mic-app-windows/blob/509ac26e06a6990600544a972ab14ea479cc7422/Bugs/2026-12-25-voice-ime-probe-cold-start-split.md#L5-L25)。[遥控搭子 Windows 的手动重置](https://github.com/zfdang/remote-buddy-windows/blob/v26-12-27.598/src/RemoteBuddy.App/ViewModels/MainViewModel.cs#L1730-L1768)避免多点按一次而重新打开听写。

RcHarness 的[自动同步](../apps/windows/crates/ui/src/runtime/tap_sync.rs)只处理听写点按。普通快捷键、长按模式和电脑麦克风保留原有行为。检测条件和开关见 [Windows 语音输入](../apps/windows/README.md#语音输入)。

| 观察结果 | 动作 |
| --- | --- |
| 开始前微信已在配对录音端收音 | 直接开始传音，跳过整次启动快捷键 |
| 微信已开始录音，后续连续至少 300 毫秒确认关闭 | 自动停止遥控器并排空尾音，不再点按。暂时查不到状态时重新计时 |
| 启动后持续未录音 | 给输入法留出 1.6 秒启动时间，持续确认未录音后停止并提示。短按立即结束时，最多等到本轮开始后 1.05 秒再判断是否仍需结束快捷键 |
| 正常结束、取消或断连 | 结束前再次检查，已关闭就跳过结束快捷键。开始时无法判断目标则保留原有成对触发方式。不会凭音量低或静音判定录音已结束 |

## 验收场景

2026-12-27 在 Windows 11 26H2（26300.10251）上，以 Chromecast G9N9N（固件版本未记录）、标准 `CABLE Input` → `CABLE Output` 和微信输入法 3.0.4.27 验证了点按听写。快捷键为 `Ctrl+Alt`。实测时只观察音频会话状态和电平，未保存语音。长按、其他固件和断连后恢复仍待验证。

首次试用时，RcHarness 开始送音后微信停止录音，送音结束时微信又开始录音。等遥控器停止收音，单独关闭微信语音框，再用遥控器点按开始和结束。复测时虚拟线两端电平同步变化，试用者确认有波形并出字，再次点按后两端都停止。此次 Windows 录音会话显示为 `wetype_update.exe`，客户端查询的是 `wetype_server.exe` 的权限，判断实际收音还需核对录音会话。

上述出字测试在加入自动同步前完成。新版已在本机核对空闲录音会话和同步开关。[模拟回放](../apps/windows/crates/ui/src/runtime/tap_sync.rs)覆盖微信先开、手动关框、冷启动和取消，以下两项自动纠错场景仍需实机验证。

| 场景 | 预期结果 |
| --- | --- |
| 安装了一条线，同时出现标准端和 16ch 端 | 推荐标准端，显示同一个录音端，只打开用户点选的一路 |
| 多条线、名称截断后重复、录音端禁用或拔除 | 提示具体原因，不换到其他声卡或扬声器 |
| 虚拟线能读回测试音，但输入法进程的麦克风权限被拒绝 | 分别展示回读成功和权限被拒绝，引导用户检查该应用的权限 |
| Chromecast 点按开始、再次点按结束 | 分别核对收到遥控器音频、播放排空、目标输入框出字和停止收音。长按模式独立验收 |
| 微信语音框已打开，再点按遥控器 | 语音框保持打开并收到声音，再次点按后正常关闭 |
| 用遥控器开始后手动关闭微信语音框 | 遥控器随之停止收音，语音框不会重开，下一次轻点可正常开始 |
