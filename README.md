# NodeX

零服务器部署、高性能、低延迟的跨平台局域网远程控制软件（对标网易 UU 远程交互体验）。

## 核心特性

- **零服务器组网 & 安全配对**：`_nodex._udp.local.` mDNS 自动发现 + Wake-on-LAN 远程开机；Ed25519 持久化身份 + TLS 1.3 mTLS 双向证书固定；`SPAKE2` 零知识**双模配对**（6 位动态配对码 / 无人值守固定密码）+ 信任列表免密秒连。
- **高性能视频管线**：
  - macOS：`ScreenCaptureKit` + `VideoToolbox` **H.264 / HEVC** 硬编硬解（零 B 帧、Annex-B、`CVPixelBuffer` 步长安全拷贝，H.264 自动回退 `OpenH264`）。
  - Windows：`Win32 GDI`（可复用 DIBSection + `BitBlt`）+ `SendInput` 虚拟桌面键鼠注入 + `LockWorkStation` + `OpenH264`。
  - Linux：`x11rb`（`RandR` 多屏 + `get_image` + `XTest` 键鼠注入）+ `loginctl`/`xdg-screensaver` + `OpenH264`。
  - 传输：`quinn` QUIC 多路复用 + Unreliable Datagram（4MB 缓冲）+ **Block-XOR FEC 前向纠错** + **智能 VFR 静态帧降频** + **断线自动重连**。
- **原生 GPU 远控视窗 (`nodex-viewer`)**：`winit 0.30` + `wgpu 30` + `egui-wgpu 0.38`，内置中文字体回退、UU 远程风格顶部悬浮胶囊控制中心、实时性能浮窗、**拖拽文件直传**、远程锁屏/断开后自动锁屏、手动刷新 IDR 关键帧、`Cmd+Shift+Esc` / `Ctrl+Shift+Esc` 紧急断开。
- **UU 远程风格桌面管理端 (`apps/nodex-desktop`)**：Tauri v2 + React + Tailwind v4，包含 **我的设备**、**文件快传**（原生文件选择器 + 窗口拖拽 + SHA-256 校验）、**远程终端**（真实 `portable-pty` 交互式 Shell）、**本机被控**、**偏好设置**、双模配对弹窗。

## 已生成三端安装包（`dist-installers/`）

| 平台 | 架构 | 安装包 | 大小 | 内置二进制 |
| :--- | :--- | :--- | :--- | :--- |
| macOS | Apple Silicon (`arm64`) | `dist-installers/NodeX_0.1.0_macos_aarch64.dmg` | 17 MB | `nodex-desktop`、`nodex-viewer`、`nodex-hostd` (Mach-O arm64) |
| Windows | PC (`x86_64`) | `dist-installers/NodeX_0.1.0_windows_x64-setup.exe` | 11 MB | `nodex-desktop.exe`、`nodex-viewer.exe`、`nodex-hostd.exe` (PE32+ x64, NSIS) |
| Linux | PC (`amd64`) | `dist-installers/NodeX_0.1.0_linux_amd64.deb` | 22 MB | `nodex-desktop`、`nodex-viewer`、`nodex-hostd` (ELF 64-bit x86-64) |

## 本地一键复现打包

```bash
# macOS (.app + .dmg)
./scripts/build-macos.sh

# Windows x64 (NSIS .exe, 需 llvm + lld + nasm + makensis + cargo-xwin)
./scripts/build-windows.sh

# Linux amd64 (.deb，单次 tauri build；如需同时打 AppImage 可加 INCLUDE_APPIMAGE=1)
./scripts/build-linux.sh linux/amd64
```

也可直接推送 `v*` tag 触发 [.github/workflows/release.yml](file:///Users/xitang/Documents/code/PC/nodex/.github/workflows/release.yml)，在原生 `macos-latest` / `windows-latest` / `ubuntu-24.04` 上并行无转译构建三端安装包。

## 开发与测试

```bash
export PATH="$HOME/.cargo/bin:$PATH"

# 运行全量测试（含 VideoToolbox H.264/HEVC、OpenH264、FEC、双模 SPAKE2、PTY 终端、4MB 文件 SHA-256 校验）
cargo test --workspace -- --nocapture

# 启动桌面管理端（开发模式，默认虚拟回环画布免 macOS 权限）
cd apps/nodex-desktop
npm install
npm run tauri dev
```

### CLI 快速回环调试

```bash
# 终端 A（被控端）
./target/debug/nodex-hostd --source virtual --pairing-code 482910 --port 45880

# 终端 B（远控视窗）
./target/debug/nodex-viewer --addr 127.0.0.1:45880 --pairing-code 482910 --loopback
```

## macOS 真实屏幕权限说明

切换到「真实屏幕采集 (ScreenCaptureKit)」时，需要在系统设置中授权：
1. **隐私与安全性 → 屏幕录制**
2. **隐私与安全性 → 辅助功能**（用于 `CGEvent` 键鼠控制）

本机回环真实屏幕模式下默认关闭本机键鼠注入，防止光标自我控制死循环。
