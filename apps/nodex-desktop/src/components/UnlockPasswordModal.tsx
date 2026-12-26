import { useEffect, useState } from "react";
import { LockKeyhole, Trash2, X } from "lucide-react";
import type { DeviceCardInfo } from "../types";

interface UnlockPasswordModalProps {
  target: DeviceCardInfo | null;
  isLight: boolean;
  onClose: () => void;
  onSave: (fingerprint: string, password: string | null) => Promise<void>;
}

export function UnlockPasswordModal({
  target,
  isLight,
  onClose,
  onSave,
}: UnlockPasswordModalProps) {
  const [password, setPassword] = useState("");
  const [submitting, setSubmitting] = useState(false);

  useEffect(() => {
    setPassword("");
    setSubmitting(false);
  }, [target?.fingerprint]);

  if (!target) return null;

  const isWindows = target.os.toLowerCase() === "windows";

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
                isLight
                  ? "bg-blue-50 text-blue-600"
                  : "bg-blue-500/15 text-blue-300"
              }`}
            >
              <LockKeyhole className="h-5 w-5" />
            </div>
            <div>
              <h3 className="text-base font-semibold">自动开锁密码</h3>
              <p
                className={`text-xs ${
                  isLight ? "text-slate-500" : "text-slate-400"
                }`}
              >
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

        <div
          className={`mb-4 space-y-1.5 rounded-xl border px-3.5 py-2.5 text-xs leading-relaxed ${
            isLight
              ? "border-slate-200 bg-slate-50 text-slate-600"
              : "border-slate-700/80 bg-slate-900/60 text-slate-300"
          }`}
        >
          <p>
            密码将使用本机设备密钥以 <span className="font-mono font-semibold">AES-256-GCM</span>{" "}
            加密保存在本地信任列表，仅在远端处于锁屏状态时自动输入。
          </p>
          <p
            className={
              isWindows
                ? isLight
                  ? "text-amber-700"
                  : "text-amber-300"
                : "opacity-80"
            }
          >
            {isWindows
              ? "提示：Windows 锁屏受系统安全桌面隔离限制，当前用户态进程无法向锁屏界面自动输入密码。"
              : "支持 macOS 与 Linux X11 自动开锁；Windows 锁屏因系统安全桌面隔离暂不支持自动输入。"}
          </p>
        </div>

        <form
          onSubmit={async (e) => {
            e.preventDefault();
            if (password.length === 0 || submitting) return;
            setSubmitting(true);
            try {
              await onSave(target.fingerprint, password);
            } finally {
              setSubmitting(false);
            }
          }}
        >
          <label
            className={`mb-1.5 block text-xs font-medium ${
              isLight ? "text-slate-600" : "text-slate-400"
            }`}
          >
            {target.has_unlock_password
              ? "更新对方系统锁屏密码（留空不修改）"
              : "输入对方系统锁屏密码"}
          </label>
          <input
            autoFocus
            type="password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            placeholder={
              target.has_unlock_password ? "输入新密码以覆盖保存" : "请输入系统登录/锁屏密码"
            }
            className={`w-full rounded-xl border px-4 py-2.5 text-sm font-mono outline-none transition ${
              isLight
                ? "border-slate-300 bg-slate-50 text-slate-900 focus:border-blue-500 focus:bg-white focus:ring-3 focus:ring-blue-500/10"
                : "border-slate-700 bg-slate-900 text-white focus:border-blue-400"
            }`}
          />

          <div className="mt-5 flex items-center justify-between gap-2">
            <div>
              {target.has_unlock_password && (
                <button
                  type="button"
                  disabled={submitting}
                  onClick={async () => {
                    setSubmitting(true);
                    try {
                      await onSave(target.fingerprint, null);
                    } finally {
                      setSubmitting(false);
                    }
                  }}
                  className={`inline-flex items-center gap-1 rounded-xl border px-3 py-2 text-xs font-medium transition disabled:opacity-45 cursor-pointer ${
                    isLight
                      ? "border-rose-200 bg-rose-50 text-rose-700 hover:bg-rose-100"
                      : "border-rose-500/40 bg-rose-500/10 text-rose-300 hover:bg-rose-500/20"
                  }`}
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  清除密码
                </button>
              )}
            </div>

            <div className="flex items-center gap-2">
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
                disabled={password.length === 0 || submitting}
                className="rounded-xl bg-blue-600 px-5 py-2 text-xs font-semibold text-white shadow-sm hover:bg-blue-700 disabled:opacity-45 transition cursor-pointer"
              >
                保存密码
              </button>
            </div>
          </div>
        </form>
      </div>
    </div>
  );
}
