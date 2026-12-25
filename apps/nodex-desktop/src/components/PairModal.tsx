import { useState } from "react";
import { KeyRound, X } from "lucide-react";
import type { DeviceCardInfo } from "../types";

interface PairModalProps {
  target: DeviceCardInfo | null;
  localPairingCode?: string;
  isLight: boolean;
  onClose: () => void;
  onConfirm: (secret: string, authKind: "pairing" | "password") => void;
}

export function PairModal({
  target,
  localPairingCode,
  isLight,
  onClose,
  onConfirm,
}: PairModalProps) {
  const [secret, setSecret] = useState("");
  const [authKind, setAuthKind] = useState<"pairing" | "password">("pairing");
  if (!target) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 backdrop-blur-xs p-4">
      <div
        className={`w-full max-w-md rounded-2xl border p-6 shadow-2xl ${
          isLight
            ? "border-slate-200 bg-white text-slate-900"
            : "border-slate-700 bg-[#1a2234] text-slate-100"
        }`}
      >
        <div className="mb-4 flex items-start justify-between">
          <div className="flex items-center gap-3">
            <div
              className={`flex h-10 w-10 items-center justify-center rounded-xl ${
                isLight ? "bg-blue-50 text-blue-600" : "bg-blue-500/15 text-blue-300"
              }`}
            >
              <KeyRound className="h-5 w-5" />
            </div>
            <div>
              <h3 className="text-base font-semibold">首次配对连接</h3>
              <p className={`text-xs ${isLight ? "text-slate-500" : "text-slate-400"}`}>
                {target.name} · {target.addr}
              </p>
            </div>
          </div>
          <button
            onClick={onClose}
            className={`rounded-lg p-1.5 transition cursor-pointer ${
              isLight
                ? "text-slate-400 hover:bg-slate-100 hover:text-slate-700"
                : "text-slate-400 hover:bg-slate-800 hover:text-white"
            }`}
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Auth Kind Switcher */}
        <div
          className={`mb-4 grid grid-cols-2 gap-1 rounded-xl p-1 ${
            isLight ? "bg-slate-100" : "bg-slate-900"
          }`}
        >
          <button
            type="button"
            onClick={() => {
              setAuthKind("pairing");
              setSecret("");
            }}
            className={`rounded-lg py-1.5 text-xs font-medium transition cursor-pointer ${
              authKind === "pairing"
                ? isLight
                  ? "bg-white text-slate-900 shadow-xs"
                  : "bg-slate-700 text-white"
                : isLight
                  ? "text-slate-500 hover:text-slate-800"
                  : "text-slate-400 hover:text-slate-200"
            }`}
          >
            动态配对码
          </button>
          <button
            type="button"
            onClick={() => {
              setAuthKind("password");
              setSecret("");
            }}
            className={`rounded-lg py-1.5 text-xs font-medium transition cursor-pointer ${
              authKind === "password"
                ? isLight
                  ? "bg-white text-slate-900 shadow-xs"
                  : "bg-slate-700 text-white"
                : isLight
                  ? "text-slate-500 hover:text-slate-800"
                  : "text-slate-400 hover:text-slate-200"
            }`}
          >
            无人值守密码
          </button>
        </div>

        {target.is_loopback && authKind === "pairing" && localPairingCode && (
          <div
            className={`mb-4 flex items-center justify-between rounded-xl border px-3.5 py-2.5 text-xs ${
              isLight
                ? "border-blue-200 bg-blue-50 text-blue-800"
                : "border-blue-500/30 bg-blue-500/10 text-blue-200"
            }`}
          >
            <span>本机回环配对码：</span>
            <button
              type="button"
              onClick={() => setSecret(localPairingCode)}
              className="font-mono font-semibold underline underline-offset-2 cursor-pointer"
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
          <label
            className={`mb-1.5 block text-xs font-medium ${
              isLight ? "text-slate-600" : "text-slate-400"
            }`}
          >
            {authKind === "pairing"
              ? "输入被控端 6 位动态配对码"
              : "输入被控端无人值守固定密码"}
          </label>
          <input
            autoFocus
            type={authKind === "password" ? "password" : "text"}
            value={secret}
            onChange={(e) => setSecret(e.target.value)}
            placeholder={authKind === "pairing" ? "例如：482910" : "请输入密码"}
            className={`w-full rounded-xl border px-4 py-2.5 text-sm font-mono tracking-widest outline-none transition ${
              isLight
                ? "border-slate-300 bg-slate-50 text-slate-900 focus:border-blue-500 focus:bg-white focus:ring-3 focus:ring-blue-500/10"
                : "border-slate-700 bg-slate-900 text-white focus:border-blue-400"
            }`}
          />

          <div className="mt-5 flex justify-end gap-2">
            <button
              type="button"
              onClick={onClose}
              className={`rounded-xl px-4 py-2 text-xs font-medium transition cursor-pointer ${
                isLight
                  ? "text-slate-600 hover:bg-slate-100"
                  : "text-slate-300 hover:bg-slate-800"
              }`}
            >
              取消
            </button>
            <button
              type="submit"
              disabled={!secret.trim()}
              className="rounded-xl bg-blue-600 px-5 py-2 text-xs font-semibold text-white shadow-sm hover:bg-blue-700 disabled:opacity-45 transition cursor-pointer"
            >
              连接桌面
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
