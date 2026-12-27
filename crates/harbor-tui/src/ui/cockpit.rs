use super::*;

impl App {
    pub(super) fn overview(&self, frame: &mut Frame, area: Rect, p: Palette) {
        let Some(s) = &self.session.snapshot else {
            let text = if self.session.profile.is_some() && self.busy() {
                "Připojuji k MariaDB a načítám první snímek…\nF10 → Odpojit zruší připojování."
                    .into()
            } else if let Some(error) = &self.session.error {
                format!(
                    "! Spojení není dostupné\n{}\n\nF3 → zkontrolujte profil a použijte Test.",
                    safe_text(error)
                )
            } else {
                "F3 → vyberte profil. Enter otevře nastavení spojení.\nPro simulaci bez serveru stiskněte : a napište demo.".into()
            };
            frame.render_widget(
                Paragraph::new(text)
                    .wrap(Wrap { trim: false })
                    .block(self.block(" Server ", p)),
                area,
            );
            return;
        };
        let t = self.session.triage();
        let small = area.height < 17;
        let wide = area.width >= 112;
        let [heading, metrics, trend, body] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(2),
            Constraint::Length(if small {
                0
            } else if area.height >= 25 {
                5
            } else {
                3
            }),
            Constraint::Min(1),
        ])
        .areas(area);
        let version = clip(&safe_text(&s.version), if wide { 35 } else { 15 });
        let summary = format!(
            " MariaDB {version}  •  {}d {:02}:{:02}  •  {} DB  {}",
            s.uptime / 86400,
            s.uptime / 3600 % 24,
            s.uptime / 60 % 60,
            s.databases.len(),
            human_bytes(s.bytes())
        );
        frame.render_widget(
            Paragraph::new(clip(&summary, heading.width as usize)).style(p.base.fg(p.muted)),
            heading,
        );
        let cells = Layout::horizontal(if area.width >= 76 {
            vec![Constraint::Ratio(1, 5); 5]
        } else {
            vec![Constraint::Ratio(1, 4); 4]
        })
        .split(metrics);
        let qps = self
            .session
            .qps
            .map(|q| format!("{q:.1}"))
            .unwrap_or_else(|| "—".into());
        let pct = t
            .utilization
            .map(|pct| format!(" {pct:.0}%"))
            .unwrap_or_default();
        let danger = |n: usize| if n > 0 { p.warning } else { p.accent };
        let values = [
            (
                "Spojení",
                format!("{}/{}{pct}", s.connections, s.max_connections),
                if t.utilization.is_some_and(|n| n >= 85.) {
                    p.warning
                } else {
                    p.accent
                },
            ),
            ("Dotazy/s", qps, p.accent),
            ("Aktivní", t.active.to_string(), p.accent),
            ("Blokované", t.blocked.to_string(), danger(t.blocked)),
            ("Dlouhé ≥30 s", t.slow.to_string(), danger(t.slow)),
        ];
        for ((label, value, color), cell) in values.into_iter().zip(cells.iter()) {
            let value = if self.session.stale {
                "—".to_string()
            } else {
                value
            };
            frame.render_widget(
                Paragraph::new(vec![
                    Line::styled(format!(" {label}"), p.base.fg(p.muted)),
                    Line::styled(
                        format!(" {value}"),
                        p.base.fg(color).add_modifier(Modifier::BOLD),
                    ),
                ])
                .style(p.base.bg(p.panel)),
                *cell,
            );
        }
        if !small {
            self.trend(frame, trend, p);
        }
        let (list, detail) = if wide {
            let [list, detail] =
                Layout::horizontal([Constraint::Percentage(45), Constraint::Percentage(55)])
                    .areas(body);
            (list, detail)
        } else {
            let rows = if self.detail_focus {
                3
            } else {
                (body.height / 2).min(t.findings.len().clamp(1, 8) as u16 + 2)
            };
            let [list, detail] =
                Layout::vertical([Constraint::Length(rows), Constraint::Min(1)]).areas(body);
            (list, detail)
        };
        if wide && list.height >= 11 && !self.session.stale {
            let [incidents, facts] = Layout::vertical([
                Constraint::Length((t.findings.len().clamp(1, 8) as u16 + 2).min(list.height - 6)),
                Constraint::Min(6),
            ])
            .areas(list);
            self.draw_incidents(frame, incidents, p, &t);
            self.activity(frame, facts, p, s);
        } else {
            self.draw_incidents(frame, list, p, &t);
        }
        let current = t.findings.get(self.selected);
        let mut lines = Vec::new();
        if let Some(incident) = current {
            lines.push(format!(
                "{} • {}",
                safe_text(&incident.title),
                safe_text(&incident.evidence)
            ));
            lines.push(format!("Další krok: {}", safe_text(&incident.next_step)));
        }
        if self.session.stale {
            lines.push("! Snímek není aktuální. Před zásahem ověřte spojení.".into());
        }
        for gap in &t.gaps {
            lines.push(format!("! {}", safe_text(gap)));
        }
        lines.extend(s.notices.iter().map(|n| safe_text(n)));
        if !self.session.stale {
            lines.push(format!(
                "Dlouhé ≥30 s: {} • Slow_queries/min: {} • Threads_running: {}",
                t.slow,
                t.slow_per_min
                    .map(|v| format!("{v:.1}"))
                    .unwrap_or_else(|| "—".into()),
                t.threads_running
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "—".into())
            ));
        }
        if !s.demo {
            lines.push(format!(
                "Verze: {} • pásmo: {}",
                safe_text(&s.version),
                safe_text(&s.timezone)
            ));
        }
        if !s.demo {
            if let Some(profile) = &self.session.profile {
                lines.push(format!(
                    "{} • {}",
                    workbench::endpoint(profile),
                    profile.security_label()
                ));
            }
        }
        let destination = current
            .map(|f| format!("Enter → {}", f.target.label()))
            .unwrap_or_else(|| "Měření".into());
        let title = format!(
            " {}{destination} • Tab: detail a omezení ",
            if self.detail_focus { "> " } else { "" }
        );
        self.draw_detail(frame, detail, p, title, lines.join("\n"));
    }

    fn activity(&self, frame: &mut Frame, area: Rect, p: Palette, s: &Snapshot) {
        let mut users = std::collections::BTreeMap::<&str, (usize, usize)>::new();
        for process in s.processes.iter().filter(|pr| pr.id != s.source) {
            let entry = users.entry(&process.user).or_default();
            entry.0 += 1;
            entry.1 += usize::from(matches!(process.command.as_str(), "Query" | "Execute"));
        }
        let mut users: Vec<_> = users.into_iter().collect();
        users.sort_by_key(|(_, counts)| std::cmp::Reverse(*counts));
        let mut lines = vec![Line::styled(" 4  Viditelné relace bez Harboru", p.menu)];
        if users.is_empty() {
            lines.push(Line::from(" Žádné další viditelné relace."));
        }
        for (user, (total, active)) in users.iter().take(3) {
            lines.push(Line::from(format!(
                " {:<19} {:>4} celkem  {:>3} aktivní",
                clip(&safe_text(user), 19),
                total,
                active
            )));
        }
        let mut dbs: Vec<_> = s.databases.iter().filter(|db| !db.system()).collect();
        dbs.sort_by_key(|db| std::cmp::Reverse(db.bytes));
        if !dbs.is_empty() && area.height as usize >= lines.len() + 4 {
            lines.push(Line::styled(" 2  Největší uživatelské databáze", p.menu));
            for db in dbs.iter().take(5) {
                lines.push(Line::from(format!(
                    " {:<19} {:>6} tab.  {:>10}",
                    clip(&safe_text(&db.name), 19),
                    db.tables,
                    human_bytes(db.bytes)
                )));
            }
        }
        frame.render_widget(Paragraph::new(lines).block(self.block(" Provoz ", p)), area);
    }

    fn trend(&self, frame: &mut Frame, area: Rect, p: Palette) {
        let history = &self.session.history;
        let count = history.len().min(area.width.saturating_sub(2) as usize);
        let samples: Vec<_> = history
            .iter()
            .skip(history.len() - count)
            .copied()
            .collect();
        let peak = samples.iter().copied().fold(0.0, f64::max);
        let title = if samples.is_empty() || self.session.stale {
            " Dotazy/s bez Harboru ".to_string()
        } else {
            let mean = samples.iter().sum::<f64>() / count as f64;
            format!(" Dotazy/s bez Harboru • prům. {mean:.1} • max {peak:.1} • {count} vz. ")
        };
        let block = self.block(title, p);
        let inner = block.inner(area);
        frame.render_widget(block, area);
        if self.session.stale || samples.is_empty() || peak == 0.0 {
            let message = if self.session.stale {
                "! Neaktuální data"
            } else if samples.is_empty() {
                "Čekám na druhý snímek pro výpočet rychlosti…"
            } else {
                "Bez provozu klientů ve zobrazeném intervalu."
            };
            frame.render_widget(Paragraph::new(message).style(p.base.fg(p.muted)), inner);
            return;
        }
        // Scale fractional QPS too; the newest sample stays at the right edge.
        let data: Vec<_> = samples.iter().map(|q| (q * 1000.).round() as u64).collect();
        let chart = Rect::new(
            inner.right() - count as u16,
            inner.y,
            count as u16,
            inner.height,
        );
        frame.render_widget(
            Sparkline::default().data(&data).style(p.base.fg(p.success)),
            chart,
        );
    }

    fn draw_incidents(&self, frame: &mut Frame, area: Rect, p: Palette, t: &Triage) {
        let count = t.findings.len();
        let label = if self.session.stale {
            "NEAKTUÁLNÍ".into()
        } else if !t.gaps.is_empty() {
            format!("Omezení: {}", t.gaps.len())
        } else {
            "Živý snímek".into()
        };
        let title = format!(" Incidenty • {count}   {label} ");
        let block = self.block(title, p);
        let inner = block.inner(area);
        frame.render_widget(block, area);
        if count == 0 {
            let text = if self.session.stale || !t.gaps.is_empty() {
                "Neúplné měření • viz omezení."
            } else {
                "Bez nálezu ve snímku • 6 podrobná kontrola"
            };
            frame.render_widget(Paragraph::new(text).style(p.base), inner);
            return;
        }
        let items = t.findings.iter().map(|f| {
            let id = if let Some(channel) = &f.channel {
                if channel.is_empty() {
                    " • výchozí".into()
                } else {
                    format!(" • {}", clip(&safe_text(channel), inner.width as usize / 3))
                }
            } else {
                f.thread.map(|id| format!(" #{id}")).unwrap_or_default()
            };
            let title = clip(
                &safe_text(&f.title),
                (inner.width as usize).saturating_sub(14 + Line::from(id.as_str()).width()),
            );
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("{:<9}", f.severity.label()),
                    p.base.fg(p.severity(f.severity)),
                ),
                Span::raw(format!(" {title}{id}")),
            ]))
        });
        let mut state = ListState::default().with_selected(Some(self.selected));
        frame.render_stateful_widget(
            List::new(items)
                .highlight_symbol("> ")
                .highlight_style(p.selected),
            inner,
            &mut state,
        );
    }

    pub(super) fn open_incident(&mut self) {
        let report = self.session.triage();
        let Some(incident) = report.findings.get(self.selected) else {
            self.detail_focus = true;
            return;
        };
        self.drilldown(incident);
    }
    pub(super) fn drilldown(&mut self, incident: &Incident) {
        let page = match incident.target {
            IncidentTarget::Processes | IncidentTarget::Locks => PROCESSES,
            IncidentTarget::Performance => PERFORMANCE,
            IncidentTarget::Replication => REPLICATION,
            IncidentTarget::Service => SERVICE,
            IncidentTarget::Health => HEALTH,
        };
        self.filters[page].clear();
        if page == PROCESSES {
            self.locks_view = incident.target == IncidentTarget::Locks;
            self.long = false;
            self.ui.active_only = false;
            self.locks_requested = None;
            if self.locks_view {
                self.session.locks = None;
            }
        }
        // Opening an incident is an explicit retry, even after a failed autoload.
        match page {
            HEALTH => {
                self.ui.severity_only = false;
                self.loaded_health = None;
            }
            PERFORMANCE => self.loaded_performance = None,
            REPLICATION => {
                // Never focus a channel from the previous report while its refresh is queued.
                self.session.replication = None;
                self.loaded_replication = None;
            }
            _ => (),
        }
        self.run(Action::Page(page));
        match page {
            PERFORMANCE if self.session.performance.is_some() => {
                self.run(Action::PerformanceReload)
            }
            HEALTH if self.session.health.is_some() => self.run(Action::RunHealth),
            REPLICATION => self.ui.pending_channel = incident.channel.clone(),
            SERVICE => self.run(Action::HostRefresh),
            _ => (),
        }
        if let Some(thread) = incident.thread {
            if self.locks_view {
                self.ui.pending_thread = Some(thread);
            } else {
                self.focus_thread(thread);
            }
        }
    }

    pub(super) fn follow_drilldown(&mut self) {
        if self.page == REPLICATION && (self.session.replication.is_some() || !self.busy()) {
            if let Some(channel) = self.ui.pending_channel.take() {
                let key = RowKey::Variable(format!("channel:{channel}"));
                if let Some(index) = self.row_keys().iter().position(|k| *k == key) {
                    self.selected = index;
                    self.selected_key = Some(key);
                } else if self.session.replication.is_some() {
                    self.run(Action::Page(SERVER));
                    self.say("Vybraný kanál už není ve výpisu. F5 obnoví měření.");
                }
            }
        }
        if self.page == PROCESSES
            && self.locks_view
            && (self.session.locks.is_some() || !self.busy())
        {
            if let Some(id) = self.ui.pending_thread.take() {
                if self.session.locks.is_some() {
                    self.focus_thread(id);
                }
            }
        }
    }

    pub(super) fn focus_thread(&mut self, id: u64) {
        self.filters[PROCESSES].clear();
        self.reset_cursor();
        if self.locks_view
            && !self.transactions().iter().any(|t| t.thread == id)
            && self
                .session
                .locks
                .as_ref()
                .is_some_and(|report| report.metadata_waits.iter().any(|wait| wait.thread == id))
        {
            self.locks_view = false;
        }
        let key = RowKey::Process(id);
        if let Some(index) = self.row_keys().iter().position(|k| *k == key) {
            self.selected = index;
            self.selected_key = Some(key);
        } else {
            self.run(Action::Page(SERVER));
            self.say(format!(
                "Spojení #{id} už není v seznamu. F5 obnoví měření."
            ));
        }
    }
}
