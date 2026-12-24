import { useState } from "react";
import {
  ArrowRight,
  FolderUp,
  Laptop,
  Monitor,
  Power,
  Radar,
  ShieldCheck,
  Terminal,
} from "lucide-react";
import type { DeviceCardInfo } from "../types";

interface DeviceGridProps {
  devices: DeviceCardInfo[];
  onConnect: (device: DeviceCardInfo) => void;
  onQuickConnect: (addr: string) => void;
  onSendFile: (device: DeviceCardInfo) => void;
  onOpenTerminal: (device: DeviceCardInfo) => void;
  onWol: (mac: string) => void;
  isLight: boolean;
}

function osLabel(os: string) {
  switch (os.toLowerCase()) {
    case "macos":
      return "macOS";
    case "windows":
      return "Windows";
    case "linux":
      return "Linux";
    default:
      return "Desktop";
  }
}

export function DeviceGrid({
  devices,
  onConnect,
  onQuickConnect,
  onSendFile,
  onOpenTerminal,
  onWol,
  isLight,
}: DeviceGridProps) {
  const [quickAddr, setQuickAddr] = useState("");

  const cardBg = isLight
    ? "bg-white border-slate-200 hover:border-blue-300 shadow-sm"
    : "bg-[#121926]/90 border-slate-800 hover:border-cyan-500/40";
  const textMain = isLight ? "text-slate-900" : "text-slate-100";
  const textSub = isLight ? "text-slate-500" : "text-slate-400";

  return (
    <div className="space-y-6">
      {/* Header + Quick IP Connect Bar */}
      <div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
        <div>
          <h1 className={`text-xl font-bold tracking-tight ${textMain}`}>我的设备</h1>
          <p className={`mt-1 flex items-center gap-2 text-xs ${textSub}`}>
            <Radar className="h-3.5 w-3.5 text-cyan-400 animate-pulse" />
            零服务器 mDNS 自动发现运行中 · 发现 {devices.filter((d) => d.online).length} 台在线设备
          </p>
        </div>

        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (quickAddr.trim()) onQuickConnect(quickAddr.trim());
          }}
          className="flex items-center gap-2"
        >
          <input
            type="text"
            value={quickAddr}
            onChange={(e) => setQuickAddr(e.target.value)}
            placeholder="输入局域网 IP:45880 直连"
            className={`w-60 rounded-xl border px-3.5 py-2 text-xs outline-none transition ${
              isLight
                ? "border-slate-300 bg-white text-slate-900 focus:border-blue-500"
                : "border-slate-700/80 bg-slate-900/80 text-slate-100 placeholder:text-slate-500 focus:border-cyan-400"
            }`}
          />
          <button
            type="submit"
            className="inline-flex items-center gap-1 rounded-xl bg-slate-800 px-3.5 py-2 text-xs font-medium text-white hover:bg-slate-700 transition cursor-pointer"
          >
            直连
            <ArrowRight className="h-3.5 w-3.5" />
          </button>
        </form>
      </div>

      {/* Device Card Grid */}
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3">
        {devices.map((dev) => (
          <div
            key={dev.id}
            className={`group relative flex flex-col justify-between rounded-2xl border p-5 transition-all duration-200 hover:-translate-y-0.5 ${cardBg}`}
          >
            <div>
              <div className="flex items-start justify-between gap-2">
                <div className="flex items-center gap-3">
                  <div
                    className={`flex h-11 w-11 items-center justify-center rounded-xl ${
                      dev.is_loopback
                        ? "bg-gradient-to-br from-cyan-500/20 to-blue-600/25 text-cyan-400 ring-1 ring-cyan-500/30"
                        : dev.online
                          ? "bg-emerald-500/15 text-emerald-400 ring-1 ring-emerald-500/25"
                          : "bg-slate-800 text-slate-400"
                    }`}
                  >
                    {dev.os === "macos" ? (
                      <Laptop className="h-5 w-5" />
                    ) : (
                      <Monitor className="h-5 w-5" />
                    )}
                  </div>
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5">
                      <h3 className={`truncate text-sm font-semibold ${textMain}`}>{dev.name}</h3>
                    </div>
                    <p className={`text-[11px] font-mono ${textSub}`}>{dev.device_id}</p>
                  </div>
                </div>

                <span
                  className={`shrink-0 inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[10.5px] font-medium ${
                    dev.is_loopback
                      ? "bg-cyan-500/15 text-cyan-300"
                      : dev.online
                        ? "bg-emerald-500/15 text-emerald-300"
                        : "bg-slate-700/60 text-slate-400"
                  }`}
                >
                  <span
                    className={`h-1.5 w-1.5 rounded-full ${
                      dev.is_loopback
                        ? "bg-cyan-400"
                        : dev.online
                          ? "bg-emerald-400"
                          : "bg-slate-500"
                    }`}
                  />
                  {dev.is_loopback ? "本机回环" : dev.online ? "LAN 在线" : "离线"}
                </span>
              </div>

              <div className={`mt-4 grid grid-cols-2 gap-2 text-[11px] ${textSub}`}>
                <div className="rounded-lg bg-slate-500/10 px-2.5 py-1.5">
                  <span className="opacity-70">地址 </span>
                  <span className={`font-mono ${textMain}`}>{dev.addr}</span>
                </div>
                <div className="rounded-lg bg-slate-500/10 px-2.5 py-1.5">
                  <span className="opacity-70">系统 </span>
                  <span className={textMain}>{osLabel(dev.os)}</span>
                </div>
              </div>

              {dev.trusted && (
                <div className="mt-2.5 inline-flex items-center gap-1 text-[11px] text-emerald-400">
                  <ShieldCheck className="h-3.5 w-3.5" />
                  <span>已信任 · Ed25519 密钥固定免密秒连</span>
                </div>
              )}
            </div>

            <div className="mt-5 flex items-center gap-2">
              {dev.online ? (
                <>
                  <button
                    onClick={() => onConnect(dev)}
                    className="flex-1 rounded-xl bg-gradient-to-r from-cyan-500 to-blue-600 px-4 py-2.5 text-xs font-semibold text-white shadow-md shadow-blue-600/20 hover:brightness-110 active:scale-[0.99] transition cursor-pointer"
                  >
                    进入桌面
                  </button>
                  <button
                    onClick={() => onSendFile(dev)}
                    title="局域网高速传文件"
                    className={`rounded-xl border p-2.5 transition cursor-pointer ${
                      isLight
                        ? "border-slate-200 text-slate-600 hover:bg-slate-100"
                        : "border-slate-700/80 text-slate-300 hover:bg-slate-800 hover:text-cyan-300"
                    }`}
                  >
                    <FolderUp className="h-4 w-4" />
                  </button>
                  <button
                    onClick={() => onOpenTerminal(dev)}
                    title="打开远程终端"
                    className={`rounded-xl border p-2.5 transition cursor-pointer ${
                      isLight
                        ? "border-slate-200 text-slate-600 hover:bg-slate-100"
                        : "border-slate-700/80 text-slate-300 hover:bg-slate-800 hover:text-emerald-300"
                    }`}
                  >
                    <Terminal className="h-4 w-4" />
                  </button>
                </>
              ) : (
                <button
                  disabled={!dev.mac_addr}
                  onClick={() => dev.mac_addr && onWol(dev.mac_addr)}
                  className="flex-1 inline-flex items-center justify-center gap-1.5 rounded-xl border border-amber-500/40 bg-amber-500/10 px-4 py-2.5 text-xs font-semibold text-amber-300 hover:bg-amber-500/20 disabled:opacity-40 transition cursor-pointer"
                >
                  <Power className="h-3.5 w-3.5" />
                  {dev.mac_addr ? "远程开机 (WOL)" : "无 MAC 地址"}
                </button>
              )}
            </div>
          </div>
        ))}
      </div>

      {/* Subtle Roadmap Card */}
      <div
        className={`flex items-center justify-between rounded-2xl border p-4 text-xs ${
          isLight
            ? "border-slate-200 bg-slate-50 text-slate-600"
            : "border-slate-800/80 bg-[#0f1623] text-slate-400"
        }`}
      >
        <div className="flex items-center gap-2.5">
          <Terminal className="h-4 w-4 text-cyan-400" />
          <span>
            传输引擎：QUIC + TLS 1.3 (mTLS) + Block-XOR FEC · Apple VideoToolbox + OpenH264 跨平台编解码
          </span>
        </div>
        <span className="hidden sm:inline font-mono text-[11px] text-slate-500">v0.1.0 MVP</span>
      </div>
    </div>
  );
}
