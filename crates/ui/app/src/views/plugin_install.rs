// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Interactive plugin installer modal (candidate selection, security inspection, live logs)
//! and bottom system-install progress bar.

use ui::{kit, Color, Font, Rect};

use crate::app::{Action, Scroll, State, Ui};
use crate::plugin_db::{format_label, InstallRelation, LogLevel, ValidationStatus};
use crate::plugin_install_ui::{PluginInstallAct, PluginInstallStage};

const MODAL_W: f32 = 660.0;
const MODAL_H: f32 = 490.0;
const CAND_ROW_H: f32 = 52.0;
const LOG_LINE_H: f32 = 16.0;

pub fn bottom_bar_rect(screen: (f32, f32)) -> Rect {
    let (sw, sh) = screen;
    let w = (sw - 430.0).clamp(280.0, 540.0).min((sw - 24.0).max(200.0));
    Rect::new(12.0, (sh - 40.0).max(40.0), w, 28.0)
}

pub fn bottom_bar_damage(s: &State) -> Option<Rect> {
    let st = s.plugin_install.as_ref()?;
    if st.stage.is_busy() || st.bar_until.is_some() {
        Some(bottom_bar_rect(s.screen).outset(4.0))
    } else {
        None
    }
}

/// Paints the bottom system-install loading bar while inspecting, installing, or shortly after finishing.
pub fn paint_bottom_bar(ui: &mut Ui, s: &State) {
    let Some(st) = &s.plugin_install else { return };
    if !st.stage.is_busy() && st.bar_until.is_none() {
        return;
    }

    let t = ui.t;
    let bar = bottom_bar_rect(ui.c.size());
    let font = Font::new(12);
    let accent = match &st.stage {
        PluginInstallStage::Completed { failed: 0, .. } => Color::rgb(0x4ea864),
        PluginInstallStage::Completed { .. } => Color::rgb(0xf0b240),
        PluginInstallStage::Failed(_) => Color::rgb(0xe8502a),
        _ => t.accent,
    };

    ui.c.fill_rrect(bar.outset(1.0), 5.0, Color::rgb(0x000000).with_alpha(56));
    ui.c.fill_rrect(bar, 4.0, t.s(0x23272c));
    ui.c.stroke_rrect(bar, 4.0, 1.0, t.window_border.mix(accent, 0.45));

    // Action buttons at the right end of the bar.
    let cancel_w = if st.stage.is_busy() { 58.0 } else { 22.0 };
    let cancel_r = Rect::new(
        bar.right() - cancel_w - 4.0,
        bar.y + 4.0,
        cancel_w,
        bar.h - 8.0,
    );
    let details_w = if !st.open { 58.0 } else { 0.0 };
    let details_r = Rect::new(
        cancel_r.x - details_w - if details_w > 0.0 { 4.0 } else { 0.0 },
        bar.y + 4.0,
        details_w,
        bar.h - 8.0,
    );

    let bar_hov = ui.hit(
        bar,
        Action::PluginInstall(PluginInstallAct::ReopenModal),
        "Open plugin installer details",
    );
    if details_w > 0.0 {
        let dhov = ui.hit(
            details_r,
            Action::PluginInstall(PluginInstallAct::ReopenModal),
            "Show installer window",
        );
        kit::button(ui.c, t, details_r, kit::State::hover(dhov || bar_hov));
        ui.c.text_center(Font::new(11), details_r, t.text, "Details");
    }
    let chov = ui.hit(
        cancel_r,
        Action::PluginInstall(PluginInstallAct::CancelOrClose),
        if st.stage.is_busy() {
            "Cancel installation"
        } else {
            "Dismiss"
        },
    );
    kit::button(ui.c, t, cancel_r, kit::State::hover(chov));
    if st.stage.is_busy() {
        ui.c.text_center(Font::new(11), cancel_r, t.text, "Cancel");
    } else {
        ui.c.icon(
            &ui::tabler::X,
            cancel_r.inset(4.0),
            if chov { t.glyph } else { t.text_dim },
        );
    }

    // Label + percentage.
    let right_limit = if details_w > 0.0 {
        details_r.x - 8.0
    } else {
        cancel_r.x - 8.0
    };
    let text_x = bar.x + 10.0;
    let text_w = (right_limit - text_x).max(40.0);
    let pct = (st.progress.clamp(0.0, 1.0) * 100.0).round() as u32;
    let label = if st.stage.is_busy() {
        format!("{} ({pct}%)", st.status_text)
    } else {
        st.status_text.clone()
    };
    ui.c.text_clip(font, text_x, bar.y + 5.0, text_w, t.text, &label);

    // Loading progress track along bottom of the bar.
    let track = Rect::new(bar.x + 4.0, bar.bottom() - 4.0, bar.w - 8.0, 2.5);
    ui.c.fill_rrect(track, 1.0, t.sunken_dark);
    let fill_w =
        (track.w * st.progress.clamp(0.0, 1.0)).max(if st.stage.is_busy() { 8.0 } else { 0.0 });
    if fill_w > 0.0 {
        ui.c.fill_rrect(Rect::new(track.x, track.y, fill_w, track.h), 1.0, accent);
    }
}

pub fn modal_rect(screen: (f32, f32)) -> Rect {
    let (sw, sh) = screen;
    let w = MODAL_W.min((sw - 32.0).max(320.0));
    let h = MODAL_H.min((sh - 64.0).max(280.0));
    Rect::new(((sw - w) * 0.5).round(), ((sh - h) * 0.5).round(), w, h)
}

pub fn paint_modal(ui: &mut Ui, s: &State) {
    let Some(st) = &s.plugin_install else { return };
    if !st.open {
        return;
    }

    let t = ui.t;
    let (sw, sh) = ui.c.size();
    let screen = Rect::new(0.0, 0.0, sw, sh);
    ui.hit(
        screen,
        Action::PluginInstall(PluginInstallAct::Backdrop),
        "",
    );
    ui.c.fill_rect(screen, Color::rgb(0x000000).with_alpha(110));

    let card = modal_rect((sw, sh));
    ui.c.fill_rrect(card.outset(6.0), 10.0, Color::rgb(0x000000).with_alpha(72));
    ui.c.fill_rrect(card, 7.0, t.window_body);
    ui.c.stroke_rrect(card, 7.0, 1.0, t.window_border);
    ui.hit(card, Action::Swallow, "");

    // Header.
    let hdr = Rect::new(card.x + 1.0, card.y + 1.0, card.w - 2.0, 38.0);
    ui.c.fill_rrect(hdr, 6.0, t.sunken_dark);
    ui.c.text_clip(
        Font::new(14).bold(),
        hdr.x + 14.0,
        hdr.y + 10.0,
        hdr.w - 150.0,
        t.text,
        &format!("Plugin Installer — {}", st.source_name),
    );

    let (badge_txt, badge_col) = match &st.stage {
        PluginInstallStage::Inspecting => ("Inspecting", t.accent),
        PluginInstallStage::Review => ("Review & Select", t.accent),
        PluginInstallStage::Installing => ("Installing", t.accent),
        PluginInstallStage::Completed { failed: 0, .. } => ("Completed", Color::rgb(0x4ea864)),
        PluginInstallStage::Completed { .. } => ("Completed with issues", Color::rgb(0xf0b240)),
        PluginInstallStage::Failed(_) => ("Failed", Color::rgb(0xe8502a)),
    };
    let bw = ui.c.text_width(Font::new(11), badge_txt) + 14.0;
    let badge_r = Rect::new(hdr.right() - 34.0 - bw, hdr.y + 9.0, bw, 20.0);
    ui.c.fill_rrect(badge_r, 4.0, badge_col.with_alpha(44));
    ui.c.stroke_rrect(badge_r, 4.0, 1.0, badge_col.with_alpha(150));
    ui.c.text_center(Font::new(11), badge_r, badge_col, badge_txt);

    let close_r = Rect::new(hdr.right() - 28.0, hdr.y + 9.0, 20.0, 20.0);
    let close_hov = ui.hit(
        close_r,
        Action::PluginInstall(PluginInstallAct::Backdrop),
        if st.stage.is_busy() {
            "Minimize to bottom bar"
        } else {
            "Close"
        },
    );
    ui.c.icon(
        &ui::tabler::X,
        close_r.inset(3.0),
        if close_hov { t.glyph } else { t.text_dim },
    );

    let ix = card.x + 14.0;
    let iw = card.w - 28.0;
    let mut y = hdr.bottom() + 10.0;

    // Security warnings / failure banner if present.
    if let PluginInstallStage::Failed(err) = &st.stage {
        let banner = Rect::new(ix, y, iw, 34.0);
        ui.c.fill_rrect(banner, 4.0, Color::rgb(0x6a3030));
        ui.c.stroke_rrect(banner, 4.0, 1.0, Color::rgb(0xe8502a));
        ui.c.text_clip(
            Font::new(12),
            banner.x + 10.0,
            banner.y + 9.0,
            banner.w - 20.0,
            t.text,
            err,
        );
        y += 42.0;
    } else if let Some(report) = &st.report
        && !report.warnings.is_empty()
    {
        let banner = Rect::new(ix, y, iw, 32.0);
        ui.c.fill_rrect(banner, 4.0, Color::rgb(0x524020));
        ui.c.stroke_rrect(banner, 4.0, 1.0, Color::rgb(0xf0b240));
        ui.c.text_clip(
            Font::new(12),
            banner.x + 10.0,
            banner.y + 8.0,
            banner.w - 20.0,
            Color::rgb(0xffdfa0),
            &report.warnings[0],
        );
        y += 40.0;
    }

    // Candidates list (top section).
    let footer_h = 74.0;
    let avail_h = (card.bottom() - footer_h - y).max(120.0);
    let cand_h = if st.report.as_ref().is_some_and(|r| !r.candidates.is_empty()) {
        (avail_h * 0.52).clamp(108.0, 210.0)
    } else {
        0.0
    };

    if cand_h > 0.0
        && let Some(report) = &st.report
    {
        ui.c.text(
            Font::new(12).bold(),
            ix,
            y,
            t.text_dim,
            "Detected Plugins & Security Verification",
        );
        y += 18.0;
        let box_h = cand_h - 18.0;
        let cbox = Rect::new(ix, y, iw, box_h);
        ui.c.fill_rrect(cbox, 5.0, t.sunken_dark);
        ui.c.stroke_rrect(cbox, 5.0, 1.0, t.window_border.mix(t.window_body, 0.5));
        ui.hit(
            cbox,
            Action::PluginInstall(PluginInstallAct::CandidatesArea),
            "",
        );
        let view = cbox.inset(2.0);
        let total = report.candidates.len() as f32 * CAND_ROW_H + 4.0;
        let has_scroll = total > view.h;
        let scroll = st.candidate_scroll.clamp(0.0, (total - view.h).max(0.0));
        let rows = Rect::new(
            view.x,
            view.y,
            view.w - if has_scroll { 9.0 } else { 0.0 },
            view.h,
        );
        ui.c.push_clip(rows);
        let first_hit = ui.hit_count();

        for (idx, c) in report.candidates.iter().enumerate() {
            let ry = cbox.y + 4.0 + idx as f32 * CAND_ROW_H - scroll;
            if ry >= rows.bottom() {
                break;
            }
            if ry + CAND_ROW_H <= rows.y {
                continue;
            }
            let rr = Rect::new(
                cbox.x + 4.0,
                ry,
                cbox.w - 8.0 - if has_scroll { 9.0 } else { 0.0 },
                CAND_ROW_H - 4.0,
            );
            let can_toggle = st.stage == PluginInstallStage::Review && c.status.is_installable();
            let hov = can_toggle
                && ui.hit_in(
                    rows,
                    rr,
                    Action::PluginInstall(PluginInstallAct::ToggleCandidate(idx)),
                    "Toggle plugin selection",
                );
            let row_bg = if c.selected {
                t.accent.with_alpha(30)
            } else if hov {
                t.s(0x2a2e33)
            } else if idx % 2 == 1 {
                t.s(0x1f2225)
            } else {
                Color::rgb(0).with_alpha(0)
            };
            if row_bg.a > 0 {
                ui.c.fill_rrect(rr, 4.0, row_bg);
            }

            super::project_forms::check_with_action(
                ui,
                (rr.x + 8.0, rr.y + 17.0),
                "",
                c.selected,
                can_toggle,
                Action::PluginInstall(PluginInstallAct::ToggleCandidate(idx)),
                "Toggle plugin selection",
            );
            let tx = rr.x + 32.0;
            let fmt = format_label(c.format);
            let rel_tag = match &c.relation {
                InstallRelation::NewInstall => String::new(),
                InstallRelation::AlreadyInstalled {
                    managed_by_haze,
                    installed_version,
                    ..
                } => {
                    let scope = if *managed_by_haze {
                        "Installed"
                    } else {
                        "External • Installed"
                    };
                    if installed_version.is_empty() {
                        format!(" • {scope}")
                    } else {
                        format!(" • {scope} v{installed_version}")
                    }
                }
                InstallRelation::UpdateAvailable {
                    managed_by_haze,
                    installed_version,
                    ..
                } => {
                    let scope = if *managed_by_haze {
                        "Update"
                    } else {
                        "External • Update"
                    };
                    if installed_version.is_empty() {
                        format!(" • {scope}")
                    } else {
                        format!(" • {scope} from v{installed_version}")
                    }
                }
                InstallRelation::Downgrade {
                    managed_by_haze,
                    installed_version,
                    ..
                } => {
                    let scope = if *managed_by_haze {
                        "Downgrade"
                    } else {
                        "External • Downgrade"
                    };
                    if installed_version.is_empty() {
                        format!(" • {scope}")
                    } else {
                        format!(" • {scope} from v{installed_version}")
                    }
                }
                InstallRelation::Reinstall { .. } => " • Reinstall".to_string(),
            };
            let ver_tag = if c.version.is_empty() {
                String::new()
            } else {
                format!(" v{}", c.version)
            };
            let title = format!("{}{}  [{}{}]", c.name, ver_tag, fmt, rel_tag);
            ui.c.text_clip(
                Font::new(13).bold(),
                tx,
                rr.y + 5.0,
                rr.w - 160.0,
                t.text,
                &title,
            );

            // Status pill on right: `Verified` ONLY when isolated runtime validation succeeded.
            let (st_col, st_lbl) = match &c.status {
                ValidationStatus::Verified => (Color::rgb(0x4ea864), "Verified"),
                ValidationStatus::ValidHeader => (t.text_dim, "Static only"),
                ValidationStatus::WineBridgeable { .. } => (Color::rgb(0x4ea8d6), "Wine bridge"),
                ValidationStatus::RuntimeFailed { .. } => (Color::rgb(0xe8502a), "Runtime failed"),
                ValidationStatus::Incompatible { .. } => (Color::rgb(0xf0b240), "Incompatible"),
                ValidationStatus::Blocked { .. } => (Color::rgb(0xe8502a), "Blocked"),
            };
            let sw_pill = ui.c.text_width(Font::new(11), st_lbl) + 12.0;
            let pill = Rect::new(rr.right() - sw_pill - 8.0, rr.y + 5.0, sw_pill, 18.0);
            ui.c.fill_rrect(pill, 3.0, st_col.with_alpha(38));
            ui.c.text_center(Font::new(11), pill, st_col, st_lbl);

            // Detail line: explicit validation dimensions (integrity, authenticity, compatibility, runtime) or failure reason.
            let detail = match &c.status {
                ValidationStatus::Blocked { reason }
                | ValidationStatus::Incompatible { reason }
                | ValidationStatus::WineBridgeable { reason }
                | ValidationStatus::RuntimeFailed { reason } => reason.clone(),
                ValidationStatus::Verified => {
                    let hash = if c.sha256.len() >= 10 {
                        &c.sha256[..10]
                    } else {
                        "-"
                    };
                    let vendor = if c.vendor.is_empty() {
                        "Third-party"
                    } else {
                        c.vendor.as_str()
                    };
                    format!(
                        "{vendor} • {} • {} • Runtime OK • Integrity OK • sha256:{hash}",
                        c.arch, c.target_os
                    )
                }
                ValidationStatus::ValidHeader => {
                    let hash = if c.sha256.len() >= 10 {
                        &c.sha256[..10]
                    } else {
                        "-"
                    };
                    format!(
                        "{} • {} • Integrity OK • Runtime not verified • sha256:{hash}",
                        c.arch, c.target_os
                    )
                }
            };
            let dcol = match &c.status {
                ValidationStatus::Blocked { .. } | ValidationStatus::RuntimeFailed { .. } => {
                    Color::rgb(0xf08c74)
                }
                ValidationStatus::Incompatible { .. } => Color::rgb(0xf0b240),
                ValidationStatus::WineBridgeable { .. } => Color::rgb(0x7cc4e8),
                _ => t.text_dim,
            };
            ui.c.text_clip(Font::new(11), tx, rr.y + 26.0, rr.w - 42.0, dcol, &detail);
        }
        ui.clip_hits_since(first_hit);
        ui.c.pop_clip();
        if has_scroll {
            let track = Rect::new(cbox.right() - 9.0, cbox.y + 4.0, 6.0, cbox.h - 8.0);
            super::scrollbar(
                ui,
                track,
                true,
                scroll,
                view.h,
                total,
                Scroll::PluginInstallCandidates,
            );
        }
        y += box_h + 10.0;
    }

    // Live installation & verification log panel.
    ui.c.text(Font::new(12).bold(), ix, y, t.text_dim, "Installation Log");
    y += 18.0;
    let log_h = (card.bottom() - footer_h - y).max(70.0);
    let log_box = Rect::new(ix, y, iw, log_h);
    ui.c.fill_rrect(log_box, 5.0, t.s(0x131517));
    ui.c.stroke_rrect(log_box, 5.0, 1.0, t.window_border.mix(t.window_body, 0.5));
    ui.hit(
        log_box,
        Action::PluginInstall(PluginInstallAct::LogArea),
        "",
    );

    let vis_lines = ((log_box.h - 10.0) / LOG_LINE_H).floor().max(1.0) as usize;
    let total_logs = st.logs.len();
    let max_top = total_logs.saturating_sub(vis_lines);
    let top = if st.stage.is_busy() {
        max_top
    } else {
        st.log_top.min(max_top)
    };

    ui.c.push_clip(log_box.inset(4.0));
    let log_font = Font::new(12);
    for (i, entry) in st.logs.iter().enumerate().skip(top).take(vis_lines) {
        let ly = log_box.y + 6.0 + (i - top) as f32 * LOG_LINE_H;
        let (tag, col) = match entry.level {
            LogLevel::Info => ("[INFO]", t.text_dim),
            LogLevel::Success => ("[OK]", Color::rgb(0x68c47a)),
            LogLevel::Warning => ("[WARN]", Color::rgb(0xf0b240)),
            LogLevel::Error => ("[ERR]", Color::rgb(0xe8502a)),
        };
        ui.c.text(log_font, log_box.x + 8.0, ly, col, tag);
        ui.c.text_clip(
            log_font,
            log_box.x + 56.0,
            ly,
            log_box.w - 74.0,
            if entry.level == LogLevel::Info {
                t.text
            } else {
                col
            },
            &entry.message,
        );
    }
    ui.c.pop_clip();

    if total_logs > vis_lines {
        let track = Rect::new(log_box.right() - 9.0, log_box.y + 4.0, 6.0, log_box.h - 8.0);
        super::scrollbar(
            ui,
            track,
            true,
            top as f32 * LOG_LINE_H,
            vis_lines as f32 * LOG_LINE_H,
            total_logs as f32 * LOG_LINE_H,
            Scroll::PluginInstallLogs,
        );
    }

    // Footer: progress bar + status + buttons.
    let fy = card.bottom() - footer_h + 6.0;
    let ptrack = Rect::new(ix, fy, iw, 8.0);
    kit::sunken(ui.c, t, ptrack, t.sunken_dark);
    let fill_col = match &st.stage {
        PluginInstallStage::Completed { failed: 0, .. } => Color::rgb(0x4ea864),
        PluginInstallStage::Failed(_) => Color::rgb(0xe8502a),
        _ => t.accent,
    };
    let fw = ((ptrack.w - 2.0) * st.progress.clamp(0.0, 1.0)).max(if st.stage.is_busy() {
        8.0
    } else {
        0.0
    });
    if fw > 0.0 {
        ui.c.fill_rrect(
            Rect::new(ptrack.x + 1.0, ptrack.y + 1.0, fw, ptrack.h - 2.0),
            2.0,
            fill_col,
        );
    }
    ui.c.text_clip(
        Font::new(12),
        ix,
        fy + 13.0,
        iw - 240.0,
        t.text_dim,
        &st.status_text,
    );

    // Action buttons.
    let btn_y = card.bottom() - 36.0;
    let cancel_lbl = if st.stage.is_busy() {
        "Cancel"
    } else if matches!(st.stage, PluginInstallStage::Completed { .. }) {
        "Done"
    } else {
        "Close"
    };
    let cancel_r = Rect::new(card.right() - 14.0 - 86.0, btn_y, 86.0, 26.0);
    let chov = ui.hit(
        cancel_r,
        Action::PluginInstall(PluginInstallAct::CancelOrClose),
        cancel_lbl,
    );
    kit::button(ui.c, t, cancel_r, kit::State::hover(chov));
    ui.c.text_center(
        Font::new(13),
        cancel_r,
        if chov { t.glyph } else { t.text },
        cancel_lbl,
    );

    if st.stage == PluginInstallStage::Review {
        let sel = st.selected_count();
        let inst_lbl = format!("Install ({sel})");
        let inst_r = Rect::new(cancel_r.x - 120.0 - 8.0, btn_y, 120.0, 26.0);
        if sel > 0 {
            let ihov = ui.hit(
                inst_r,
                Action::PluginInstall(PluginInstallAct::ConfirmInstall),
                "Install selected plugins",
            );
            ui.c.fill_rrect(
                inst_r,
                4.0,
                if ihov {
                    t.accent.mix(Color::rgb(0xffffff), 0.14)
                } else {
                    t.accent
                },
            );
            ui.c.text_center(
                Font::new(13).bold(),
                inst_r,
                Color::rgb(0x141618),
                &inst_lbl,
            );
        } else {
            ui.off(inst_r, "Select at least one compatible plugin");
            kit::button(ui.c, t, inst_r, kit::State::NORMAL.with_disabled(true));
            ui.c.text_center(Font::new(13), inst_r, t.text_dim, &inst_lbl);
        }

        if st.report.as_ref().is_some_and(|r| r.candidates.len() > 1) {
            let all_r = Rect::new(inst_r.x - 134.0 - 8.0, btn_y, 134.0, 26.0);
            let ahov = ui.hit(
                all_r,
                Action::PluginInstall(PluginInstallAct::SelectAllCompatible),
                "Select all compatible plugins",
            );
            kit::button(ui.c, t, all_r, kit::State::hover(ahov));
            ui.c.text_center(
                Font::new(12),
                all_r,
                if ahov { t.glyph } else { t.text },
                "Select compatible",
            );
        }
    }
}
