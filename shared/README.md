# 跨平台数据

每份 JSON 带有整数 `version`，当前为 1。变更字段含义或删除字段时，先更新版本和两端的读取测试。这里不存储用户配置、设备序列号、录音或本机路径。

| 文件 | 维护入口 | 用途 |
| --- | --- | --- |
| [前台应用匹配](fixtures/application-binding.json) | 按[绑定规则](../docs/features/application-binding.md)直接编辑 | 核对运行与编辑方案、启用与解绑回退 |
| [手势回放](fixtures/gestures.json) | 按[格式](schemas/gestures.schema.json)直接编辑 | Swift 和 Rust 各自回放事件，逐项核对输出，详见[手势规则](../docs/features/gestures.md) |
| [应用语言](fixtures/app-language.json) | 按[语言规则](../docs/features/app-language.md)直接编辑 | 核对两端的默认值、系统语言匹配与手动选择 |
| [蓝牙配对](fixtures/remote-pairing.json) | 按[配对提示规则](../docs/features/remote-pairing.md)直接编辑 | 核对各型号配对组合键及显示顺序 |
| [设备目录](devices/remotes.json) | [RemoteProfiles](../apps/macos/Sources/RcHarness/Core.swift) | 稳定型号 ID、标识符、名称、逻辑按键、配对组合键与[图片文件名](../assets/remotes) |
| [内置常用语](presets/phrases.json) | [DefaultPhrases](../apps/macos/Sources/RcHarness/DefaultPhrases.swift) | 有序的中英文标题和正文，按稳定 UUID 引用 |

设备目录与内置常用语由 Swift 导出。Windows 的 [core 模型](../apps/windows/crates/core/src/model.rs)在编译时嵌入这两份 JSON，只列出已有 Windows 输入适配的型号，并用内置常用语初始化新配置。编辑来源后，在仓库根目录执行以下命令并检查 JSON 差异。常规测试只读。

```sh
RC_HARNESS_EXPORT_SHARED=1 swift test --package-path apps/macos --filter SharedCatalogTests
swift test --package-path apps/macos --filter Shared
cargo test --manifest-path apps/windows/Cargo.toml --locked -p rcharness-core
```

同一 VID/PID 可能对应多个型号。`bluetooth_names` 用于完整名称匹配，`bluetooth_name_fragments` 存储片段，`voice_model_numbers` 是语音设备报告的型号。部分型号还需检查传输方式、输入接口和其他设备信息。目录不能单独用来判定设备来源或平台支持情况，实测范围见[功能矩阵](../docs/feature-matrix.md)。
