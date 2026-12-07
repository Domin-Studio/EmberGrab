//! Settings: folders, download behaviour, defaults, network & privacy,
//! components and about.

use crate::app::App;
use crate::theme::{self, AMBER, SUCCESS, TEXT, TEXT_MUTED, WARNING};
use crate::widgets::{self, chip, small_muted, toggle_row};
use eframe::egui::{self, RichText, Ui, Vec2};
use egui_phosphor::regular as ph;
use embergrab_core::media::{AudioFormat, Container};
use embergrab_core::planner::{OutputKind, SubtitleFormat, VideoQuality};
use embergrab_core::settings::MAX_CONCURRENT_LIMIT;
use embergrab_engine::Command;
use embergrab_engine::tools::Component;
use std::path::PathBuf;

fn section(ui: &mut Ui, icon: &str, title: &str, add: impl FnOnce(&mut Ui)) {
    theme::card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon).size(18.0).color(AMBER));
            ui.label(RichText::new(title).font(theme::heading(16.0)));
        });
        ui.add_space(8.0);
        add(ui);
    });
    ui.add_space(12.0);
}

fn row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(150.0, 30.0), egui::Sense::hover());
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(14.0),
            TEXT_MUTED,
        );
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            add(ui);
        });
    });
}

impl App {
    pub fn settings_page(&mut self, ui: &mut Ui) {
        ui.label(widgets::muted("Changes are saved automatically."));
        ui.add_space(14.0);
        let mut changed = false;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(860.0);
                changed |= self.folders_section(ui);
                changed |= self.downloads_section(ui);
                changed |= self.defaults_section(ui);
                changed |= self.privacy_section(ui);
                self.components_section(ui);
                ui.add_space(24.0);
            });
        if changed {
            self.save_settings();
        }
    }

    fn folders_section(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        section(ui, ph::FOLDER, "Folders", |ui| {
            let s = &mut self.settings;
            for (label, dir) in [
                ("Videos", &mut s.video_dir),
                ("Audio", &mut s.audio_dir),
                ("Playlists", &mut s.playlist_dir),
            ] {
                row(ui, label, |ui| {
                    theme::inset_frame()
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_width(380.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(dir.display().to_string()).size(13.0).color(TEXT),
                                )
                                .truncate(),
                            );
                        });
                    if widgets::button(ui, ph::FOLDER_OPEN, "Change…").clicked()
                        && let Some(p) = rfd::FileDialog::new().set_directory(&*dir).pick_folder()
                    {
                        *dir = p;
                        changed = true;
                    }
                    if widgets::icon_button(ui, ph::ARROW_SQUARE_OUT, "Open folder").clicked() {
                        let _ = std::fs::create_dir_all(&*dir);
                        crate::app::open_path(dir);
                    }
                });
            }
            ui.label(small_muted("Playlists are saved in their own sub-folder. Unfinished downloads are kept in a hidden .embergrab-tmp folder and removed when finished."));
        });
        changed
    }

    fn downloads_section(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        let speed_text = &mut self.speed_limit_text;
        section(ui, ph::DOWNLOAD_SIMPLE, "Downloads", |ui| {
            let s = &mut self.settings;
            row(ui, "Simultaneous downloads", |ui| {
                changed |= ui
                    .add(egui::Slider::new(&mut s.max_concurrent, 1..=MAX_CONCURRENT_LIMIT))
                    .changed();
            });
            row(ui, "Speed limit", |ui| {
                let mut on = s.speed_limit.is_some();
                if widgets::toggle(ui, &mut on).changed() {
                    s.speed_limit = on.then_some(2 * 1024 * 1024);
                    *speed_text = s.speed_limit.map(|b| (b / 1024).to_string()).unwrap_or_default();
                    changed = true;
                }
                if on {
                    let r = ui.add(egui::TextEdit::singleline(speed_text).desired_width(80.0));
                    ui.label(small_muted("KB/s total"));
                    if r.lost_focus() {
                        match speed_text.trim().parse::<u64>() {
                            Ok(k) if k >= 16 => {
                                s.speed_limit = Some(k * 1024);
                                changed = true;
                            }
                            _ => {
                                *speed_text =
                                    s.speed_limit.map(|b| (b / 1024).to_string()).unwrap_or_default()
                            }
                        }
                    }
                }
            });
            ui.add_space(4.0);
            changed |= toggle_row(
                ui,
                &mut s.auto_retry,
                "Retry failed downloads automatically",
                "Network errors and timeouts are retried with increasing delays.",
            );
            if s.auto_retry {
                row(ui, "Attempts", |ui| {
                    changed |= ui.add(egui::Slider::new(&mut s.max_retries, 1..=10)).changed();
                });
            }
            changed |= toggle_row(
                ui,
                &mut s.watch_clipboard,
                "Pick up copied links",
                "When you copy a link and switch to EmberGrab, it's filled in and looked up automatically.",
            );
            changed |= toggle_row(
                ui,
                &mut s.auto_download,
                "Start downloading right after analysis",
                "Uses your default choices below for single items. Duplicates and playlists still ask first.",
            );
            changed |= toggle_row(
                ui,
                &mut s.resume_on_startup,
                "Resume interrupted downloads on startup",
                "Otherwise they wait, paused, in the queue.",
            );
            changed |= toggle_row(
                ui,
                &mut s.warn_duplicates,
                "Warn about duplicates",
                "Tells you when a link is already queued or was downloaded before.",
            );
            changed |= toggle_row(
                ui,
                &mut s.number_playlist_items,
                "Number playlist items",
                "Prefix files with their playlist position, e.g. \"03 - Title\".",
            );
        });
        changed
    }

    fn defaults_section(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        let langs_text = &mut self.sub_langs_text;
        section(ui, ph::SLIDERS_HORIZONTAL, "Default choices", |ui| {
            let s = &mut self.settings;
            row(ui, "Download", |ui| {
                for (k, l) in [
                    (OutputKind::Video, "Video"),
                    (OutputKind::Audio, "Audio only"),
                    (OutputKind::VideoOnly, "Video without sound"),
                ] {
                    if chip(ui, s.default_kind == k, l).clicked() {
                        s.default_kind = k;
                        changed = true;
                    }
                }
            });
            row(ui, "Video quality", |ui| {
                let opts = [
                    (VideoQuality::Best, "Best".to_string()),
                    (VideoQuality::P(2160), "4K".into()),
                    (VideoQuality::P(1440), "1440p".into()),
                    (VideoQuality::P(1080), "1080p".into()),
                    (VideoQuality::P(720), "720p".into()),
                    (VideoQuality::P(480), "480p".into()),
                    (VideoQuality::Smallest, "Smallest".into()),
                ];
                for (q, l) in opts {
                    if chip(ui, s.default_video_quality == q, l).clicked() {
                        s.default_video_quality = q;
                        changed = true;
                    }
                }
            });
            row(ui, "Video format", |ui| {
                for c in Container::ALL {
                    if chip(ui, s.default_container == c, c.label()).clicked() {
                        s.default_container = c;
                        changed = true;
                    }
                }
            });
            row(ui, "Audio format", |ui| {
                for f in AudioFormat::ALL {
                    if chip(ui, s.default_audio_format == f, f.label()).clicked() {
                        s.default_audio_format = f;
                        changed = true;
                    }
                }
            });
            row(ui, "Audio bitrate", |ui| {
                for k in [128, 192, 256, 320] {
                    if chip(ui, s.default_audio_kbps == k, format!("{k} kbps")).clicked() {
                        s.default_audio_kbps = k;
                        changed = true;
                    }
                }
            });
            row(ui, "Subtitle languages", |ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(langs_text)
                        .hint_text("e.g. en, de")
                        .desired_width(200.0),
                );
                if r.lost_focus() {
                    s.default_subtitle_langs = langs_text
                        .split([',', ' ', ';'])
                        .map(|l| l.trim().to_string())
                        .filter(|l| !l.is_empty())
                        .collect();
                    changed = true;
                }
                ui.label(small_muted("Pre-selected when available"));
            });
            row(ui, "Subtitle file type", |ui| {
                for f in [
                    SubtitleFormat::Srt,
                    SubtitleFormat::Vtt,
                    SubtitleFormat::Ass,
                    SubtitleFormat::Original,
                ] {
                    if chip(ui, s.default_subtitle_format == f, f.label()).clicked() {
                        s.default_subtitle_format = f;
                        changed = true;
                    }
                }
            });
            ui.add_space(4.0);
            changed |= toggle_row(
                ui,
                &mut s.embed_subtitles,
                "Embed subtitles in videos",
                "Where the format supports it (MP4, MKV, WebM, MOV).",
            );
            changed |= toggle_row(ui, &mut s.embed_metadata, "Embed title and artist info", "");
            changed |= toggle_row(
                ui,
                &mut s.embed_thumbnail,
                "Embed cover art",
                "For MP3, M4A, FLAC and MP4/MKV videos.",
            );
        });
        changed
    }

    fn privacy_section(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        section(ui, ph::SHIELD_CHECK, "Network & privacy", |ui| {
            let s = &mut self.settings;
            changed |= toggle_row(
                ui,
                &mut s.allow_local_network,
                "Allow links to local network addresses",
                "Off by default: links to your router, localhost or other private addresses are refused to protect your network.",
            );
            changed |= toggle_row(
                ui,
                &mut s.check_component_updates,
                "Check for updates on startup",
                "Asks GitHub for the latest EmberGrab, yt-dlp, FFmpeg and Deno versions. Nothing is installed without your click.",
            );
            ui.add_space(4.0);
            widgets::notice(
                ui,
                SUCCESS,
                ph::EYE_SLASH,
                "EmberGrab has no telemetry, analytics or accounts. History and settings stay on this computer.",
            );
        });
        changed
    }

    fn components_section(&mut self, ui: &mut Ui) {
        let mut install = None;
        let mut refresh = false;
        let busy = self.install_busy();
        let installing = self.installing;
        let downloads_running = self.jobs.iter().any(|j| j.status.state.is_active());
        section(ui, ph::PUZZLE_PIECE, "Components", |ui| {
            ui.label(small_muted("EmberGrab uses these open-source tools as separate programs. They are downloaded from their official GitHub releases and checked with SHA-256."));
            ui.add_space(6.0);
            for c in Component::ALL {
                let info = self.component(c).cloned();
                theme::inset_frame()
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width((ui.available_width() - 200.0).max(200.0));
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(c.name()).font(theme::heading(14.5)));
                                    match &info {
                                        Some(i) if i.installed() => {
                                            widgets::badge(
                                                ui,
                                                i.version.as_deref().unwrap_or("installed"),
                                                SUCCESS,
                                            );
                                            if !i.managed {
                                                widgets::badge(ui, "system", TEXT_MUTED).on_hover_text(
                                                    "Found on your PATH; EmberGrab uses it as-is.",
                                                );
                                            }
                                            if i.update_available() {
                                                widgets::badge(
                                                    ui,
                                                    &format!("update: {}", i.latest.as_deref().unwrap_or("")),
                                                    AMBER,
                                                );
                                            }
                                        }
                                        Some(i) if i.error.is_some() => {
                                            widgets::badge(ui, "not working", WARNING)
                                                .on_hover_text(i.error.clone().unwrap_or_default());
                                        }
                                        _ => {
                                            widgets::badge(ui, "not installed", WARNING);
                                        }
                                    }
                                });
                                ui.label(small_muted(format!("{} · {}", c.purpose(), c.licence())));
                                if let Some(p) = info.as_ref().and_then(|i| i.path.clone()) {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(p.display().to_string())
                                                .size(11.5)
                                                .color(theme::TEXT_FAINT),
                                        )
                                        .truncate(),
                                    );
                                }
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if let Some((ic, done, total)) = installing
                                    && ic == c
                                {
                                    ui.add(egui::Spinner::new().color(theme::ORANGE));
                                    let t = match total {
                                        Some(t) if t > 0 => format!("{:.0}%", done as f64 / t as f64 * 100.0),
                                        _ => "Installing…".into(),
                                    };
                                    ui.label(small_muted(t));
                                    return;
                                }
                                let label = match &info {
                                    Some(i) if i.installed() && i.update_available() => Some("Update"),
                                    Some(i) if i.installed() && i.managed => Some("Reinstall"),
                                    Some(i) if i.installed() => None,
                                    _ => Some("Install"),
                                };
                                if let Some(l) = label {
                                    let enabled = !busy && !downloads_running;
                                    let r = ui.add_enabled(
                                        enabled,
                                        egui::Button::new(format!("{}  {l}", ph::DOWNLOAD_SIMPLE)),
                                    );
                                    let r = if downloads_running {
                                        r.on_disabled_hover_text("Wait for running downloads to finish")
                                    } else {
                                        r
                                    };
                                    if r.clicked() {
                                        install = Some(c);
                                    }
                                }
                            });
                        });
                    });
                ui.add_space(6.0);
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(format!("{}  Check for updates", ph::ARROWS_CLOCKWISE)),
                    )
                    .clicked()
                {
                    refresh = true;
                }
                if widgets::button(ui, ph::FOLDER_OPEN, "Open components folder").clicked() {
                    crate::app::open_path(&self.paths.tools_dir);
                }
            });
        });
        if let Some(c) = install {
            self.install_components(vec![c]);
        }
        if refresh {
            self.send(Command::RefreshComponents { check_latest: true });
        }
    }

    pub fn about_section(&mut self, ui: &mut Ui) {
        let logs: PathBuf = self.paths.logs_dir.clone();
        let data: PathBuf = self.paths.data_dir.clone();
        section(ui, ph::INFO, "About", |ui| {
            ui.label(
                RichText::new(format!("EmberGrab {}", env!("CARGO_PKG_VERSION"))).font(theme::heading(15.0)),
            );
            ui.label(small_muted(
                "By Domin-Studio. Free and open source under the MIT or Apache-2.0 licence.",
            ));
            ui.add_space(6.0);
            ui.label(RichText::new("Use EmberGrab only for media you have the right to download. It does not bypass DRM, paywalls, logins or other access controls.").size(13.0).color(TEXT));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.hyperlink_to(
                    format!("{} Source code", ph::GITHUB_LOGO),
                    "https://github.com/Domin-Studio/EmberGrab",
                );
                ui.label(small_muted("·"));
                ui.hyperlink_to(
                    "Licences",
                    "https://github.com/Domin-Studio/EmberGrab/blob/main/LICENCES.md",
                );
                ui.label(small_muted("·"));
                ui.hyperlink_to(
                    "Supported sites",
                    "https://github.com/Domin-Studio/EmberGrab/blob/main/SUPPORTED-SOURCES.md",
                );
            });
            ui.add_space(6.0);
            if let Some(home) = embergrab_engine::paths::portable_home() {
                ui.label(small_muted(format!(
                    "Portable mode: settings, data and components are kept in {}",
                    home.display()
                )));
                ui.add_space(4.0);
            }
            self.update_row(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, ph::FILE_TEXT, "Open logs").clicked() {
                    crate::app::open_path(&logs);
                }
                if widgets::button(ui, ph::DATABASE, "Open data folder").clicked() {
                    crate::app::open_path(&data);
                }
            });
        });
    }

    /// "Check for updates" button and the result of the last check.
    fn update_row(&mut self, ui: &mut Ui) {
        use embergrab_engine::AppUpdate;
        ui.horizontal(|ui| {
            let label = if self.app_update_checking {
                "Checking…"
            } else {
                "Check for updates"
            };
            if ui
                .add_enabled(
                    !self.app_update_checking,
                    egui::Button::new(format!("{} {label}", ph::ARROWS_CLOCKWISE)),
                )
                .clicked()
            {
                self.app_update_checking = true;
                self.send(Command::CheckAppUpdate);
            }
            match &self.app_update {
                Some(AppUpdate::Available { version, url }) => {
                    ui.label(
                        RichText::new(format!("EmberGrab {version} is available.")).color(theme::ORANGE),
                    );
                    ui.hyperlink_to("Download", url);
                }
                Some(AppUpdate::UpToDate) => {
                    ui.label(small_muted("You have the latest version."));
                }
                Some(AppUpdate::NoReleases) => {
                    ui.label(small_muted("No releases have been published yet."));
                }
                Some(AppUpdate::Failed(_)) => {
                    ui.label(small_muted("Couldn't reach GitHub."));
                }
                None => {}
            }
        });
    }
}
