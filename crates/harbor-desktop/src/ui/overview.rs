use super::*;
use egui::{pos2, vec2, Align2, Rect, Sense};

fn number(v: f64) -> String {
    format!("{v:.1}").replace('.', ",")
}

fn uptime(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds} s")
    } else if seconds < 3600 {
        format!("{} min {} s", seconds / 60, seconds % 60)
    } else if seconds < 86400 {
        format!("{} h {} min", seconds / 3600, seconds / 60 % 60)
    } else {
        format!("{} d {} h", seconds / 86400, seconds / 3600 % 24)
    }
}

fn metric(
    ui: &mut egui::Ui,
    p: Palette,
    id: usize,
    title: &str,
    value: &str,
    subtitle: &str,
) -> bool {
    let hero = id == PERFORMANCE && ui.visuals().dark_mode;
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 112.), Sense::click());
    let fill = if hero { p.tint } else { p.surface };
    ui.painter().rect_filled(r, p.radius, fill);
    let stroke = if response.hovered() || response.has_focus() {
        p.accent
    } else {
        p.border
    };
    ui.painter().rect_stroke(
        r,
        p.radius,
        Stroke::new(1., stroke),
        egui::StrokeKind::Inside,
    );
    let inner = r.shrink2(vec2(16., 0.));
    let color = if hero { p.accent } else { p.ink };
    let mut title_rect = inner.translate(vec2(0., -32.));
    title_rect.max.x -= 26.;
    line(ui, title_rect, title, bold(14.), p.muted);
    icon(
        ui.painter(),
        title_rect.right_center() + vec2(15., 0.),
        id,
        p.accent,
    );
    line(
        ui,
        inner,
        value,
        p.title(if hero { 34. } else { 28. }),
        color,
    );
    line(
        ui,
        inner.translate(vec2(0., 32.)),
        subtitle,
        FontId::proportional(13.5),
        p.muted,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

impl Harbor {
    pub(super) fn drill_down(&mut self, incident: &Incident) {
        match incident.target {
            IncidentTarget::Processes | IncidentTarget::Locks => {
                self.open_thread(incident.thread, incident.target == IncidentTarget::Locks);
                self.session.locks = None;
            }
            IncidentTarget::Performance => {
                self.page = PERFORMANCE;
                self.selected_stat = None;
                self.session.performance = None;
                self.session.host_slow_log = None;
                self.session.host_error = None;
                self.loaded_performance = Some(self.scope_generation);
            }
            IncidentTarget::Replication => {
                self.page = REPLICATION;
                self.incident_channel = incident.channel.clone();
                self.selected_binlog = None;
                self.session.replication = None;
                self.loaded_replication = Some(self.scope_generation);
            }
            IncidentTarget::Service => {
                self.page = SERVICE;
                self.log_level = 0;
                self.log_from_file = false;
                self.session.host_message = None;
            }
            IncidentTarget::Health => {
                self.page = HEALTH;
                self.selected_finding = None;
                self.workspace.alerts_only = false;
                self.session.health = None;
                self.loaded_health = Some(self.scope_generation);
            }
        }
        self.filters[self.page].clear();
        self.workspace.drilling = Some(self.page);
        self.refresh_page();
    }

    pub(super) fn pending_detail(&mut self, ui: &mut egui::Ui, p: Palette) -> bool {
        let Some(page) = self.workspace.drilling else {
            return false;
        };
        if page != self.page {
            self.workspace.drilling = None;
            return false;
        }
        if self.session.worker.busy
            || self.session.has_pending()
            || (page == SERVICE && self.session.host_busy())
        {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Načítám aktuální podrobnosti události…");
            });
            return true;
        }
        // A failed SQL snapshot must not hide independent host diagnostics,
        // particularly when MariaDB itself is stopped.
        if page != SERVICE && self.session.error.is_some() {
            banner(
                ui,
                p,
                Severity::Warning,
                "Aktuální podrobnosti se nepodařilo načíst.",
                None,
            );
            if ui.button("Opakovat načtení").clicked() {
                self.refresh_page();
            }
            return true;
        }
        self.workspace.drilling = None;
        false
    }

    pub(super) fn overview(&mut self, ui: &mut egui::Ui, p: Palette) {
        let Some(s) = self.session.snapshot.clone() else {
            return;
        };
        let t = self.session.triage();
        let stale = self.session.stale;
        let missing = "—".to_string();
        let rate = self
            .session
            .qps
            .map(number)
            .unwrap_or_else(|| missing.clone());
        let utilization = t
            .utilization
            .map(|v| format!("{} % kapacity", number(v)))
            .unwrap_or_else(|| "Limit není známý".into());
        let size = human_bytes(s.bytes());
        let viewport = ui.available_height();
        let height = (viewport - 422.).clamp(220., 435.);
        let count = |n: usize| {
            if stale {
                missing.clone()
            } else {
                n.to_string()
            }
        };
        egui::ScrollArea::vertical().id_salt("overview").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(14., 14.);
            ui.columns(4, |cols| {
                let slow = t.slow_per_min.map(|v| format!("Pomalé: {} / min", number(v))).unwrap_or_else(|| "Pomalé: bez měření".into());
                if metric(&mut cols[0], p, PERFORMANCE, "Dotazy / s", &rate, &slow) {
                    self.page = PERFORMANCE;
                }
                if metric(&mut cols[1], p, PROCESSES, "Spojení", &format!("{} / {}", s.connections, s.max_connections), &utilization) {
                    self.open_thread(None, false);
                }
                if metric(&mut cols[2], p, DATABASES, "Objem dat", &size, &format!("Viditelné databáze: {}", s.databases.len())) {
                    self.page = DATABASES;
                }
                if metric(&mut cols[3], p, CLOCK, "Doba běhu", &uptime(s.uptime), "Služba a logy") {
                    self.page = SERVICE;
                }
            });
            ui.columns(2, |cols| {
                panel_frame(p).inner_margin(17.).show(&mut cols[0], |ui| {
                    ui.set_min_size(vec2(ui.available_width(), height));
                    ui.spacing_mut().item_spacing.y = 9.;
                    ui.horizontal_wrapped(|ui| {
                        ui.heading("Provoz serveru");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            badge(ui, p, "QPS", p.accent);
                        });
                    });
                    let values = self.session.history.make_contiguous();
                    chart(ui, p, values, height - 94.);
                    let peak = values.iter().copied().reduce(f64::max).map(number).unwrap_or_else(|| missing.clone());
                    ui.label(RichText::new(format!("Vzorky: {} / 120     ·     Maximum: {peak}     ·     Bez monitoru Harbor", values.len())).size(13.).color(p.muted));
                });
                panel_frame(p).inner_margin(17.).show(&mut cols[1], |ui| {
                    ui.set_min_size(vec2(ui.available_width(), height));
                    ui.spacing_mut().item_spacing.y = 9.;
                    ui.horizontal_wrapped(|ui| {
                        ui.heading("Provozní události");
                        let severity = t.findings.first().map(|i| i.severity).unwrap_or(Severity::Info);
                        badge(ui, p, &t.findings.len().to_string(), p.severity(severity));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Spustit Doktora").clicked() {
                                self.page = HEALTH;
                                self.filters[HEALTH].clear();
                                self.workspace.alerts_only = false;
                                self.workspace.drilling = Some(HEALTH);
                                self.session.health = None;
                                self.loaded_health = Some(self.session.worker.generation());
                                self.session.request(Operation::Health);
                            }
                        });
                    });
                    let count = t.findings.len();
                    let limited = !t.gaps.is_empty() || !s.notices.is_empty();
                    let mut selected = self.workspace.incident_index.min(count.saturating_sub(1));
                    if count == 0 || !limited {
                        self.workspace.show_gaps = false;
                    }
                    if count > 1 || limited && count > 0 {
                        ui.horizontal_wrapped(|ui| {
                            if count > 1 {
                                if ui.add_enabled(selected > 0, egui::Button::new("←")).on_hover_text("Předchozí událost").clicked() {
                                    selected -= 1;
                                    self.workspace.show_gaps = false;
                                }
                                ui.label(format!("{} z {count}", selected + 1));
                                if ui.add_enabled(selected + 1 < count, egui::Button::new("→")).on_hover_text("Další událost").clicked() {
                                    selected += 1;
                                    self.workspace.show_gaps = false;
                                }
                            }
                            if limited {
                                ui.toggle_value(&mut self.workspace.show_gaps, emphasis("Omezení měření").color(p.warn));
                            }
                        });
                    }
                    self.workspace.incident_index = selected;
                    ui.separator();
                    // Use the overview's single scroll area. No nested wheel trap:
                    // long evidence and all permission gaps are reachable.
                    if limited && (count == 0 || self.workspace.show_gaps) {
                        ui.label(emphasis("Omezený rozsah měření").color(p.warn));
                        for gap in t.gaps.iter().chain(&s.notices) {
                            ui.label(RichText::new(format!("•  {}", safe_text(gap))).color(p.muted).size(14.));
                        }
                    } else if let Some(incident) = t.findings.get(selected) {
                        ui.horizontal_wrapped(|ui| {
                            badge(ui, p, incident.severity.label(), p.severity(incident.severity));
                            ui.label(emphasis(safe_text(&incident.title)));
                        });
                        ui.add(egui::Label::new(safe_text(&incident.evidence)).wrap());
                        ui.add(
                            egui::Label::new(
                                RichText::new(safe_text(&incident.next_step)).color(p.muted),
                            )
                            .wrap(),
                        );
                        let thread = incident.thread.map(|id| format!(" #{id}")).unwrap_or_default();
                        if ui.link(emphasis(format!("{}{} →", incident.target.label(), thread)).color(p.accent)).clicked() {
                            self.drill_down(incident);
                        }
                        // Keep the selected incident intact. Extra rows appear only
                        // when the remaining viewport can hold them without clipping.
                        let room = ui.available_height();
                        if count > 1 && room >= 56. {
                            ui.separator();
                            ui.small("Další události");
                            let slots = if room >= 140. { 3 } else { 1 };
                            for (i, other) in t.findings.iter().enumerate().filter(|(i, _)| *i != selected).take(slots) {
                                if ui.available_height() < 32. {
                                    break;
                                }
                                let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
                                if response.hovered() {
                                    ui.painter().rect_filled(r, 5., p.bg);
                                }
                                ui.painter().circle_filled(r.left_center() + vec2(6., 0.), 4., p.severity(other.severity));
                                let mut label = r.shrink2(vec2(20., 0.));
                                label.max.x -= 8.;
                                line(ui, label, &other.title, bold(14.), p.ink);
                                icon(ui.painter(), r.right_center() - vec2(10., 0.), ARROW, p.muted);
                                if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    self.workspace.incident_index = i;
                                }
                            }
                        }
                    } else if !stale {
                        ui.label(emphasis("Ve sledovaných údajích nejsou nové události."));
                    }
                });
            });
            ui.columns(2, |cols| {
                panel_frame(p).inner_margin(17.).show(&mut cols[0], |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 6.;
                    ui.horizontal(|ui| {
                        ui.heading("Aktivita relací");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.link(emphasis("Všechna spojení →").color(p.accent)).clicked() {
                                self.open_thread(None, false);
                            }
                        });
                    });
                    for (title, n, id) in [("Běžící dotazy", t.active, PROCESSES), ("Dotazy od 30 s", t.slow, CLOCK), ("Čekání na zámek", t.blocked, LOCK)] {
                        let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
                        if res.hovered() {
                            ui.painter().rect_filled(r, 6., p.bg);
                        }
                        icon(ui.painter(), r.left_center() + vec2(12., 0.), id, p.muted);
                        ui.painter().text(r.left_center() + vec2(34., 0.), Align2::LEFT_CENTER, title, FontId::proportional(15.), p.ink);
                        ui.painter()
                            .text(r.right_center() - vec2(34., 0.), Align2::RIGHT_CENTER, count(n), bold(16.), if n > 0 && id != PROCESSES { p.warn } else { p.ink });
                        icon(ui.painter(), r.right_center() - vec2(10., 0.), ARROW, p.muted);
                        if res.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            self.open_thread(None, id == LOCK);
                            self.workspace.running_only = id == PROCESSES;
                            self.long_only = id == CLOCK;
                        }
                    }
                    let threads = t.threads_running.map(|n| n.to_string()).unwrap_or_else(|| missing.clone());
                    ui.separator();
                    ui.small(format!("Bez monitoru Harbor   ·   Vlákna včetně monitoru: {threads}"));
                });
                panel_frame(p).inner_margin(17.).show(&mut cols[1], |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 6.;
                    ui.horizontal(|ui| {
                        ui.heading("Největší databáze");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.link(emphasis("Všechny →").color(p.accent)).clicked() {
                                self.page = DATABASES;
                            }
                        });
                    });
                    let mut dbs: Vec<_> = s.databases.iter().filter(|db| !db.system()).collect();
                    dbs.sort_by_key(|d| std::cmp::Reverse(d.bytes));
                    let total = dbs.iter().map(|db| db.bytes).sum::<u64>().max(1);
                    if dbs.is_empty() {
                        ui.label("Účet nevidí žádné uživatelské databáze.");
                    }
                    for db in dbs.into_iter().take(4) {
                        let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
                        let mut name = r;
                        name.max.x -= 106.;
                        name.max.y -= 7.;
                        line(ui, name, &db.name, bold(14.), p.ink);
                        ui.painter().text(r.right_center() - vec2(0., 3.), Align2::RIGHT_CENTER, human_bytes(db.bytes), FontId::proportional(14.), p.muted);
                        let mut track = Rect::from_min_max(r.left_bottom() - vec2(0., 5.), r.right_bottom());
                        ui.painter().rect_filled(track, 3., p.border);
                        track.max.x = track.left() + track.width() * (db.bytes as f32 / total as f32);
                        ui.painter().rect_filled(track, 3., if res.hovered() { p.bright } else { p.accent });
                        if res.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("Otevřít {}", safe_text(&db.name))).clicked() {
                            self.open_database(db.name.clone());
                        }
                    }
                    ui.separator();
                    ui.small("Podíl na objemu uživatelských databází · odhad");
                });
            });
        });
    }
}

/// X is the sample index, never a guessed time: manual refreshes are irregular.
fn chart(ui: &mut egui::Ui, p: Palette, values: &[f64], height: f32) {
    let (outer, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let plot = Rect::from_min_max(outer.min + vec2(46., 12.), outer.max - vec2(12., 22.));
    let painter = ui.painter_at(outer);
    let max = values.iter().copied().fold(1.0, f64::max).ceil();
    for i in 0..=4 {
        let t = i as f32 / 4.;
        let y = plot.bottom() - t * plot.height();
        painter.hline(plot.x_range(), y, Stroke::new(1., p.border));
        let tick = max * t as f64;
        let label = if max >= 10000. {
            format!("{:.0}k", tick / 1000.)
        } else if tick.fract() == 0. {
            format!("{tick:.0}")
        } else {
            format!("{tick:.2}").replace('.', ",")
        };
        painter.text(
            pos2(plot.left() - 9., y),
            Align2::RIGHT_CENTER,
            label,
            FontId::proportional(12.),
            p.muted,
        );
    }
    if values.len() < 2 {
        painter.text(
            plot.center(),
            Align2::CENTER_CENTER,
            "Čekám na dva vzorky QPS…",
            FontId::proportional(14.),
            p.muted,
        );
        return;
    }
    let points: Vec<_> = values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            pos2(
                plot.left() + plot.width() * i as f32 / (values.len() - 1) as f32,
                plot.bottom() - plot.height() * (v / max) as f32,
            )
        })
        .collect();
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        painter.add(egui::Shape::convex_polygon(
            vec![a, b, pos2(b.x, plot.bottom()), pos2(a.x, plot.bottom())],
            p.accent.gamma_multiply(0.12),
            Stroke::NONE,
        ));
    }
    painter.add(egui::Shape::line(
        points.clone(),
        Stroke::new(2.4, p.accent),
    ));
    let mut index = points.len() - 1;
    if let Some(pos) = response.hover_pos() {
        index =
            (egui::remap_clamp(pos.x, plot.x_range(), 0.0..=1.0) * index as f32).round() as usize;
        painter.vline(points[index].x, plot.y_range(), Stroke::new(1., p.muted));
        response.on_hover_text(format!(
            "Vzorek {} · {} QPS",
            index + 1,
            number(values[index])
        ));
    }
    painter.circle_filled(points[index], 7., p.accent.gamma_multiply(0.17));
    painter.circle_filled(points[index], 3.5, p.accent);
    painter.text(
        plot.left_bottom() + vec2(0., 6.),
        Align2::LEFT_TOP,
        "Nejstarší",
        FontId::proportional(12.),
        p.muted,
    );
    painter.text(
        plot.right_bottom() + vec2(0., 6.),
        Align2::RIGHT_TOP,
        "Poslední",
        FontId::proportional(12.),
        p.muted,
    );
}
