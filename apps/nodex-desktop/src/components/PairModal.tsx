import { useState } from "react";
import { KeyRound, ShieldCheck, X } from "lucide-react";
import type { DeviceCardInfo } from "../types";

interface PairModalProps {
  target: DeviceCardInfo | null;
  localPairingCode?: string;
  onClose: () => void;
  onConfirm: (secret: string, authKind: "pairing" | "password") => void;
}

export function PairModal({ target, localPairingCode, onClose, onConfirm }: PairModalProps) {
  const [secret, setSecret] = useState("");
  const [authKind, setAuthKind] = useState<"pairing" | "password">("pairing");
  if (!target) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 backdrop-blur-sm p-4">
      <div className="w-full max-w-md rounded-2xl border border-slate-700/70 bg-[#111827] shadow-2xl p-6">
        <div className="flex items-start justify-between mb-4">
          <div className="flex items-center gap-3">
            <div className="flex h-10 w-10 items-center justify-center rounded-xl bg-cyan-500/15 text-cyan-400">
              <KeyRound className="h-5 w-5" />
            </div>
            <div>
              <h3 className="text-base font-semibold text-white">首次安全配对</h3>
              <p className="text-xs text-slate-400">{target.name} · {target.addr}</p>
            </div>
          </div>
          <button
            onClick={onClose}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-white transition"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <p className="text-xs leading-relaxed text-slate-300 mb-4 flex items-start gap-2 rounded-xl bg-slate-800/60 p-3 border border-slate-700/60">
          <ShieldCheck className="h-4 w-4 shrink-0 text-emerald-400 mt-0.5" />
          <span>
            采用 SPAKE2 零知识口令协议与 Ed25519 双向证书固定，密码绝不经网络明文传输。配对成功后将自动加入信任列表，后续点击一键秒连。
          </span>
        </p>

        {/* Auth Kind Segmented Switcher */}
        <div className="mb-4 grid grid-cols-2 gap-1.5 rounded-xl bg-slate-900 p-1 border border-slate-800">
          <button
            type="button"
            onClick={() => { setAuthKind("pairing"); setSecret(""); }}
            className={`rounded-lg py-1.5 text-xs font-medium transition cursor-pointer ${
              authKind === "pairing"
                ? "bg-cyan-500/20 text-cyan-300"
                : "text-slate-400 hover:text-slate-200"
            }`}
          >
            6 位动态配对码
          </button>
          <button
            type="button"
            onClick={() => { setAuthKind("password"); setSecret(""); }}
            className={`rounded-lg py-1.5 text-xs font-medium transition cursor-pointer ${
              authKind === "password"
                ? "bg-cyan-500/20 text-cyan-300"
                : "text-slate-400 hover:text-slate-200"
            }`}
          >
            无人值守固定密码
          </button>
        </div>

        {target.is_loopback && authKind === "pairing" && localPairingCode && (
          <div className="mb-4 flex items-center justify-between rounded-xl border border-cyan-500/30 bg-cyan-500/10 px-3.5 py-2.5 text-xs">
            <span className="text-cyan-200">本机回环测试动态码：</span>
            <button
              type="button"
              onClick={() => setSecret(localPairingCode)}
              className="font-mono font-semibold text-cyan-300 hover:text-white underline underline-offset-2 cursor-pointer"
            >
              {localPairingCode}（点击填入）
            </button>
          </div>
        )}

        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (secret.trim()) onConfirm(secret.trim(), authKind);
          }}
        >
          <label className="block text-xs font-medium text-slate-400 mb-1.5">
            {authKind === "pairing" ? "输入被控端 6 位动态配对码" : "输入被控端设置的无人值守密码"}
          </label>
          <input
            autoFocus
            type={authKind === "password" ? "password" : "text"}
            value={secret}
            onChange={(e) => setSecret(e.target.value)}
            placeholder={authKind === "pairing" ? "例如：482910" : "请输入密码"}
            className="w-full rounded-xl border border-slate-700 bg-slate-900/90 px-4 py-2.5 text-sm font-mono tracking-widest text-white outline-none focus:border-cyan-400 focus:ring-2 focus:ring-cyan-500/20"
          />

          <div className="mt-5 flex justify-end gap-2.5">
            <button
              type="button"
              onClick={onClose}
              className="rounded-xl px-4 py-2 text-xs font-medium text-slate-300 hover:bg-slate-800 transition"
            >
              取消
            </button>
            <button
              type="submit"
              disabled={!secret.trim()}
              className="rounded-xl bg-gradient-to-r from-cyan-500 to-blue-600 px-5 py-2 text-xs font-semibold text-white shadow-lg shadow-blue-600/25 hover:brightness-110 disabled:opacity-40 transition cursor-pointer"
            >
              配对并进入桌面
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
