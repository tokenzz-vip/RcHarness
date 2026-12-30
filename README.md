<img src="assets/brand/rcharness-icon-v2.png" align="right" width="80" alt="">

# 逍遥控（RcHarness）

用蓝牙遥控器在电脑上听写、输入常用语、切换窗口和控制鼠标。**按键方案随前台应用自动切换**。你可以自定义按键，也可以直接使用 ChatGPT、Claude、Cursor 等内置方案。

[下载与安装](#下载与安装) · [macOS 使用指南](docs/macos-guide.md) · [Windows 使用指南](apps/windows/README.md) · [功能支持矩阵](docs/feature-matrix.md) · [公开反馈](https://github.com/tokenzz-vip/RcHarness/issues)

## 支持的遥控器

| 遥控器 | macOS | Windows x64（开发预览） |
| --- | --- | --- |
| 小米蓝牙遥控器 2、2 Pro | 正式版支持 | 支持 |
| Google Chromecast G9N9N | 正式版支持 | **部分支持**（[样机可点按听写，普通键无响应](docs/windows-g9n9n-buttons.md)） |
| Apple Siri Remote 第 2、3、4 代 | 预发布版支持（[实验性收音](docs/macos-guide.md#配置语音输入)） | 不支持 |
| G10S PRO BT | 仅源码版支持 | [源码已适配，待实机验证](apps/windows/README.md#g10s-pro-bt) |

Windows 版尚未完成实机验收，使用遥控器麦克风需另备[虚拟声卡](apps/windows/README.md#语音输入)。

> [!CAUTION]
> **购买前请注意**
>
> - **Google Chromecast G9N9N** 仅验证了拼多多店铺「金利达数码科技大全」销售的版本。
> - **G10S PRO BT** 仅支持拼多多店铺「华强换购数码」销售的版本。
>
> 即使型号相同，其他店铺或批次的产品也不保证兼容。

## 下载与安装

Mac 版需要 **macOS 14 或更高版本**。打开「关于本机」查看芯片类型，下载对应的安装包。

| 版本 | 下载或构建 |
| --- | --- |
| [macOS 正式版 v1.8.0](https://github.com/tokenzz-vip/RcHarness/releases/latest) | [Apple Silicon](https://github.com/tokenzz-vip/RcHarness/releases/latest/download/RcHarness-macos-arm64.dmg) · [Intel](https://github.com/tokenzz-vip/RcHarness/releases/latest/download/RcHarness-macos-x86_64.dmg) |
| [macOS 预发布版 v2.0.0-alpha.1](https://github.com/tokenzz-vip/RcHarness/releases/tag/v2.0.0-alpha.1) | [Apple Silicon](https://github.com/tokenzz-vip/RcHarness/releases/download/v2.0.0-alpha.1/RcHarness-macos-arm64.dmg) · [Intel](https://github.com/tokenzz-vip/RcHarness/releases/download/v2.0.0-alpha.1/RcHarness-macos-x86_64.dmg) |
| macOS 源码版 | [从源码构建](docs/macos-development.md) |
| Windows x64 开发预览 | [从源码构建](apps/windows/README.md#从源码构建) · [首次使用](apps/windows/README.md#第一次使用) |

## 在 Mac 上试用

将 DMG 中的逍遥控（`RcHarness.app`）拖入「应用程序」并打开，按[设置向导](docs/macos-guide.md#首次设置)授权并配对。只用按键时可跳过[语音设置](docs/macos-guide.md#配置语音输入)。

用小米遥控器试试 ChatGPT 的默认方案。**双击 OK** 新建会话，**长按 OK** 打开常用语。

![小米蓝牙遥控器 2 的 ChatGPT 默认按键方案](docs/images/key-mapping.png)

[默认按键](docs/macos-guide.md#默认按键) · [更多截图](docs/macos-guide.md#界面预览) · [常见问题](docs/macos-guide.md#常见问题) · [仓库架构与开发](docs/architecture.md)

## 赞助与致谢

<a href="https://tokenzz.vip/"><img src="assets/sponsors/tokenzz.png" alt="" width="40" align="middle"> TokenZZ</a>　我们只是 token 的搬运工，官方纯净 token 转发。

感谢 [JoyHarness](https://github.com/nixihz/JoyHarness) 与 [无线麦 SayAll](https://github.com/HD838A/remote-mic-app) 提供遥控器按键、蓝牙语音及虚拟麦克风的实现参考。

© 2026 tokenzz-vip · [GPL-3.0-only](LICENSE) · [第三方图片与商标说明](assets/remotes/README.md)

<details><summary>Star History</summary>

<a href="https://www.star-history.com/#tokenzz-vip/RcHarness&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=tokenzz-vip/RcHarness&amp;type=Date&amp;theme=dark">
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=tokenzz-vip/RcHarness&amp;type=Date">
    <img src="https://api.star-history.com/svg?repos=tokenzz-vip/RcHarness&amp;type=Date" alt="逍遥控 GitHub Star 数量随时间变化的趋势图" width="800">
  </picture>
</a>

</details>
