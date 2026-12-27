use super::*;
use egui::{vec2, Align, Key, Layout, Modifiers, Rect, Sense};

#[derive(Default)]
pub(super) struct Workspace {
    compact: bool,
    palette: Option<String>,
    cursor: usize,
    pub host_tab: bool,
    pub show_test: bool,
    pub table_filter: String,
    pub alerts_only: bool,
    pub running_only: bool,
    pub drilling: Option<usize>,
    pub refresh_host_after_busy: bool,
    pub incident_index: usize,
    pub show_gaps: bool,
    pub previous_sql: Option<(String, String)>,
}

#[derive(Clone)]
enum Destination {
    Page(usize),
    Profile(Profile),
    Database(String),
    Table(String, String),
    Account(Account),
    Process(u64),
    Locks,
    Variable(String),
}

struct Match {
    label: String,
    category: &'static str,
    destination: Destination,
}

pub(super) fn endpoint(profile: &Profile) -> String {
    safe_text(&match &profile.transport {
        Transport::Tcp { host, port } => format!("{}@{host}:{port}", profile.user),
        Transport::Unix { path } => format!("{} · {path}", profile.user),
    })
}

impl Harbor {
    fn results(&self, query: &str) -> Vec<Match> {
        let mut items = Vec::new();
        let mut add = |label: String, category, destination, terms: &[&str]| {
            if matches_filter(query, &[&label, category]) || matches_filter(query, terms) {
                items.push(Match {
                    label,
                    category,
                    destination,
                });
            }
        };
        for page in NAV {
            add(
                PAGES[page].into(),
                "Stránka",
                Destination::Page(page),
                &[page_subtitle(page)],
            );
        }
        add(
            "Transakce a zámky".into(),
            "Diagnostika",
            Destination::Locks,
            &["locks", "blokování"],
        );
        for profile in &self.settings.profiles {
            add(
                profile.name.clone(),
                "Profil",
                Destination::Profile(profile.clone()),
                &[&endpoint(profile)],
            );
        }
        if !query.trim().is_empty() {
            if let Some(snapshot) = &self.session.snapshot {
                for db in &snapshot.databases {
                    add(
                        db.name.clone(),
                        "Databáze",
                        Destination::Database(db.name.clone()),
                        &[],
                    );
                }
                if let Some(db) = &self.session.database {
                    for table in &db.tables {
                        add(
                            format!("{}.{}", db.name, table.name),
                            "Tabulka",
                            Destination::Table(db.name.clone(), table.name.clone()),
                            &[],
                        );
                    }
                }
                for account in &snapshot.accounts {
                    add(
                        account.label(),
                        "Účet",
                        Destination::Account(account.clone()),
                        &[],
                    );
                }
                for proc in snapshot
                    .processes
                    .iter()
                    .filter(|x| x.id != snapshot.source)
                {
                    add(
                        format!("#{}  {} · {}", proc.id, proc.user, proc.command),
                        "Spojení",
                        Destination::Process(proc.id),
                        &[&proc.database, &proc.state, &proc.query],
                    );
                }
                for v in self.session.variables.iter().flatten() {
                    add(
                        v.name.clone(),
                        "Proměnná",
                        Destination::Variable(v.name.clone()),
                        &[&v.comment],
                    );
                }
            }
        }
        let query = query.trim().to_lowercase();
        items.sort_by_key(|item| !item.label.to_lowercase().starts_with(&query));
        items
    }

    pub(super) fn select_database(&mut self, name: String) {
        self.workspace.table_filter.clear();
        self.selected_table = None;
        self.session.request(Operation::Tables(name.clone()));
        self.selected_db = Some(name);
    }

    pub(super) fn open_database(&mut self, name: String) {
        self.page = DATABASES;
        self.filters[DATABASES].clear();
        self.system |= Database::system_name(&name);
        self.select_database(name);
    }

    pub(super) fn open_thread(&mut self, thread: Option<u64>, locks: bool) {
        self.page = PROCESSES;
        self.filters[PROCESSES].clear();
        self.workspace.running_only = false;
        self.long_only = false;
        self.locks_view = locks;
        self.locks_requested = None;
        self.selected_trx = thread;
        self.selected_process = self
            .session
            .snapshot
            .as_ref()
            .and_then(|s| s.processes.iter().find(|x| Some(x.id) == thread).cloned());
    }

    fn go(&mut self, destination: Destination) {
        match destination {
            Destination::Page(page) => self.page = page,
            Destination::Locks => self.open_thread(None, true),
            Destination::Process(id) => self.open_thread(Some(id), false),
            Destination::Profile(profile) => {
                self.page = CONNECTION;
                self.filters[CONNECTION].clear();
                self.load_profile(profile);
            }
            Destination::Database(name) => self.open_database(name),
            Destination::Table(database, table) => {
                self.open_database(database.clone());
                self.selected_table = Some(table.clone());
                self.session.request(Operation::Table { database, table });
            }
            Destination::Account(account) => {
                self.page = ACCOUNTS;
                self.filters[ACCOUNTS].clear();
                self.drop_account_drafts();
                self.selected_account = Some(account.clone());
                self.session.request(Operation::Grants(account));
            }
            Destination::Variable(name) => {
                self.page = VARIABLES;
                self.filters[VARIABLES].clear();
                self.changed_only = false;
                self.key_only = false;
                self.selected_variable = Some(name);
            }
        }
    }

    pub(super) fn refresh_page(&mut self) {
        if self.page == BACKUPS {
            self.reload_backups();
            return;
        }
        if self.page == SERVICE {
            self.workspace.refresh_host_after_busy = self.session.host_busy();
            self.session.host_status = None;
            self.session.host_logs = None;
            self.session.host_config = None;
            self.session.host_error = None;
            return;
        }
        if self.session.snapshot.is_none() {
            return;
        }
        let op = match self.page {
            VARIABLES => Operation::Variables,
            HEALTH => Operation::Health,
            REPLICATION => Operation::Replication,
            PERFORMANCE => {
                self.session.host_slow_log = None;
                Operation::Performance
            }
            _ => Operation::Refresh,
        };
        self.session.request(op);
        match self.page {
            PROCESSES if self.locks_view => self.locks_requested = None,
            DATABASES => {
                if let Some(database) = self.selected_db.clone() {
                    self.session.request(Operation::Tables(database.clone()));
                    if let Some(table) = self.selected_table.clone() {
                        self.session.request(Operation::Table { database, table });
                    }
                }
            }
            ACCOUNTS => {
                if let Some(account) = self.selected_account.clone() {
                    self.session.request(Operation::Grants(account));
                }
            }
            _ => (),
        }
    }

    pub(super) fn dialog_open(&self) -> bool {
        self.confirmation.is_some()
            || self.ask.is_some()
            || self.delete_profile.is_some()
            || self.draft.is_some()
            || self.privilege_editor.is_some()
            || self.properties_editor.is_some()
            || self.restore_open
            || self.backup_form_open
            || self.config_variable.is_some()
            || self.schedule_open
            || self.workspace.palette.is_some()
    }

    fn open_palette(&mut self) {
        self.workspace.cursor = 0;
        self.workspace.palette = Some(String::new());
    }

    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.dialog_open() {
            return;
        }
        let key = |m, k| ctx.input_mut(|i| i.consume_key(m, k));
        if key(Modifiers::COMMAND, Key::K) || key(Modifiers::NONE, Key::F1) {
            self.open_palette();
        } else if key(Modifiers::NONE, Key::F5) {
            self.refresh_page();
        } else if key(Modifiers::NONE, Key::F3) {
            self.page = CONNECTION;
        } else if key(Modifiers::COMMAND, Key::F) {
            if matches!(
                self.page,
                DATABASES
                    | ACCOUNTS
                    | VARIABLES
                    | PROCESSES
                    | CONNECTION
                    | PERFORMANCE
                    | SERVICE
                    | HEALTH
                    | BACKUPS
                    | CONSOLE
                    | REPLICATION
                    | COMPARE
            ) {
                ctx.memory_mut(|m| m.request_focus(egui::Id::new("page-filter")));
            } else {
                self.open_palette();
            }
        } else {
            for (number, page) in [
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
                Key::Num7,
                Key::Num8,
                Key::Num9,
                Key::Num0,
            ]
            .into_iter()
            .enumerate()
            {
                if key(Modifiers::ALT, page) {
                    self.page = number;
                }
            }
        }
    }

    pub(super) fn quick_switch(&mut self, ctx: &egui::Context, p: Palette) {
        let Some(mut query) = self.workspace.palette.take() else {
            return;
        };
        let mut choice = None;
        let modal = egui::Modal::new("quick-switch".into()).frame(panel_frame(p).inner_margin(18.)).show(ctx, |ui| {
            ui.set_width(540.);
            ui.heading("Rychlý přechod");
            let down = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
            let up = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp));
            let enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            let response = ui.add(egui::TextEdit::singleline(&mut query).desired_width(f32::INFINITY).margin(10.).hint_text("Stránky, profily, načtené objekty nebo #ID spojení…"));
            response.request_focus();
            if response.changed() {
                self.workspace.cursor = 0;
            }
            let matches = self.results(&query);
            let cursor = &mut self.workspace.cursor;
            *cursor = (*cursor + usize::from(down)).saturating_sub(usize::from(up)).min(matches.len().saturating_sub(1));
            let mut scroll = egui::ScrollArea::vertical().max_height(320.).auto_shrink([false, false]);
            if response.changed() {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            scroll.show_rows(ui, 32., matches.len(), |ui, range| {
                for i in range {
                    let item = &matches[i];
                    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
                    if i == *cursor || response.hovered() {
                        ui.painter().rect_filled(r, 6., p.highlight());
                    }
                    if i == *cursor && (up || down) {
                        response.scroll_to_me(None);
                    }
                    let mut label = r.shrink2(vec2(10., 0.));
                    label.max.x -= 104.;
                    line(ui, label, &item.label, bold(14.), p.ink);
                    ui.painter().text(r.right_center() - vec2(10., 0.), egui::Align2::RIGHT_CENTER, item.category, FontId::proportional(13.), p.muted);
                    if response.clicked() {
                        choice = Some(item.destination.clone())
                    }
                }
                if matches.is_empty() {
                    ui.label("Žádná shoda. Zkuste kratší část názvu.");
                }
            });
            if enter {
                choice = matches.get(*cursor).map(|m| m.destination.clone());
            }
            ui.separator();
            ui.small("↑ ↓   Vybrat       Enter   Otevřít       Esc   Zavřít       Ctrl+F   Filtr stránky");
        });
        if let Some(destination) = choice {
            self.go(destination);
        } else if !modal.should_close() {
            self.workspace.palette = Some(query);
        }
    }

    pub(super) fn shell(&mut self, ctx: &egui::Context, p: Palette) {
        let blocked = self.dialog_open();
        let compact = self.workspace.compact || ctx.screen_rect().width() < 1110.;
        let dark = matches!(self.theme, ThemeId::Original | ThemeId::Nocturne);
        let ink = if dark { SIDEBAR_TEXT } else { p.ink };
        let muted = mix(ink, p.side, 0.25);
        let accent = if self.theme == ThemeId::Original {
            p.bright
        } else {
            p.accent
        };
        egui::SidePanel::left("navigation")
            .exact_width(if compact { 64. } else { 226. })
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(p.side)
                    .inner_margin(egui::Margin::symmetric(10, 12)),
            )
            .show(ctx, |ui| {
                if blocked {
                    ui.disable();
                }
                if self.theme == ThemeId::Original {
                    dark_sidebar(ui.visuals_mut(), p);
                }
                ui.spacing_mut().item_spacing.y = 2.;
                let (brand, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::click());
                crate::logo::paint(
                    ui.painter(),
                    Rect::from_center_size(
                        brand.left_center() + vec2(if compact { 22. } else { 28. }, 0.),
                        Vec2::splat(34.),
                    ),
                    p.accent,
                );
                if !compact {
                    ui.painter().text(
                        brand.left_center() + vec2(56., 0.),
                        egui::Align2::LEFT_CENTER,
                        "Harbor",
                        bold(24.),
                        ink,
                    );
                    icon(
                        ui.painter(),
                        brand.right_center() - vec2(19., 0.),
                        COLLAPSE,
                        muted,
                    );
                }
                if response
                    .on_hover_text("Sbalit / rozbalit navigaci")
                    .clicked()
                {
                    self.workspace.compact = !self.workspace.compact;
                }
                let height = ((ui.available_height() - 140.) / 14.).clamp(30., 41.);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for page in NAV {
                        let category = match page {
                            OVERVIEW => "MONITOROVÁNÍ",
                            DATABASES => "SPRÁVA",
                            CONNECTION => "PRACOVNÍ PROSTOR",
                            _ => "",
                        };
                        if !category.is_empty() {
                            let (r, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), if compact { 12. } else { 34. }),
                                Sense::hover(),
                            );
                            if compact {
                                ui.painter().hline(
                                    r.x_range(),
                                    r.center().y,
                                    Stroke::new(1., mix(p.side, ink, 0.2)),
                                );
                            } else {
                                ui.painter().text(
                                    r.left_center() + vec2(13., 4.),
                                    egui::Align2::LEFT_CENTER,
                                    category,
                                    bold(11.),
                                    muted,
                                );
                            }
                        }
                        let active = self.page == page;
                        let (rect, response) = ui.allocate_exact_size(
                            vec2(ui.available_width(), height),
                            Sense::click(),
                        );
                        let color = if active && !dark { p.accent } else { ink };
                        if active || response.hovered() || response.has_focus() {
                            ui.painter().rect_filled(
                                rect,
                                7.,
                                if active {
                                    p.tint
                                } else {
                                    mix(p.side, ink, 0.09)
                                },
                            );
                        }
                        if active {
                            ui.painter().rect_filled(
                                Rect::from_center_size(
                                    rect.left_center() + vec2(2., 0.),
                                    vec2(3., height * 0.5),
                                ),
                                2.,
                                accent,
                            );
                        }
                        icon(
                            ui.painter(),
                            rect.left_center() + vec2(23., 0.),
                            page,
                            if active { accent } else { muted },
                        );
                        if !compact {
                            let title = match page {
                                ACCOUNTS => "Účty a oprávnění",
                                PROCESSES => "Spojení a zámky",
                                _ => PAGES[page],
                            };
                            ui.painter().text(
                                rect.left_center() + vec2(44., 0.),
                                egui::Align2::LEFT_CENTER,
                                title,
                                if active {
                                    bold(15.)
                                } else {
                                    FontId::proportional(15.)
                                },
                                color,
                            );
                        }
                        let key = if page < 10 {
                            format!("   Alt+{}", (page + 1) % 10)
                        } else {
                            String::new()
                        };
                        if response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(format!("{}{key}\n{}", PAGES[page], page_subtitle(page)))
                            .clicked()
                        {
                            self.page = page;
                        }
                    }
                });
            });
        egui::TopBottomPanel::top("server-context")
            .exact_height(58.)
            .frame(
                egui::Frame::new()
                    .fill(p.surface)
                    .inner_margin(egui::Margin::symmetric(22, 10)),
            )
            .show(ctx, |ui| {
                if blocked {
                    ui.disable();
                }
                ui.horizontal_centered(|ui| {
                    let connected = self.session.snapshot.is_some();
                    let stale = self.session.stale && connected;
                    let demo = self.session.snapshot.as_ref().is_some_and(|s| s.demo);
                    let status = if stale {
                        "Neaktuální"
                    } else if demo {
                        "DEMO"
                    } else if connected {
                        "Připojeno"
                    } else if self.session.worker.busy {
                        "Čekám…"
                    } else {
                        "Odpojeno"
                    };
                    let color = if stale || demo {
                        p.warn
                    } else if connected {
                        p.good
                    } else {
                        p.muted
                    };
                    let name = self
                        .session
                        .profile
                        .as_ref()
                        .map(|x| safe_text(&x.name))
                        .unwrap_or_else(|| "Vybrat profil".into());
                    let w = (ui.available_width() * 0.23).clamp(130., 300.);
                    let (r, response) = ui.allocate_exact_size(vec2(w, 34.), Sense::click());
                    icon(
                        ui.painter(),
                        r.left_center() + vec2(11., 0.),
                        CONNECTION,
                        p.muted,
                    );
                    let mut label = r;
                    label.min.x += 32.;
                    label.max.x -= 22.;
                    line(ui, label, &name, bold(15.), p.ink);
                    icon(
                        ui.painter(),
                        r.right_center() - vec2(10., 0.),
                        ARROW,
                        p.muted,
                    );
                    if response
                        .on_hover_text(format!("{name} · Připojení (F3)"))
                        .clicked()
                    {
                        self.page = CONNECTION;
                    }
                    ui.separator();
                    let (dot, _) = ui.allocate_exact_size(vec2(10., 10.), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4., color);
                    ui.label(emphasis(status).color(color));
                    if self.session.read_only() {
                        badge(ui, p, "Jen pro čtení", p.warn);
                    }
                    if self.session.worker.busy {
                        ui.spinner();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if connected || self.page == BACKUPS {
                            let (r, refresh) =
                                ui.allocate_exact_size(vec2(35., 34.), Sense::click());
                            if refresh.hovered() {
                                ui.painter().rect_filled(r, 6., p.highlight());
                            }
                            icon(ui.painter(), r.center(), REFRESH, p.ink);
                            if refresh.on_hover_text("Obnovit stránku (F5)").clicked() {
                                self.refresh_page();
                            }
                        }
                        let w = ui.available_width().clamp(80., 310.);
                        let (r, search) = ui.allocate_exact_size(vec2(w, 34.), Sense::click());
                        ui.painter().rect_filled(
                            r,
                            7.,
                            if search.hovered() {
                                p.highlight()
                            } else {
                                p.bg
                            },
                        );
                        ui.painter().rect_stroke(
                            r,
                            7.,
                            Stroke::new(1., p.border),
                            egui::StrokeKind::Inside,
                        );
                        icon(
                            ui.painter(),
                            r.left_center() + vec2(18., 0.),
                            SEARCH,
                            p.muted,
                        );
                        if w > 184. {
                            ui.painter().text(
                                r.left_center() + vec2(36., 0.),
                                egui::Align2::LEFT_CENTER,
                                "Rychlý přechod",
                                FontId::proportional(14.),
                                p.muted,
                            );
                        }
                        ui.painter().text(
                            r.right_center() - vec2(10., 0.),
                            egui::Align2::RIGHT_CENTER,
                            "Ctrl+K",
                            bold(12.),
                            p.muted,
                        );
                        if search.clicked() {
                            self.open_palette();
                        }
                    });
                });
            });
        egui::TopBottomPanel::bottom("activity")
            .exact_height(32.)
            .frame(egui::Frame::new().fill(p.surface).inner_margin(egui::Margin::symmetric(22, 0)))
            .show(ctx, |ui| {
                if blocked {
                    ui.disable();
                }
                ui.horizontal_centered(|ui| {
                    if let Some(job) = self.session.jobs.iter().find(|j| !j.finished()) {
                        let progress = job.progress();
                        if ui.link(format!("Úloha {:.0} %", progress.fraction() * 100.)).clicked() {
                            self.page = BACKUPS;
                        }
                    }
                    if let (Some(profile), Some(snapshot)) = (&self.session.profile, &self.session.snapshot) {
                        let label = if snapshot.demo {
                            "Simulace bez připojení".into()
                        } else {
                            format!("{}   ·   {}", safe_text(&profile.user), profile.security_label())
                        };
                        ui.label(RichText::new(label).small().color(p.muted)).on_hover_text(endpoint(profile));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let text = if self.session.stale {
                                "Data nejsou aktuální".to_string()
                            } else {
                                format!("Snímek před {} s    ·    Interval {} s", self.session.last_refresh.elapsed().as_secs(), self.settings.refresh_seconds)
                            };
                            ui.label(RichText::new(text).small().color(p.muted)).on_hover_text("Automatická obnova platí pro přehled a spojení. F5 obnoví i detail.");
                        });
                    } else {
                        ui.small(format!("Harbor {}     /     MariaDB", env!("CARGO_PKG_VERSION")));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.small("F3   Připojení       Ctrl+K   Rychlý přechod");
                        });
                    }
                });
            });
    }
}
