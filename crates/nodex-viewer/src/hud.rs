use egui::{Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, RichText, Stroke, Vec2};
use nodex_protocol::{StreamConfig, VideoCodec};

use crate::client::SessionTelemetry;

pub struct HudState {
    pub expanded: bool,
    pub collapsed_to_bar: bool,
    pub show_stats_overlay: bool,
    pub input_enabled: bool,
    pub swap_cmd_ctrl: bool,
    pub clipboard_sync: bool,
    pub lock_on_disconnect: bool,
    pub current_cfg: StreamConfig,
    pub is_loopback: bool,
}

impl HudState {
    pub fn new(initial_cfg: StreamConfig, is_loopback: bool) -> Self {
        Self {
            expanded: false,
            collapsed_to_bar: false,
            show_stats_overlay: true,
            // Always safe on virtual canvas; warn when real screen loopback
            input_enabled: true,
            swap_cmd_ctrl: false,
            clipboard_sync: true,
            lock_on_disconnect: false,
            current_cfg: initial_cfg,
            is_loopback,
        }
    }
}

pub enum HudAction {
    UpdateStream(StreamConfig),
    SelectDisplay(u32),
    RequestKeyFrame,
    LockRemoteScreen,
    SetClipboardSync(bool),
    Disconnect,
}

pub fn load_cjk_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let candidates = [
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/System/Library/Fonts/PingFang.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "C:\\Windows\\Fonts\\msyh.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("nodex_cjk".to_owned(), FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .push("nodex_cjk".to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push("nodex_cjk".to_owned());
            break;
        }
    }
    ctx.set_fonts(fonts);
}

/// Renders the UU远程-inspired top-center floating capsule toolbar, collapsible control panel,
/// and optional top-left geek telemetry box. Returns true if the HUD consumed/wants pointer events.
pub fn draw_hud(
    ctx: &egui::Context,
    hud: &mut HudState,
    tel: &SessionTelemetry,
    actions: &mut Vec<HudAction>,
) -> bool {
    let bg_glass = Color32::from_rgba_unmultiplied(15, 23, 38, 224);
    let border_subtle = Color32::from_rgba_unmultiplied(100, 116, 139, 90);
    let accent_cyan = Color32::from_rgb(6, 182, 212);
    let accent_blue = Color32::from_rgb(59, 130, 246);
    let emerald = Color32::from_rgb(16, 185, 129);
    let amber = Color32::from_rgb(245, 158, 11);
    let danger = Color32::from_rgb(239, 68, 68);

    // Waiting / Error centered card
    if !tel.connected {
        egui::Area::new(egui::Id::unique("nodex_connecting_card"))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(bg_glass)
                    .stroke(Stroke::new(1.0, border_subtle))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(egui::Margin::symmetric(28, 22))
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("NodeX 远控会话")
                                    .size(20.0)
                                    .strong()
                                    .color(accent_cyan),
                            );
                            ui.add_space(8.0);
                            let msg_color = if tel.error.is_some() {
                                danger
                            } else {
                                Color32::from_rgb(226, 232, 240)
                            };
                            ui.label(RichText::new(&tel.status_text).size(14.0).color(msg_color));
                            if tel.error.is_some() {
                                ui.add_space(12.0);
                                if ui.button("关闭窗口").clicked() {
                                    actions.push(HudAction::Disconnect);
                                }
                            }
                        });
                    });
            });
    }

    // Optional top-left real-time telemetry HUD
    if tel.connected && hud.show_stats_overlay {
        egui::Area::new(egui::Id::unique("nodex_stats_overlay"))
            .anchor(Align2::LEFT_TOP, Vec2::new(12.0, 12.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(11, 15, 23, 195))
                    .stroke(Stroke::new(1.0, border_subtle))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.style_mut().spacing.item_spacing = Vec2::new(6.0, 2.0);
                        ui.label(
                            RichText::new(format!(
                                "{}  {}×{}  {}",
                                tel.codec.label(),
                                tel.width,
                                tel.height,
                                if tel.capture_source == "virtual" {
                                    "虚拟画布"
                                } else {
                                    "真实屏幕"
                                }
                            ))
                            .size(11.5)
                            .strong()
                            .color(accent_cyan),
                        );
                        ui.label(
                            RichText::new(format!(
                                "RTT: {:.1} ms   FPS: {:.0}",
                                tel.rtt_ms, tel.rx_fps
                            ))
                            .size(11.0)
                            .color(emerald),
                        );
                        ui.label(
                            RichText::new(format!(
                                "编码: {:.2} ms   解码: {:.2} ms",
                                tel.host_encode_ms, tel.decode_ms
                            ))
                            .size(11.0)
                            .color(Color32::from_rgb(203, 213, 225)),
                        );
                        ui.label(
                            RichText::new(format!(
                                "码率: {:.2} Mbps   FEC恢复: {}   丢帧: {}",
                                tel.bitrate_mbps, tel.fec_recovered, tel.dropped_frames
                            ))
                            .size(11.0)
                            .color(Color32::from_rgb(148, 163, 184)),
                        );
                    });
            });
    }

    // Top-center floating capsule toolbar (UU远程 style)
    let mut hud_rect = egui::Rect::NOTHING;
    let resp = egui::Area::new(egui::Id::unique("nodex_top_capsule"))
        .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 10.0))
        .show(ctx, |ui| {
            if hud.collapsed_to_bar && !hud.expanded {
                if ui
                    .add(
                        egui::Button::new(RichText::new("  NodeX 控制栏 ▾  ").size(11.0).color(Color32::from_rgb(226, 232, 240)))
                            .fill(Color32::from_rgba_unmultiplied(15, 23, 38, 175))
                            .corner_radius(CornerRadius::same(10)),
                    )
                    .clicked()
                {
                    hud.collapsed_to_bar = false;
                }
                return;
            }

            egui::Frame::new()
                .fill(bg_glass)
                .stroke(Stroke::new(1.0, border_subtle))
                .corner_radius(CornerRadius::same(99))
                .inner_margin(egui::Margin::symmetric(14, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let dot_color = if tel.connected { emerald } else { amber };
                        ui.colored_label(dot_color, "●");
                        ui.label(
                            RichText::new(format!(
                                "{:.0} FPS · {:.1}ms · {}",
                                tel.rx_fps,
                                tel.rtt_ms,
                                tel.codec.label()
                            ))
                            .size(12.0)
                            .strong()
                            .color(Color32::from_rgb(241, 245, 249)),
                        );
                        ui.separator();

                        let ctrl_label = if hud.expanded {
                            "控制中心 ▴"
                        } else {
                            "控制中心 ▾"
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(ctrl_label)
                                        .size(12.0)
                                        .color(if hud.expanded {
                                            accent_cyan
                                        } else {
                                            Color32::from_rgb(226, 232, 240)
                                        }),
                                )
                                .fill(Color32::TRANSPARENT),
                            )
                            .clicked()
                        {
                            hud.expanded = !hud.expanded;
                        }

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(if hud.input_enabled { "控键鼠:开" } else { "仅观看" })
                                        .size(11.5)
                                        .color(if hud.input_enabled {
                                            emerald
                                        } else {
                                            amber
                                        }),
                                )
                                .fill(Color32::TRANSPARENT),
                            )
                            .clicked()
                        {
                            hud.input_enabled = !hud.input_enabled;
                        }

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("收起").size(11.5).color(Color32::from_rgb(148, 163, 184)),
                                )
                                .fill(Color32::TRANSPARENT),
                            )
                            .clicked()
                        {
                            hud.expanded = false;
                            hud.collapsed_to_bar = true;
                        }

                        ui.separator();
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("断开").size(12.0).strong().color(Color32::WHITE),
                                )
                                .fill(danger)
                                .corner_radius(CornerRadius::same(99)),
                            )
                            .clicked()
                        {
                            actions.push(HudAction::Disconnect);
                        }
                    });
                });
        });
    hud_rect = hud_rect.union(resp.response.rect);

    // Expanded control center popover
    if hud.expanded {
        let pop = egui::Area::new(egui::Id::unique("nodex_control_popover"))
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 52.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(bg_glass)
                    .stroke(Stroke::new(1.0, border_subtle))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(egui::Margin::symmetric(16, 14))
                    .show(ui, |ui| {
                        ui.set_min_width(360.0);
                        ui.label(
                            RichText::new(format!(
                                "控制中心  ·  {}",
                                if tel.server_name.is_empty() {
                                    "远程设备"
                                } else {
                                    &tel.server_name
                                }
                            ))
                            .size(13.5)
                            .strong()
                            .color(Color32::WHITE),
                        );
                        if hud.is_loopback && tel.capture_source == "screen" {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("⚠ 本机真实屏幕回环模式：建议保持「仅观看」防止光标自我死循环")
                                    .size(11.0)
                                    .color(amber),
                            );
                        }
                        ui.add_space(8.0);
                        ui.label(RichText::new("画质预设").size(11.5).color(Color32::from_rgb(148, 163, 184)));
                        ui.horizontal(|ui| {
                            let presets = [
                                ("原画 40M", 40_000u32),
                                ("超清 20M", 20_000u32),
                                ("流畅 8M", 8_000u32),
                            ];
                            for (label, br) in presets {
                                let active = hud.current_cfg.bitrate_kbps == br;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(label)
                                                .size(12.0)
                                                .color(if active { Color32::WHITE } else { Color32::from_rgb(203, 213, 225) }),
                                        )
                                        .fill(if active { accent_blue } else { Color32::from_rgb(30, 41, 59) })
                                        .corner_radius(CornerRadius::same(8)),
                                    )
                                    .clicked()
                                {
                                    hud.current_cfg.bitrate_kbps = br;
                                    actions.push(HudAction::UpdateStream(hud.current_cfg.clone()));
                                }
                            }
                        });

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("编码:").size(11.5).color(Color32::from_rgb(148, 163, 184)));
                            for codec in [VideoCodec::Hevc, VideoCodec::H264] {
                                let supported = tel.supported_codecs.is_empty()
                                    || tel.supported_codecs.contains(&codec);
                                let active = tel.codec == codec;
                                let resp = ui.add_enabled(
                                    supported,
                                    egui::Button::selectable(active, codec.label()),
                                );
                                if resp.clicked() && !active {
                                    hud.current_cfg.codec = codec;
                                    actions.push(HudAction::UpdateStream(hud.current_cfg.clone()));
                                }
                            }
                            ui.separator();
                            ui.label(RichText::new("帧率:").size(11.5).color(Color32::from_rgb(148, 163, 184)));
                            for fps in [30u32, 60, 120] {
                                let active = hud.current_cfg.fps == fps;
                                if ui
                                    .selectable_label(active, format!("{fps}"))
                                    .clicked()
                                    && !active
                                {
                                    hud.current_cfg.fps = fps;
                                    actions.push(HudAction::UpdateStream(hud.current_cfg.clone()));
                                }
                            }
                        });

                        if !tel.displays.is_empty() {
                            ui.add_space(8.0);
                            ui.label(RichText::new("显示器切换").size(11.5).color(Color32::from_rgb(148, 163, 184)));
                            ui.horizontal_wrapped(|ui| {
                                for d in &tel.displays {
                                    let active = hud.current_cfg.display_id == d.id;
                                    if ui.selectable_label(active, &d.name).clicked() && !active {
                                        hud.current_cfg.display_id = d.id;
                                        actions.push(HudAction::SelectDisplay(d.id));
                                    }
                                }
                            });
                        }

                        ui.add_space(8.0);
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            let mut c444 = hud.current_cfg.chroma_444;
                            if ui.checkbox(&mut c444, "4:4:4 真彩").changed() {
                                hud.current_cfg.chroma_444 = c444;
                                actions.push(HudAction::UpdateStream(hud.current_cfg.clone()));
                            }
                            ui.checkbox(&mut hud.show_stats_overlay, "性能浮窗");
                            ui.checkbox(&mut hud.swap_cmd_ctrl, "Mac↔Win 键位");
                            if ui.checkbox(&mut hud.clipboard_sync, "剪贴板同步").changed() {
                                actions.push(HudAction::SetClipboardSync(hud.clipboard_sync));
                            }
                            ui.checkbox(&mut hud.lock_on_disconnect, "断开后锁屏");
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.button("刷新画质 (IDR)").clicked() {
                                actions.push(HudAction::RequestKeyFrame);
                            }
                            if ui.button("锁定远端屏幕").clicked() {
                                actions.push(HudAction::LockRemoteScreen);
                            }
                        });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("拖拽文件到窗口可直传 · 紧急断开: Cmd+Shift+Esc / Ctrl+Shift+Esc")
                                .size(10.5)
                                .color(Color32::from_rgb(100, 116, 139)),
                        );
                    });
            });
        hud_rect = hud_rect.union(pop.response.rect);
    }

    // Bottom-center drag-and-drop file transfer toast banner
    if let Some(banner) = &tel.transfer_banner {
        egui::Area::new(egui::Id::unique("nodex_transfer_banner"))
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -18.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(bg_glass)
                    .stroke(Stroke::new(1.0, accent_cyan))
                    .corner_radius(CornerRadius::same(99))
                    .inner_margin(egui::Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        ui.label(RichText::new(banner).size(12.0).color(Color32::WHITE));
                    });
            });
    }

    ctx.pointer_hover_pos()
        .map(|p| hud_rect.contains(p))
        .unwrap_or(false)
        || ctx.is_pointer_over_egui()
}
