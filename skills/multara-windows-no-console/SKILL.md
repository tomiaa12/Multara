---
name: multara-windows-no-console
description: 排查 Multara Windows 桌面端切换页面、刷新设备、启动后台工具时短暂弹出的 CMD、PowerShell 或控制台黑框。新增或审查 Rust、Node 后台进程时也可使用。保留用户主动打开的终端和图形窗口。
---

# Multara Windows 后台进程

从触发动作定位到真正创建进程的地方。检查 Vue 的挂载、watch 和轮询，经 `src/services/backend.ts` 的命令名找到 Tauri 处理函数。区分首次进入、手动刷新、设备启动和实时画面连接。

设备列表由 `TestingView.vue` 和 `DevicePanel.vue` 调用 `listHostDevices`。在 `src-tauri/src/device.rs` 跟踪 `list_host_devices`、`command_stdout_timeout` 和独立的 ffmpeg 探测。画面和 SSH 隧道还涉及 `device_hub.rs`。

## 实现

- Rust 后台进程使用 `crate::process::command(program)`。它在 `src-tauri/src/process.rs` 统一设置 Windows 的 `CREATE_NO_WINDOW`，其他平台沿用标准行为。保留原有参数、管道、环境、超时和退出码处理。重定向 stdout 或 stderr 本身不能阻止控制台出现。
- 检查后续 `creation_flags` 是否覆盖了原来的标志。遇到 Node 再启动子进程，检查对应的 `spawn`、`execFile` 或同步调用是否设置 `windowsHide: true`。设备 Hub 的模拟器启动可参考 `WINDOWS_EMULATOR_PRELOAD`。调整 `detached` 前核对退出时的进程归属。
- 保留显式交互终端、PTY 和用户要求显示的窗口。避免全局修改 shell 配置或用删除刷新逻辑掩盖问题。

## 验证

在项目根目录执行设备与公共进程测试。

```powershell
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib -- device::tests process::tests device_hub::tests
```

Windows 专用测试 `device_probe_has_no_console_window` 通过设备探测调用链检查 `GetConsoleWindow()` 返回空句柄。它覆盖直接子进程。若仍闪窗，检查孙进程、脚本包装器及单独的工具探测。

用重新编译的桌面端复测原操作。设备场景需确认进入「测试 → 设备与环境」、手动刷新和切回页面时没有黑框，设备列表或缺少依赖提示仍正常。报告时区分自动测试和实际桌面复测。
