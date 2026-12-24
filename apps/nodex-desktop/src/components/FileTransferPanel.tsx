import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { AlertCircle, CheckCircle2, FileUp, FolderOpen, Send } from "lucide-react";
import type { DeviceCardInfo, FileTransferProgress } from "../types";

interface FileTransferPanelProps {
  devices: DeviceCardInfo[];
  initialTargetId: string | null;
  localPairingCode: string;
  progress: FileTransferProgress | null;
  onSend: (params: {
    addr: string;
    expectedFingerprint: string | null;
    pairingSecret: string | null;
    authKind: "pairing" | "password";
    filePath: string;
  }) => void;
  isLight: boolean;
}

export function FileTransferPanel({
  devices,
  initialTargetId,
  localPairingCode,
  progress,
  onSend,
  isLight,
}: FileTransferPanelProps) {
  const onlineDevices = devices.filter((d) => d.online);
  const [selectedId, setSelectedId] = useState(
    initialTargetId || onlineDevices[0]?.id || ""
  );
  const [filePath, setFilePath] = useState("");
  const [secret, setSecret] = useState("");
  const [authKind, setAuthKind] = useState<"pairing" | "password">("pairing");
  const [dragOver, setDragOver] = useState(false);

  useEffect(() => {
    if (initialTargetId) setSelectedId(initialTargetId);
  }, [initialTargetId]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type === "over" || event.payload.type === "enter") {
          setDragOver(true);
        } else if (event.payload.type === "leave") {
          setDragOver(false);
        } else if (event.payload.type === "drop") {
          setDragOver(false);
          const first = event.payload.paths?.[0];
          if (first) setFilePath(first);
        }
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  const target = onlineDevices.find((d) => d.id === selectedId) || onlineDevices[0];
  const card = isLight ? "bg-white border-slate-200 shadow-sm" : "bg-[#121926]/90 border-slate-800";
  const textMain = isLight ? "text-slate-900" : "text-slate-100";
  const textSub = isLight ? "text-slate-500" : "text-slate-400";

  const pickFile = async () => {
    const picked = await invoke<string | null>("pick_file_dialog");
    if (picked) setFilePath(picked);
  };

  return (
    <div className="space-y-5">
      <div>
        <h1 className={`text-xl font-bold tracking-tight ${textMain}`}>文件快传</h1>
        <p className={`mt-1 text-xs ${textSub}`}>
          支持拖入窗口或原生文件选择器，独立 QUIC 流 + 端到端 SHA-256 校验，不卡顿远控画面
        </p>
      </div>

      <div className={`rounded-2xl border p-6 space-y-4 ${card}`}>
        <div>
          <label className={`block text-xs font-medium mb-1.5 ${textSub}`}>目标设备</label>
          <select
            value={target?.id || ""}
            onChange={(e) => setSelectedId(e.target.value)}
            className={`w-full rounded-xl border px-3.5 py-2.5 text-xs outline-none ${
              isLight
                ? "border-slate-300 bg-white text-slate-900"
                : "border-slate-700 bg-slate-900 text-slate-100"
            }`}
          >
            {onlineDevices.map((d) => (
              <option key={d.id} value={d.id}>
                {d.name} ({d.addr}) {d.trusted ? "· 已信任" : "· 需配对码"}
              </option>
            ))}
          </select>
        </div>

        <div>
          <label className={`block text-xs font-medium mb-1.5 ${textSub}`}>
            选择或拖拽文件到此处
          </label>
          <div
            className={`flex items-center gap-2 rounded-xl border border-dashed px-4 py-4 transition ${
              dragOver
                ? "border-cyan-400 bg-cyan-500/10"
                : "border-slate-600/80 bg-slate-500/5"
            }`}
          >
            <FileUp className="h-5 w-5 text-cyan-400 shrink-0" />
            <input
              type="text"
              value={filePath}
              onChange={(e) => setFilePath(e.target.value)}
              placeholder="拖拽文件到此窗口，或点击右侧「选择文件」"
              className={`w-full bg-transparent text-xs outline-none ${textMain}`}
            />
            <button
              type="button"
              onClick={pickFile}
              className="shrink-0 inline-flex items-center gap-1 rounded-lg bg-slate-800 px-3 py-1.5 text-xs font-medium text-slate-100 hover:bg-slate-700 cursor-pointer"
            >
              <FolderOpen className="h-3.5 w-3.5" />
              选择文件
            </button>
          </div>
        </div>

        {target && !target.trusted && (
          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2 text-xs">
                <button
                  type="button"
                  onClick={() => setAuthKind("pairing")}
                  className={`rounded-lg px-2.5 py-1 cursor-pointer ${
                    authKind === "pairing" ? "bg-cyan-500/20 text-cyan-300" : textSub
                  }`}
                >
                  6 位动态码
                </button>
                <button
                  type="button"
                  onClick={() => setAuthKind("password")}
                  className={`rounded-lg px-2.5 py-1 cursor-pointer ${
                    authKind === "password" ? "bg-cyan-500/20 text-cyan-300" : textSub
                  }`}
                >
                  无人值守密码
                </button>
              </div>
              {target.is_loopback && authKind === "pairing" && (
                <button
                  type="button"
                  onClick={() => setSecret(localPairingCode)}
                  className="text-[11px] text-cyan-400 hover:underline cursor-pointer"
                >
                  填入本机动态码 {localPairingCode}
                </button>
              )}
            </div>
            <input
              type="password"
              value={secret}
              onChange={(e) => setSecret(e.target.value)}
              placeholder={authKind === "pairing" ? "6 位配对码" : "无人值守密码"}
              className={`w-full rounded-xl border px-3.5 py-2 text-xs font-mono outline-none ${
                isLight
                  ? "border-slate-300 bg-white text-slate-900"
                  : "border-slate-700 bg-slate-900 text-slate-100"
              }`}
            />
          </div>
        )}

        <button
          disabled={!target || !filePath.trim()}
          onClick={() =>
            target &&
            onSend({
              addr: target.addr,
              expectedFingerprint: target.fingerprint || null,
              pairingSecret: secret.trim() || null,
              authKind,
              filePath: filePath.trim(),
            })
          }
          className="inline-flex items-center gap-2 rounded-xl bg-gradient-to-r from-cyan-500 to-blue-600 px-5 py-2.5 text-xs font-semibold text-white shadow-md shadow-blue-600/20 hover:brightness-110 disabled:opacity-40 transition cursor-pointer"
        >
          <Send className="h-3.5 w-3.5" />
          开始高速传输
        </button>

        {progress && (
          <div className="mt-4 rounded-xl border border-slate-700/70 bg-slate-900/50 p-4 space-y-2">
            <div className="flex items-center justify-between text-xs">
              <span className="font-medium text-slate-100 truncate">{progress.file_name}</span>
              <span className="font-mono text-cyan-400">
                {progress.status === "hashing"
                  ? "校验 SHA-256…"
                  : `${progress.percent.toFixed(1)}% · ${progress.speed_mb_s.toFixed(1)} MB/s`}
              </span>
            </div>
            <div className="h-2 w-full overflow-hidden rounded-full bg-slate-800">
              <div
                className="h-full rounded-full bg-gradient-to-r from-cyan-500 to-blue-500 transition-all duration-150"
                style={{ width: `${Math.min(100, Math.max(0, progress.percent))}%` }}
              />
            </div>
            {progress.status === "done" && (
              <p className="flex items-center gap-1.5 text-[11px] text-emerald-400">
                <CheckCircle2 className="h-3.5 w-3.5" />
                传输完成并通过 SHA-256 校验，已保存至：{progress.saved_path}
              </p>
            )}
            {progress.status === "error" && (
              <p className="flex items-center gap-1.5 text-[11px] text-rose-400">
                <AlertCircle className="h-3.5 w-3.5" />
                {progress.error || "传输失败"}
              </p>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
