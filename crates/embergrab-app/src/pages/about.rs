//! About tab.

use crate::app::App;
use crate::theme::{self, TEXT, TEXT_MUTED};
use crate::widgets::small_muted;
use eframe::egui::{self, RichText, Ui};
use embergrab_engine::tools::Component;

impl App {
    pub fn about_page(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(760.0);
                ui.label(
                    RichText::new("Download videos and audio from the web — simply.")
                        .font(theme::heading(17.0))
                        .color(TEXT),
                );
                ui.add_space(4.0);
                ui.label(RichText::new(
                "Paste a link, pick the format and quality, and EmberGrab does the rest. It copies streams \
                 without re-encoding whenever it can, tells you before anything is converted, resumes \
                 interrupted downloads and checks every finished file.",
            ).color(TEXT_MUTED));
                ui.add_space(12.0);
                self.about_section(ui);
                ui.label(RichText::new("Components").font(theme::heading(15.0)));
                ui.add_space(4.0);
                for c in Component::ALL {
                    let v = self
                        .component(c)
                        .and_then(|i| i.version.clone())
                        .unwrap_or_else(|| "not installed".into());
                    ui.label(small_muted(format!(
                        "{} {v} — {} ({})",
                        c.name(),
                        c.purpose(),
                        c.licence()
                    )));
                }
                ui.add_space(8.0);
                ui.label(small_muted(
                    "No telemetry, no accounts, no ads. Everything stays on this computer.",
                ));
            });
    }
}
