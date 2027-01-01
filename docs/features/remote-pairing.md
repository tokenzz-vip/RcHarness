# 遥控器蓝牙配对提示

「连接与语音」页在遥控器图片和型号选择框之间常驻显示配对组合键。切换型号时立即更新，已连接和未连接时都可查看。提示只说明如何操作实体遥控器，不触发配对，也不随用户改绑按键而改变。

两个按键用独立的键帽显示，中间用「+」连接。例如「长按 主页 + 菜单 进行蓝牙配对」，英文为 “Hold Home + Menu to pair”。首次设置向导使用相同的按键和顺序，并保留各型号的详细步骤。

| 型号 | 同时长按的实体按键 |
| --- | --- |
| 小米蓝牙遥控器 2、2 Pro | 主页 + 菜单 |
| Chromecast G9N9N | 返回 + 主页 |
| G10S PRO BT | OK + 返回 |
| Siri Remote 第 2、3、4 代（仅 macOS） | 返回 + 音量加 |

按键顺序由 Swift 的 `RemoteProfile.pairingButtons` 定义，随[设备目录](../../shared/devices/remotes.json)导出为 `pairing_buttons`。两端用[共享样例](../../shared/fixtures/remote-pairing.json)核对各自支持的所有型号。平台范围见[功能支持矩阵](../feature-matrix.md#遥控器)。
