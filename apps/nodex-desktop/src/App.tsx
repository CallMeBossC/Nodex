import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Download, Monitor, Server, Settings, ShieldAlert, X, Zap } from "lucide-react";
import { DeviceGrid } from "./components/DeviceGrid";
import { HostPanel } from "./components/HostPanel";
import { PairModal } from "./components/PairModal";
import { SettingsPanel } from "./components/SettingsPanel";
import { UnlockPasswordModal } from "./components/UnlockPasswordModal";
import type {
  DeviceCardInfo,
  HostStatusSnapshot,
  UpdateCheckResult,
  UpdateProgressEvent,
  UpdaterSettings,
  ViewerPreferences,
} from "./types";

type TabKey = "remote" | "host" | "settings";

const DEFAULT_PREFS: ViewerPreferences = {
  codec: "h264",
  fps: 60,
  bitrateKbps: 16_000,
  chroma444: false,
  theme: "light",
};

function loadPrefs(): ViewerPreferences {
  try {
    const raw = localStorage.getItem("nodex_prefs_v2");
    if (!raw) return DEFAULT_PREFS;
    const parsed = JSON.parse(raw) as Partial<ViewerPreferences>;
    return {
      codec: parsed.codec === "hevc" ? "hevc" : "h264",
      fps: parsed.fps === 30 || parsed.fps === 120 ? parsed.fps : 60,
      bitrateKbps: typeof parsed.bitrateKbps === "number" ? parsed.bitrateKbps : 16_000,
      chroma444: Boolean(parsed.chroma444),
      theme: parsed.theme === "dark" ? "dark" : "light",
    };
  } catch {
    return DEFAULT_PREFS;
  }
}

export default function App() {
  const [tab, setTab] = useState<TabKey>("remote");
  const [hostStatus, setHostStatus] = useState<HostStatusSnapshot | null>(null);
  const [devices, setDevices] = useState<DeviceCardInfo[]>([]);
  const [pairTarget, setPairTarget] = useState<DeviceCardInfo | null>(null);
  const [unlockTarget, setUnlockTarget] = useState<DeviceCardInfo | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const [prefs, setPrefs] = useState<ViewerPreferences>(loadPrefs);
  const [updaterSettings, setUpdaterSettings] = useState<UpdaterSettings | null>(null);
  const [updateCheck, setUpdateCheck] = useState<UpdateCheckResult | null>(null);
  const [updateChecking, setUpdateChecking] = useState(false);
  const [updateError, setUpdateError] = useState<string | null>(null);
  const [updateProgress, setUpdateProgress] = useState<UpdateProgressEvent | null>(null);
  const [updateBannerDismissed, setUpdateBannerDismissed] = useState(false);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    setTimeout(() => setToast(null), 3000);
  }, []);

  const updatePrefs = useCallback((next: ViewerPreferences) => {
    setPrefs(next);
    try {
      localStorage.setItem("nodex_prefs_v2", JSON.stringify(next));
    } catch {
      // ignore storage errors
    }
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
    return () => clearInterval(timer);
  }, [refreshAll]);

  const handleCheckUpdate = useCallback(
    async (silent = false) => {
      if (!silent) {
        setUpdateChecking(true);
        setUpdateError(null);
      }
      try {
        const res = await invoke<UpdateCheckResult>("check_for_update");
        setUpdateCheck(res);
        setUpdateError(null);
        if (res.has_update) {
          setUpdateBannerDismissed(false);
          if (!silent) {
            showToast(`发现新版本 v${res.latest_version}`);
          }
        } else if (!silent) {
          showToast(`当前已是最新版本 (v${res.current_version})`);
        }
      } catch (e) {
        if (!silent) {
          setUpdateError(String(e));
        }
      } finally {
        if (!silent) {
          setUpdateChecking(false);
        }
      }
    },
    [showToast]
  );

  const handleDownloadAndInstall = useCallback(async () => {
    if (!updateCheck?.asset_name) {
      showToast("当前平台没有可用的安装包资源");
      return;
    }
    setUpdateError(null);
    try {
      await invoke<string>("download_and_install_update", {
        req: {
          asset_name: updateCheck.asset_name,
          asset_download_url: updateCheck.asset_download_url,
          asset_size: updateCheck.asset_size,
          asset_digest: updateCheck.asset_digest,
        },
      });
    } catch (e) {
      const msg = String(e);
      setUpdateError(msg);
      showToast(`更新失败: ${msg}`);
    }
  }, [updateCheck, showToast]);

  useEffect(() => {
    invoke<UpdaterSettings>("get_updater_settings")
      .then(setUpdaterSettings)
      .catch(() => {});

    let unlisten: (() => void) | null = null;
    listen<UpdateProgressEvent>("update-progress", (ev) => {
      setUpdateProgress(ev.payload);
    })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});

    const autoCheckTimer = setTimeout(() => {
      handleCheckUpdate(true);
    }, 2500);

    return () => {
      clearTimeout(autoCheckTimer);
      if (unlisten) unlisten();
    };
  }, [handleCheckUpdate]);

  useEffect(() => {
    const html = document.documentElement;
    if (prefs.theme === "dark") {
      html.classList.remove("light");
      html.classList.add("dark");
    } else {
      html.classList.remove("dark");
      html.classList.add("light");
    }
  }, [prefs.theme]);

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
      showToast(`正在打开远程桌面 → ${device.name}`);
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
    const trimmed = rawAddr.trim();
    if (!trimmed) return;
    const addr = trimmed.includes(":") ? trimmed : `${trimmed}:45880`;
    const isLoopback = addr.startsWith("127.0.0.1") || addr.startsWith("localhost");
    const matched = devices.find((d) => d.addr === addr);
    if (matched) {
      handleConnect(matched);
      return;
    }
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
      has_unlock_password: false,
      is_loopback: isLoopback,
    });
  };

  const openPermission = async (kind: "screen" | "accessibility") => {
    try {
      await invoke("open_macos_permission", { kind });
      showToast(
        kind === "screen"
          ? "已申请录屏权限并打开设置。若更新重装后已勾选仍报错，请先点「-」移除再重新添加，并 ⌘Q 完全退出重启"
          : "已向系统申请辅助功能权限并打开设置，勾选 NodeX 后即可生效"
      );
    } catch (e) {
      showToast(String(e));
    }
  };

  const isLight = prefs.theme === "light";
  const loopbackDevice = devices.find((d) => d.is_loopback) || null;
  const needsMacPermissions =
    hostStatus?.permissions.platform === "macos" &&
    (!hostStatus.permissions.screen_recording || !hostStatus.permissions.accessibility);

  const navItems: { key: TabKey; label: string; icon: typeof Monitor }[] = [
    { key: "remote", label: "远程控制", icon: Monitor },
    { key: "host", label: "本机被控", icon: Server },
    { key: "settings", label: "设置", icon: Settings },
  ];

  return (
    <div
      className={`flex h-screen w-screen overflow-hidden transition-colors ${
        isLight ? "bg-[#F5F7FA] text-slate-900" : "bg-[#111622] text-slate-100"
      }`}
    >
      {/* Left Navigation Sidebar */}
      <aside
        className={`flex w-48 shrink-0 flex-col justify-between border-r p-4 ${
          isLight
            ? "border-slate-200/80 bg-white"
            : "border-slate-800 bg-[#161c2a]"
        }`}
      >
        <div>
          <div className="mb-7 flex items-center gap-2.5 px-1.5">
            <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-blue-600 shadow-sm shadow-blue-600/30">
              <Zap className="h-4.5 w-4.5 text-white" />
            </div>
            <div>
              <div
                className={`text-sm font-bold tracking-tight ${
                  isLight ? "text-slate-900" : "text-white"
                }`}
              >
                NodeX
              </div>
              <div
                className={`text-[10px] font-medium ${
                  isLight ? "text-slate-400" : "text-slate-500"
                }`}
              >
                局域网远控
              </div>
            </div>
          </div>

          <nav className="space-y-1">
            {navItems.map(({ key, label, icon: Icon }) => {
              const active = tab === key;
              const showDot = key === "settings" && Boolean(updateCheck?.has_update);
              return (
                <button
                  key={key}
                  onClick={() => setTab(key)}
                  className={`flex w-full items-center justify-between rounded-xl px-3 py-2.5 text-xs transition cursor-pointer ${
                    active
                      ? isLight
                        ? "bg-blue-50 text-blue-600 font-semibold"
                        : "bg-blue-500/15 text-blue-300 font-semibold"
                      : isLight
                        ? "text-slate-600 hover:bg-slate-100 font-medium"
                        : "text-slate-400 hover:bg-slate-800/70 hover:text-slate-200 font-medium"
                  }`}
                >
                  <span className="flex items-center gap-2.5">
                    <Icon className="h-4 w-4" />
                    {label}
                  </span>
                  {showDot && (
                    <span className="h-2 w-2 rounded-full bg-blue-500" title="有可用更新" />
                  )}
                </button>
              );
            })}
          </nav>
        </div>

        {/* Compact Local Host Status */}
        <div
          className={`rounded-xl border px-3 py-2.5 text-[11px] ${
            isLight
              ? "border-slate-200 bg-slate-50 text-slate-600"
              : "border-slate-800 bg-slate-900/60 text-slate-400"
          }`}
        >
          <div className="flex items-center gap-1.5 font-medium">
            <span
              className={`h-2 w-2 rounded-full ${
                hostStatus?.running ? "bg-emerald-500" : "bg-amber-500"
              }`}
            />
            <span className={isLight ? "text-slate-700" : "text-slate-200"}>
              {hostStatus?.running ? "可被控制" : "已暂停被控"}
            </span>
          </div>
          {hostStatus && (
            <p className="mt-1 font-mono text-[10.5px] opacity-75">
              :{hostStatus.port}
              {updaterSettings ? ` · v${updaterSettings.current_version}` : ""}
            </p>
          )}
        </div>
      </aside>

      {/* Main Content Area */}
      <main className="flex-1 overflow-y-auto px-7 py-6">
        <div className="mx-auto max-w-4xl space-y-5">
          {updateCheck?.has_update && !updateBannerDismissed && (
            <div
              className={`flex flex-wrap items-center justify-between gap-3 rounded-2xl border px-4 py-3 text-xs ${
                isLight
                  ? "border-blue-200 bg-blue-50 text-blue-900"
                  : "border-blue-500/30 bg-blue-500/10 text-blue-200"
              }`}
            >
              <div className="flex items-center gap-2">
                <Download className="h-4 w-4 shrink-0 text-blue-600" />
                <span>
                  发现新版本 <span className="font-mono font-semibold">v{updateCheck.latest_version}</span>
                  （当前 v{updateCheck.current_version}）
                </span>
              </div>
              <div className="flex items-center gap-2">
                {updateCheck.asset_name && (
                  <button
                    onClick={handleDownloadAndInstall}
                    disabled={
                      updateProgress?.stage === "downloading" ||
                      updateProgress?.stage === "verifying" ||
                      updateProgress?.stage === "installing"
                    }
                    className="rounded-lg bg-blue-600 px-3 py-1 text-[11px] font-medium text-white hover:bg-blue-700 disabled:opacity-60 transition cursor-pointer"
                  >
                    立即更新
                  </button>
                )}
                <button
                  onClick={() => setTab("settings")}
                  className={`rounded-lg border px-2.5 py-1 text-[11px] font-medium transition cursor-pointer ${
                    isLight
                      ? "border-blue-200 bg-white text-blue-700 hover:bg-blue-100"
                      : "border-blue-400/40 bg-transparent text-blue-200 hover:bg-blue-500/20"
                  }`}
                >
                  查看详情
                </button>
                <button
                  onClick={() => setUpdateBannerDismissed(true)}
                  className="rounded-lg p-1 text-blue-500 hover:bg-blue-100/70 transition cursor-pointer"
                  title="暂不提醒"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
            </div>
          )}

          {needsMacPermissions && hostStatus && (
            <div
              className={`flex flex-wrap items-center justify-between gap-3 rounded-2xl border px-4 py-3 text-xs ${
                isLight
                  ? "border-amber-200 bg-amber-50 text-amber-900"
                  : "border-amber-500/30 bg-amber-500/10 text-amber-200"
              }`}
            >
              <div className="flex items-center gap-2">
                <ShieldAlert className="h-4 w-4 shrink-0 text-amber-500" />
                <span>
                  本机作为被控端需授权系统权限，否则远端将黑屏或无法操作键鼠。
                </span>
              </div>
              <div className="flex items-center gap-2">
                {!hostStatus.permissions.screen_recording && (
                  <button
                    onClick={() => openPermission("screen")}
                    className="rounded-lg bg-amber-500 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-amber-600 transition cursor-pointer"
                  >
                    开启屏幕录制
                  </button>
                )}
                {!hostStatus.permissions.accessibility && (
                  <button
                    onClick={() => openPermission("accessibility")}
                    className={`rounded-lg border px-2.5 py-1 text-[11px] font-medium transition cursor-pointer ${
                      isLight
                        ? "border-amber-300 bg-white text-amber-800 hover:bg-amber-100"
                        : "border-amber-400/40 bg-transparent text-amber-200 hover:bg-amber-500/20"
                    }`}
                  >
                    开启辅助功能
                  </button>
                )}
              </div>
            </div>
          )}

          {tab === "remote" && (
            <DeviceGrid
              devices={devices}
              hostStatus={hostStatus}
              onConnect={handleConnect}
              onConfigureUnlock={setUnlockTarget}
              onQuickConnect={handleQuickConnect}
              onWol={async (mac) => {
                try {
                  await invoke("send_wol_packet", { macAddr: mac });
                  showToast(`已发送唤醒魔术包 → ${mac}`);
                } catch (e) {
                  showToast(`唤醒失败: ${String(e)}`);
                }
              }}
              onCopy={(label, value) => {
                navigator.clipboard.writeText(value);
                showToast(`已复制${label}`);
              }}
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
              onSetPassword={async (password) => {
                const next = await invoke<HostStatusSnapshot>("set_unattended_password", { password });
                setHostStatus(next);
                showToast(password ? "已保存无人值守密码" : "已清除无人值守密码");
              }}
              onToggleVirtualDisplay={async (enabled) => {
                try {
                  const next = await invoke<HostStatusSnapshot>("set_virtual_display", { enabled });
                  setHostStatus(next);
                  showToast(enabled ? "已启用虚拟显示器 (1920×1080)" : "已关闭虚拟显示器");
                } catch (e) {
                  showToast(`虚拟显示器操作失败: ${String(e)}`);
                }
              }}
              onRevokePeer={async (fingerprint) => {
                const next = await invoke<HostStatusSnapshot>("revoke_trusted_peer", { fingerprint });
                setHostStatus(next);
                refreshAll();
                showToast("已撤销该设备信任");
              }}
              onOpenPermission={openPermission}
              onCopy={(label, value) => {
                navigator.clipboard.writeText(value);
                showToast(`已复制${label}`);
              }}
            />
          )}

          {tab === "settings" && (
            <SettingsPanel
              prefs={prefs}
              hostStatus={hostStatus}
              onChange={updatePrefs}
              onSetSource={async (source) => {
                try {
                  const next = await invoke<HostStatusSnapshot>("set_capture_source", { source });
                  setHostStatus(next);
                  showToast(source === "virtual" ? "已切换为虚拟测试画布" : "已切换为真实屏幕采集");
                } catch (e) {
                  showToast(`切换失败: ${String(e)}`);
                }
              }}
              onSetLoopbackInput={async (enabled) => {
                const next = await invoke<HostStatusSnapshot>("set_loopback_input", { enabled });
                setHostStatus(next);
              }}
              onConnectLoopback={
                loopbackDevice ? () => handleConnect(loopbackDevice) : undefined
              }
              updaterSettings={updaterSettings}
              updateCheck={updateCheck}
              updateChecking={updateChecking}
              updateError={updateError}
              updateProgress={updateProgress}
              onCheckUpdate={() => handleCheckUpdate(false)}
              onDownloadAndInstall={handleDownloadAndInstall}
              onOpenReleaseUrl={async (url) => {
                try {
                  await invoke("open_release_url", { url });
                } catch (e) {
                  showToast(String(e));
                }
              }}
            />
          )}
        </div>
      </main>

      <PairModal
        target={pairTarget}
        localPairingCode={hostStatus?.pairing_code}
        isLight={isLight}
        onClose={() => setPairTarget(null)}
        onConfirm={(secret, authKind) => {
          const target = pairTarget;
          setPairTarget(null);
          if (target) {
            launchViewer(target, secret, authKind);
          }
        }}
      />

      <UnlockPasswordModal
        target={unlockTarget}
        isLight={isLight}
        onClose={() => setUnlockTarget(null)}
        onSave={async (fingerprint, password) => {
          try {
            const saved = await invoke<boolean>("set_peer_unlock_password", {
              fingerprint,
              password,
            });
            setUnlockTarget(null);
            await refreshAll();
            showToast(saved ? "已加密保存自动开锁密码" : "已清除开锁密码");
          } catch (e) {
            showToast(`保存失败: ${String(e)}`);
          }
        }}
      />

      {toast && (
        <div
          className={`fixed bottom-5 right-5 z-50 rounded-xl border px-4 py-2.5 text-xs font-medium shadow-lg ${
            isLight
              ? "border-slate-200 bg-white text-slate-800"
              : "border-slate-700 bg-slate-800 text-slate-100"
          }`}
        >
          {toast}
        </div>
      )}
    </div>
  );
}
