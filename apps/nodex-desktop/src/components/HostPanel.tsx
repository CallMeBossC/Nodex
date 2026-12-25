import { useState } from "react";
import {
  CheckCircle2,
  Copy,
  Eye,
  EyeOff,
  Monitor,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import type { HostStatusSnapshot } from "../types";

interface HostPanelProps {
  status: HostStatusSnapshot;
  onToggleHost: (enabled: boolean) => void;
  onRotateCode: () => void;
  onSetPassword: (password: string | null) => void;
  onToggleVirtualDisplay: (enabled: boolean) => void;
  onRevokePeer: (fp: string) => void;
  onOpenPermission: (kind: "screen" | "accessibility") => void;
  onCopy: (label: string, value: string) => void;
  isLight: boolean;
}

export function HostPanel({
  status,
  onToggleHost,
  onRotateCode,
  onSetPassword,
  onToggleVirtualDisplay,
  onRevokePeer,
  onOpenPermission,
  onCopy,
  isLight,
}: HostPanelProps) {
  const [showCode, setShowCode] = useState(true);
  const [copied, setCopied] = useState<string | null>(null);
  const [unattendedPw, setUnattendedPw] = useState("");

  const card = isLight
    ? "bg-white border-slate-200 shadow-xs"
    : "bg-[#1a2234] border-slate-800";
  const textMain = isLight ? "text-slate-900" : "text-slate-100";
  const textSub = isLight ? "text-slate-500" : "text-slate-400";
  const inputCls = isLight
    ? "border-slate-300 bg-slate-50/70 text-slate-900 focus:border-blue-500 focus:bg-white"
    : "border-slate-700 bg-slate-900 text-slate-100 focus:border-blue-400";
  const iconBtn = isLight
    ? "text-slate-400 hover:bg-slate-100 hover:text-blue-600"
    : "text-slate-400 hover:bg-slate-800 hover:text-blue-300";

  const copy = (key: string, label: string, value: string) => {
    onCopy(label, value);
    setCopied(key);
    setTimeout(() => setCopied(null), 1500);
  };

  const lanAddr = `${status.lan_ips[0] || "127.0.0.1"}:${status.port}`;
  const isMac = status.permissions.platform === "macos";

  return (
    <div className="space-y-5">
      <div className="flex items-center justify-between gap-3">
        <div>
          <h1 className={`text-lg font-bold tracking-tight ${textMain}`}>本机被控</h1>
          <p className={`mt-0.5 text-xs ${textSub}`}>
            管理连接凭据、无屏虚拟显示器与系统权限
          </p>
        </div>
        <button
          onClick={() => onToggleHost(!status.running)}
          className={`rounded-xl px-4 py-2 text-xs font-semibold transition cursor-pointer ${
            status.running
              ? isLight
                ? "bg-emerald-50 text-emerald-700 ring-1 ring-emerald-200 hover:bg-emerald-100"
                : "bg-emerald-500/15 text-emerald-300 ring-1 ring-emerald-500/30 hover:bg-emerald-500/25"
              : isLight
                ? "bg-slate-200 text-slate-700 hover:bg-slate-300"
                : "bg-slate-800 text-slate-300 hover:bg-slate-700"
          }`}
        >
          {status.running ? "● 允许被控制" : "○ 已暂停接受连接"}
        </button>
      </div>

      {/* Connection Credentials Card */}
      <div className={`rounded-2xl border p-5 space-y-5 ${card}`}>
        <div className="grid grid-cols-1 gap-5 md:grid-cols-2">
          <div>
            <p className={`text-xs ${textSub}`}>本机局域网地址</p>
            <div className="mt-1.5 flex items-center gap-2">
              <span className={`font-mono text-xl font-bold tracking-tight ${textMain}`}>
                {lanAddr}
              </span>
              <button
                onClick={() => copy("addr", "本机地址", lanAddr)}
                className={`rounded-lg p-1.5 transition cursor-pointer ${iconBtn}`}
                title="复制地址"
              >
                {copied === "addr" ? (
                  <CheckCircle2 className="h-4 w-4 text-emerald-500" />
                ) : (
                  <Copy className="h-4 w-4" />
                )}
              </button>
            </div>
            <p className={`mt-1.5 text-[11.5px] ${textSub}`}>
              设备 ID：<span className="font-mono">{status.device_id}</span> · 活跃会话{" "}
              {status.active_sessions} 个
            </p>
          </div>

          <div>
            <div className="flex items-center justify-between">
              <p className={`text-xs ${textSub}`}>6 位动态配对码</p>
              <div className="flex items-center gap-0.5">
                <button
                  onClick={() => setShowCode(!showCode)}
                  className={`rounded-lg p-1.5 transition cursor-pointer ${iconBtn}`}
                  title={showCode ? "隐藏" : "显示"}
                >
                  {showCode ? <EyeOff className="h-3.5 w-3.5" /> : <Eye className="h-3.5 w-3.5" />}
                </button>
                <button
                  onClick={onRotateCode}
                  className={`rounded-lg p-1.5 transition cursor-pointer ${iconBtn}`}
                  title="刷新配对码"
                >
                  <RefreshCw className="h-3.5 w-3.5" />
                </button>
                <button
                  onClick={() => copy("code", "配对码", status.pairing_code)}
                  className={`rounded-lg p-1.5 transition cursor-pointer ${iconBtn}`}
                  title="复制配对码"
                >
                  {copied === "code" ? (
                    <CheckCircle2 className="h-3.5 w-3.5 text-emerald-500" />
                  ) : (
                    <Copy className="h-3.5 w-3.5" />
                  )}
                </button>
              </div>
            </div>
            <div className="mt-1 font-mono text-2xl font-bold tracking-[0.22em] text-blue-600">
              {showCode ? status.pairing_code : "••••••"}
            </div>
          </div>
        </div>

        <div className={`border-t pt-4 ${isLight ? "border-slate-100" : "border-slate-800"}`}>
          <p className={`text-xs font-medium ${textMain}`}>无人值守固定密码</p>
          <p className={`mt-0.5 text-[11.5px] ${textSub}`}>
            适合无接屏幕的 Mac mini 长期远程连接，设置后主控端可直接用该密码配对
          </p>
          <div className="mt-2.5 flex gap-2">
            <input
              type="password"
              value={unattendedPw}
              onChange={(e) => setUnattendedPw(e.target.value)}
              placeholder={
                status.has_unattended_password
                  ? "已设置（输入新密码替换，留空保存可清除）"
                  : "输入固定密码"
              }
              className={`flex-1 rounded-xl border px-3.5 py-2 text-xs outline-none transition ${inputCls}`}
            />
            <button
              onClick={() => {
                onSetPassword(unattendedPw.trim() || null);
                setUnattendedPw("");
              }}
              className="rounded-xl bg-blue-600 px-4 py-2 text-xs font-semibold text-white hover:bg-blue-700 transition cursor-pointer"
            >
              保存
            </button>
          </div>
        </div>
      </div>

      {/* Headless Virtual Display & Permissions Card */}
      <div className={`rounded-2xl border p-5 space-y-4 ${card}`}>
        <div className="flex items-start justify-between gap-4">
          <div className="flex items-start gap-2.5">
            <div
              className={`mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg ${
                isLight ? "bg-blue-50 text-blue-600" : "bg-blue-500/15 text-blue-300"
              }`}
            >
              <Monitor className="h-4 w-4" />
            </div>
            <div>
              <h3 className={`text-sm font-semibold ${textMain}`}>
                显示与权限（{status.permissions.platform}）
              </h3>
              <p className={`mt-0.5 text-xs ${textSub}`}>
                当前活动显示器：
                {status.displays.length > 0
                  ? status.displays.map((d) => d.name).join("、")
                  : "未检测到显示器"}
              </p>
            </div>
          </div>
        </div>

        {isMac && (
          <>
            <div
              className={`flex items-center justify-between gap-4 rounded-xl border px-4 py-3 ${
                status.has_physical_display && status.virtual_display_active
                  ? isLight
                    ? "border-amber-300 bg-amber-50/80"
                    : "border-amber-500/40 bg-amber-500/10"
                  : isLight
                    ? "border-slate-200 bg-slate-50/70"
                    : "border-slate-800 bg-slate-900/50"
              }`}
            >
              <div>
                <p className={`text-xs font-semibold ${textMain}`}>
                  {status.has_physical_display && status.virtual_display_active
                    ? "已检测到物理显示器，建议关闭虚拟屏"
                    : "无显示器虚拟屏 (1920×1080)"}
                </p>
                <p
                  className={`mt-0.5 text-[11.5px] ${
                    status.has_physical_display && status.virtual_display_active
                      ? isLight
                        ? "text-amber-800"
                        : "text-amber-200"
                      : textSub
                  }`}
                >
                  {status.has_physical_display && status.virtual_display_active
                    ? "虚拟屏会多出一块看不见的扩展副屏，可能打乱桌面窗口布局；请点击右侧关闭。"
                    : status.has_physical_display
                      ? "已检测到物理显示器，无需开启虚拟屏（虚拟屏仅用于无接任何显示器的 Mac mini 防黑屏；在已有显示器的 Mac 上开启会多出一块不可见扩展副屏）。"
                      : status.virtual_display_active
                        ? "已启用 · 解决 Mac mini 无外接显示器黑屏问题"
                        : "未启用 · 检测到无物理显示器，远控连接时会自动开启"}
                </p>
              </div>
              <button
                onClick={() => onToggleVirtualDisplay(!status.virtual_display_active)}
                className={`shrink-0 rounded-xl px-3.5 py-2 text-xs font-semibold transition cursor-pointer ${
                  status.has_physical_display && status.virtual_display_active
                    ? "bg-amber-600 text-white hover:bg-amber-700"
                    : status.virtual_display_active
                      ? isLight
                        ? "bg-white border border-slate-300 text-slate-700 hover:bg-slate-100"
                        : "bg-slate-800 text-slate-200 hover:bg-slate-700"
                      : status.has_physical_display
                        ? isLight
                          ? "bg-white border border-slate-300 text-slate-600 hover:bg-slate-100"
                          : "bg-slate-800 text-slate-300 hover:bg-slate-700"
                        : "bg-blue-600 text-white hover:bg-blue-700"
                }`}
              >
                {status.virtual_display_active
                  ? "关闭虚拟屏"
                  : status.has_physical_display
                    ? "手动开启虚拟副屏"
                    : "开启虚拟屏"}
              </button>
            </div>

            <div className="space-y-2">
              <div
                className={`rounded-xl px-4 py-2.5 text-xs ${
                  isLight ? "bg-slate-50" : "bg-slate-900/50"
                }`}
              >
                <div className="flex items-center justify-between">
                  <div className="flex items-center gap-2">
                    {status.permissions.screen_recording ? (
                      <ShieldCheck className="h-4 w-4 text-emerald-500" />
                    ) : (
                      <ShieldAlert className="h-4 w-4 text-amber-500" />
                    )}
                    <span className={textMain}>屏幕录制权限</span>
                  </div>
                  <button
                    onClick={() => onOpenPermission("screen")}
                    className={`font-medium cursor-pointer ${
                      status.permissions.screen_recording
                        ? "text-emerald-600"
                        : "text-blue-600 hover:underline"
                    }`}
                  >
                    {status.permissions.screen_recording ? "已授权" : "去开启"}
                  </button>
                </div>
                {!status.permissions.screen_recording && (
                  <p className={`mt-1.5 text-[11px] leading-relaxed ${textSub}`}>
                    更新重装后若设置里已勾选仍显示未授权，请先选中 NodeX 点「-」移除再重新添加，并完全退出（⌘Q）重启。
                  </p>
                )}
              </div>

              <div
                className={`flex items-center justify-between rounded-xl px-4 py-2.5 text-xs ${
                  isLight ? "bg-slate-50" : "bg-slate-900/50"
                }`}
              >
                <div className="flex items-center gap-2">
                  {status.permissions.accessibility ? (
                    <ShieldCheck className="h-4 w-4 text-emerald-500" />
                  ) : (
                    <ShieldAlert className="h-4 w-4 text-amber-500" />
                  )}
                  <span className={textMain}>辅助功能权限（键鼠控制）</span>
                </div>
                <button
                  onClick={() => onOpenPermission("accessibility")}
                  className={`font-medium cursor-pointer ${
                    status.permissions.accessibility
                      ? "text-emerald-600"
                      : "text-blue-600 hover:underline"
                  }`}
                >
                  {status.permissions.accessibility ? "已授权" : "去开启"}
                </button>
              </div>
            </div>
          </>
        )}
      </div>

      {/* Trusted Peers Whitelist */}
      <div className={`rounded-2xl border p-5 ${card}`}>
        <h3 className={`text-sm font-semibold ${textMain}`}>
          已信任设备（{status.trusted_peers.length}）
        </h3>
        {status.trusted_peers.length === 0 ? (
          <p className={`mt-2 text-xs ${textSub}`}>
            暂无已信任设备，首次配对成功后会自动记录，后续免密直连。
          </p>
        ) : (
          <div
            className={`mt-3 divide-y ${
              isLight ? "divide-slate-100" : "divide-slate-800"
            }`}
          >
            {status.trusted_peers.map((peer) => (
              <div
                key={peer.fingerprint}
                className="flex items-center justify-between py-2.5 text-xs"
              >
                <div>
                  <span className={`font-medium ${textMain}`}>{peer.name}</span>
                  <span className={`ml-2 font-mono text-[11px] ${textSub}`}>
                    {peer.last_addr}
                  </span>
                </div>
                <button
                  onClick={() => onRevokePeer(peer.fingerprint)}
                  className="inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-rose-600 hover:bg-rose-50 transition cursor-pointer"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  撤销
                </button>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
