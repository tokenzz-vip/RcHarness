# Windows 客户端

在 `apps/windows` 中运行 Cargo。使用 Rust 2024、MSVC 和 GPUI Kit，依赖版本以工作区 `Cargo.toml` 与 `Cargo.lock` 为准。新增依赖先征得同意。

- `crates/app` 管理进程与窗口生命周期，`crates/ui` 负责 GPUI Kit 视图和运行时调度，`crates/core` 负责配置、手势与动作引擎，`crates/platform` 封装 Windows 系统调用。核心引擎不依赖 UI、Win32 或系统时钟。
- 优先阅读 [共享规范](../../docs/features/gestures.md) 与[功能支持矩阵](../../docs/feature-matrix.md)。阅读 Swift 代码时区分通用规则和 Mac 特例。禁止直接复用 Mac 按键码、应用路径、用户偏好或签名流程。
- 时间以单调毫秒数输入手势识别器。测试用共享输入回放，比对输出时间、动作及按下和释放，不在真实桌面发送事件。更新检查使用本地发布列表样例。
- 设备身份从共享目录读取。Raw Input 先核对设备来源，跳过普通键盘载荷。只向用户指定的音频设备输出，设备失效时停止。新增型号或能力时区分代码实现与 Windows 实机验证结果。
- Rust 改动后运行以下检查。修改界面还要在 Windows 验证窗口、深浅色、最小尺寸和交互。非 Windows 环境记录已执行的检查和待验证项。

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked --bin RcHarness
```

非 Windows 环境可运行 `cargo test --locked -p rcharness-core -p rcharness-platform`。已安装 MSVC 目标时可用 `cargo check --target x86_64-pc-windows-msvc -p rcharness-platform --locked` 检查系统适配代码。工具链、启动及预发布说明见 [README](README.md)。
