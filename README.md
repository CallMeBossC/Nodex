# NodeX

零服务器部署、高性能、低延迟的跨平台局域网远程控制软件（对标网易 UU 远程交互体验）。

## 架构概览

| 模块 | 职责 |
| :--- | :--- |
| `crates/nodex-protocol` | 线协议消息、24 字节视频分片头、Block-XOR FEC 前向纠错与重排器 |
| `crates/nodex-crypto` | Ed25519 设备身份、自签名 mTLS 证书、`SPAKE2` 零知识配对、TrustStore 信任持久化 |
| `crates/nodex-discovery` | `_nodex._udp.local.` mDNS 局域网零配置发现 + Wake-on-LAN 魔术包 |
| `crates/nodex-transport` | `quinn` QUIC 多路复用传输层（4MB datagram 缓冲 + 严格流分类） |
| `crates/nodex-platform` | 跨平台采集/编解码/注入抽象；已实现完整 **macOS 原生 bridge**（`ScreenCaptureKit` + `VideoToolbox` H.264/HEVC 硬编硬解 + `CGEvent` 键鼠注入）与 60fps 虚拟回环测试画布 |
| `crates/nodex-host` | 常驻被控引擎 + `nodex-hostd` CLI 守护进程 |
| `crates/nodex-viewer` | 独立原生 GPU 远控视窗（`winit 0.30` + `wgpu 30` Metal + `egui-wgpu 0.38` 悬浮控制中心） |
| `apps/nodex-desktop` | Tauri v2 + React + Tailwind v4 管理面板（UU 远程风格：设备网格、文件快传、本机被控、偏好设置） |

> 安全说明：全程使用 `rustls` + `ring` + TLS 1.3 mTLS 双向 Ed25519 公钥指纹固定；无需 `cmake` 或 `aws-lc-rs`。

## 快速开始（macOS 本机回环测试）

### 1. 运行全量测试（包含 VideoToolbox 硬编硬解与 127.0.0.1 端到端回环测试）

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cargo test --workspace -- --nocapture
```

### 2. 编译所有二进制

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --workspace
```

### 3. 启动桌面管理面板（UU 远程风格）

```bash
cd apps/nodex-desktop
npm install
npm run tauri dev
```

启动后在 **「我的设备」** 中直接点击 **「本机回环测试」** 卡片即可拉起原生 GPU 远控视窗。默认使用 **虚拟测试画布**，免 macOS 权限即可体验 60fps 动态画面、实时光标/按键回显、性能浮窗与 4MB+ 局域网文件快传（可在「本机被控」页随时切换为真实屏幕 `ScreenCaptureKit`）。

### 4. CLI 独立回环调试

终端 A（被控端）：
```bash
./target/debug/nodex-hostd --source virtual --pairing-code 482910 --port 45880
```

终端 B（原生 GPU 远控端）：
```bash
./target/debug/nodex-viewer --addr 127.0.0.1:45880 --pairing-code 482910 --loopback
```

紧急断开快捷键：`Cmd+Shift+Esc` 或 `Ctrl+Shift+Esc`。

## macOS 真实屏幕权限说明

切换到「真实屏幕采集 (ScreenCaptureKit)」时，需要在系统设置中授权：
1. **隐私与安全性 → 屏幕录制**
2. **隐私与安全性 → 辅助功能**（用于 `CGEvent` 键鼠控制）

本机回环真实屏幕模式下默认关闭本机键鼠注入，防止光标自我控制死循环。

## 后续跨平台路线

- **Windows**：`DXGI Desktop Duplication` + `NVENC / QSV / AMF` + `SendInput` + Session 0 `SYSTEM` UAC/锁屏穿透服务
- **Linux**：`xdg-desktop-portal` + `PipeWire DMA-BUF` (Wayland) / `XShm` (X11) + `VA-API / NVENC` + `uinput`
- **进阶体验**：音频 (`Opus`)、4:4:4 无损文字增强、虚拟副屏、独立远程终端、系统级常驻服务安装包
