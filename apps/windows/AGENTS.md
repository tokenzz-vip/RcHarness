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

## 修改后自动编译安装

每次完成影响 Windows 客户端的修改后，主动执行以下步骤，无需等用户另行要求。仅修改文档时跳过。

1. 在 `apps/windows` 运行上述检查和 Release 构建。构建成功后再停止旧版，避免构建失败中断使用。
2. 沿用现有安装目录，首次安装默认使用 `%LOCALAPPDATA%\Programs\RcHarness`。若旧版正在运行，核对可执行文件路径，停止旧版并确认进程已退出。关闭窗口可能只会最小化到托盘。
3. 将 `target/release/RcHarness.exe` 安装到该目录，保留用户配置。核对安装文件与本次构建产物的 SHA-256 一致。若安装前旧版正在运行，从安装目录启动新版并确认进程正常运行。
