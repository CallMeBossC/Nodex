import { useState } from "react";
import {
  ArrowRight,
  Copy,
  KeyRound,
  Laptop,
  Monitor,
  Power,
  Radar,
  ShieldCheck,
} from "lucide-react";
import type { DeviceCardInfo, HostStatusSnapshot } from "../types";

interface DeviceGridProps {
  devices: DeviceCardInfo[];
  hostStatus: HostStatusSnapshot | null;
  onConnect: (device: DeviceCardInfo) => void;
  onConfigureUnlock: (device: DeviceCardInfo) => void;
  onQuickConnect: (addr: string) => void;
  onWol: (mac: string) => void;
  onCopy: (label: string, value: string) => void;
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
      return "桌面设备";
  }
}

function formatCode(code: string) {
  return code.length === 6 ? `${code.slice(0, 3)} ${code.slice(3)}` : code;
}

export function DeviceGrid({
  devices,
  hostStatus,
  onConnect,
  onConfigureUnlock,
  onQuickConnect,
  onWol,
  onCopy,
  isLight,
}: DeviceGridProps) {
  const [quickAddr, setQuickAddr] = useState("");
  const lanDevices = devices.filter((d) => !d.is_loopback);
  const localAddr = hostStatus
    ? `${hostStatus.lan_ips[0] || "127.0.0.1"}:${hostStatus.port}`
    : "";

  const card = isLight
    ? "bg-white border-slate-200 shadow-xs"
    : "bg-[#1a2234] border-slate-800";
  const textMain = isLight ? "text-slate-900" : "text-slate-100";
  const textSub = isLight ? "text-slate-500" : "text-slate-400";

  return (
    <div className="space-y-5">
      {/* Quick-Connect Hero Card */}
      <div className={`rounded-2xl border p-6 ${card}`}>
        <div className="flex flex-col gap-1 mb-4">
          <h1 className={`text-lg font-bold tracking-tight ${textMain}`}>
            连接远程设备
          </h1>
          <p className={`text-xs ${textSub}`}>
            输入对方局域网 IP 即可直连，或点击下方自动发现的设备
          </p>
        </div>

        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (quickAddr.trim()) onQuickConnect(quickAddr.trim());
          }}
          className="flex flex-col gap-2.5 sm:flex-row"
        >
          <input
            type="text"
            value={quickAddr}
            onChange={(e) => setQuickAddr(e.target.value)}
            placeholder="输入对方局域网 IP，例如 192.168.1.10"
            className={`flex-1 rounded-xl border px-4 py-2.5 text-sm outline-none transition ${
              isLight
                ? "border-slate-300 bg-slate-50/70 text-slate-900 placeholder:text-slate-400 focus:border-blue-500 focus:bg-white focus:ring-3 focus:ring-blue-500/10"
                : "border-slate-700 bg-slate-900 text-slate-100 placeholder:text-slate-500 focus:border-blue-400"
            }`}
          />
          <button
            type="submit"
            disabled={!quickAddr.trim()}
            className="inline-flex shrink-0 items-center justify-center gap-1.5 rounded-xl bg-blue-600 px-6 py-2.5 text-sm font-semibold text-white shadow-sm hover:bg-blue-700 active:scale-[0.99] disabled:opacity-45 transition cursor-pointer"
          >
            立即连接
            <ArrowRight className="h-4 w-4" />
          </button>
        </form>
      </div>

      {/* Compact Local Info Strip */}
      {hostStatus && (
        <div
          className={`flex flex-wrap items-center justify-between gap-3 rounded-2xl border px-5 py-3.5 text-xs ${card}`}
        >
          <div className="flex flex-wrap items-center gap-x-5 gap-y-2">
            <div className="flex items-center gap-2">
              <span className={textSub}>本机地址</span>
              <span className={`font-mono font-semibold ${textMain}`}>
                {localAddr}
              </span>
              <button
                type="button"
                onClick={() => onCopy("本机地址", localAddr)}
                className={`rounded-md p-1 transition cursor-pointer ${
                  isLight
                    ? "text-slate-400 hover:bg-slate-100 hover:text-blue-600"
                    : "text-slate-500 hover:bg-slate-800 hover:text-blue-400"
                }`}
                title="复制地址"
              >
                <Copy className="h-3.5 w-3.5" />
              </button>
            </div>

            <div className="flex items-center gap-2">
              <span className={textSub}>配对码</span>
              <span className="font-mono text-sm font-bold tracking-wider text-blue-600">
                {formatCode(hostStatus.pairing_code)}
              </span>
              <button
                type="button"
                onClick={() => onCopy("配对码", hostStatus.pairing_code)}
                className={`rounded-md p-1 transition cursor-pointer ${
                  isLight
                    ? "text-slate-400 hover:bg-slate-100 hover:text-blue-600"
                    : "text-slate-500 hover:bg-slate-800 hover:text-blue-400"
                }`}
                title="复制配对码"
              >
                <Copy className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>

          {hostStatus.virtual_display_active && (
            <span
              className={`inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px] font-medium ${
                isLight
                  ? "bg-blue-50 text-blue-700"
                  : "bg-blue-500/15 text-blue-300"
              }`}
            >
              虚拟屏 1920×1080
            </span>
          )}
        </div>
      )}

      {/* LAN Devices Section */}
      <div className="space-y-3">
        <div className="flex items-center justify-between px-1">
          <h2 className={`text-sm font-semibold ${textMain}`}>局域网设备</h2>
          <span className={`flex items-center gap-1.5 text-[11.5px] ${textSub}`}>
            <Radar className="h-3.5 w-3.5 text-blue-500" />
            自动发现中 · {lanDevices.filter((d) => d.online).length} 台在线
          </span>
        </div>

        {lanDevices.length === 0 ? (
          <div
            className={`flex flex-col items-center justify-center rounded-2xl border border-dashed px-6 py-12 text-center ${
              isLight
                ? "border-slate-300 bg-white/60 text-slate-500"
                : "border-slate-700 bg-slate-900/30 text-slate-400"
            }`}
          >
            <Monitor className="mb-2.5 h-8 w-8 opacity-40" />
            <p className={`text-sm font-medium ${textMain}`}>暂未发现其他局域网设备</p>
            <p className="mt-1 text-xs opacity-80">
              请确保被控端已打开 NodeX 并与本机在同一局域网，也可在上方直接输入对方 IP 连接
            </p>
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-3.5 md:grid-cols-2">
            {lanDevices.map((dev) => (
              <div
                key={dev.id}
                className={`flex flex-col justify-between rounded-2xl border p-4 transition hover:shadow-sm ${
                  isLight
                    ? "bg-white border-slate-200 hover:border-blue-300"
                    : "bg-[#1a2234] border-slate-800 hover:border-blue-500/40"
                }`}
              >
                <div className="flex items-start justify-between gap-3">
                  <div className="flex items-center gap-3 min-w-0">
                    <div
                      className={`flex h-10 w-10 shrink-0 items-center justify-center rounded-xl ${
                        dev.online
                          ? isLight
                            ? "bg-blue-50 text-blue-600"
                            : "bg-blue-500/15 text-blue-300"
                          : isLight
                            ? "bg-slate-100 text-slate-400"
                            : "bg-slate-800 text-slate-500"
                      }`}
                    >
                      {dev.os === "macos" ? (
                        <Laptop className="h-5 w-5" />
                      ) : (
                        <Monitor className="h-5 w-5" />
                      )}
                    </div>
                    <div className="min-w-0">
                      <h3 className={`truncate text-sm font-semibold ${textMain}`}>
                        {dev.name}
                      </h3>
                      <p className={`mt-0.5 truncate text-xs ${textSub}`}>
                        {osLabel(dev.os)} · <span className="font-mono">{dev.addr}</span>
                      </p>
                    </div>
                  </div>

                  <span
                    className={`shrink-0 inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium ${
                      dev.online
                        ? isLight
                          ? "bg-emerald-50 text-emerald-700"
                          : "bg-emerald-500/15 text-emerald-300"
                        : isLight
                          ? "bg-slate-100 text-slate-500"
                          : "bg-slate-800 text-slate-400"
                    }`}
                  >
                    <span
                      className={`h-1.5 w-1.5 rounded-full ${
                        dev.online ? "bg-emerald-500" : "bg-slate-400"
                      }`}
                    />
                    {dev.online ? "在线" : "离线"}
                  </span>
                </div>

                <div className="mt-4 flex items-center justify-between gap-2">
                  <div className="min-h-5">
                    {dev.trusted && (
                      <span className="inline-flex items-center gap-1 text-[11px] font-medium text-emerald-600">
                        <ShieldCheck className="h-3.5 w-3.5" />
                        {dev.has_unlock_password ? "已信任 · 自动开锁" : "已信任 · 免密连接"}
                      </span>
                    )}
                  </div>

                  <div className="flex items-center gap-2">
                    {dev.trusted && !dev.is_loopback && (
                      <button
                        onClick={() => onConfigureUnlock(dev)}
                        className={`inline-flex items-center gap-1 rounded-xl border px-3 py-2 text-xs font-medium transition cursor-pointer ${
                          dev.has_unlock_password
                            ? isLight
                              ? "border-blue-200 bg-blue-50 text-blue-700 hover:bg-blue-100"
                              : "border-blue-500/40 bg-blue-500/15 text-blue-300 hover:bg-blue-500/25"
                            : isLight
                              ? "border-slate-200 bg-slate-50 text-slate-600 hover:bg-slate-100"
                              : "border-slate-700 bg-slate-800/70 text-slate-300 hover:bg-slate-800"
                        }`}
                        title={
                          dev.has_unlock_password
                            ? "修改或清除已记住的系统锁屏密码"
                            : "记住对方系统锁屏密码，下次连接时自动开锁"
                        }
                      >
                        <KeyRound className="h-3.5 w-3.5" />
                        {dev.has_unlock_password ? "自动开锁" : "开锁密码"}
                      </button>
                    )}

                    {dev.online ? (
                      <button
                        onClick={() => onConnect(dev)}
                        className="rounded-xl bg-blue-600 px-4 py-2 text-xs font-semibold text-white hover:bg-blue-700 transition cursor-pointer"
                      >
                        连接桌面
                      </button>
                    ) : (
                      <button
                        disabled={!dev.mac_addr}
                        onClick={() => dev.mac_addr && onWol(dev.mac_addr)}
                        className={`inline-flex items-center gap-1 rounded-xl border px-3.5 py-2 text-xs font-semibold transition disabled:opacity-40 cursor-pointer ${
                          isLight
                            ? "border-amber-200 bg-amber-50 text-amber-700 hover:bg-amber-100"
                            : "border-amber-500/40 bg-amber-500/10 text-amber-300 hover:bg-amber-500/20"
                        }`}
                      >
                        <Power className="h-3.5 w-3.5" />
                        远程开机
                      </button>
                    )}
                  </div>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
