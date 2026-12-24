import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { FolderUp, Monitor, Server, Settings, Terminal, Zap } from "lucide-react";
import { DeviceGrid } from "./components/DeviceGrid";
import { FileTransferPanel } from "./components/FileTransferPanel";
import { HostPanel } from "./components/HostPanel";
import { PairModal } from "./components/PairModal";
import { SettingsPanel } from "./components/SettingsPanel";
import { TerminalPanel } from "./components/TerminalPanel";
import type {
  DeviceCardInfo,
  FileTransferProgress,
  HostStatusSnapshot,
  ViewerPreferences,
} from "./types";

type TabKey = "devices" | "files" | "terminal" | "host" | "settings";

export default function App() {
  const [tab, setTab] = useState<TabKey>("devices");
  const [hostStatus, setHostStatus] = useState<HostStatusSnapshot | null>(null);
  const [devices, setDevices] = useState<DeviceCardInfo[]>([]);
  const [pairTarget, setPairTarget] = useState<DeviceCardInfo | null>(null);
  const [fileTargetId, setFileTargetId] = useState<string | null>(null);
  const [termTargetId, setTermTargetId] = useState<string | null>(null);
  const [fileProgress, setFileProgress] = useState<FileTransferProgress | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const [prefs, setPrefs] = useState<ViewerPreferences>({
    codec: "hevc",
    fps: 60,
    bitrateKbps: 20_000,
    chroma444: false,
    theme: "dark",
  });

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    setTimeout(() => setToast(null), 3000);
  }, []);

  const refreshAll = useCallback(async () => {
    try {
      const [status, list] = await Promise.all([
        invoke<HostStatusSnapshot>("get_host_status"),
        invoke<DeviceCardInfo[]>("list_devices"),
      ]);
      setHostStatus(status);
      setDevices(list);
    } catch (e) {
      console.error("refreshAll failed:", e);
    }
  }, []);

  useEffect(() => {
    refreshAll();
    const timer = setInterval(refreshAll, 2000);
    const unlistenPromise = listen<FileTransferProgress>("file-transfer-progress", (ev) => {
      setFileProgress(ev.payload);
    });
    return () => {
      clearInterval(timer);
      unlistenPromise.then((u) => u());
    };
  }, [refreshAll]);

  const launchViewer = async (
    device: DeviceCardInfo,
    pairingSecret: string | null,
    authKind: "pairing" | "password" = "pairing"
  ) => {
    try {
      await invoke("launch_remote_session", {
        req: {
          addr: device.addr,
          name: device.name,
          fingerprint: device.fingerprint || null,
          pairing_secret: pairingSecret,
          auth_kind: authKind,
          codec: prefs.codec,
          fps: prefs.fps,
          bitrate_kbps: prefs.bitrateKbps,
          chroma_444: prefs.chroma444,
          is_loopback: device.is_loopback,
        },
      });
      showToast(`已启动原生 GPU 远控视窗 → ${device.name}`);
    } catch (e) {
      showToast(`启动失败: ${String(e)}`);
    }
  };

  const handleConnect = (device: DeviceCardInfo) => {
    if (device.trusted) {
      launchViewer(device, null);
    } else {
      setPairTarget(device);
    }
  };

  const handleQuickConnect = (rawAddr: string) => {
    const addr = rawAddr.includes(":") ? rawAddr : `${rawAddr}:45880`;
    const isLoopback = addr.startsWith("127.0.0.1") || addr.startsWith("localhost");
    setPairTarget({
      id: `quick-${addr}`,
      device_id: "直连设备",
      fingerprint: "",
      name: addr,
      os: "unknown",
      addr,
      port: Number(addr.split(":")[1]) || 45880,
      mac_addr: null,
      online: true,
      trusted: false,
      is_loopback: isLoopback,
    });
  };

  const isLight = prefs.theme === "light";

  const navItems: { key: TabKey; label: string; icon: typeof Monitor }[] = [
    { key: "devices", label: "我的设备", icon: Monitor },
    { key: "files", label: "文件快传", icon: FolderUp },
    { key: "terminal", label: "远程终端", icon: Terminal },
    { key: "host", label: "本机被控", icon: Server },
    { key: "settings", label: "偏好设置", icon: Settings },
  ];

  return (
    <div
      className={`flex h-screen w-screen overflow-hidden transition-colors ${
        isLight ? "light bg-[#f3f6fb] text-slate-900" : "bg-[#0b0f17] text-slate-100"
      }`}
    >
      {/* Left Navigation Sidebar (UU远程 style) */}
      <aside
        className={`flex w-56 shrink-0 flex-col justify-between border-r p-4 ${
          isLight ? "border-slate-200 bg-white" : "border-slate-800/90 bg-[#0d1320]"
        }`}
      >
        <div>
          <div className="mb-7 flex items-center gap-2.5 px-2">
            <div className="flex h-9 w-9 items-center justify-center rounded-xl bg-gradient-to-br from-cyan-400 to-blue-600 shadow-lg shadow-blue-600/30">
              <Zap className="h-5 w-5 text-white" />
            </div>
            <div>
              <div className="text-base font-bold tracking-tight">NodeX</div>
              <div className="text-[10px] font-medium text-cyan-400">LAN ZERO-SERVER</div>
            </div>
          </div>

          <nav className="space-y-1">
            {navItems.map(({ key, label, icon: Icon }) => {
              const active = tab === key;
              return (
                <button
                  key={key}
                  onClick={() => setTab(key)}
                  className={`flex w-full items-center gap-2.5 rounded-xl px-3.5 py-2.5 text-xs font-medium transition cursor-pointer ${
                    active
                      ? isLight
                        ? "bg-blue-50 text-blue-600"
                        : "bg-gradient-to-r from-cyan-500/20 to-blue-600/15 text-cyan-300 ring-1 ring-cyan-500/25"
                      : isLight
                        ? "text-slate-600 hover:bg-slate-100"
                        : "text-slate-400 hover:bg-slate-800/60 hover:text-slate-200"
                  }`}
                >
                  <Icon className="h-4 w-4" />
                  {label}
                </button>
              );
            })}
          </nav>
        </div>

        {/* Local Host Status Pill */}
        <div
          className={`rounded-xl border p-3 text-[11px] ${
            isLight
              ? "border-slate-200 bg-slate-50 text-slate-600"
              : "border-slate-800 bg-slate-900/60 text-slate-400"
          }`}
        >
          <div className="flex items-center gap-1.5 font-medium">
            <span
              className={`h-2 w-2 rounded-full ${
                hostStatus?.running ? "bg-emerald-400" : "bg-amber-400"
              }`}
            />
            <span className={isLight ? "text-slate-800" : "text-slate-200"}>
              {hostStatus?.running ? "被控服务运行中" : "被控已暂停"}
            </span>
          </div>
          {hostStatus && (
            <p className="mt-1 font-mono text-[10.5px] opacity-80">
              {hostStatus.device_id} · :{hostStatus.port}
            </p>
          )}
        </div>
      </aside>

      {/* Main Content Area */}
      <main className="flex-1 overflow-y-auto p-7">
        {tab === "devices" && (
          <DeviceGrid
            devices={devices}
            onConnect={handleConnect}
            onQuickConnect={handleQuickConnect}
            onSendFile={(dev) => {
              setFileTargetId(dev.id);
              setTab("files");
            }}
            onOpenTerminal={(dev) => {
              setTermTargetId(dev.id);
              setTab("terminal");
            }}
            onWol={async (mac) => {
              try {
                await invoke("send_wol_packet", { macAddr: mac });
                showToast(`已发送 WOL 唤醒魔术包 → ${mac}`);
              } catch (e) {
                showToast(`WOL 失败: ${String(e)}`);
              }
            }}
            isLight={isLight}
          />
        )}

        {tab === "files" && (
          <FileTransferPanel
            devices={devices}
            initialTargetId={fileTargetId}
            localPairingCode={hostStatus?.pairing_code || ""}
            progress={fileProgress}
            isLight={isLight}
            onSend={async ({ addr, expectedFingerprint, pairingSecret, authKind, filePath }) => {
              try {
                const ack = await invoke<{ ok: boolean; saved_path: string; error?: string }>(
                  "send_file_to_peer",
                  {
                    addr,
                    expectedFingerprint,
                    pairingSecret,
                    authKind,
                    filePath,
                  }
                );
                if (ack.ok) {
                  showToast("文件发送成功并通过 SHA-256 校验");
                  refreshAll();
                } else {
                  showToast(`发送失败: ${ack.error || "未知错误"}`);
                }
              } catch (e) {
                showToast(`发送失败: ${String(e)}`);
              }
            }}
          />
        )}

        {tab === "terminal" && (
          <TerminalPanel
            devices={devices}
            initialTargetId={termTargetId}
            localPairingCode={hostStatus?.pairing_code || ""}
            isLight={isLight}
          />
        )}

        {tab === "host" && hostStatus && (
          <HostPanel
            status={hostStatus}
            isLight={isLight}
            onToggleHost={async (enabled) => {
              const next = await invoke<HostStatusSnapshot>("toggle_host", { enabled });
              setHostStatus(next);
            }}
            onRotateCode={async () => {
              await invoke<string>("rotate_pairing_code");
              refreshAll();
              showToast("已刷新 6 位动态配对码");
            }}
            onSetSource={async (source) => {
              const next = await invoke<HostStatusSnapshot>("set_capture_source", { source });
              setHostStatus(next);
              showToast(source === "virtual" ? "已切换至虚拟回环测试画布" : "已切换至真实屏幕采集");
            }}
            onSetPassword={async (password) => {
              const next = await invoke<HostStatusSnapshot>("set_unattended_password", { password });
              setHostStatus(next);
              showToast(password ? "已更新无人值守密码" : "已清除无人值守密码");
            }}
            onSetLoopbackInput={async (enabled) => {
              const next = await invoke<HostStatusSnapshot>("set_loopback_input", { enabled });
              setHostStatus(next);
            }}
            onRevokePeer={async (fingerprint) => {
              const next = await invoke<HostStatusSnapshot>("revoke_trusted_peer", { fingerprint });
              setHostStatus(next);
              refreshAll();
              showToast("已撤销该设备信任");
            }}
            onOpenPermission={async (kind) => {
              try {
                await invoke("open_macos_permission", { kind });
              } catch (e) {
                showToast(String(e));
              }
            }}
          />
        )}

        {tab === "settings" && <SettingsPanel prefs={prefs} onChange={setPrefs} />}
      </main>

      <PairModal
        target={pairTarget}
        localPairingCode={hostStatus?.pairing_code}
        onClose={() => setPairTarget(null)}
        onConfirm={(secret, authKind) => {
          const target = pairTarget;
          setPairTarget(null);
          if (target) {
            launchViewer(target, secret, authKind);
          }
        }}
      />

      {toast && (
        <div className="fixed bottom-5 right-5 z-50 rounded-xl border border-cyan-500/30 bg-[#111827]/95 px-4 py-2.5 text-xs text-slate-100 shadow-2xl backdrop-blur-md">
          {toast}
        </div>
      )}
    </div>
  );
}
