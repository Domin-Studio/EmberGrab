//! History: every finished download, searchable and filterable.

use crate::app::{App, Since};
use crate::theme::{self, ERROR, SUCCESS, TEXT, TEXT_MUTED};
use crate::widgets::{self, chip, icon_button, small_muted};
use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as ph;
use embergrab_core::units::format_bytes;
use embergrab_engine::Command;

impl App {
    pub fn history_page(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(widgets::muted(
                    "Everything you've downloaded. Stored only on this computer.",
                ));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !self.history.entries.is_empty()
                    && widgets::button(ui, ph::TRASH, "Clear history").clicked()
                {
                    self.history.confirm_clear = true;
                }
            });
        });
        ui.add_space(12.0);

        // Filters
        let mut dirty = false;
        ui.horizontal(|ui| {
            theme::inset_frame()
                .inner_margin(egui::Margin::symmetric(8, 2))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(ph::MAGNIFYING_GLASS).color(TEXT_MUTED));
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut self.history.text)
                                .hint_text("Search titles and links")
                                .desired_width(260.0)
                                .frame(egui::Frame::NONE),
                        );
                        if r.changed() {
                            dirty = true;
                        }
                    });
                });
            let src = self
                .history
                .source
                .clone()
                .unwrap_or_else(|| "All sources".into());
            egui::ComboBox::from_id_salt("hist-src")
                .selected_text(src)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(self.history.source.is_none(), "All sources")
                        .clicked()
                    {
                        self.history.source = None;
                        dirty = true;
                    }
                    for s in self.history.sources.clone() {
                        if ui
                            .selectable_label(self.history.source.as_deref() == Some(&s), &s)
                            .clicked()
                        {
                            self.history.source = Some(s);
                            dirty = true;
                        }
                    }
                });
            for (s, label) in [
                (Since::Any, "Any time"),
                (Since::Today, "Today"),
                (Since::Week, "7 days"),
                (Since::Month, "30 days"),
            ] {
                if chip(ui, self.history.since == s, label).clicked() {
                    self.history.since = s;
                    dirty = true;
                }
            }
        });
        if dirty {
            self.history.dirty = true;
        }
        ui.add_space(10.0);

        if self.history.entries.is_empty() {
            let filtered = !self.history.text.is_empty()
                || self.history.source.is_some()
                || self.history.since != Since::Any;
            if filtered {
                widgets::empty_state(
                    ui,
                    ph::MAGNIFYING_GLASS,
                    "No matches",
                    "Try a different search or filter.",
                );
            } else {
                widgets::empty_state(
                    ui,
                    ph::CLOCK_COUNTER_CLOCKWISE,
                    "No history yet",
                    "Finished downloads are listed here.",
                );
            }
        } else {
            ui.label(small_muted(format!(
                "{} item(s){}",
                self.history.entries.len(),
                if self.history.entries.len() >= 500 {
                    " (showing the newest 500)"
                } else {
                    ""
                }
            )));
            ui.add_space(4.0);
            let mut delete = None;
            let entries = self.history.entries.clone();
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for e in &entries {
                        theme::card_frame()
                            .inner_margin(egui::Margin::symmetric(14, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let ok = e.status == "completed";
                                    ui.label(
                                        RichText::new(if ok { ph::CHECK_CIRCLE } else { ph::WARNING_CIRCLE })
                                            .size(18.0)
                                            .color(if ok { SUCCESS } else { ERROR }),
                                    );
                                    ui.vertical(|ui| {
                                        ui.set_width((ui.available_width() - 150.0).max(160.0));
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&e.title)
                                                    .color(TEXT)
                                                    .font(theme::heading(14.0)),
                                            )
                                            .truncate(),
                                        );
                                        let when = chrono::DateTime::from_timestamp(e.finished_at, 0)
                                            .map(|d| {
                                                d.with_timezone(&chrono::Local)
                                                    .format("%d %b %Y, %H:%M")
                                                    .to_string()
                                            })
                                            .unwrap_or_default();
                                        let mut meta = vec![e.source.clone(), e.format.clone(), when];
                                        if let Some(s) = e.file_size {
                                            meta.push(format_bytes(s));
                                        }
                                        ui.add(egui::Label::new(small_muted(meta.join("  ·  "))).truncate());
                                        if let Some(err) = &e.error {
                                            ui.label(RichText::new(err).size(12.0).color(ERROR));
                                        }
                                    });
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 2.0;
                                        if icon_button(ui, ph::TRASH, "Remove from history (keeps the file)")
                                            .clicked()
                                        {
                                            delete = Some(e.id);
                                        }
                                        if icon_button(ui, ph::COPY, "Copy link").clicked() {
                                            ui.ctx().copy_text(e.url.clone());
                                        }
                                        if let Some(p) = &e.file_path {
                                            let exists = p.exists();
                                            if ui
                                                .add_enabled(
                                                    exists,
                                                    egui::Button::new(
                                                        RichText::new(ph::FOLDER_OPEN).size(16.0),
                                                    )
                                                    .frame_when_inactive(false)
                                                    .min_size(egui::Vec2::splat(30.0)),
                                                )
                                                .on_hover_text("Show in folder")
                                                .on_disabled_hover_text("The file has been moved or deleted")
                                                .clicked()
                                            {
                                                crate::app::reveal_path(p);
                                            }
                                            if exists && icon_button(ui, ph::PLAY_CIRCLE, "Open").clicked() {
                                                crate::app::open_path(p);
                                            }
                                        }
                                    });
                                });
                            });
                        ui.add_space(6.0);
                    }
                });
            if let Some(id) = delete {
                self.send(Command::DeleteHistory(id));
                self.history.entries.retain(|e| e.id != id);
            }
        }

        if self.history.confirm_clear {
            let ctx = ui.ctx().clone();
            let r = egui::Modal::new(egui::Id::unique("clear-history")).show(&ctx, |ui| {
                ui.set_width(380.0);
                ui.label(RichText::new("Clear all history?").font(theme::heading(18.0)));
                ui.add_space(4.0);
                ui.label(widgets::muted(
                    "This removes the list of past downloads. Your downloaded files are not deleted.",
                ));
                ui.add_space(12.0);
                let mut out = None;
                ui.horizontal(|ui| {
                    if widgets::primary_button(ui, ph::TRASH, "Clear history", true).clicked() {
                        out = Some(true);
                    }
                    if widgets::button(ui, "", "Cancel").clicked() {
                        out = Some(false);
                    }
                });
                out
            });
            match r.inner {
                Some(true) => {
                    self.send(Command::ClearHistory);
                    self.history.entries.clear();
                    self.history.sources.clear();
                    self.history.confirm_clear = false;
                }
                Some(false) => self.history.confirm_clear = false,
                None if r.should_close() => self.history.confirm_clear = false,
                None => {}
            }
        }
    }
}
