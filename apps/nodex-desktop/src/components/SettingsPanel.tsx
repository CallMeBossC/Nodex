import { useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  Download,
  ExternalLink,
  Moon,
  RefreshCw,
  Sun,
} from "lucide-react";
import type {
  HostStatusSnapshot,
  UpdateCheckResult,
  UpdateProgressEvent,
  UpdaterSettings,
  ViewerPreferences,
} from "../types";

interface SettingsPanelProps {
  prefs: ViewerPreferences;
  hostStatus: HostStatusSnapshot | null;
  onChange: (next: ViewerPreferences) => void;
  onSetSource: (source: "virtual" | "screen") => void;
  onSetLoopbackInput: (enabled: boolean) => void;
  onConnectLoopback?: () => void;
  updaterSettings: UpdaterSettings | null;
  updateCheck: UpdateCheckResult | null;
  updateChecking: boolean;
  updateError: string | null;
  updateProgress: UpdateProgressEvent | null;
  onCheckUpdate: () => void;
  onDownloadAndInstall: () => void;
  onSaveUpdaterToken: (token: string | null) => void;
  onOpenReleaseUrl: (url: string) => void;
}

const QUALITY_PRESETS: {
  id: string;
  title: string;
  subtitle: string;
  bitrateKbps: number;
  fps: 30 | 60;
}[] = [
  {
    id: "smooth",
    title: "流畅",
    subtitle: "8 Mbps · 30 FPS",
    bitrateKbps: 8_000,
    fps: 30,
  },
  {
    id: "hd",
    title: "高清（推荐）",
    subtitle: "16 Mbps · 60 FPS",
    bitrateKbps: 16_000,
    fps: 60,
  },
  {
    id: "ultra",
    title: "原画",
    subtitle: "32 Mbps · 60 FPS",
    bitrateKbps: 32_000,
    fps: 60,
  },
];

export function SettingsPanel({
  prefs,
  hostStatus,
  onChange,
  onSetSource,
  onSetLoopbackInput,
  onConnectLoopback,
  updaterSettings,
  updateCheck,
  updateChecking,
  updateError,
  updateProgress,
  onCheckUpdate,
  onDownloadAndInstall,
  onSaveUpdaterToken,
  onOpenReleaseUrl,
}: SettingsPanelProps) {
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [tokenInput, setTokenInput] = useState("");
  const isUpdating =
    updateProgress?.stage === "downloading" ||
    updateProgress?.stage === "verifying" ||
    updateProgress?.stage === "installing";
  const formatMb = (bytes: number) => `${(bytes / (1024 * 1024)).toFixed(1)} MB`;

  const isLight = prefs.theme === "light";
  const card = isLight
    ? "bg-white border-slate-200 shadow-xs"
    : "bg-[#1a2234] border-slate-800";
  const textMain = isLight ? "text-slate-900" : "text-slate-100";
  const textSub = isLight ? "text-slate-500" : "text-slate-400";

  const activePill = isLight
    ? "border-blue-500 bg-blue-50 text-blue-700"
    : "border-blue-500 bg-blue-500/15 text-blue-300";
  const idlePill = isLight
    ? "border-slate-200 bg-slate-50 text-slate-600 hover:border-slate-300 hover:bg-slate-100"
    : "border-slate-700 bg-slate-900/50 text-slate-400 hover:text-slate-200";

  return (
    <div className="space-y-5">
      <div>
        <h1 className={`text-lg font-bold tracking-tight ${textMain}`}>设置</h1>
        <p className={`mt-0.5 text-xs ${textSub}`}>
          调整默认画面预设与界面外观
        </p>
      </div>

      {/* Quality & Appearance Card */}
      <div className={`rounded-2xl border p-6 space-y-6 ${card}`}>
        <div>
          <p className={`text-xs font-semibold mb-2.5 ${textMain}`}>画面预设</p>
          <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-3">
            {QUALITY_PRESETS.map((preset) => {
              const active =
                prefs.bitrateKbps === preset.bitrateKbps && prefs.fps === preset.fps;
              return (
                <button
                  key={preset.id}
                  onClick={() =>
                    onChange({
                      ...prefs,
                      bitrateKbps: preset.bitrateKbps,
                      fps: preset.fps,
                    })
                  }
                  className={`rounded-xl border px-4 py-3 text-left transition cursor-pointer ${
                    active ? activePill : idlePill
                  }`}
                >
                  <div className="text-xs font-semibold">{preset.title}</div>
                  <div className="mt-0.5 text-[11px] opacity-80">{preset.subtitle}</div>
                </button>
              );
            })}
          </div>
        </div>

        <div
          className={`flex items-center justify-between border-t pt-5 ${
            isLight ? "border-slate-100" : "border-slate-800"
          }`}
        >
          <div>
            <p className={`text-xs font-semibold ${textMain}`}>外观主题</p>
            <p className={`mt-0.5 text-[11.5px] ${textSub}`}>默认使用清爽浅色界面</p>
          </div>
          <div
            className={`inline-flex rounded-xl border p-1 ${
              isLight
                ? "border-slate-200 bg-slate-100"
                : "border-slate-700 bg-slate-900"
            }`}
          >
            <button
              onClick={() => onChange({ ...prefs, theme: "light" })}
              className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition cursor-pointer ${
                isLight
                  ? "bg-white text-slate-900 shadow-xs"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              <Sun className="h-3.5 w-3.5" />
              浅色
            </button>
            <button
              onClick={() => onChange({ ...prefs, theme: "dark" })}
              className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition cursor-pointer ${
                !isLight
                  ? "bg-slate-700 text-white shadow-xs"
                  : "text-slate-500 hover:text-slate-800"
              }`}
            >
              <Moon className="h-3.5 w-3.5" />
              深色
            </button>
          </div>
        </div>
      </div>

      {/* GitHub Releases Updater Card */}
      <div className={`rounded-2xl border p-6 space-y-4 ${card}`}>
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <div className="flex items-center gap-2">
              <p className={`text-xs font-semibold ${textMain}`}>软件更新</p>
              {updaterSettings && (
                <span
                  className={`rounded-full px-2 py-0.5 font-mono text-[10.5px] font-medium ${
                    isLight
                      ? "bg-slate-100 text-slate-600"
                      : "bg-slate-800 text-slate-300"
                  }`}
                >
                  v{updaterSettings.current_version}
                </span>
              )}
              {updateCheck?.has_update && (
                <span className="rounded-full bg-blue-600 px-2 py-0.5 text-[10.5px] font-medium text-white">
                  发现 v{updateCheck.latest_version}
                </span>
              )}
            </div>
            <p className={`mt-1 text-[11.5px] ${textSub}`}>
              来源：GitHub Releases（{updaterSettings?.repo || "CallMeBossC/Nodex"}）
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <button
              onClick={onCheckUpdate}
              disabled={updateChecking || isUpdating}
              className={`inline-flex items-center gap-1.5 rounded-xl border px-3.5 py-2 text-xs font-medium transition cursor-pointer disabled:opacity-60 ${
                isLight
                  ? "border-slate-300 bg-white text-slate-700 hover:bg-slate-50"
                  : "border-slate-700 bg-slate-800 text-slate-200 hover:bg-slate-700"
              }`}
            >
              <RefreshCw
                className={`h-3.5 w-3.5 ${updateChecking ? "animate-spin" : ""}`}
              />
              {updateChecking ? "检查中…" : "检查更新"}
            </button>
            {updateCheck?.asset_name && (
              <button
                onClick={onDownloadAndInstall}
                disabled={isUpdating}
                className={`inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-semibold transition cursor-pointer disabled:opacity-60 ${
                  updateCheck.has_update
                    ? "bg-blue-600 text-white hover:bg-blue-700"
                    : isLight
                      ? "border border-slate-300 bg-white text-slate-700 hover:bg-slate-50"
                      : "border border-slate-700 bg-slate-800 text-slate-200 hover:bg-slate-700"
                }`}
              >
                <Download className="h-3.5 w-3.5" />
                {updateCheck.has_update ? "一键下载并更新" : "重新下载安装包"}
              </button>
            )}
            {updateCheck?.release_url && (
              <button
                onClick={() => onOpenReleaseUrl(updateCheck.release_url)}
                className={`inline-flex items-center gap-1 rounded-xl border px-3 py-2 text-xs font-medium transition cursor-pointer ${
                  isLight
                    ? "border-slate-200 bg-slate-50 text-slate-600 hover:bg-slate-100"
                    : "border-slate-700 bg-slate-900/50 text-slate-300 hover:bg-slate-800"
                }`}
              >
                <ExternalLink className="h-3.5 w-3.5" />
                Release
              </button>
            )}
          </div>
        </div>

        {updateCheck && !updateError && (
          <div
            className={`rounded-xl border px-4 py-3 text-xs space-y-1.5 ${
              updateCheck.has_update
                ? isLight
                  ? "border-blue-200 bg-blue-50/70 text-blue-900"
                  : "border-blue-500/30 bg-blue-500/10 text-blue-100"
                : isLight
                  ? "border-slate-200 bg-slate-50/70 text-slate-700"
                  : "border-slate-800 bg-slate-900/50 text-slate-300"
            }`}
          >
            <div className="flex flex-wrap items-center justify-between gap-2 font-medium">
              <span>
                {updateCheck.has_update
                  ? `最新可用版本：v${updateCheck.latest_version}`
                  : `已是最新版本（v${updateCheck.latest_version}）`}
              </span>
              {updateCheck.asset_name && updateCheck.asset_size ? (
                <span className="font-mono text-[11px] opacity-80">
                  {updateCheck.asset_name} · {formatMb(updateCheck.asset_size)}
                </span>
              ) : null}
            </div>
            {updateCheck.release_notes && (
              <pre
                className={`max-h-36 overflow-y-auto whitespace-pre-wrap font-sans text-[11.5px] leading-relaxed ${textSub}`}
              >
                {updateCheck.release_notes}
              </pre>
            )}
          </div>
        )}

        {updateError && (
          <div
            className={`rounded-xl border px-4 py-2.5 text-xs ${
              isLight
                ? "border-rose-200 bg-rose-50 text-rose-700"
                : "border-rose-500/30 bg-rose-500/10 text-rose-300"
            }`}
          >
            {updateError}
          </div>
        )}

        {updateProgress && (
          <div className="space-y-1.5">
            <div className="flex items-center justify-between text-[11.5px]">
              <span className={textMain}>{updateProgress.message}</span>
              <span className={`font-mono ${textSub}`}>
                {updateProgress.stage === "downloading" && updateProgress.total_bytes > 0
                  ? `${formatMb(updateProgress.downloaded_bytes)} / ${formatMb(updateProgress.total_bytes)} (${updateProgress.percent.toFixed(0)}%)`
                  : `${updateProgress.percent.toFixed(0)}%`}
              </span>
            </div>
            <div
              className={`h-2 w-full overflow-hidden rounded-full ${
                isLight ? "bg-slate-200" : "bg-slate-800"
              }`}
            >
              <div
                className={`h-full rounded-full transition-all ${
                  updateProgress.stage === "error" ? "bg-rose-500" : "bg-blue-600"
                }`}
                style={{ width: `${Math.max(2, Math.min(100, updateProgress.percent))}%` }}
              />
            </div>
          </div>
        )}

        <div className={`border-t pt-4 ${isLight ? "border-slate-100" : "border-slate-800"}`}>
          <div className="flex items-center justify-between gap-2">
            <p className={`text-xs font-medium ${textMain}`}>
              私有仓库访问 Token（可选）
            </p>
            {updaterSettings?.has_token && (
              <span
                className={`rounded-full px-2 py-0.5 text-[10.5px] font-medium ${
                  isLight
                    ? "bg-emerald-50 text-emerald-700"
                    : "bg-emerald-500/15 text-emerald-300"
                }`}
              >
                已配置
              </span>
            )}
          </div>
          <p className={`mt-0.5 text-[11px] leading-relaxed ${textSub}`}>
            公开仓库无需填写；私有仓库请填写只读 GitHub Token（repo 或 Contents: Read），仅保存在本机。
          </p>
          <div className="mt-2.5 flex gap-2">
            <input
              type="password"
              value={tokenInput}
              onChange={(e) => setTokenInput(e.target.value)}
              placeholder={
                updaterSettings?.has_token
                  ? "已配置（输入新 Token 替换，留空保存可清除）"
                  : "ghp_... / github_pat_..."
              }
              className={`flex-1 rounded-xl border px-3.5 py-2 font-mono text-xs outline-none transition ${
                isLight
                  ? "border-slate-300 bg-slate-50/70 text-slate-900 focus:border-blue-500 focus:bg-white"
                  : "border-slate-700 bg-slate-900 text-slate-100 focus:border-blue-400"
              }`}
            />
            <button
              onClick={() => {
                onSaveUpdaterToken(tokenInput.trim() || null);
                setTokenInput("");
              }}
              className="rounded-xl bg-blue-600 px-4 py-2 text-xs font-semibold text-white hover:bg-blue-700 transition cursor-pointer"
            >
              保存
            </button>
          </div>
        </div>
      </div>

      {/* Collapsible Advanced & Debug Card */}
      <div className={`rounded-2xl border overflow-hidden ${card}`}>
        <button
          type="button"
          onClick={() => setAdvancedOpen((v) => !v)}
          className={`flex w-full items-center justify-between px-6 py-4 text-left text-xs font-semibold transition cursor-pointer ${textMain} ${
            isLight ? "hover:bg-slate-50" : "hover:bg-slate-800/40"
          }`}
        >
          <span>高级与调试</span>
          {advancedOpen ? (
            <ChevronDown className="h-4 w-4 text-slate-400" />
          ) : (
            <ChevronRight className="h-4 w-4 text-slate-400" />
          )}
        </button>

        {advancedOpen && (
          <div
            className={`space-y-5 border-t px-6 py-5 ${
              isLight ? "border-slate-100" : "border-slate-800"
            }`}
          >
            <div>
              <p className={`text-xs font-semibold mb-2 ${textMain}`}>默认视频编码器</p>
              <div className="flex flex-wrap gap-2.5">
                <button
                  onClick={() => onChange({ ...prefs, codec: "h264" })}
                  className={`rounded-xl border px-3.5 py-2 text-xs font-medium transition cursor-pointer ${
                    prefs.codec === "h264" ? activePill : idlePill
                  }`}
                >
                  H.264（跨平台推荐）
                </button>
                <button
                  onClick={() => onChange({ ...prefs, codec: "hevc" })}
                  className={`rounded-xl border px-3.5 py-2 text-xs font-medium transition cursor-pointer ${
                    prefs.codec === "hevc" ? activePill : idlePill
                  }`}
                >
                  HEVC（仅 Mac 互连）
                </button>
              </div>
            </div>

            <label
              className={`flex items-center justify-between text-xs cursor-pointer ${textMain}`}
            >
              <span>4:4:4 真彩模式（文字边缘更锐利）</span>
              <input
                type="checkbox"
                checked={prefs.chroma444}
                onChange={(e) => onChange({ ...prefs, chroma444: e.target.checked })}
                className="h-4 w-4 accent-blue-600"
              />
            </label>

            {hostStatus && (
              <div
                className={`space-y-3 border-t pt-4 ${
                  isLight ? "border-slate-100" : "border-slate-800"
                }`}
              >
                <p className={`text-xs font-semibold ${textMain}`}>本机采集源</p>
                <div className="flex flex-wrap gap-2.5">
                  <button
                    onClick={() => onSetSource("screen")}
                    className={`rounded-xl border px-3.5 py-2 text-xs font-medium transition cursor-pointer ${
                      hostStatus.capture_source === "real_screen" ? activePill : idlePill
                    }`}
                  >
                    真实屏幕采集
                  </button>
                  <button
                    onClick={() => onSetSource("virtual")}
                    className={`rounded-xl border px-3.5 py-2 text-xs font-medium transition cursor-pointer ${
                      hostStatus.capture_source === "virtual_test_canvas" ? activePill : idlePill
                    }`}
                  >
                    虚拟测试画布
                  </button>
                </div>
                <label className={`flex items-center gap-2 text-xs cursor-pointer ${textSub}`}>
                  <input
                    type="checkbox"
                    checked={hostStatus.allow_loopback_input}
                    onChange={(e) => onSetLoopbackInput(e.target.checked)}
                    className="accent-blue-600"
                  />
                  允许本机回环向真实屏幕注入键鼠（默认关闭）
                </label>
                {onConnectLoopback && (
                  <button
                    onClick={onConnectLoopback}
                    className={`rounded-xl border px-4 py-2 text-xs font-medium transition cursor-pointer ${
                      isLight
                        ? "border-slate-300 bg-white text-slate-700 hover:bg-slate-50"
                        : "border-slate-700 bg-slate-800 text-slate-200 hover:bg-slate-700"
                    }`}
                  >
                    打开本机回环测试窗口
                  </button>
                )}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
