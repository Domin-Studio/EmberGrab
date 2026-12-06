//! The Downloads tab — the heart of EmberGrab, laid out like a classic grabber:
//! status banner → link field → Format / Quality / big button → current
//! downloads table → actions for the selected download.

use crate::app::{App, CardState, Page};
use crate::theme::{self, ERROR, INFO, ORANGE, SUCCESS, TEXT, TEXT_MUTED, WARNING};
use crate::widgets::{self, chip, small_muted};
use eframe::egui::{self, Color32, RichText, Sense, Stroke, Ui, Vec2};
use egui_phosphor::regular as ph;
use embergrab_core::errors::ErrorKind;
use embergrab_core::media::{Analysis, AudioFormat, Container, MediaInfo};
use embergrab_core::planner::{
    AudioQuality, OutputKind, QualityImpact, Selection, SubtitleFormat, VideoQuality, quality_label,
};
use embergrab_core::units::{format_bytes, format_duration, format_eta, format_speed};
use embergrab_engine::job::{ConvertTarget, JobKind, JobSnapshot, JobSpec, JobState, Phase};
use embergrab_engine::{Command, MoveTo};

const ROW_H: f32 = 26.0;

enum BannerAction {
    None,
    Setup,
    Retry,
    ChoosePlaylist,
    CancelInstall,
    OpenPlaylist(String),
}

impl App {
    pub fn downloads_tab(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        // Nothing on this tab may grow wider than the panel.
        ui.set_max_width(ui.available_width());
        self.banner(ui);

        // Link field (+ a small paste button, our touch)
        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding = Vec2::new(4.0, 4.0);
            let w = ui.available_width() - 32.0 - ui.spacing().item_spacing.x;
            let resp = ui.add_sized(
                [w, 30.0],
                egui::TextEdit::singleline(&mut self.url_input)
                    .hint_text("Paste a link here — or just copy one, EmberGrab picks it up")
                    .align(egui::Align2::LEFT_CENTER)
                    .margin(egui::Margin::symmetric(9, 4))
                    .font(egui::FontId::proportional(15.0)),
            );
            if resp.changed() {
                self.input_changed(ui.input(|i| i.time));
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.input_changed_at = None;
                self.submit_field(&ctx, true);
            }
            if ui
                .add_sized(
                    [32.0, 30.0],
                    egui::Button::new(RichText::new(ph::CLIPBOARD_TEXT).size(16.0)),
                )
                .on_hover_text("Paste from the clipboard")
                .clicked()
                && let Ok(t) = arboard::Clipboard::new().and_then(|mut c| c.get_text())
            {
                self.url_input = t.trim().to_string();
                self.submit_field(&ctx, true);
            }
        });

        self.choice_row(ui);
        self.extras_line(ui);

        // Current downloads
        let buttons_h = 34.0;
        let group_h = (ui.available_height() - buttons_h - 8.0).max(120.0);
        let (group, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), group_h), Sense::hover());
        ui.painter().rect_stroke(
            group,
            egui::CornerRadius::same(3),
            Stroke::new(1.0, theme::BORDER_STRONG),
            egui::StrokeKind::Inside,
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(group.shrink(10.0))
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                let active = self.count(|s| s.is_active());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Current Downloads:").size(15.0).color(TEXT));
                    if active > 0 {
                        let speed: f64 = self
                            .jobs
                            .iter()
                            .filter(|j| j.status.state.is_active())
                            .map(|j| j.status.progress.speed)
                            .sum();
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(small_muted(format!("{active} running · {}", format_speed(speed))));
                        });
                    }
                });
                self.table(ui);
            },
        );
        ui.add_space(8.0);
        self.selected_buttons(ui);

        self.playlist_picker_ui(&ctx);
    }

    // ------------------------------------------------------------------
    // Banner
    // ------------------------------------------------------------------

    fn banner(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let mut color = ORANGE;
        let mut spinner = false;
        let mut right: Option<(BannerAction, String)> = None;
        let mut detail: Option<String> = None;
        let mut progress: Option<Option<f32>> = None;
        let text: String = match self.cards.first() {
            Some(c) => match &c.state {
                CardState::Analysing => {
                    spinner = true;
                    "Looking up the link…".into()
                }
                CardState::Failed(f) => {
                    color = ERROR;
                    if f.kind == ErrorKind::MissingEngine {
                        right = Some((BannerAction::Setup, "Set up now".into()));
                    } else {
                        right = Some((BannerAction::Retry, "Try again".into()));
                    }
                    f.user_message().to_string()
                }
                CardState::Ready(r) => match &r.analysis {
                    Analysis::Media(m) => {
                        let mut d = vec![r.source.name.clone()];
                        if let Some(dur) = m.duration {
                            d.push(format_duration(dur));
                        }
                        detail = Some(d.join(" · "));
                        if let Some(pl) = &r.playlist_hint {
                            let label = if pl.contains("list=RD") {
                                "Whole Mix"
                            } else {
                                "Whole playlist"
                            };
                            right = Some((BannerAction::OpenPlaylist(pl.clone()), label.into()));
                        }
                        m.title.clone()
                    }
                    Analysis::Playlist(p) => {
                        let picked = c.picked.iter().filter(|b| **b).count();
                        right = Some((BannerAction::ChoosePlaylist, "Choose items…".into()));
                        format!(
                            "Playlist: {} — {picked} of {} items selected",
                            p.title,
                            p.entries.len()
                        )
                    }
                },
            },
            None => {
                let missing = self.missing_components();
                if let Some((comp, done, total)) = self.installing {
                    right = Some((BannerAction::CancelInstall, "Cancel".into()));
                    progress = Some(total.filter(|t| *t > 0).map(|t| done as f32 / t as f32));
                    match total {
                        Some(t) => format!(
                            "Setting up {} — {} of {}",
                            comp.name(),
                            format_bytes(done),
                            format_bytes(t)
                        ),
                        None => format!("Setting up {}…", comp.name()),
                    }
                } else if !missing.is_empty() {
                    right = Some((BannerAction::Setup, "Set up now".into()));
                    let names: Vec<&str> = missing.iter().map(|c| c.name()).collect();
                    format!(
                        "One-time setup: EmberGrab needs {} to read video sites.",
                        names.join(" and ")
                    )
                } else {
                    "Please paste the link to the video or audio you want to download into the field below."
                        .into()
                }
            }
        };

        let mut action = BannerAction::None;
        egui::Frame::new()
            .fill(color)
            .corner_radius(egui::CornerRadius::same(3))
            .inner_margin(egui::Margin::symmetric(12, 0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(42.0);
                ui.horizontal_centered(|ui| {
                    if spinner {
                        ui.add(egui::Spinner::new().size(16.0).color(Color32::WHITE));
                    }
                    let right_w = right.as_ref().map(|_| 130.0).unwrap_or(0.0)
                        + detail.as_ref().map(|_| 190.0).unwrap_or(0.0);
                    ui.scope(|ui| {
                        ui.set_max_width((ui.available_width() - right_w).max(120.0));
                        ui.add(
                            egui::Label::new(RichText::new(&text).size(15.5).color(Color32::WHITE))
                                .truncate(),
                        )
                        .on_hover_text(&text);
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some((a, label)) = right.take() {
                            let b = egui::Button::new(RichText::new(label).color(color).size(14.0))
                                .fill(Color32::WHITE)
                                .stroke(Stroke::NONE)
                                .min_size(Vec2::new(0.0, 28.0));
                            if ui
                                .add(b)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                action = a;
                            }
                        }
                        if let Some(d) = &detail {
                            ui.label(RichText::new(d).size(13.5).color(Color32::from_white_alpha(225)));
                        }
                    });
                });
            });
        if let Some(frac) = progress {
            widgets::progress_bar(ui, frac, ui.available_width(), true);
        }
        match action {
            BannerAction::None => {}
            BannerAction::Setup => {
                let missing = self.missing_components();
                self.install_components(missing);
            }
            BannerAction::Retry => self.submit_field(&ctx, true),
            BannerAction::ChoosePlaylist => self.playlist_picker = true,
            BannerAction::CancelInstall => {
                self.install_queue.clear();
                self.send(Command::CancelInstall);
            }
            BannerAction::OpenPlaylist(url) => self.open_playlist(url),
        }
    }

    // ------------------------------------------------------------------
    // Format / Quality / Download
    // ------------------------------------------------------------------

    fn choice_row(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let avail = ui.available_width();
        let label_w = 62.0;
        let combo_w = ((avail - 2.0 * label_w - 40.0) * 0.3).clamp(140.0, 260.0);
        let mut queue: Option<bool> = None;
        let mut queue_all = false;

        // The current result (if ready) drives the controls; otherwise they're disabled.
        let mut placeholder = self.settings.default_selection();
        let (enabled, is_playlist, plan_ok, picked, req, has_video, has_audio, qualities) =
            match self.cards.first() {
                Some(c) => match &c.state {
                    CardState::Ready(r) => match &r.analysis {
                        Analysis::Media(m) => (
                            true,
                            false,
                            matches!(c.plan, Some(Ok(_))),
                            1,
                            c.req,
                            m.has_video(),
                            m.has_audio(),
                            Some(m.available_qualities()),
                        ),
                        Analysis::Playlist(_) => {
                            let n = c.picked.iter().filter(|b| **b).count();
                            (true, true, n > 0, n, c.req, true, true, None)
                        }
                    },
                    _ => (false, false, false, 0, 0, true, true, None),
                },
                None => (false, false, false, 0, 0, true, true, None),
            };

        let mut changed = false;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(enabled, |ui| {
                let sel: &mut Selection = match self.cards.first_mut() {
                    Some(c) if enabled => &mut c.selection,
                    _ => &mut placeholder,
                };
                ui.label(RichText::new("Format:").size(14.5).color(TEXT_MUTED));
                changed |= format_combo(ui, req, sel, has_video, has_audio, combo_w);
                ui.add_space(4.0);
                ui.label(RichText::new("Quality:").size(14.5).color(TEXT_MUTED));
                changed |= quality_combo(ui, req, sel, qualities.as_deref(), combo_w);
            });
            ui.add_space(4.0);
            let label = if is_playlist {
                format!("Download {picked} clip{}", if picked == 1 { "" } else { "s" })
            } else {
                "Download this clip".to_string()
            };
            let w = ui.available_width();
            let resp = widgets::primary_button_fill(
                ui,
                ph::DOWNLOAD_SIMPLE,
                &label,
                enabled && plan_ok,
                Vec2::new(w, 32.0),
            );
            if resp.clicked() {
                queue = Some(false);
            }
            resp.context_menu(|ui| {
                if ui
                    .button(format!("{}  Add to the queue paused", ph::PAUSE))
                    .clicked()
                {
                    queue = Some(true);
                    ui.close();
                }
            });
        });
        if changed
            && let Some(c) = self.cards.first_mut()
            && let CardState::Ready(r) = &c.state
            && let Analysis::Media(m) = &r.analysis
        {
            c.plan = Some(embergrab_core::planner::plan(m, &c.selection));
        }

        // More links waiting (batch paste)
        let more = self
            .cards
            .iter()
            .skip(1)
            .filter(|c| !c.queued && matches!((&c.state, &c.plan), (CardState::Ready(_), Some(Ok(_)))))
            .count();
        let pending = self
            .cards
            .iter()
            .skip(1)
            .filter(|c| matches!(c.state, CardState::Analysing))
            .count();
        if more + pending > 0 {
            ui.horizontal(|ui| {
                ui.label(small_muted(match pending {
                    0 => format!("{more} more link(s) ready, using the same kind of choices."),
                    p => format!("{more} more link(s) ready, {p} still being looked up."),
                }));
                if more > 0
                    && ui
                        .link(format!("Download all {}", more + usize::from(plan_ok)))
                        .clicked()
                {
                    queue_all = true;
                }
            });
        }

        if let Some(paused) = queue {
            self.queue_card(&ctx, 0, paused);
            if self.cards.first().is_some_and(|c| c.queued) {
                self.cards.remove(0);
                self.url_input.clear();
                self.last_submitted.clear();
            }
        }
        if queue_all {
            let mut i = 0;
            while i < self.cards.len() {
                let c = &self.cards[i];
                if !c.queued && matches!((&c.state, &c.plan), (CardState::Ready(_), Some(Ok(_)))) {
                    self.queue_card(&ctx, i, false);
                    if self.cards[i].queued {
                        self.cards.remove(i);
                        continue;
                    }
                }
                i += 1;
            }
            self.url_input.clear();
            self.last_submitted.clear();
        }
    }

    /// Our extras under the main row: subtitles, audio track and what you'll get.
    fn extras_line(&mut self, ui: &mut Ui) {
        let Some(card) = self.cards.first_mut() else {
            return;
        };
        let state = std::mem::replace(&mut card.state, CardState::Analysing);
        let mut open_playlist = None;
        if let CardState::Ready(r) = &state
            && let Analysis::Media(m) = &r.analysis
        {
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if !m.subtitles.is_empty() && card.selection.kind != OutputKind::Audio {
                    ui.label(RichText::new("Subtitles:").size(13.5).color(TEXT_MUTED));
                    changed |= subtitles_combo(ui, card, m);
                    ui.add_space(6.0);
                }
                let langs = m.audio_languages();
                if card.selection.kind != OutputKind::VideoOnly && langs.len() > 1 {
                    ui.label(RichText::new("Audio track:").size(13.5).color(TEXT_MUTED));
                    let sel = &mut card.selection;
                    egui::ComboBox::from_id_salt(("alang", card.req))
                        .width(120.0)
                        .selected_text(sel.audio_language.clone().unwrap_or_else(|| "Original".into()))
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(sel.audio_language.is_none(), "Original").clicked() {
                                sel.audio_language = None;
                                changed = true;
                            }
                            for l in &langs {
                                if ui.selectable_label(sel.audio_language.as_deref() == Some(l), l).clicked() {
                                    sel.audio_language = Some(l.clone());
                                    changed = true;
                                }
                            }
                        });
                    ui.add_space(6.0);
                }
                match &card.plan {
                    Some(Ok(plan)) => {
                        let mut s = format!("{} file", plan.final_ext.to_uppercase());
                        if let Some(sz) = plan.estimated_size {
                            s.push_str(&format!(", about {}", format_bytes(sz)));
                        }
                        let streams: Vec<String> =
                            [&plan.video, &plan.audio].into_iter().flatten().map(|s| s.description.clone()).collect();
                        let resp = ui.label(RichText::new(s).size(13.5).color(TEXT_MUTED));
                        if !streams.is_empty() {
                            resp.on_hover_text(streams.join("\n"));
                        }
                        let (t, c, tip) = match plan.impact {
                            QualityImpact::Lossless => ("No quality loss", SUCCESS, "Streams are copied exactly as the site provides them."),
                            QualityImpact::Reencode => ("Will re-encode", WARNING, "Part of the media must be converted (slight quality loss, takes longer). MKV usually avoids it."),
                            QualityImpact::LosslessFromLossy => ("Bigger file, no extra loss", INFO, "Stored losslessly: no further quality loss, but a bigger file."),
                        };
                        widgets::badge(ui, t, c).on_hover_text(tip);
                        if !plan.notes.is_empty() {
                            ui.label(RichText::new(ph::INFO).color(INFO)).on_hover_text(plan.notes.join("\n"));
                        }
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(format!("{}  {e}", ph::PROHIBIT)).size(13.5).color(ERROR));
                    }
                    None => {}
                }
                widgets::badge(ui, r.source.level.label(), match r.source.level {
                    embergrab_core::sources::SupportLevel::Tested => SUCCESS,
                    embergrab_core::sources::SupportLevel::Partial => INFO,
                    embergrab_core::sources::SupportLevel::Experimental => WARNING,
                })
                .on_hover_text(match r.source.level {
                    embergrab_core::sources::SupportLevel::Tested => "This site is verified end to end.",
                    embergrab_core::sources::SupportLevel::Partial => "Common cases work; some features are unverified.",
                    embergrab_core::sources::SupportLevel::Experimental => "Handled by the extraction engine but not yet verified by EmberGrab.",
                });
            });
            if r.in_queue {
                ui.label(
                    RichText::new(format!("{}  This is already in your downloads.", ph::QUEUE))
                        .size(13.0)
                        .color(INFO),
                );
            }
            if let Some(h) = &r.already_downloaded
                && self.settings.warn_duplicates
            {
                let when = chrono::DateTime::from_timestamp(h.finished_at, 0)
                    .map(|d| d.with_timezone(&chrono::Local).format("%d %b %Y").to_string())
                    .unwrap_or_default();
                ui.label(
                    RichText::new(format!(
                        "{}  You downloaded this on {when}. Downloading again saves a new copy.",
                        ph::COPY
                    ))
                    .size(13.0)
                    .color(WARNING),
                );
            }
            if let Some(pl) = &r.playlist_hint {
                ui.horizontal(|ui| {
                    ui.label(small_muted(format!(
                        "{}  This video is part of a playlist.",
                        ph::PLAYLIST
                    )));
                    if ui.link("Get the whole playlist").clicked() {
                        open_playlist = Some(pl.clone());
                    }
                });
            }
            if changed {
                card.plan = Some(embergrab_core::planner::plan(m, &card.selection));
            }
        }
        card.state = state;
        if let Some(url) = open_playlist {
            self.open_playlist(url);
        }
    }

    /// Switches the current result to the whole playlist the video belongs to.
    pub fn open_playlist(&mut self, url: String) {
        self.url_input = url.clone();
        self.last_submitted = url.clone();
        for c in self.cards.drain(..) {
            if matches!(c.state, CardState::Analysing) {
                self.engine.send(Command::CancelAnalysis { req: c.req });
            }
        }
        self.start_analysis(url, false);
    }

    // ------------------------------------------------------------------
    // Table
    // ------------------------------------------------------------------

    fn table(&mut self, ui: &mut Ui) {
        let rect = ui.available_rect_before_wrap();
        let (frame, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
        let p = ui.painter();
        p.rect_filled(frame, egui::CornerRadius::ZERO, theme::SURFACE);
        p.rect_stroke(
            frame,
            egui::CornerRadius::ZERO,
            Stroke::new(1.0, theme::BORDER_STRONG),
            egui::StrokeKind::Inside,
        );
        let inner = frame.shrink(1.0);
        let cols = Cols::new(inner.width());

        // Header
        let head = egui::Rect::from_min_size(inner.min, Vec2::new(inner.width(), ROW_H));
        p.rect_filled(head, egui::CornerRadius::ZERO, theme::SURFACE_RAISED);
        p.hline(head.x_range(), head.bottom(), Stroke::new(1.0, theme::BORDER));
        let font = egui::FontId::proportional(14.5);
        for (i, (x, label)) in [
            (cols.site, "Site"),
            (cols.title, "Title"),
            (cols.quality, "Quality"),
            (cols.format, "Format"),
            (cols.progress, "Progress"),
        ]
        .into_iter()
        .enumerate()
        {
            p.text(
                egui::pos2(head.left() + x + 4.0, head.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                font.clone(),
                TEXT,
            );
            if i > 0 {
                p.vline(head.left() + x, head.y_range(), Stroke::new(1.0, theme::BORDER));
            }
        }

        let body = egui::Rect::from_min_max(egui::pos2(inner.left(), head.bottom() + 1.0), inner.max);
        let jobs: Vec<JobSnapshot> = self.jobs.clone();
        if jobs.is_empty() {
            ui.painter().text(
                body.center(),
                egui::Align2::CENTER_CENTER,
                "Downloads you start appear here.",
                egui::FontId::proportional(14.0),
                theme::TEXT_FAINT,
            );
            return;
        }
        let mut cmd: Vec<Command> = Vec::new();
        let mut convert = None;
        let mut new_sel = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for j in &jobs {
                        let (row, resp) =
                            ui.allocate_exact_size(Vec2::new(body.width(), ROW_H), Sense::click());
                        let selected = self.selected == Some(j.id);
                        let p = ui.painter();
                        if selected {
                            p.rect_filled(row, egui::CornerRadius::ZERO, theme::SELECTED_ROW);
                        } else if resp.hovered() {
                            p.rect_filled(row, egui::CornerRadius::ZERO, theme::SURFACE_HOVER);
                        }
                        let fg = if selected { Color32::WHITE } else { TEXT };
                        let font = egui::FontId::proportional(14.5);
                        let cell = |x: f32, w: f32| {
                            egui::Rect::from_min_size(
                                egui::pos2(row.left() + x + 4.0, row.top()),
                                Vec2::new(w - 8.0, ROW_H),
                            )
                        };
                        let text_in = |r: egui::Rect, s: &str, c: Color32| {
                            let g = p.layout(s.to_string(), font.clone(), c, f32::INFINITY);
                            let clip = p.with_clip_rect(r);
                            clip.galley(egui::pos2(r.left(), r.center().y - g.size().y / 2.0), g, c);
                        };
                        text_in(cell(cols.site, cols.title - cols.site), &j.spec.source_name, fg);
                        text_in(cell(cols.title, cols.quality - cols.title), &j.spec.title, fg);
                        text_in(
                            cell(cols.quality, cols.format - cols.quality),
                            &job_quality(&j.spec),
                            fg,
                        );
                        text_in(
                            cell(cols.format, cols.progress - cols.format),
                            &job_format(&j.spec),
                            fg,
                        );
                        let (ptext, pcolor, frac) = progress_text(j);
                        let pc = cell(cols.progress, inner.width() - cols.progress);
                        if let Some(f) = frac {
                            // Our touch: a thin progress line under the text.
                            let track = egui::Rect::from_min_size(
                                egui::pos2(pc.left(), row.bottom() - 4.0),
                                Vec2::new(pc.width(), 2.5),
                            );
                            p.rect_filled(
                                track,
                                egui::CornerRadius::same(1),
                                if selected {
                                    Color32::from_white_alpha(70)
                                } else {
                                    theme::TRACK
                                },
                            );
                            let fill = egui::Rect::from_min_size(
                                track.min,
                                Vec2::new(track.width() * f, track.height()),
                            );
                            p.rect_filled(
                                fill,
                                egui::CornerRadius::same(1),
                                if selected { Color32::WHITE } else { ORANGE },
                            );
                        }
                        text_in(
                            pc,
                            &ptext,
                            if selected {
                                Color32::WHITE
                            } else {
                                pcolor.unwrap_or(fg)
                            },
                        );

                        if resp.clicked() || resp.secondary_clicked() {
                            new_sel = Some(j.id);
                        }
                        if resp.double_clicked()
                            && let Some(out) = &j.status.output
                        {
                            crate::app::open_path(out);
                        }
                        let resp = if let Some(e) = &j.status.error {
                            resp.on_hover_text(format!(
                                "{}\n\n{}",
                                e.user_message(),
                                e.detail.chars().take(600).collect::<String>()
                            ))
                        } else {
                            resp
                        };
                        resp.context_menu(|ui| row_menu(ui, j, &mut cmd, &mut convert));
                    }
                });
        });
        if let Some(id) = new_sel {
            self.selected = Some(id);
        }
        for c in cmd {
            self.send(c);
        }
        if let Some(p) = convert {
            self.open_convert(p);
        }
    }

    fn selected_buttons(&mut self, ui: &mut Ui) {
        let sel: Option<JobSnapshot> = self
            .selected
            .and_then(|id| self.jobs.iter().find(|j| j.id == id).cloned());
        if sel.is_none() {
            self.selected = None;
        }
        let w = (ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 3.0 - 2.0;
        let size = Vec2::new(w, 30.0);
        ui.horizontal(|ui| {
            // 1: pause / resume / retry
            let (label, cmd): (&str, Option<Command>) = match &sel {
                Some(j) => match j.status.state {
                    JobState::Downloading | JobState::Processing | JobState::Queued => {
                        ("Pause selected download", Some(Command::Pause(j.id)))
                    }
                    JobState::Paused => ("Resume selected download", Some(Command::Resume(j.id))),
                    JobState::Failed | JobState::Cancelled => {
                        ("Retry selected download", Some(Command::Retry(j.id)))
                    }
                    JobState::Completed => ("Pause selected download", None),
                },
                None => ("Pause selected download", None),
            };
            if ui
                .add_enabled(cmd.is_some(), egui::Button::new(label).min_size(size))
                .clicked()
                && let Some(c) = cmd
            {
                self.send(c);
            }
            // 2: cancel / remove
            let (label, cmd): (&str, Option<Command>) = match &sel {
                Some(j) if j.status.state.is_finished() => {
                    ("Remove selected from list", Some(Command::Remove(j.id)))
                }
                Some(j) => ("Cancel selected download", Some(Command::Cancel(j.id))),
                None => ("Cancel selected download", None),
            };
            if ui
                .add_enabled(cmd.is_some(), egui::Button::new(label).min_size(size))
                .clicked()
                && let Some(c) = cmd
            {
                self.send(c);
            }
            // 3: open target folder
            let target = sel.as_ref().map(|j| {
                j.status
                    .output
                    .clone()
                    .filter(|p| p.exists())
                    .unwrap_or_else(|| j.spec.output_dir.clone())
            });
            if ui
                .add_enabled(
                    target.is_some(),
                    egui::Button::new("Open the target folder of the selected download").min_size(size),
                )
                .clicked()
                && let Some(t) = target
            {
                if t.is_file() {
                    crate::app::reveal_path(&t);
                } else {
                    let _ = std::fs::create_dir_all(&t);
                    crate::app::open_path(&t);
                }
            }
        });
    }

    fn playlist_picker_ui(&mut self, ctx: &egui::Context) {
        if !self.playlist_picker {
            return;
        }
        let Some(card) = self.cards.first_mut() else {
            self.playlist_picker = false;
            return;
        };
        let CardState::Ready(r) = &card.state else {
            self.playlist_picker = false;
            return;
        };
        let Analysis::Playlist(p) = &r.analysis else {
            self.playlist_picker = false;
            return;
        };
        let mut close = false;
        let resp = egui::Modal::new(egui::Id::unique("playlist-picker")).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.label(RichText::new(&p.title).font(theme::heading(17.0)));
            let picked = card.picked.iter().filter(|b| **b).count();
            ui.horizontal(|ui| {
                ui.label(small_muted(format!("{picked} of {} selected", p.entries.len())));
                if ui.link("All").clicked() {
                    card.picked.iter_mut().for_each(|b| *b = true);
                }
                if ui.link("None").clicked() {
                    card.picked.iter_mut().for_each(|b| *b = false);
                }
            });
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                for (e, on) in p.entries.iter().zip(card.picked.iter_mut()) {
                    ui.horizontal(|ui| {
                        ui.checkbox(on, "");
                        ui.label(
                            RichText::new(format!("{:>3}", e.index))
                                .monospace()
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                        let t = e.title.clone().unwrap_or_else(|| format!("Item {}", e.index));
                        ui.add(egui::Label::new(RichText::new(t).size(14.0)).truncate());
                        if let Some(d) = e.duration {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(small_muted(format_duration(d)))
                            });
                        }
                    });
                }
            });
            ui.add_space(8.0);
            ui.label(small_muted(
                "Each item gets the closest match to your Format and Quality choice.",
            ));
            ui.add_space(6.0);
            if widgets::primary_button(ui, "", "Done", true).clicked() {
                close = true;
            }
        });
        if close || resp.should_close() {
            self.playlist_picker = false;
        }
    }
}

/// Right-click menu for a table row.
fn row_menu(ui: &mut Ui, j: &JobSnapshot, cmd: &mut Vec<Command>, convert: &mut Option<std::path::PathBuf>) {
    let st = j.status.state;
    if let Some(out) = j.status.output.as_ref().filter(|p| p.exists()) {
        if ui.button(format!("{}  Open", ph::PLAY_CIRCLE)).clicked() {
            crate::app::open_path(out);
            ui.close();
        }
        if ui
            .button(format!("{}  Show in folder", ph::FOLDER_OPEN))
            .clicked()
        {
            crate::app::reveal_path(out);
            ui.close();
        }
        if ui
            .button(format!("{}  Convert…", ph::ARROWS_LEFT_RIGHT))
            .clicked()
        {
            *convert = Some(out.clone());
            ui.close();
        }
        ui.separator();
    }
    let mut item = |ui: &mut Ui, label: String, c: Command| {
        if ui.button(label).clicked() {
            cmd.push(c);
            ui.close();
        }
    };
    match st {
        JobState::Downloading | JobState::Processing | JobState::Queued => {
            item(ui, format!("{}  Pause", ph::PAUSE), Command::Pause(j.id))
        }
        JobState::Paused => item(ui, format!("{}  Resume", ph::PLAY), Command::Resume(j.id)),
        JobState::Failed | JobState::Cancelled => item(
            ui,
            format!("{}  Retry", ph::ARROW_CLOCKWISE),
            Command::Retry(j.id),
        ),
        JobState::Completed => {}
    }
    if matches!(st, JobState::Queued | JobState::Paused) {
        item(
            ui,
            format!("{}  Move to top", ph::ARROW_LINE_UP),
            Command::Move {
                id: j.id,
                to: MoveTo::Top,
            },
        );
        item(
            ui,
            format!("{}  Move up", ph::ARROW_UP),
            Command::Move {
                id: j.id,
                to: MoveTo::Up,
            },
        );
        item(
            ui,
            format!("{}  Move down", ph::ARROW_DOWN),
            Command::Move {
                id: j.id,
                to: MoveTo::Down,
            },
        );
    }
    if !st.is_finished() {
        item(ui, format!("{}  Cancel", ph::X), Command::Cancel(j.id));
    }
    ui.separator();
    if ui.button(format!("{}  Copy link", ph::COPY)).clicked() {
        ui.ctx().copy_text(j.spec.url.clone());
        ui.close();
    }
    item(
        ui,
        format!("{}  Remove from list", ph::TRASH),
        Command::Remove(j.id),
    );
}

/// Column x offsets (from the table's left edge).
struct Cols {
    site: f32,
    title: f32,
    quality: f32,
    format: f32,
    progress: f32,
}

impl Cols {
    fn new(w: f32) -> Self {
        let progress_w = (w * 0.27).clamp(190.0, 330.0);
        let format_w = 70.0;
        let quality_w = 100.0;
        let site_w = 96.0;
        let progress = w - progress_w;
        let format = progress - format_w;
        let quality = format - quality_w;
        Self {
            site: 0.0,
            title: site_w,
            quality,
            format,
            progress,
        }
    }
}

fn job_quality(spec: &JobSpec) -> String {
    match &spec.kind {
        JobKind::Download { selection, plan, .. } => match selection.kind {
            OutputKind::Audio => match selection.audio_quality {
                AudioQuality::Kbps(k) if selection.audio_format.has_bitrate() => format!("{k} kbps"),
                AudioQuality::Smallest => "Smallest".into(),
                _ if selection.audio_format.is_lossless() => "Lossless".into(),
                _ => "Best".into(),
            },
            _ => match (&plan.video, selection.video_quality) {
                (Some(v), _) => v.description.split(" · ").next().unwrap_or("").to_string(),
                (None, VideoQuality::P(p)) => format!("≤ {}", quality_label(p)),
                (None, q) => q.label(),
            },
        },
        JobKind::Convert { .. } => "—".into(),
    }
}

fn job_format(spec: &JobSpec) -> String {
    match &spec.kind {
        JobKind::Download { selection, plan, .. } => {
            if !plan.final_ext.is_empty() {
                plan.final_ext.to_uppercase()
            } else if selection.kind == OutputKind::Audio {
                selection.audio_format.label().to_string()
            } else {
                selection.container.label().to_string()
            }
        }
        JobKind::Convert { target, .. } => match target {
            ConvertTarget::Video(c) => c.label().to_string(),
            ConvertTarget::Audio { format, .. } => format.label().to_string(),
        },
    }
}

/// Text for the Progress column, an optional colour, and the bar fraction.
fn progress_text(j: &JobSnapshot) -> (String, Option<Color32>, Option<f32>) {
    let st = &j.status;
    let p = &st.progress;
    match st.state {
        JobState::Downloading | JobState::Processing => {
            let frac = p.fraction();
            let s = match p.phase {
                Phase::Downloading { part, parts } => {
                    let mut s = match (frac, p.total) {
                        (Some(f), Some(t)) => format!(
                            "{:.1} % ({} / {})",
                            f * 100.0,
                            format_bytes(p.downloaded),
                            format_bytes(t)
                        ),
                        (Some(f), None) => format!("{:.1} %", f * 100.0),
                        _ => format_bytes(p.downloaded),
                    };
                    if p.speed > 0.0 {
                        s.push_str(&format!(" · {}", format_speed(p.speed)));
                    }
                    if let Some(e) = p.eta {
                        s.push_str(&format!(" · {}", format_eta(e)));
                    }
                    if parts > 1 {
                        s = format!("[{part}/{parts}] {s}");
                    }
                    s
                }
                other => match frac {
                    Some(f) => format!("{} {:.0} %", other.label(), f * 100.0),
                    None => format!("{}…", other.label()),
                },
            };
            (s, None, Some(frac.unwrap_or(0.0)))
        }
        JobState::Queued => {
            let s = match &st.notice {
                Some(n) => n.clone(),
                None if st.attempts > 0 => format!("Waiting to retry (attempt {})", st.attempts + 1),
                None => "Waiting".into(),
            };
            (s, Some(TEXT_MUTED), None)
        }
        JobState::Paused => {
            let s = match p.fraction().filter(|f| *f > 0.0) {
                Some(f) => format!("Paused ({:.0} %)", f * 100.0),
                None => "Paused".into(),
            };
            (s, Some(WARNING), p.fraction().filter(|f| *f > 0.0))
        }
        JobState::Completed => ("Finished".into(), Some(SUCCESS), None),
        JobState::Failed => {
            let m = st.error.as_ref().map(|e| e.user_message()).unwrap_or("Failed");
            (format!("Failed — {m}"), Some(ERROR), None)
        }
        JobState::Cancelled => ("Cancelled".into(), Some(TEXT_MUTED), None),
    }
}

// ---------------------------------------------------------------------------
// Format dropdown: one list covering video containers, audio formats and
// video without sound.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum FormatChoice {
    Video(Container),
    Audio(AudioFormat),
    Silent(Container),
}

impl FormatChoice {
    fn of(sel: &Selection) -> Self {
        match sel.kind {
            OutputKind::Video => Self::Video(sel.container),
            OutputKind::Audio => Self::Audio(sel.audio_format),
            OutputKind::VideoOnly => Self::Silent(sel.container),
        }
    }
    fn label(self) -> String {
        match self {
            Self::Video(c) => format!("{}  {} video", widgets::ICON_VIDEO, c.label()),
            Self::Audio(AudioFormat::Original) => format!("{}  Original audio", widgets::ICON_AUDIO),
            Self::Audio(f) => format!("{}  {} audio", widgets::ICON_AUDIO, f.label()),
            Self::Silent(c) => format!("{}  {} (no sound)", ph::SPEAKER_SIMPLE_X, c.label()),
        }
    }
    fn apply(self, sel: &mut Selection) {
        match self {
            Self::Video(c) => {
                sel.kind = OutputKind::Video;
                sel.container = c;
            }
            Self::Silent(c) => {
                sel.kind = OutputKind::VideoOnly;
                sel.container = c;
            }
            Self::Audio(f) => {
                sel.kind = OutputKind::Audio;
                sel.audio_format = f;
                if !f.has_bitrate() && matches!(sel.audio_quality, AudioQuality::Kbps(_)) {
                    sel.audio_quality = AudioQuality::Best;
                } else if f.has_bitrate() && !matches!(sel.audio_quality, AudioQuality::Kbps(_)) {
                    sel.audio_quality = AudioQuality::Kbps(192);
                }
            }
        }
    }
}

fn format_combo(
    ui: &mut Ui,
    id: u64,
    sel: &mut Selection,
    has_video: bool,
    has_audio: bool,
    width: f32,
) -> bool {
    let mut changed = false;
    let current = FormatChoice::of(sel);
    egui::ComboBox::from_id_salt(("fmt", id))
        .width(width)
        .height(420.0)
        .selected_text(current.label())
        .show_ui(ui, |ui| {
            let mut opt = |ui: &mut Ui, c: FormatChoice| {
                if ui.selectable_label(current == c, c.label()).clicked() && current != c {
                    c.apply(sel);
                    changed = true;
                }
            };
            if has_video && has_audio {
                for c in Container::ALL {
                    opt(ui, FormatChoice::Video(c));
                }
                ui.separator();
            }
            if has_audio {
                for f in [
                    AudioFormat::Mp3,
                    AudioFormat::M4a,
                    AudioFormat::Opus,
                    AudioFormat::Flac,
                    AudioFormat::Wav,
                    AudioFormat::Aac,
                    AudioFormat::Original,
                ] {
                    opt(ui, FormatChoice::Audio(f));
                }
            }
            if has_video {
                ui.separator();
                for c in [Container::Mp4, Container::Mkv, Container::Webm] {
                    opt(ui, FormatChoice::Silent(c));
                }
            }
        });
    changed
}

/// Quality dropdown. `available` = exact qualities (single media) or `None`
/// for "up to" caps (playlists).
fn quality_combo(ui: &mut Ui, id: u64, sel: &mut Selection, available: Option<&[u32]>, width: f32) -> bool {
    let mut changed = false;
    if sel.kind == OutputKind::Audio {
        let text = match sel.audio_quality {
            AudioQuality::Kbps(k) => format!("{k} kbps"),
            AudioQuality::Best if sel.audio_format.is_lossless() => "Lossless".into(),
            AudioQuality::Best => "Best".into(),
            AudioQuality::Smallest => "Smallest file".into(),
        };
        let enabled = sel.audio_format.has_bitrate() || sel.audio_format == AudioFormat::Original;
        ui.add_enabled_ui(enabled, |ui| {
            egui::ComboBox::from_id_salt(("q", id))
                .width(width)
                .selected_text(text)
                .show_ui(ui, |ui| {
                    if sel.audio_format.has_bitrate() {
                        for k in [320, 256, 192, 160, 128, 96] {
                            let q = AudioQuality::Kbps(k);
                            if ui
                                .selectable_label(sel.audio_quality == q, format!("{k} kbps"))
                                .clicked()
                            {
                                sel.audio_quality = q;
                                changed = true;
                            }
                        }
                    } else {
                        for (q, l) in [
                            (AudioQuality::Best, "Best"),
                            (AudioQuality::Smallest, "Smallest file"),
                        ] {
                            if ui.selectable_label(sel.audio_quality == q, l).clicked() {
                                sel.audio_quality = q;
                                changed = true;
                            }
                        }
                    }
                });
        });
        return changed;
    }
    let text = match (sel.video_quality, available) {
        (VideoQuality::P(p), None) => format!("Up to {}", quality_label(p)),
        (VideoQuality::Best, _) => "Best available".into(),
        (q, _) => q.label(),
    };
    egui::ComboBox::from_id_salt(("q", id))
        .width(width)
        .height(420.0)
        .selected_text(text)
        .show_ui(ui, |ui| {
            let mut opt = |ui: &mut Ui, q: VideoQuality, l: String| {
                if ui.selectable_label(sel.video_quality == q, l).clicked() {
                    sel.video_quality = q;
                    changed = true;
                }
            };
            opt(ui, VideoQuality::Best, "Best available".into());
            match available {
                Some(list) => {
                    for p in list.iter().rev() {
                        opt(ui, VideoQuality::P(*p), quality_label(*p));
                    }
                }
                None => {
                    for p in [2160, 1440, 1080, 720, 480, 360] {
                        opt(ui, VideoQuality::P(p), format!("Up to {}", quality_label(p)));
                    }
                }
            }
            opt(ui, VideoQuality::Smallest, "Smallest file".into());
        });
    changed
}

fn subtitles_combo(ui: &mut Ui, card: &mut crate::app::Card, m: &MediaInfo) -> bool {
    let mut changed = false;
    let sel = &mut card.selection;
    let text = match sel.subtitles.langs.len() {
        0 => "None".to_string(),
        1 => m
            .subtitles
            .iter()
            .find(|s| s.lang == sel.subtitles.langs[0])
            .map(|s| s.name.clone().unwrap_or_else(|| s.lang.clone()))
            .unwrap_or_else(|| sel.subtitles.langs[0].clone()),
        n => format!("{n} languages"),
    };
    let show_auto = &mut card.show_auto_subs;
    egui::ComboBox::from_id_salt(("subs", card.req))
        .width(190.0)
        .height(380.0)
        .selected_text(text)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            ui.set_min_width(250.0);
            let manual: Vec<_> = m.subtitles.iter().filter(|s| !s.auto).collect();
            let auto: Vec<_> = m.subtitles.iter().filter(|s| s.auto).collect();
            if manual.is_empty() {
                ui.label(small_muted("Only auto-generated captions are available."));
            }
            for s in &manual {
                let mut on = sel.subtitles.langs.contains(&s.lang);
                if ui.checkbox(&mut on, s.label()).changed() {
                    toggle_lang(&mut sel.subtitles.langs, &s.lang, on);
                    changed = true;
                }
            }
            if !auto.is_empty() {
                ui.separator();
                ui.checkbox(
                    show_auto,
                    small_muted(format!("Show auto-generated ({})", auto.len())),
                );
                if *show_auto {
                    for s in &auto {
                        let mut on = sel.subtitles.langs.contains(&s.lang);
                        if ui.checkbox(&mut on, s.label()).changed() {
                            toggle_lang(&mut sel.subtitles.langs, &s.lang, on);
                            changed = true;
                        }
                    }
                }
            }
            if !sel.subtitles.langs.is_empty() {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(small_muted("File type"));
                    for f in [
                        SubtitleFormat::Srt,
                        SubtitleFormat::Vtt,
                        SubtitleFormat::Ass,
                        SubtitleFormat::Original,
                    ] {
                        if ui
                            .selectable_label(sel.subtitles.format == f, f.label())
                            .clicked()
                        {
                            sel.subtitles.format = f;
                            changed = true;
                        }
                    }
                });
                if sel.kind != OutputKind::Audio {
                    changed |= ui
                        .checkbox(&mut sel.subtitles.embed, "Embed in the video")
                        .changed();
                }
                changed |= ui
                    .checkbox(&mut sel.subtitles.keep_files, "Keep subtitle files")
                    .changed();
            }
        });
    changed
}

fn toggle_lang(langs: &mut Vec<String>, lang: &str, on: bool) {
    if on {
        if !langs.iter().any(|l| l == lang) {
            langs.push(lang.to_string());
        }
    } else {
        langs.retain(|l| l != lang);
    }
}

impl App {
    pub fn convert_dialog(&mut self, ctx: &egui::Context) {
        let Some(d) = &mut self.convert else { return };
        let mut close = false;
        let mut start = None;
        let resp = egui::Modal::new(egui::Id::unique("convert")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(RichText::new("Convert file").font(theme::heading(19.0)));
            let name = d.input.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            ui.add(egui::Label::new(small_muted(name)).truncate());
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if chip(ui, !d.audio, format!("{}  Video", widgets::ICON_VIDEO)).clicked() {
                    d.audio = false;
                }
                if chip(ui, d.audio, format!("{}  Audio only", widgets::ICON_AUDIO)).clicked() {
                    d.audio = true;
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if d.audio {
                    for f in AudioFormat::ALL.into_iter().filter(|f| *f != AudioFormat::Original) {
                        if chip(ui, d.audio_format == f, f.label()).clicked() {
                            d.audio_format = f;
                        }
                    }
                } else {
                    for c in Container::ALL {
                        if chip(ui, d.container == c, c.label()).clicked() {
                            d.container = c;
                        }
                    }
                }
            });
            if d.audio && d.audio_format.has_bitrate() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for k in [128, 192, 256, 320] {
                        if chip(ui, d.kbps == k, format!("{k} kbps")).clicked() {
                            d.kbps = k;
                        }
                    }
                });
            }
            ui.add_space(8.0);
            let msg = if d.audio {
                if d.audio_format.is_lossless() {
                    "The audio is stored losslessly: no further quality loss, but the file will be larger."
                } else {
                    "If the audio already uses this codec it's copied; otherwise it's re-encoded (small quality loss)."
                }
            } else {
                "Compatible streams are copied without quality loss; only incompatible ones are re-encoded."
            };
            widgets::notice(ui, theme::INFO, ph::INFO, msg);
            ui.add_space(4.0);
            ui.label(small_muted("The result is saved next to the original. The original file is kept."));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if widgets::primary_button(ui, ph::ARROWS_LEFT_RIGHT, "Convert", true).clicked() {
                    let target = if d.audio {
                        ConvertTarget::Audio {
                            format: d.audio_format,
                            bitrate_kbps: d.audio_format.has_bitrate().then_some(d.kbps),
                        }
                    } else {
                        ConvertTarget::Video(d.container)
                    };
                    start = Some((d.input.clone(), target));
                }
                if widgets::button(ui, "", "Cancel").clicked() {
                    close = true;
                }
            });
        });
        if resp.should_close() {
            close = true;
        }
        if let Some((input, target)) = start {
            let output_dir = input.parent().map(|p| p.to_path_buf()).unwrap_or_default();
            self.send(Command::Convert {
                input,
                target,
                output_dir,
            });
            self.page = Page::Downloads;
            close = true;
        }
        if close {
            self.convert = None;
        }
    }
}
