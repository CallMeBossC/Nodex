import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Play, Square, Terminal, Trash2 } from "lucide-react";
import type { DeviceCardInfo } from "../types";

interface TerminalPanelProps {
  devices: DeviceCardInfo[];
  initialTargetId: string | null;
  localPairingCode: string;
  isLight: boolean;
}

interface TermOutputEvent {
  session_id: number;
  text: string;
}

interface TermClosedEvent {
  session_id: number;
  reason: string;
}

// Strip ANSI escape codes cleanly for plain monospace display without heavy xterm bundle
function stripAnsi(input: string): string {
  return input
    // eslint-disable-next-line no-control-regex
    .replace(/\x1B\[[0-9;?]*[ -/]*[@-~]/g, "")
    // eslint-disable-next-line no-control-regex
    .replace(/\x1B\][^\x07]*\x07/g, "")
    .replace(/\r\n/g, "\n")
    .replace(/\r/g, "");
}

export function TerminalPanel({
  devices,
  initialTargetId,
  localPairingCode,
  isLight,
}: TerminalPanelProps) {
  const onlineDevices = devices.filter((d) => d.online);
  const [selectedId, setSelectedId] = useState(
    initialTargetId || onlineDevices[0]?.id || ""
  );
  const [authKind, setAuthKind] = useState<"pairing" | "password">("pairing");
  const [secret, setSecret] = useState("");
  const [sessionId, setSessionId] = useState<number | null>(null);
  const [output, setOutput] = useState<string>("");
  const [cmdInput, setCmdInput] = useState("");
  const [connecting, setConnecting] = useState(false);
  const outputRef = useRef<HTMLPreElement>(null);
  const activeSessionRef = useRef<number | null>(null);
  activeSessionRef.current = sessionId;

  useEffect(() => {
    if (initialTargetId) setSelectedId(initialTargetId);
  }, [initialTargetId]);

  useEffect(() => {
    const u1 = listen<TermOutputEvent>("terminal-output", (ev) => {
      if (ev.payload.session_id === activeSessionRef.current) {
        setOutput((prev) => {
          const next = prev + stripAnsi(ev.payload.text);
          return next.length > 60_000 ? next.slice(next.length - 60_000) : next;
        });
      }
    });
    const u2 = listen<TermClosedEvent>("terminal-closed", (ev) => {
      if (ev.payload.session_id === activeSessionRef.current) {
        setOutput((prev) => prev + `\n[${ev.payload.reason}]\n`);
        setSessionId(null);
      }
    });
    return () => {
      u1.then((f) => f());
      u2.then((f) => f());
    };
  }, []);

  useEffect(() => {
    if (outputRef.current) {
      outputRef.current.scrollTop = outputRef.current.scrollHeight;
    }
  }, [output]);

  const target = onlineDevices.find((d) => d.id === selectedId) || onlineDevices[0];
  const card = isLight ? "bg-white border-slate-200 shadow-sm" : "bg-[#121926]/90 border-slate-800";
  const textMain = isLight ? "text-slate-900" : "text-slate-100";
  const textSub = isLight ? "text-slate-500" : "text-slate-400";

  const handleOpen = async () => {
    if (!target) return;
    setConnecting(true);
    setOutput(`正在连接远程终端 → ${target.name} (${target.addr})...\n`);
    try {
      const id = await invoke<number>("open_remote_terminal", {
        addr: target.addr,
        expectedFingerprint: target.fingerprint || null,
        pairingSecret: secret.trim() || null,
        authKind,
        cols: 100,
        rows: 30,
      });
      setSessionId(id);
    } catch (e) {
      setOutput((prev) => prev + `连接失败: ${String(e)}\n`);
    } finally {
      setConnecting(false);
    }
  };

  const handleClose = async () => {
    if (sessionId !== null) {
      await invoke("close_remote_terminal", { sessionId });
      setSessionId(null);
    }
  };

  const sendRaw = async (data: string) => {
    if (sessionId === null) return;
    await invoke("write_remote_terminal", { sessionId, data });
  };

  return (
    <div className="flex h-full flex-col space-y-4">
      <div>
        <h1 className={`text-xl font-bold tracking-tight ${textMain}`}>远程终端</h1>
        <p className={`mt-1 text-xs ${textSub}`}>
          无需开启桌面画面，通过独立 QUIC 加密流直连被控端原生 Shell（PTY）
        </p>
      </div>

      <div className={`rounded-2xl border p-4 space-y-3 ${card}`}>
        <div className="flex flex-wrap items-center gap-2.5">
          <select
            value={target?.id || ""}
            disabled={sessionId !== null}
            onChange={(e) => setSelectedId(e.target.value)}
            className={`min-w-56 flex-1 rounded-xl border px-3 py-2 text-xs outline-none ${
              isLight
                ? "border-slate-300 bg-white text-slate-900"
                : "border-slate-700 bg-slate-900 text-slate-100"
            }`}
          >
            {onlineDevices.map((d) => (
              <option key={d.id} value={d.id}>
                {d.name} ({d.addr}) {d.trusted ? "· 已信任" : "· 需配对"}
              </option>
            ))}
          </select>

          {target && !target.trusted && sessionId === null && (
            <>
              <select
                value={authKind}
                onChange={(e) => setAuthKind(e.target.value as "pairing" | "password")}
                className={`rounded-xl border px-2.5 py-2 text-xs ${
                  isLight ? "border-slate-300 bg-white" : "border-slate-700 bg-slate-900 text-slate-200"
                }`}
              >
                <option value="pairing">动态码</option>
                <option value="password">无人值守密码</option>
              </select>
              <input
                type="password"
                value={secret}
                onChange={(e) => setSecret(e.target.value)}
                placeholder={authKind === "pairing" ? "6 位配对码" : "固定密码"}
                className={`w-36 rounded-xl border px-3 py-2 text-xs font-mono outline-none ${
                  isLight ? "border-slate-300 bg-white" : "border-slate-700 bg-slate-900 text-slate-100"
                }`}
              />
              {target.is_loopback && authKind === "pairing" && (
                <button
                  type="button"
                  onClick={() => setSecret(localPairingCode)}
                  className="text-[11px] text-cyan-400 hover:underline cursor-pointer"
                >
                  填入 {localPairingCode}
                </button>
              )}
            </>
          )}

          {sessionId === null ? (
            <button
              disabled={!target || connecting}
              onClick={handleOpen}
              className="inline-flex items-center gap-1.5 rounded-xl bg-gradient-to-r from-cyan-500 to-blue-600 px-4 py-2 text-xs font-semibold text-white hover:brightness-110 disabled:opacity-40 cursor-pointer"
            >
              <Play className="h-3.5 w-3.5" />
              {connecting ? "连接中…" : "打开终端"}
            </button>
          ) : (
            <button
              onClick={handleClose}
              className="inline-flex items-center gap-1.5 rounded-xl bg-rose-600 px-4 py-2 text-xs font-semibold text-white hover:bg-rose-500 cursor-pointer"
            >
              <Square className="h-3.5 w-3.5" />
              断开
            </button>
          )}

          <button
            onClick={() => setOutput("")}
            title="清屏"
            className="rounded-xl border border-slate-700/70 p-2 text-slate-400 hover:text-white cursor-pointer"
          >
            <Trash2 className="h-3.5 w-3.5" />
          </button>
        </div>

        {/* Terminal Output Window */}
        <pre
          ref={outputRef}
          className="h-80 overflow-y-auto whitespace-pre-wrap break-all rounded-xl border border-slate-800 bg-[#070b12] p-4 font-mono text-xs leading-relaxed text-emerald-300"
        >
          {output || "点击「打开终端」启动远程 Shell 会话…"}
        </pre>

        {/* Command Input & Quick Keys */}
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (sessionId !== null) {
              sendRaw(cmdInput + "\n");
              setCmdInput("");
            }
          }}
          className="flex items-center gap-2"
        >
          <div className="flex flex-1 items-center gap-2 rounded-xl border border-slate-700 bg-slate-900/90 px-3 py-2">
            <Terminal className="h-3.5 w-3.5 text-cyan-400 shrink-0" />
            <input
              type="text"
              disabled={sessionId === null}
              value={cmdInput}
              onChange={(e) => setCmdInput(e.target.value)}
              placeholder={sessionId !== null ? "输入命令后按回车执行…" : "请先打开终端会话"}
              className="w-full bg-transparent font-mono text-xs text-slate-100 outline-none"
            />
          </div>
          <button
            type="submit"
            disabled={sessionId === null}
            className="rounded-xl bg-slate-700 px-4 py-2 text-xs font-medium text-white hover:bg-slate-600 disabled:opacity-40 cursor-pointer"
          >
            发送
          </button>
        </form>

        <div className="flex flex-wrap gap-1.5 text-[11px]">
          {[
            { label: "Ctrl+C", data: "\x03" },
            { label: "uname -a", data: "uname -a\n" },
            { label: "ls -la", data: "ls -la\n" },
            { label: "whoami", data: "whoami\n" },
            { label: "pwd", data: "pwd\n" },
          ].map((btn) => (
            <button
              key={btn.label}
              disabled={sessionId === null}
              onClick={() => sendRaw(btn.data)}
              className="rounded-lg border border-slate-700/70 bg-slate-800/50 px-2.5 py-1 font-mono text-slate-300 hover:border-cyan-500/40 hover:text-cyan-300 disabled:opacity-35 cursor-pointer"
            >
              {btn.label}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
