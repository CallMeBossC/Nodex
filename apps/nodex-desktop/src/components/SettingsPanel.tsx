import { Moon, Sun } from "lucide-react";
import type { ViewerPreferences } from "../types";

interface SettingsPanelProps {
  prefs: ViewerPreferences;
  onChange: (next: ViewerPreferences) => void;
}

export function SettingsPanel({ prefs, onChange }: SettingsPanelProps) {
  const isLight = prefs.theme === "light";
  const card = isLight ? "bg-white border-slate-200 shadow-sm" : "bg-[#121926]/90 border-slate-800";
  const textMain = isLight ? "text-slate-900" : "text-slate-100";
  const textSub = isLight ? "text-slate-500" : "text-slate-400";

  return (
    <div className="space-y-5">
      <div>
        <h1 className={`text-xl font-bold tracking-tight ${textMain}`}>偏好设置</h1>
        <p className={`mt-1 text-xs ${textSub}`}>
          配置默认远控画质、硬件编码器与界面外观（远控会话中也可实时热切换）
        </p>
      </div>

      <div className={`rounded-2xl border p-6 space-y-5 ${card}`}>
        <div>
          <p className={`text-xs font-medium mb-2 ${textMain}`}>默认视频编码</p>
          <div className="flex gap-2.5">
            {(["hevc", "h264"] as const).map((codec) => (
              <button
                key={codec}
                onClick={() => onChange({ ...prefs, codec })}
                className={`rounded-xl border px-4 py-2 text-xs font-medium transition cursor-pointer ${
                  prefs.codec === codec
                    ? "border-cyan-500 bg-cyan-500/15 text-cyan-300"
                    : "border-slate-700 bg-slate-800/40 text-slate-400 hover:text-white"
                }`}
              >
                {codec === "hevc" ? "HEVC (推荐 · 更清晰低码率)" : "H.264 (极致兼容性)"}
              </button>
            ))}
          </div>
        </div>

        <div>
          <p className={`text-xs font-medium mb-2 ${textMain}`}>默认帧率上限</p>
          <div className="flex gap-2.5">
            {([30, 60, 120] as const).map((fps) => (
              <button
                key={fps}
                onClick={() => onChange({ ...prefs, fps })}
                className={`rounded-xl border px-4 py-2 text-xs font-medium transition cursor-pointer ${
                  prefs.fps === fps
                    ? "border-cyan-500 bg-cyan-500/15 text-cyan-300"
                    : "border-slate-700 bg-slate-800/40 text-slate-400 hover:text-white"
                }`}
              >
                {fps} FPS
              </button>
            ))}
          </div>
        </div>

        <div>
          <p className={`text-xs font-medium mb-2 ${textMain}`}>默认码率预设</p>
          <div className="flex gap-2.5">
            {[
              { label: "原画 40 Mbps", value: 40_000 },
              { label: "超清 20 Mbps", value: 20_000 },
              { label: "流畅 8 Mbps", value: 8_000 },
            ].map((p) => (
              <button
                key={p.value}
                onClick={() => onChange({ ...prefs, bitrateKbps: p.value })}
                className={`rounded-xl border px-4 py-2 text-xs font-medium transition cursor-pointer ${
                  prefs.bitrateKbps === p.value
                    ? "border-cyan-500 bg-cyan-500/15 text-cyan-300"
                    : "border-slate-700 bg-slate-800/40 text-slate-400 hover:text-white"
                }`}
              >
                {p.label}
              </button>
            ))}
          </div>
        </div>

        <label className={`flex items-center justify-between text-xs cursor-pointer ${textMain}`}>
          <span>默认开启 4:4:4 真彩模式（文字与代码边缘更锐利）</span>
          <input
            type="checkbox"
            checked={prefs.chroma444}
            onChange={(e) => onChange({ ...prefs, chroma444: e.target.checked })}
            className="h-4 w-4 accent-cyan-500"
          />
        </label>

        <div className="flex items-center justify-between pt-2 border-t border-slate-700/40">
          <span className={`text-xs font-medium ${textMain}`}>界面主题</span>
          <button
            onClick={() => onChange({ ...prefs, theme: isLight ? "dark" : "light" })}
            className="inline-flex items-center gap-1.5 rounded-xl bg-slate-800 px-3.5 py-2 text-xs font-medium text-slate-100 hover:bg-slate-700 cursor-pointer"
          >
            {isLight ? <Moon className="h-3.5 w-3.5" /> : <Sun className="h-3.5 w-3.5" />}
            {isLight ? "切换深色" : "切换浅色"}
          </button>
        </div>
      </div>
    </div>
  );
}
