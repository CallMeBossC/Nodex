import { useState } from "react";
import { CheckCircle2, Copy, Eye, EyeOff, RefreshCw, ShieldAlert, ShieldCheck, Trash2 } from "lucide-react";
import type { HostStatusSnapshot } from "../types";

interface HostPanelProps {
  status: HostStatusSnapshot;
  onToggleHost: (enabled: boolean) => void;
  onRotateCode: () => void;
  onSetSource: (source: "virtual" | "screen") => void;
  onSetPassword: (password: string | null) => void;
  onSetLoopbackInput: (enabled: boolean) => void;
  onRevokePeer: (fp: string) => void;
  onOpenPermission: (kind: "screen" | "accessibility") => void;
  isLight: boolean;
}

export function HostPanel({
  status,
  onToggleHost,
  onRotateCode,
  onSetSource,
  onSetPassword,
  onSetLoopbackInput,
  onRevokePeer,
  onOpenPermission,
  isLight,
}: HostPanelProps) {
  const [showCode, setShowCode] = useState(true);
  const [copied, setCopied] = useState<string | null>(null);
  const [unattendedPw, setUnattendedPw] = useState("");

  const card = isLight
    ? "bg-white border-slate-200 shadow-sm"
    : "bg-[#121926]/90 border-slate-800";
  const textMain = isLight ? "text-slate-900" : "text-slate-100";
  const textSub = isLight ? "text-slate-500" : "text-slate-400";

  const copy = (label: string, value: string) => {
    navigator.clipboard.writeText(value);
    setCopied(label);
    setTimeout(() => setCopied(null), 1500);
  };

  return (
    <div className="space-y-5">
      <div className="flex items-center justify-between">
        <div>
          <h1 className={`text-xl font-bold tracking-tight ${textMain}`}>本机被控</h1>
          <p className={`mt-1 text-xs ${textSub}`}>
            管理本机 QUIC 被控服务、动态配对码、采集源与 macOS 系统权限
          </p>
        </div>
        <button
          onClick={() => onToggleHost(!status.running)}
          className={`rounded-xl px-4 py-2 text-xs font-semibold transition cursor-pointer ${
            status.running
              ? "bg-emerald-500/15 text-emerald-300 ring-1 ring-emerald-500/30 hover:bg-emerald-500/25"
              : "bg-slate-700 text-slate-200 hover:bg-slate-600"
          }`}
        >
          {status.running ? "● 允许被远程控制" : "○ 已暂停接受连接"}
        </button>
      </div>

      {/* Identity & Pairing Code */}
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
        <div className={`rounded-2xl border p-5 ${card}`}>
          <p className={`text-xs ${textSub}`}>本机设备识别码</p>
          <div className="mt-2 flex items-center justify-between">
            <span className={`font-mono text-2xl font-bold tracking-wider ${textMain}`}>
              {status.device_id}
            </span>
            <button
              onClick={() => copy("id", status.device_id)}
              className="rounded-lg p-2 text-slate-400 hover:bg-slate-700/40 hover:text-cyan-400 transition cursor-pointer"
            >
              {copied === "id" ? <CheckCircle2 className="h-4 w-4 text-emerald-400" /> : <Copy className="h-4 w-4" />}
            </button>
          </div>
          <div className={`mt-3 space-y-1 text-xs ${textSub}`}>
            <p>
              局域网地址：
              <span className={`font-mono ${textMain}`}>
                {(status.lan_ips[0] || "127.0.0.1")}:{status.port}
              </span>
            </p>
            <p>当前活跃会话：{status.active_sessions} 个</p>
          </div>
        </div>

        <div className={`rounded-2xl border p-5 ${card}`}>
          <div className="flex items-center justify-between">
            <p className={`text-xs ${textSub}`}>6 位动态配对码（SPAKE2 零知识校验）</p>
            <div className="flex items-center gap-1">
              <button
                onClick={() => setShowCode(!showCode)}
                className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-700/40 hover:text-white cursor-pointer"
                title={showCode ? "隐藏" : "显示"}
              >
                {showCode ? <EyeOff className="h-3.5 w-3.5" /> : <Eye className="h-3.5 w-3.5" />}
              </button>
              <button
                onClick={onRotateCode}
                className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-700/40 hover:text-cyan-400 cursor-pointer"
                title="刷新配对码"
              >
                <RefreshCw className="h-3.5 w-3.5" />
              </button>
              <button
                onClick={() => copy("code", status.pairing_code)}
                className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-700/40 hover:text-cyan-400 cursor-pointer"
                title="复制配对码"
              >
                {copied === "code" ? <CheckCircle2 className="h-3.5 w-3.5 text-emerald-400" /> : <Copy className="h-3.5 w-3.5" />}
              </button>
            </div>
          </div>
          <div className="mt-2 font-mono text-3xl font-bold tracking-[0.28em] text-cyan-400">
            {showCode ? status.pairing_code : "••••••"}
          </div>

          <div className="mt-3 flex gap-2">
            <input
              type="password"
              value={unattendedPw}
              onChange={(e) => setUnattendedPw(e.target.value)}
              placeholder={status.has_unattended_password ? "已设置无人值守密码（输入替换）" : "可选：设置无人值守固定密码"}
              className={`flex-1 rounded-lg border px-3 py-1.5 text-xs outline-none ${
                isLight
                  ? "border-slate-300 bg-slate-50 text-slate-900"
                  : "border-slate-700 bg-slate-900/70 text-slate-100"
              }`}
            />
            <button
              onClick={() => {
                onSetPassword(unattendedPw.trim() || null);
                setUnattendedPw("");
              }}
              className="rounded-lg bg-slate-700 px-3 py-1.5 text-xs font-medium text-white hover:bg-slate-600 cursor-pointer"
            >
              保存
            </button>
          </div>
        </div>
      </div>

      {/* Capture Source & macOS Permissions */}
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
        <div className={`rounded-2xl border p-5 ${card}`}>
          <h3 className={`text-sm font-semibold ${textMain}`}>画面采集源（回环调试切换）</h3>
          <p className={`mt-1 text-xs ${textSub}`}>
            本机回环测试推荐先用「虚拟测试画布」，零风险验证硬编硬解、60fps 与键鼠回显。
          </p>
          <div className="mt-3 grid grid-cols-2 gap-2.5">
            <button
              onClick={() => onSetSource("virtual")}
              className={`rounded-xl border px-3 py-2.5 text-left text-xs transition cursor-pointer ${
                status.capture_source === "virtual_test_canvas"
                  ? "border-cyan-500/60 bg-cyan-500/15 text-cyan-200"
                  : "border-slate-700/70 bg-slate-800/40 text-slate-400 hover:text-slate-200"
              }`}
            >
              <div className="font-semibold">虚拟测试画布</div>
              <div className="mt-0.5 text-[10.5px] opacity-80">免权限 · 60fps 动态图案</div>
            </button>
            <button
              onClick={() => onSetSource("screen")}
              className={`rounded-xl border px-3 py-2.5 text-left text-xs transition cursor-pointer ${
                status.capture_source === "real_screen"
                  ? "border-cyan-500/60 bg-cyan-500/15 text-cyan-200"
                  : "border-slate-700/70 bg-slate-800/40 text-slate-400 hover:text-slate-200"
              }`}
            >
              <div className="font-semibold">真实屏幕采集</div>
              <div className="mt-0.5 text-[10.5px] opacity-80">ScreenCaptureKit 原生</div>
            </button>
          </div>
          <label className={`mt-3 flex items-center gap-2 text-xs ${textSub} cursor-pointer`}>
            <input
              type="checkbox"
              checked={status.allow_loopback_input}
              onChange={(e) => onSetLoopbackInput(e.target.checked)}
              className="accent-cyan-500"
            />
            允许本机回环向真实屏幕注入 CGEvent 键鼠（默认关闭防死循环）
          </label>
        </div>

        <div className={`rounded-2xl border p-5 ${card}`}>
          <h3 className={`text-sm font-semibold ${textMain}`}>系统权限自检（{status.permissions.platform}）</h3>
          <div className="mt-3 space-y-2.5">
            <div className="flex items-center justify-between rounded-xl bg-slate-500/10 px-3.5 py-2.5 text-xs">
              <div className="flex items-center gap-2">
                {status.permissions.screen_recording ? (
                  <ShieldCheck className="h-4 w-4 text-emerald-400" />
                ) : (
                  <ShieldAlert className="h-4 w-4 text-amber-400" />
                )}
                <span className={textMain}>屏幕录制权限 (ScreenCaptureKit)</span>
              </div>
              <button
                onClick={() => onOpenPermission("screen")}
                className="text-cyan-400 hover:underline cursor-pointer"
              >
                {status.permissions.screen_recording ? "已授权" : "去授权"}
              </button>
            </div>
            <div className="flex items-center justify-between rounded-xl bg-slate-500/10 px-3.5 py-2.5 text-xs">
              <div className="flex items-center gap-2">
                {status.permissions.accessibility ? (
                  <ShieldCheck className="h-4 w-4 text-emerald-400" />
                ) : (
                  <ShieldAlert className="h-4 w-4 text-amber-400" />
                )}
                <span className={textMain}>辅助功能权限 (CGEvent 键鼠)</span>
              </div>
              <button
                onClick={() => onOpenPermission("accessibility")}
                className="text-cyan-400 hover:underline cursor-pointer"
              >
                {status.permissions.accessibility ? "已授权" : "去授权"}
              </button>
            </div>
          </div>
        </div>
      </div>

      {/* Trusted Peers Whitelist */}
      <div className={`rounded-2xl border p-5 ${card}`}>
        <h3 className={`text-sm font-semibold ${textMain}`}>
          已信任主控设备 ({status.trusted_peers.length})
        </h3>
        {status.trusted_peers.length === 0 ? (
          <p className={`mt-2 text-xs ${textSub}`}>暂无已信任设备，首次配对成功后会自动记录其 Ed25519 公钥指纹。</p>
        ) : (
          <div className="mt-3 divide-y divide-slate-800/70">
            {status.trusted_peers.map((peer) => (
              <div key={peer.fingerprint} className="flex items-center justify-between py-2.5 text-xs">
                <div>
                  <span className={`font-medium ${textMain}`}>{peer.name}</span>
                  <span className={`ml-2 font-mono text-[11px] ${textSub}`}>{peer.device_id}</span>
                  <p className={`font-mono text-[10.5px] ${textSub}`}>
                    FP: {peer.fingerprint.slice(0, 16)}… · {peer.last_addr}
                  </p>
                </div>
                <button
                  onClick={() => onRevokePeer(peer.fingerprint)}
                  className="inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-rose-400 hover:bg-rose-500/15 transition cursor-pointer"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  撤销信任
                </button>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
