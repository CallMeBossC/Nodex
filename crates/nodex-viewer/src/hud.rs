use egui::{Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, RichText, Stroke, Vec2};
use nodex_protocol::StreamConfig;

use crate::client::SessionTelemetry;

pub struct HudState {
    pub expanded: bool,
    pub collapsed_to_bar: bool,
    pub show_stats_overlay: bool,
    pub input_enabled: bool,
    pub swap_cmd_ctrl: bool,
    pub swap_cmd_ctrl_auto: bool,
    pub swap_cmd_ctrl_manual: bool,
    pub last_synced_remote_os: String,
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
            show_stats_overlay: false,
            input_enabled: true,
            swap_cmd_ctrl: false,
            swap_cmd_ctrl_auto: false,
            swap_cmd_ctrl_manual: false,
            last_synced_remote_os: String::new(),
            clipboard_sync: true,
            lock_on_disconnect: false,
            current_cfg: initial_cfg,
            is_loopback,
        }
    }

    pub fn sync_remote_os(&mut self, remote_os: &str) {
        if remote_os.is_empty()
            || self.swap_cmd_ctrl_manual
            || self.last_synced_remote_os == remote_os
        {
            return;
        }
        let auto_swap = crate::keymap::should_auto_swap_cmd_ctrl(
            nodex_discovery::local_os_name(),
            remote_os,
        );
        self.swap_cmd_ctrl = auto_swap;
        self.swap_cmd_ctrl_auto = auto_swap;
        self.last_synced_remote_os = remote_os.to_string();
    }
}

fn format_os_label(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        _ => "",
    }
}

pub enum HudAction {
    UpdateStream(StreamConfig),
    SelectDisplay(u32),
    RequestKeyFrame,
    LockRemoteScreen,
    UnlockRemoteScreen,
    SetClipboardSync(bool),
    KeymapToggled,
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

/// Renders a clean, light frosted-glass top-center floating toolbar, collapsible control panel,
/// and optional telemetry overlay. Returns true if the HUD consumed/wants pointer events.
pub fn draw_hud(
    ctx: &egui::Context,
    hud: &mut HudState,
    tel: &SessionTelemetry,
    actions: &mut Vec<HudAction>,
) -> bool {
    let bg_glass = Color32::from_rgba_unmultiplied(255, 255, 255, 240);
    let border_subtle = Color32::from_rgba_unmultiplied(203, 213, 225, 210);
    let text_primary = Color32::from_rgb(15, 23, 42);
    let text_muted = Color32::from_rgb(100, 116, 139);
    let accent_blue = Color32::from_rgb(37, 99, 235);
    let chip_bg = Color32::from_rgb(241, 245, 249);
    let emerald = Color32::from_rgb(16, 185, 129);
    let amber = Color32::from_rgb(217, 119, 6);
    let danger = Color32::from_rgb(225, 29, 72);

    hud.sync_remote_os(&tel.server_os);
    if tel.connected {
        if !tel.supported_codecs.is_empty()
            && !tel.supported_codecs.contains(&hud.current_cfg.codec)
        {
            hud.current_cfg.codec = tel.codec;
        }
        if hud.current_cfg.display_id == 0 && !tel.displays.is_empty() {
            let candidates = tel
                .displays
                .iter()
                .filter(|d| !(tel.capture_source == "screen" && d.id == 9999));
            if let Some(primary) = candidates
                .clone()
                .find(|d| d.is_primary)
                .or_else(|| candidates.clone().next())
            {
                hud.current_cfg.display_id = primary.id;
            }
        }
    }
    ctx.set_visuals(egui::Visuals::light());

    // Waiting / Connecting / No-frame-yet / Error centered card
    let show_wait_card = !tel.connected || tel.width == 0 || tel.error.is_some();
    if show_wait_card {
        egui::Area::new(egui::Id::unique("nodex_connecting_card"))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(bg_glass)
                    .stroke(Stroke::new(1.0, border_subtle))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(egui::Margin::symmetric(32, 24))
                    .show(ui, |ui| {
                        ui.set_max_width(480.0);
                        ui.vertical_centered(|ui| {
                            let is_capture_err = tel.connected && tel.error.is_some();
                            ui.label(
                                RichText::new(if is_capture_err {
                                    "无法获取远端屏幕画面"
                                } else {
                                    "NodeX 远程桌面"
                                })
                                .size(19.0)
                                .strong()
                                .color(if is_capture_err { danger } else { accent_blue }),
                            );
                            ui.add_space(8.0);
                            if let Some(err) = &tel.error {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(err).size(13.0).color(danger),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(12.0);
                                ui.horizontal(|ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(if is_capture_err {
                                                    "重试采集"
                                                } else {
                                                    "刷新画面"
                                                })
                                                .size(12.5)
                                                .color(text_primary),
                                            )
                                            .fill(chip_bg)
                                            .corner_radius(CornerRadius::same(8)),
                                        )
                                        .clicked()
                                    {
                                        actions.push(HudAction::RequestKeyFrame);
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("关闭窗口")
                                                    .size(12.5)
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(danger)
                                            .corner_radius(CornerRadius::same(8)),
                                        )
                                        .clicked()
                                    {
                                        actions.push(HudAction::Disconnect);
                                    }
                                });
                            } else if !tel.connected {
                                ui.label(
                                    RichText::new(&tel.status_text)
                                        .size(13.5)
                                        .color(text_primary),
                                );
                            } else {
                                ui.label(
                                    RichText::new("已连接，正在接收远端画面…")
                                        .size(13.5)
                                        .color(text_primary),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new("若被控 Mac 未接显示器，系统将自动启用虚拟屏幕")
                                        .size(11.5)
                                        .color(text_muted),
                                );
                                ui.add_space(12.0);
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("刷新画面")
                                                .size(12.5)
                                                .color(Color32::WHITE),
                                        )
                                        .fill(accent_blue)
                                        .corner_radius(CornerRadius::same(8)),
                                    )
                                    .clicked()
                                {
                                    actions.push(HudAction::RequestKeyFrame);
                                }
                            }
                        });
                    });
            });
    }

    // Optional top-left telemetry overlay (off by default for a clean viewport)
    if tel.connected && hud.show_stats_overlay {
        let loss_color = if tel.packet_loss_pct >= 5.0 {
            danger
        } else if tel.packet_loss_pct >= 1.0 {
            amber
        } else {
            text_muted
        };
        egui::Area::new(egui::Id::unique("nodex_stats_overlay"))
            .anchor(Align2::LEFT_TOP, Vec2::new(12.0, 12.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(bg_glass)
                    .stroke(Stroke::new(1.0, border_subtle))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.style_mut().spacing.item_spacing = Vec2::new(6.0, 2.0);
                        ui.label(
                            RichText::new(format!(
                                "{}  分辨率: {}×{}  {}",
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
                            .color(accent_blue),
                        );
                        ui.label(
                            RichText::new(format!(
                                "RTT: {:.1} ms   FPS: {:.0}   速率: {:.1} Mbps",
                                tel.rtt_ms, tel.rx_fps, tel.bitrate_mbps
                            ))
                            .size(11.0)
                            .color(emerald),
                        );
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("丢包率: {:.1}%", tel.packet_loss_pct))
                                    .size(11.0)
                                    .color(loss_color),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "  编码: {:.1} ms   解码: {:.1} ms",
                                    tel.host_encode_ms, tel.decode_ms
                                ))
                                .size(11.0)
                                .color(text_muted),
                            );
                        });
                    });
            });
    }

    // Top-center floating capsule toolbar
    let mut hud_rect = egui::Rect::NOTHING;
    let resp = egui::Area::new(egui::Id::unique("nodex_top_capsule"))
        .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 10.0))
        .show(ctx, |ui| {
            if hud.collapsed_to_bar && !hud.expanded {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("  控制栏 ▼  ").size(11.0).color(text_primary),
                        )
                        .fill(bg_glass)
                        .stroke(Stroke::new(1.0, border_subtle))
                        .corner_radius(CornerRadius::same(99)),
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
                        let loss_color = if tel.packet_loss_pct >= 5.0 {
                            danger
                        } else if tel.packet_loss_pct >= 1.0 {
                            amber
                        } else {
                            text_muted
                        };
                        ui.colored_label(dot_color, "●");
                        let capsule_metrics = if tel.width > 0 && tel.height > 0 {
                            format!(
                                "{}×{} · {:.0} FPS · {:.0}ms · {:.1} Mbps",
                                tel.width, tel.height, tel.rx_fps, tel.rtt_ms, tel.bitrate_mbps
                            )
                        } else {
                            format!(
                                "{:.0} FPS · {:.0}ms · {:.1} Mbps",
                                tel.rx_fps, tel.rtt_ms, tel.bitrate_mbps
                            )
                        };
                        ui.label(
                            RichText::new(capsule_metrics)
                                .size(12.0)
                                .strong()
                                .color(text_primary),
                        );
                        ui.label(
                            RichText::new(format!("· 丢包 {:.1}%", tel.packet_loss_pct))
                                .size(11.5)
                                .color(loss_color),
                        );
                        ui.separator();

                        let ctrl_label = if hud.expanded {
                            "控制 ▲"
                        } else {
                            "控制 ▼"
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(ctrl_label)
                                        .size(12.0)
                                        .color(if hud.expanded { accent_blue } else { text_primary }),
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
                                    RichText::new(if hud.input_enabled { "控键鼠" } else { "仅观看" })
                                        .size(11.5)
                                        .color(if hud.input_enabled { emerald } else { amber }),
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
                                    RichText::new("收起").size(11.5).color(text_muted),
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

    // Simplified expanded control popover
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
                        ui.set_min_width(320.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(if tel.server_name.is_empty() {
                                    "远程设备"
                                } else {
                                    &tel.server_name
                                })
                                .size(13.5)
                                .strong()
                                .color(text_primary),
                            );
                            let os_label = format_os_label(&tel.server_os);
                            if !os_label.is_empty() {
                                ui.label(
                                    RichText::new(os_label)
                                        .size(11.0)
                                        .color(text_muted),
                                );
                            }
                        });
                        if hud.is_loopback && tel.capture_source == "screen" {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("⚠ 本机回环模式：建议切换「仅观看」防止鼠标自我控制")
                                    .size(11.0)
                                    .color(amber),
                            );
                        }

                        ui.add_space(8.0);
                        ui.label(RichText::new("画质").size(11.5).color(text_muted));
                        ui.horizontal(|ui| {
                            let presets = [
                                ("流畅 8M", 8_000u32),
                                ("高清 16M", 16_000u32),
                                ("原画 32M", 32_000u32),
                            ];
                            for (label, br) in presets {
                                let active = hud.current_cfg.bitrate_kbps == br;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(label)
                                                .size(12.0)
                                                .color(if active { Color32::WHITE } else { text_primary }),
                                        )
                                        .fill(if active { accent_blue } else { chip_bg })
                                        .corner_radius(CornerRadius::same(8)),
                                    )
                                    .clicked()
                                {
                                    hud.current_cfg.bitrate_kbps = br;
                                    actions.push(HudAction::UpdateStream(hud.current_cfg.clone()));
                                }
                            }
                        });

                        if tel.displays.len() > 1 {
                            ui.add_space(8.0);
                            ui.label(RichText::new("显示器").size(11.5).color(text_muted));
                            ui.horizontal_wrapped(|ui| {
                                for d in &tel.displays {
                                    let active = hud.current_cfg.display_id == d.id;
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(&d.name)
                                                    .size(11.5)
                                                    .color(if active { Color32::WHITE } else { text_primary }),
                                            )
                                            .fill(if active { accent_blue } else { chip_bg })
                                            .corner_radius(CornerRadius::same(8)),
                                        )
                                        .clicked()
                                        && !active
                                    {
                                        hud.current_cfg.display_id = d.id;
                                        actions.push(HudAction::SelectDisplay(d.id));
                                    }
                                }
                            });
                        }

                        ui.add_space(8.0);
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            if ui.checkbox(&mut hud.clipboard_sync, "剪贴板同步").changed() {
                                actions.push(HudAction::SetClipboardSync(hud.clipboard_sync));
                            }
                            let keymap_label = if hud.swap_cmd_ctrl && hud.swap_cmd_ctrl_auto {
                                "Mac↔Win 键位 (自动)"
                            } else {
                                "Mac↔Win 键位"
                            };
                            if ui.checkbox(&mut hud.swap_cmd_ctrl, keymap_label).changed() {
                                hud.swap_cmd_ctrl_manual = true;
                                hud.swap_cmd_ctrl_auto = false;
                                actions.push(HudAction::KeymapToggled);
                            }
                            ui.checkbox(&mut hud.show_stats_overlay, "性能浮窗");
                            if ui
                                .checkbox(&mut hud.current_cfg.show_cursor, "显示远端鼠标")
                                .changed()
                            {
                                actions.push(HudAction::UpdateStream(hud.current_cfg.clone()));
                            }
                            ui.checkbox(&mut hud.lock_on_disconnect, "断开后锁屏");
                        });

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("刷新画面").size(12.0).color(text_primary),
                                    )
                                    .fill(chip_bg)
                                    .corner_radius(CornerRadius::same(8)),
                                )
                                .clicked()
                            {
                                actions.push(HudAction::RequestKeyFrame);
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("锁屏").size(12.0).color(text_primary),
                                    )
                                    .fill(chip_bg)
                                    .corner_radius(CornerRadius::same(8)),
                                )
                                .clicked()
                            {
                                actions.push(HudAction::LockRemoteScreen);
                            }
                            if tel.has_saved_unlock_password
                                && ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("解锁屏幕").size(12.0).color(accent_blue),
                                        )
                                        .fill(chip_bg)
                                        .corner_radius(CornerRadius::same(8)),
                                    )
                                    .clicked()
                            {
                                actions.push(HudAction::UnlockRemoteScreen);
                            }
                        });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("紧急断开：Cmd+Shift+Esc / Ctrl+Shift+Esc")
                                .size(10.5)
                                .color(text_muted),
                        );
                    });
            });
        hud_rect = hud_rect.union(pop.response.rect);
    }

    // Subtle warning banner when a non-loopback host is unexpectedly streaming the virtual test canvas
    if tel.connected
        && tel.width > 0
        && tel.capture_source == "virtual"
        && !hud.is_loopback
        && tel.error.is_none()
        && !hud.expanded
    {
        egui::Area::new(egui::Id::unique("nodex_virtual_canvas_warning"))
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 52.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(255, 251, 235, 242))
                    .stroke(Stroke::new(1.0, amber))
                    .corner_radius(CornerRadius::same(99))
                    .inner_margin(egui::Margin::symmetric(14, 6))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(
                                "当前显示的是被控端虚拟测试画布 — 请确认被控端已更新并开启「真实屏幕采集」与屏幕录制权限",
                            )
                            .size(11.5)
                            .color(amber),
                        );
                    });
            });
    }

    // Bottom-center drag-and-drop file transfer toast banner
    if let Some(banner) = &tel.transfer_banner {
        egui::Area::new(egui::Id::unique("nodex_transfer_banner"))
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -18.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(bg_glass)
                    .stroke(Stroke::new(1.0, accent_blue))
                    .corner_radius(CornerRadius::same(99))
                    .inner_margin(egui::Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        ui.label(RichText::new(banner).size(12.0).color(text_primary));
                    });
            });
    }

    ctx.pointer_hover_pos()
        .map(|p| hud_rect.contains(p))
        .unwrap_or(false)
        || ctx.is_pointer_over_egui()
}
