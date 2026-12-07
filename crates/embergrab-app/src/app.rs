//! Application state, engine event handling and the window shell
//! (wordmark, tabs, footer, toasts).

use crate::theme::{self, AMBER, ERROR, INFO, SUCCESS, TEXT, TEXT_MUTED, WARNING};
use crate::widgets;
use eframe::egui::{self, Color32, CornerRadius, RichText, Sense, Stroke, Vec2};
use egui_phosphor::regular as ph;
use embergrab_core::errors::Failure;
use embergrab_core::media::Analysis;
use embergrab_core::planner::{self, OutputKind, Plan, PlanError, Selection};
use embergrab_core::settings::Settings;
use embergrab_engine::analyze::AnalysisResult;
use embergrab_engine::job::{JobId, JobSnapshot, JobState};
use embergrab_engine::paths::AppPaths;
use embergrab_engine::store::{HistoryEntry, HistoryFilter};
use embergrab_engine::tools::{Component, ComponentInfo};
use embergrab_engine::{Command, Engine, Event, Level};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Downloads,
    History,
    Settings,
    About,
}

pub struct Toast {
    pub level: Level,
    pub text: String,
    pub expires: f64,
}

pub enum CardState {
    Analysing,
    Failed(Failure),
    Ready(Box<AnalysisResult>),
}

/// One analysed (or analysing) link on the Home page.
pub struct Card {
    pub req: u64,
    pub input: String,
    pub state: CardState,
    pub selection: Selection,
    pub plan: Option<Result<Plan, PlanError>>,
    /// Playlist entry checkboxes (by position in `entries`).
    pub picked: Vec<bool>,
    pub show_auto_subs: bool,
    /// Set once the user has queued this card.
    pub queued: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Since {
    Any,
    Today,
    Week,
    Month,
}

pub struct HistoryView {
    pub text: String,
    pub source: Option<String>,
    pub since: Since,
    pub entries: Vec<HistoryEntry>,
    pub sources: Vec<String>,
    pub dirty: bool,
    pub confirm_clear: bool,
}

pub struct ConvertDialog {
    pub input: PathBuf,
    pub audio: bool,
    pub container: embergrab_core::media::Container,
    pub audio_format: embergrab_core::media::AudioFormat,
    pub kbps: u32,
}

pub struct App {
    pub engine: Engine,
    pub paths: AppPaths,
    pub ready: bool,
    pub page: Page,
    pub settings: Settings,
    pub jobs: Vec<JobSnapshot>,
    pub components: Vec<ComponentInfo>,
    pub components_loaded: bool,
    pub install_queue: VecDeque<Component>,
    pub installing: Option<(Component, u64, Option<u64>)>,
    /// Last result of the EmberGrab update check (None = not checked yet).
    pub app_update: Option<embergrab_engine::AppUpdate>,
    pub app_update_checking: bool,
    pub toasts: Vec<Toast>,
    pub cards: Vec<Card>,
    pub next_req: u64,
    pub url_input: String,
    pub history: HistoryView,
    /// Selected row in the downloads table.
    pub selected: Option<JobId>,
    pub input_changed_at: Option<f64>,
    pub last_submitted: String,
    pub clipboard_last: String,
    pub clipboard_next_check: f64,
    /// Playlist item picker open (for the current result).
    pub playlist_picker: bool,
    pub convert: Option<ConvertDialog>,
    pub speed_limit_text: String,
    pub sub_langs_text: String,
    pub logo: Option<egui::TextureHandle>,
    /// Links passed on the command line, analysed once the engine is ready.
    pub startup_links: Option<String>,
    titlebar_dark: bool,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        paths: AppPaths,
        startup_links: Option<String>,
    ) -> Result<Self, String> {
        theme::install_fonts(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || ctx.request_repaint());
        let engine = Engine::start(paths.clone(), wake).map_err(|e| e.to_string())?;
        let logo = crate::load_svg_texture(&cc.egui_ctx, "ember-mark", crate::MARK_SVG, 64);
        Ok(Self {
            engine,
            paths,
            ready: false,
            page: Page::Downloads,
            settings: Settings::default(),
            jobs: Vec::new(),
            components: Vec::new(),
            components_loaded: false,
            install_queue: VecDeque::new(),
            installing: None,
            app_update: None,
            app_update_checking: false,
            toasts: Vec::new(),
            cards: Vec::new(),
            next_req: 1,
            url_input: String::new(),
            history: HistoryView {
                text: String::new(),
                source: None,
                since: Since::Any,
                entries: Vec::new(),
                sources: Vec::new(),
                dirty: true,
                confirm_clear: false,
            },
            selected: None,
            input_changed_at: None,
            last_submitted: String::new(),
            clipboard_last: String::new(),
            clipboard_next_check: 0.0,
            playlist_picker: false,
            convert: None,
            speed_limit_text: String::new(),
            sub_langs_text: String::new(),
            logo,
            startup_links,
            titlebar_dark: false,
        })
    }

    pub fn send(&self, cmd: Command) {
        self.engine.send(cmd);
    }

    pub fn toast(&mut self, ctx: &egui::Context, level: Level, text: impl Into<String>) {
        let now = ctx.input(|i| i.time);
        let secs = match level {
            Level::Error => 9.0,
            Level::Warning => 7.0,
            _ => 4.5,
        };
        self.toasts.push(Toast {
            level,
            text: text.into(),
            expires: now + secs,
        });
        if self.toasts.len() > 5 {
            self.toasts.remove(0);
        }
    }

    // ------------------------------------------------------------------
    // Engine events
    // ------------------------------------------------------------------

    fn drain_events(&mut self, ctx: &egui::Context) {
        while let Some(ev) = self.engine.try_recv() {
            self.handle(ctx, ev);
        }
    }

    fn handle(&mut self, ctx: &egui::Context, ev: Event) {
        match ev {
            Event::Ready {
                jobs,
                settings,
                interrupted,
            } => {
                self.ready = true;
                self.jobs = jobs;
                self.set_settings_local(*settings);
                if let Some(text) = self.startup_links.take() {
                    // Don't let whatever is on the clipboard replace these links.
                    if let Ok(t) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
                        self.clipboard_last = t;
                    }
                    self.url_input = text.clone();
                    self.last_submitted = text.trim().to_string();
                    self.analyse_text(ctx, &text);
                }
                if interrupted > 0 {
                    let text = if self.settings.resume_on_startup {
                        format!("Resuming {interrupted} download(s) interrupted last time.")
                    } else {
                        format!(
                            "{interrupted} download(s) were interrupted last time and are paused in the queue."
                        )
                    };
                    self.toast(ctx, Level::Info, text);
                }
            }
            Event::Analysed { req, result } => self.on_analysed(ctx, req, result),
            Event::JobAdded(s) => {
                self.jobs.retain(|j| j.id != s.id);
                self.jobs.push(s);
                self.jobs.sort_by_key(|j| j.position);
            }
            Event::JobUpdated { id, status } => {
                if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
                    let finished_now = status.state.is_finished() && !j.status.state.is_finished();
                    j.status = status;
                    if finished_now {
                        self.history.dirty = true;
                        let title = j.spec.title.clone();
                        match j.status.state {
                            JobState::Completed => {
                                self.toast(ctx, Level::Success, format!("Finished: {title}"))
                            }
                            JobState::Failed => {
                                let msg = j
                                    .status
                                    .error
                                    .as_ref()
                                    .map(|e| e.user_message())
                                    .unwrap_or("Download failed.");
                                self.toast(ctx, Level::Error, format!("{title}: {msg}"));
                            }
                            _ => {}
                        }
                    }
                }
            }
            Event::JobRemoved(id) => self.jobs.retain(|j| j.id != id),
            Event::Reordered(order) => {
                let map: HashMap<JobId, i64> = order.into_iter().collect();
                for j in &mut self.jobs {
                    if let Some(p) = map.get(&j.id) {
                        j.position = *p;
                    }
                }
                self.jobs.sort_by_key(|j| j.position);
            }
            Event::Components(list) => {
                self.components = list;
                self.components_loaded = true;
                self.retry_after_setup(ctx);
            }
            Event::InstallProgress {
                component,
                downloaded,
                total,
            } => self.installing = Some((component, downloaded, total)),
            Event::InstallFinished { component, result } => {
                self.installing = None;
                match result {
                    Ok(()) => self.toast(ctx, Level::Success, format!("{} is ready.", component.name())),
                    Err(e) => {
                        self.install_queue.clear();
                        self.toast(
                            ctx,
                            Level::Error,
                            format!("{} couldn't be installed: {e}", component.name()),
                        );
                    }
                }
                self.next_install();
            }
            Event::Thumbnail { .. } => {}
            Event::History { entries, sources } => {
                self.history.entries = entries;
                self.history.sources = sources;
            }
            Event::Notice { level, text } => self.toast(ctx, level, text),
            Event::SettingsSaved(s) => self.set_settings_local(*s),
            Event::AppUpdate(u) => {
                let manual = self.app_update_checking;
                self.app_update_checking = false;
                match &u {
                    embergrab_engine::AppUpdate::Available { version, .. } => self.toast(
                        ctx,
                        Level::Info,
                        format!("EmberGrab {version} is available. See About for the download link."),
                    ),
                    embergrab_engine::AppUpdate::Failed(_) if manual => self.toast(
                        ctx,
                        Level::Warning,
                        "Couldn't check for updates. Try again later.".to_string(),
                    ),
                    _ => {}
                }
                self.app_update = Some(u);
            }
        }
    }

    /// A link that failed only because a component was missing is analysed
    /// again as soon as that component is installed (and setup has finished).
    fn retry_after_setup(&mut self, ctx: &egui::Context) {
        use embergrab_core::errors::ErrorKind;
        use embergrab_engine::tools::Component;
        if self.installing.is_some() || !self.install_queue.is_empty() {
            return;
        }
        let have = |c: Component| self.components.iter().any(|i| i.component == c && i.installed());
        let fixed = self.cards.iter().any(|card| match &card.state {
            CardState::Failed(f) => match f.kind {
                ErrorKind::MissingEngine => have(Component::YtDlp),
                ErrorKind::MissingFfmpeg => have(Component::Ffmpeg),
                ErrorKind::MissingJsRuntime => have(Component::Deno),
                _ => false,
            },
            _ => false,
        });
        if fixed {
            self.submit_field(ctx, true);
        }
    }

    fn set_settings_local(&mut self, s: Settings) {
        self.speed_limit_text = s.speed_limit.map(|b| (b / 1024).to_string()).unwrap_or_default();
        self.sub_langs_text = s.default_subtitle_langs.join(", ");
        self.settings = s;
    }

    pub fn save_settings(&mut self) {
        self.send(Command::SetSettings(Box::new(self.settings.clone())));
    }

    // ------------------------------------------------------------------
    // Analysis
    // ------------------------------------------------------------------

    /// Starts analysing every link in `text`. Returns how many were started.
    pub fn analyse_text(&mut self, ctx: &egui::Context, text: &str) -> usize {
        let (found, rejected) = embergrab_core::url_policy::extract_urls(text);
        if !rejected.is_empty() {
            self.toast(
                ctx,
                Level::Warning,
                format!(
                    "{} link(s) were ignored because they aren't web links.",
                    rejected.len()
                ),
            );
        }
        if found.is_empty() && rejected.is_empty() && !text.trim().is_empty() {
            self.toast(
                ctx,
                Level::Warning,
                "That doesn't look like a link. Paste an https:// address.",
            );
        }
        let mut started = 0;
        for url in found {
            if self.cards.iter().any(|c| c.input == url && !c.queued) {
                continue;
            }
            self.start_analysis(url, true);
            started += 1;
        }
        started
    }

    pub fn start_analysis(&mut self, input: String, single_item: bool) {
        let req = self.next_req;
        self.next_req += 1;
        self.send(Command::Analyse {
            req,
            input: input.clone(),
            single_item,
        });
        self.cards.insert(
            0,
            Card {
                req,
                input,
                state: CardState::Analysing,
                selection: self.settings.default_selection(),
                plan: None,
                picked: Vec::new(),
                show_auto_subs: false,
                queued: false,
            },
        );
    }

    fn on_analysed(&mut self, ctx: &egui::Context, req: u64, result: Result<Box<AnalysisResult>, Failure>) {
        let auto = self.settings.auto_download;
        let Some(card) = self.cards.iter_mut().find(|c| c.req == req) else {
            return; // dismissed while analysing
        };
        match result {
            Err(f) => card.state = CardState::Failed(f),
            Ok(r) => {
                match &r.analysis {
                    Analysis::Media(m) => {
                        // Adapt the defaults to what this media actually offers.
                        if !m.has_video() && card.selection.kind != OutputKind::Audio {
                            card.selection.kind = OutputKind::Audio;
                        }
                        let available: Vec<&str> = m.subtitles.iter().map(|s| s.lang.as_str()).collect();
                        card.selection
                            .subtitles
                            .langs
                            .retain(|l| available.contains(&l.as_str()));
                        card.plan = Some(planner::plan(m, &card.selection));
                    }
                    Analysis::Playlist(p) => card.picked = vec![true; p.entries.len()],
                }
                card.state = CardState::Ready(r);
            }
        }
        if auto {
            let idx = self.cards.iter().position(|c| c.req == req);
            if let Some(i) = idx
                && self.can_quick_queue(i)
            {
                self.queue_card(ctx, i, false);
            }
        }
    }

    fn can_quick_queue(&self, i: usize) -> bool {
        let c = &self.cards[i];
        matches!((&c.state, &c.plan), (CardState::Ready(r), Some(Ok(_))) if !r.in_queue && r.already_downloaded.is_none() && matches!(r.analysis, Analysis::Media(_)))
    }

    /// Adds the card's selection to the queue.
    pub fn queue_card(&mut self, ctx: &egui::Context, i: usize, paused: bool) {
        let settings = self.settings.clone();
        let card = &mut self.cards[i];
        let CardState::Ready(r) = &card.state else { return };
        let items = match &r.analysis {
            Analysis::Media(m) => match &card.plan {
                Some(Ok(plan)) => vec![embergrab_engine::analyze::media_job(
                    r,
                    m,
                    card.selection.clone(),
                    plan.clone(),
                    &settings,
                )],
                _ => return,
            },
            Analysis::Playlist(p) => {
                let indices: Vec<usize> = p
                    .entries
                    .iter()
                    .zip(&card.picked)
                    .filter(|(_, on)| **on)
                    .map(|(e, _)| e.index)
                    .collect();
                embergrab_engine::analyze::playlist_jobs(r, p, &indices, &card.selection, &settings)
            }
        };
        if items.is_empty() {
            self.toast(ctx, Level::Warning, "Nothing selected to download.");
            return;
        }
        let n = items.len();
        card.queued = true;
        self.send(Command::Enqueue { items, paused });
        let msg = if n == 1 {
            "Added to the queue.".to_string()
        } else {
            format!("Added {n} items to the queue.")
        };
        self.toast(ctx, Level::Info, msg);
    }

    // ------------------------------------------------------------------
    // Components
    // ------------------------------------------------------------------

    pub fn component(&self, c: Component) -> Option<&ComponentInfo> {
        self.components.iter().find(|i| i.component == c)
    }

    pub fn missing_components(&self) -> Vec<Component> {
        if !self.components_loaded {
            return Vec::new();
        }
        Component::ALL
            .into_iter()
            .filter(|c| !self.component(*c).is_some_and(|i| i.installed()))
            .collect()
    }

    pub fn install_components(&mut self, list: Vec<Component>) {
        for c in list {
            if !self.install_queue.contains(&c) && self.installing.is_none_or(|(i, _, _)| i != c) {
                self.install_queue.push_back(c);
            }
        }
        if self.installing.is_none() {
            self.next_install();
        }
    }

    fn next_install(&mut self) {
        if let Some(c) = self.install_queue.pop_front() {
            self.installing = Some((c, 0, None));
            self.send(Command::InstallComponent(c));
        }
    }

    pub fn install_busy(&self) -> bool {
        self.installing.is_some() || !self.install_queue.is_empty()
    }

    // ------------------------------------------------------------------
    // Counts for the sidebar
    // ------------------------------------------------------------------

    pub fn count(&self, f: impl Fn(JobState) -> bool) -> usize {
        self.jobs.iter().filter(|j| f(j.status.state)).count()
    }

    pub fn history_filter(&self) -> HistoryFilter {
        let now = jiff::ZonedDateTime::now();
        let secs = now.timestamp().as_second();
        let since = match self.history.since {
            Since::Any => None,
            Since::Today => now.start_of_day().ok().map(|d| d.timestamp().as_second()),
            Since::Week => Some(secs - 7 * 86_400),
            Since::Month => Some(secs - 30 * 86_400),
        };
        HistoryFilter {
            text: self.history.text.trim().to_string(),
            source: self.history.source.clone(),
            since,
            limit: 500,
        }
    }

    // ------------------------------------------------------------------
    // Shell
    // ------------------------------------------------------------------

    /// Centred wordmark: flame + "Ember" + "Grab".
    fn header(&self, ui: &mut egui::Ui) {
        let light = egui::FontId::new(54.0, theme::light());
        let p = ui.painter();
        let g1 = p.layout_no_wrap("Ember".into(), light.clone(), theme::WORDMARK);
        let g2 = p.layout_no_wrap("Grab".into(), light, theme::ORANGE);
        let icon = 52.0;
        let gap = 10.0;
        let w = icon + gap + g1.size().x + g2.size().x;
        let h = g1.size().y.max(icon);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h + 8.0), Sense::hover());
        let left = rect.center().x - w / 2.0;
        let cy = rect.center().y;
        if let Some(logo) = &self.logo {
            let r = egui::Rect::from_min_size(egui::pos2(left, cy - icon / 2.0 - 2.0), Vec2::splat(icon));
            egui::Image::new(logo).paint_at(ui, r);
        }
        let x = left + icon + gap;
        let y = cy - g1.size().y / 2.0;
        let w1 = g1.size().x;
        ui.painter().galley(egui::pos2(x, y), g1, theme::WORDMARK);
        ui.painter().galley(egui::pos2(x + w1, y), g2, theme::ORANGE);
    }

    /// Classic tabs sitting on top of the content panel. Returns the selected tab's rect.
    fn tabs(&mut self, ui: &mut egui::Ui) -> egui::Rect {
        let tabs = [
            (Page::Downloads, "Downloads"),
            (Page::History, "History"),
            (Page::Settings, "Settings"),
            (Page::About, "About"),
        ];
        let mut selected_rect = egui::Rect::NOTHING;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (page, label) in tabs {
                let selected = self.page == page;
                let font = egui::FontId::proportional(15.0);
                let g = ui.painter().layout_no_wrap(label.to_string(), font, TEXT);
                let size = Vec2::new(g.size().x + 26.0, 32.0);
                let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                let body = if selected {
                    rect
                } else {
                    rect.with_min_y(rect.top() + 3.0)
                };
                let radius = CornerRadius {
                    nw: 5,
                    ne: 5,
                    sw: 0,
                    se: 0,
                };
                let fill = if selected {
                    theme::SURFACE
                } else if resp.hovered() {
                    theme::SURFACE_HOVER
                } else {
                    theme::TAB_IDLE
                };
                let p = ui.painter();
                p.rect_filled(body, radius, fill);
                p.rect_stroke(
                    body,
                    radius,
                    Stroke::new(1.0, theme::BORDER_STRONG),
                    egui::StrokeKind::Inside,
                );
                if selected {
                    // Our touch: a thin flame line along the top of the active tab.
                    let line = egui::Rect::from_min_size(
                        body.left_top() + Vec2::new(1.0, 0.0),
                        Vec2::new(body.width() - 2.0, 2.5),
                    );
                    widgets::paint_flame_rect(p, line);
                    selected_rect = body;
                }
                let color = if selected { TEXT } else { TEXT_MUTED };
                p.galley_with_override_text_color(body.center() - g.size() / 2.0, g, color);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !selected {
                    self.page = page;
                    if page == Page::History {
                        self.history.dirty = true;
                    }
                }
            }
        });
        selected_rect
    }

    /// Version and project link, centred (both ways) in the strip under the panel.
    fn footer(&self, ui: &mut egui::Ui, strip: egui::Rect) {
        let font = egui::FontId::proportional(13.5);
        let version = format!("EmberGrab {}", env!("CARGO_PKG_VERSION"));
        let link = "github.com/Domin-Studio/EmberGrab";
        let sep = "  |  ";
        let p = ui.painter();
        let g1 = p.layout_no_wrap(version, font.clone(), TEXT_MUTED);
        let g2 = p.layout_no_wrap(sep.into(), font.clone(), theme::TEXT_FAINT);
        let g3 = p.layout_no_wrap(link.into(), font, TEXT_MUTED);
        let total = g1.size().x + g2.size().x + g3.size().x;
        let h = g1.size().y;
        let mut x = strip.center().x - total / 2.0;
        let y = strip.center().y - h / 2.0;
        let (w1, w2) = (g1.size().x, g2.size().x);
        p.galley(egui::pos2(x, y), g1, TEXT_MUTED);
        x += w1;
        p.galley(egui::pos2(x, y), g2, theme::TEXT_FAINT);
        x += w2;
        let link_rect = egui::Rect::from_min_size(egui::pos2(x, y), g3.size());
        let resp = ui
            .interact(link_rect, ui.scope_id().with("footer-link"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("https://github.com/Domin-Studio/EmberGrab");
        let color = if resp.hovered() { theme::ORANGE } else { TEXT_MUTED };
        ui.painter()
            .galley_with_override_text_color(link_rect.min, g3, color);
        if resp.clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(
                "https://github.com/Domin-Studio/EmberGrab",
            ));
        }
    }

    /// The text in the link field was changed (typed or pasted).
    pub fn input_changed(&mut self, now: f64) {
        self.input_changed_at = Some(now);
    }

    /// Analyses the link field, replacing any result that hasn't been downloaded.
    pub fn submit_field(&mut self, ctx: &egui::Context, force: bool) {
        let text = self.url_input.trim().to_string();
        if text.is_empty() || (!force && text == self.last_submitted) {
            return;
        }
        self.last_submitted = text.clone();
        for c in self.cards.drain(..) {
            if matches!(c.state, CardState::Analysing) {
                self.engine.send(Command::CancelAnalysis { req: c.req });
            }
        }
        self.analyse_text(ctx, &text);
    }

    /// Picks up links copied to the clipboard (checked while the window has focus).
    fn watch_clipboard(&mut self, ctx: &egui::Context) {
        if !self.settings.watch_clipboard || !ctx.input(|i| i.viewport().focused.unwrap_or(false)) {
            return;
        }
        let now = ctx.input(|i| i.time);
        if now < self.clipboard_next_check {
            return;
        }
        self.clipboard_next_check = now + 1.0;
        let Ok(mut cb) = arboard::Clipboard::new() else {
            return;
        };
        let Ok(text) = cb.get_text() else { return };
        if text == self.clipboard_last || text.len() > 8_000 {
            return;
        }
        self.clipboard_last = text.clone();
        let (found, _) = embergrab_core::url_policy::extract_urls(&text);
        // Only react to links EmberGrab knows how to download (supported sites and
        // direct media), so ordinary copied web pages are never contacted.
        let found: Vec<String> = found
            .into_iter()
            .filter(|u| {
                url::Url::parse(u).is_ok_and(|u| {
                    !matches!(
                        embergrab_core::sources::identify(&u),
                        embergrab_core::sources::SourceMatch::Generic
                    )
                })
            })
            .collect();
        if found.is_empty() || self.cards.iter().any(|c| found.contains(&c.input)) {
            return;
        }
        if self.jobs.iter().any(|j| found.contains(&j.spec.url)) && found.len() == 1 {
            return; // just downloaded / copied from our own table
        }
        self.url_input = found.join(" ");
        self.page = Page::Downloads;
        self.submit_field(ctx, false);
    }

    fn toasts_ui(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.toasts.retain(|t| t.expires > now);
        if self.toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        let mut dismiss = None;
        egui::Area::new(egui::Id::unique("toasts"))
            .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-18.0, -18.0))
            .order(egui::Order::Foreground)
            .interactable(true)
            .show(ctx, |ui| {
                ui.set_max_width(380.0);
                for (i, t) in self.toasts.iter().enumerate().rev() {
                    let (color, icon) = level_style(t.level);
                    egui::Frame::new()
                        .fill(theme::SURFACE_RAISED)
                        .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(12, 10))
                        .shadow(egui::Shadow {
                            offset: [0, 6],
                            blur: 18,
                            spread: 0,
                            color: Color32::from_black_alpha(35),
                        })
                        .show(ui, |ui| {
                            ui.set_width(356.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(icon).color(color).size(17.0));
                                ui.add(
                                    egui::Label::new(RichText::new(&t.text).color(TEXT).size(13.5)).wrap(),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(ph::X).size(12.0).color(TEXT_MUTED),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        dismiss = Some(i);
                                    }
                                });
                            });
                        });
                    ui.add_space(6.0);
                }
            });
        if let Some(i) = dismiss {
            self.toasts.remove(i);
        }
    }

    fn handle_drops(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        let mut text = String::new();
        for f in dropped {
            let path = f.path();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            match ext.as_str() {
                // Internet shortcuts and plain link lists.
                "url" | "txt" | "webloc" => match std::fs::metadata(path) {
                    Ok(m) if m.len() <= 1024 * 1024 => {
                        if let Ok(s) = std::fs::read_to_string(path) {
                            for line in s.lines() {
                                text.push_str(line.strip_prefix("URL=").unwrap_or(line));
                                text.push('\n');
                            }
                        }
                    }
                    _ => self.toast(ctx, Level::Warning, "That file is too large to be a link list."),
                },
                e if embergrab_core::media::is_media_extension(e) => {
                    self.open_convert(path.to_path_buf());
                }
                _ => self.toast(
                    ctx,
                    Level::Warning,
                    "Drop a link, a .url shortcut, a .txt list of links, or a media file to convert.",
                ),
            }
        }
        if !text.is_empty() {
            self.url_input = text.split_whitespace().collect::<Vec<_>>().join(" ");
            self.page = Page::Downloads;
            self.submit_field(ctx, true);
        }
    }

    pub fn open_convert(&mut self, input: PathBuf) {
        let ext = input
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_string();
        let audio = embergrab_core::media::AudioFormat::from_ext(&ext).is_some();
        self.convert = Some(ConvertDialog {
            input,
            audio,
            container: embergrab_core::media::Container::Mp4,
            audio_format: embergrab_core::media::AudioFormat::Mp3,
            kbps: self.settings.default_audio_kbps,
        });
    }
}

pub fn level_style(level: Level) -> (Color32, &'static str) {
    match level {
        Level::Info => (INFO, ph::INFO),
        Level::Success => (SUCCESS, ph::CHECK_CIRCLE),
        Level::Warning => (WARNING, ph::WARNING),
        Level::Error => (ERROR, ph::WARNING_OCTAGON),
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.titlebar_dark {
            // Light window title bar to match the app (needs the window to exist).
            ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Light));
            self.titlebar_dark = true;
        }
        self.drain_events(ctx);
        self.handle_drops(ctx);
        if self.ready {
            self.watch_clipboard(ctx);
            // Analyse a typed/pasted link once the user pauses briefly.
            let now = ctx.input(|i| i.time);
            if let Some(t) = self.input_changed_at {
                if now - t > 0.6 {
                    self.input_changed_at = None;
                    if !embergrab_core::url_policy::extract_urls(&self.url_input)
                        .0
                        .is_empty()
                    {
                        self.submit_field(ctx, false);
                    }
                } else {
                    ctx.request_repaint_after(std::time::Duration::from_millis(150));
                }
            }
        }
        if self.history.dirty && self.page == Page::History {
            self.history.dirty = false;
            self.send(Command::QueryHistory(self.history_filter()));
        }
        // Keep progress (speed/ETA) fresh while something is running.
        if self.jobs.iter().any(|j| j.status.state.is_active()) || self.installing.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin {
                left: 12,
                right: 12,
                top: 14,
                bottom: 0,
            }))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                self.header(ui);
                ui.add_space(14.0);
                let tab_rect = self.tabs(ui);
                let footer_h = 38.0;
                let panel_h = (ui.available_height() - footer_h).max(200.0);
                let (panel_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), panel_h), Sense::hover());
                ui.painter()
                    .rect_filled(panel_rect, CornerRadius::same(4), theme::SURFACE);
                ui.painter().rect_stroke(
                    panel_rect,
                    CornerRadius::same(4),
                    Stroke::new(1.0, theme::BORDER_STRONG),
                    egui::StrokeKind::Inside,
                );
                // Join the selected tab to the panel.
                if tab_rect.is_positive() {
                    let gap = egui::Rect::from_min_max(
                        egui::pos2(tab_rect.left() + 1.0, panel_rect.top() - 1.0),
                        egui::pos2(tab_rect.right() - 1.0, panel_rect.top() + 1.5),
                    );
                    ui.painter().rect_filled(gap, CornerRadius::ZERO, theme::SURFACE);
                }
                let inner = panel_rect.shrink(12.0);
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(inner)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        if !self.ready {
                            ui.centered_and_justified(|ui| {
                                ui.add(egui::Spinner::new().size(26.0).color(theme::ORANGE));
                            });
                            return;
                        }
                        match self.page {
                            Page::Downloads => self.downloads_tab(ui),
                            Page::History => self.history_page(ui),
                            Page::Settings => self.settings_page(ui),
                            Page::About => self.about_page(ui),
                        }
                    },
                );
                // Measured from the panel itself, so the panel content can't shift it.
                let footer = egui::Rect::from_min_max(
                    egui::pos2(panel_rect.left(), panel_rect.bottom()),
                    egui::pos2(panel_rect.right(), panel_rect.bottom() + footer_h),
                );
                self.footer(ui, footer);
            });

        self.convert_dialog(&ctx);
        self.toasts_ui(&ctx);

        // Drop overlay.
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let screen = ctx.content_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("drop"),
            ));
            painter.rect_filled(screen, CornerRadius::ZERO, Color32::from_white_alpha(215));
            let inner = screen.shrink(28.0);
            painter.rect_stroke(
                inner,
                CornerRadius::same(18),
                Stroke::new(2.0, theme::ORANGE),
                egui::StrokeKind::Inside,
            );
            painter.text(
                inner.center() - Vec2::new(0.0, 18.0),
                egui::Align2::CENTER_CENTER,
                ph::DOWNLOAD_SIMPLE,
                egui::FontId::proportional(44.0),
                AMBER,
            );
            painter.text(
                inner.center() + Vec2::new(0.0, 30.0),
                egui::Align2::CENTER_CENTER,
                "Drop links, a .url shortcut or a media file",
                theme::heading(18.0),
                TEXT,
            );
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.engine.shutdown();
    }
}

/// Opens a file with its default application.
pub fn open_path(path: &std::path::Path) {
    if let Err(e) = std::process::Command::new("explorer").arg(path).spawn() {
        tracing::warn!("could not open {}: {e}", path.display());
    }
}

/// Opens Explorer with the file selected (or the folder itself).
pub fn reveal_path(path: &std::path::Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("explorer");
        if path.is_file() {
            // Windows paths can't contain quotes, so this quoting is safe.
            cmd.raw_arg(format!("/select,\"{}\"", path.display()));
        } else {
            cmd.arg(path);
        }
        if let Err(e) = cmd.spawn() {
            tracing::warn!("could not open Explorer: {e}");
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

/// A Unix timestamp as local date/time text (empty if out of range).
pub fn local_time(ts: i64, format: &str) -> String {
    jiff::Timestamp::from_second(ts)
        .map(|t| {
            t.to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime(format)
                .to_string()
        })
        .unwrap_or_default()
}
