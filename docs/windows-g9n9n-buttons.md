# Windows 上的 G9N9N 普通按键实测

2026-12-28，在 Windows 11（内部版本 26300）上测试一只 Chromecast Remote，型号字符串 A0，固件 26.2。蓝牙语音可用。实按方向上、长按 OK 和音量加后，标准输入及 Google 厂商通知均未收到可用按键。这个结果仅适用于本次设备组合。

## 遥控搭子与 RcHarness 的按键来源

[遥控搭子 Windows v26-12-27.598](https://github.com/zfdang/remote-buddy-windows/blob/v26-12-27.598/docs/g9n9n-buttons.md)从 Windows 驱动宿主内部取得普通键报告，再按型号解析。RcHarness 从 Windows 公开的 Raw Input 和已确认身份的 HID 接口接收报告。[索引解析器](../apps/windows/crates/platform/src/input/google.rs)支持该型号在报告 ID 1 后的 1、2、8 字节载荷。两端取得报告的方式不同。

[同固件样本 #98](https://github.com/zfdang/remote-buddy-windows/issues/98)记录了按 OK 时标准 HID 和 Windows 键盘事件均为零，另有蓝牙跟踪事件。该记录只能说明另一台设备的表现。本机需要分别验证 Windows 能否交付真实报告，以及收到报告后能否识别手势。

## SayAll 社区方案对照

| 通道 | 社区验证范围 | 本机结果 |
| --- | --- | --- |
| [Raw Input 方案 #609](https://github.com/GetSayAll/remote-mic-app-windows/pull/609) | [该分支的样机](https://github.com/hackwu-55/remote-mic-app-windows/blob/5e0f977877d7251a2c3f2b356834e1237ec6df77/docs/investigations/evidence/2026-09-18-chromecast-remote-atvv-hid-probe.md#L60-L88)有两个 HID 接口，普通键均从 Consumer Control 到达 | 用 SetupAPI 和 Raw Input 对照同一蓝牙设备，两者都只列出一个 Consumer Control 集合，输入报告长度为 3。监听器确认已连接，实按收到 0 个按键事件 |
| [Google 厂商通知方案 #354](https://github.com/GetSayAll/remote-mic-app-windows/pull/354) | 该分支尝试订阅 `D343BFC5`，[后续实测也曾收不到通知](https://github.com/niejn/remote-mic-app-windows/blob/7b756ce34d0c3bddb2c2624d0f2d3bfcaecc6ef2/Testing/WindowsChromecast.md#L382-L431) | 临时测试程序订阅成功，实按收到 0 条通知，包含未知格式在内。结束时蓝牙仍连接，通知设置与测试前相同 |
| [蓝牙事件方案 #629](https://github.com/GetSayAll/remote-mic-app-windows/pull/629) 和 [#637](https://github.com/GetSayAll/remote-mic-app-windows/pull/637) | #629 报告在前两条通道都无数据时，通过 BthPort ETW 得到完整按键值，逐键验证了 14 键 | 此前的限时诊断只收到截短的数据，无法确定完整键值。本轮没有重新采集系统事件，也没有更改全机蓝牙诊断设置 |

## 如何判断测试是否有效

先按[共享设备目录](../shared/devices/remotes.json)核对配对设备和 PnP 身份，再确认蓝牙连接状态。本次缓存与非缓存查询都在服务 `D343BFC0` 下找到 5 个特征，只有 `D343BFC5` 支持通知。测试期间保留服务、特征和回调，先统计通知总数，再检查长度与按键格式。这样可以区分没有收到通知和解析器不识别通知两种情况。测试没有读取麦克风音频或向桌面发送按键。

同一只遥控器的 ATVV `00 02` 活动通知不能区分键位。单独运行[描述符回放](../apps/windows/README.md#与-macos-对照的回归测试)能验证 14 键、松手和 OK 长按 550 毫秒的动作。实机验收还需要在按下和松手时收到对应报告。
