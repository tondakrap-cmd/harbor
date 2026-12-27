use super::*;

#[derive(Default)]
pub(super) struct Workbench {
    pub sample_at: Option<Instant>,
    pub commands: String,
    pub messages: bool,
    pub help_scroll: usize,
    pub active_only: bool,
    pub severity_only: bool,
    pub by_size: bool,
    pub performance_sort: usize,
    pub history: Option<usize>,
    pub sql_draft: Zeroizing<String>,
    pub console_db: String,
    pub pending_thread: Option<u64>,
    pub pending_channel: Option<String>,
    pub detail_end: std::cell::Cell<u16>,
    pub preview_end: std::cell::Cell<u16>,
    pub help_end: std::cell::Cell<usize>,
    pub table_filter: String,
    filter_before: Option<(String, usize, Option<RowKey>)>,
}

/// Budget terminal cells, not UTF-8 bytes (profile and object names are arbitrary).
pub(super) fn clip(s: &str, width: usize) -> String {
    if Line::from(s).width() <= width {
        return s.to_owned();
    }
    let mut left = width.saturating_sub(1);
    let mut text: String = s
        .chars()
        .take_while(|c| {
            let width = Span::raw(c.to_string()).width();
            if width > left {
                return false;
            }
            left -= width;
            true
        })
        .collect();
    if width > 0 {
        text.push('…');
    }
    text
}

pub(super) fn input_tail(s: &str, width: usize) -> String {
    if Line::from(s).width() <= width {
        return s.to_owned();
    }
    let mut left = width.saturating_sub(1);
    let mut start = s.len();
    for (i, c) in s.char_indices().rev() {
        let Some(rem) = left.checked_sub(Span::raw(c.to_string()).width()) else {
            break;
        };
        left = rem;
        start = i;
    }
    format!("…{}", &s[start..])
}

pub(super) fn endpoint(profile: &Profile) -> String {
    let address = match &profile.transport {
        Transport::Tcp { host, port } => format!("{host}:{port}"),
        Transport::Unix { path } => path.clone(),
    };
    safe_text(&format!("{}@{address}", profile.user))
}

fn fold(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'č' => 'c',
            'ď' => 'd',
            'é' | 'ě' => 'e',
            'í' => 'i',
            'ň' => 'n',
            'ó' => 'o',
            'ř' => 'r',
            'š' => 's',
            'ť' => 't',
            'ú' | 'ů' => 'u',
            'ý' => 'y',
            'ž' => 'z',
            _ => c,
        })
        .collect()
}

impl Palette {
    pub(super) fn severity(self, severity: Severity) -> Color {
        match severity {
            Severity::Critical => self.error,
            Severity::Warning => self.warning,
            Severity::Info => self.muted,
        }
    }
}

impl App {
    pub(super) fn draw_detail(
        &self,
        frame: &mut Frame,
        area: Rect,
        p: Palette,
        title: String,
        text: String,
    ) {
        let para = Paragraph::new(text).wrap(Wrap { trim: false });
        let end = para
            .line_count(area.width.saturating_sub(2))
            .saturating_sub(area.height.saturating_sub(2) as usize)
            .min(u16::MAX as usize) as u16;
        self.ui.detail_end.set(end);
        let scroll = self.detail_scroll.min(end);
        let mut block = self.block(title, p);
        if end > 0 {
            block = block.title_bottom(Line::from(format!(" ↑↓ {scroll}/{end} ")).right_aligned());
        }
        frame.render_widget(para.scroll((scroll, 0)).block(block).style(p.base), area);
    }
    pub fn fits(area: Rect) -> bool {
        area.width >= 56 && area.height >= 16
    }

    pub(super) fn busy(&self) -> bool {
        self.session.worker.busy || self.session.has_pending() || self.session.host_busy()
    }

    pub(super) fn shortcuts(&self) -> &'static str {
        match self.page {
            SERVER => "↑↓ výběr   Enter přejít   Tab důkazy   z zámky   v výkon   r replikace",
            DATABASES if self.detail_focus => "/ filtr tabulek   Enter struktura a DDL   Tab zpět",
            DATABASES => "Enter tabulky   Tab výběr tabulky   s řazení   t systémové",
            ACCOUNTS => "Enter oprávnění   u upravit práva   n nový účet",
            PROCESSES if self.locks_view => "b blokující relace   z procesy   Enter podrobnosti",
            PROCESSES => "a aktivní   d dlouhé ≥30 s   z zámky   Enter detail",
            VARIABLES => "k klíčové   m změněné   e SET GLOBAL   Tab detail",
            HEALTH => "h skrýt info   F5 nová kontrola   Tab doporučení",
            SERVICE => "l úroveň logu   j zdroj   End poslední   Tab stav",
            BACKUPS => "p kontrola obnovy   o ověřit archiv   n záloha   Tab úlohy",
            PROFILES => "Enter otevřít profil   n nový   F10 → Otevřít DEMO",
            SETTINGS => "↑↓ volba   Enter přepnout   Esc návrat",
            PERFORMANCE => "s řazení   e EXPLAIN vzorku   Tab statistiky",
            REPLICATION => "Enter stav a chyby   F5 načíst znovu   F10 správa",
            CONSOLE => "Enter SQL   Ctrl+P/N v SQL: historie   c CSV   F6 zrušit dotaz",
            COMPARE => "n porovnat   c CSV   Tab hodnoty vlevo a vpravo",
            _ => "",
        }
    }

    pub(super) fn chrome(&self, frame: &mut Frame, area: Rect, p: Palette) -> Rect {
        let w = area.width as usize;
        let session = &self.session;
        let demo = session.snapshot.as_ref().is_some_and(|s| s.demo);
        let selected = session.profile.as_ref();
        let mode = if demo {
            "DEMO"
        } else if session.read_only() {
            "JEN ČTENÍ"
        } else if session.restore_blocks_writes() {
            "OBNOVA • JEN ČTENÍ"
        } else if selected.is_some() {
            "ČTENÍ/ZÁPIS"
        } else {
            ""
        };
        let age = self
            .ui
            .sample_at
            .map(|t| t.elapsed().as_secs())
            .unwrap_or_default();
        let stale = session.stale && selected.is_some();
        let state = if selected.is_none() {
            "ODPOJENO".to_string()
        } else if session.snapshot.is_none() {
            if self.busy() {
                "PŘIPOJUJI".into()
            } else {
                "BEZ SPOJENÍ".into()
            }
        } else if stale {
            format!("NEAKTUÁLNÍ {age}s")
        } else {
            format!("Snímek {age}s / {}s", self.settings.refresh_seconds)
        };
        let right = format!(" {mode}  {state} ");
        let slots = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(area);
        let name = selected
            .map(|pr| safe_text(&pr.name))
            .unwrap_or_else(|| "MariaDB".into());
        let name = if let Some(pr) = selected.filter(|_| !demo) {
            let protocol = match &pr.transport {
                Transport::Unix { .. } => "UNIX",
                _ if pr.tls == TlsMode::VerifyIdentity => "TLS",
                _ => "! BEZ TLS",
            };
            format!("{protocol}  {name}  {}", endpoint(pr))
        } else {
            name
        };
        let header = Layout::horizontal([
            Constraint::Min(1),
            Constraint::Length(right.chars().count() as u16),
        ])
        .split(slots[0]);
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(" HARBOR  ", Modifier::BOLD),
                Span::raw(clip(&name, header[0].width.saturating_sub(9) as usize)),
            ]))
            .style(p.menu),
            header[0],
        );
        let badge = if stale || (selected.is_some() && session.snapshot.is_none() && !self.busy()) {
            p.base.fg(p.error)
        } else if demo || session.read_only() {
            p.base.fg(p.success)
        } else {
            p.base.fg(p.warning)
        };
        frame.render_widget(
            Paragraph::new(right).style(badge.add_modifier(Modifier::BOLD)),
            header[1],
        );
        let tabs = page_bar(self.page, w);
        let active = format!("[{}]", PAGES[self.page]);
        if let Some((before, after)) = tabs.split_once(&active) {
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::raw(before),
                    Span::styled(active.as_str(), p.selected),
                    Span::raw(after),
                ]))
                .style(p.base),
                slots[1],
            );
        }
        let status = self.status_line();
        let error = !status.is_empty()
            && (session.error.as_deref() == Some(status)
                || status.starts_with("Neplatný")
                || status.contains("selhal"));
        let (message, color) = if self.ui.filter_before.is_some() {
            (
                format!(
                    " / {}_  Enter uložit • Esc vrátit",
                    input_tail(
                        &safe_text(if self.table_mode() {
                            &self.ui.table_filter
                        } else {
                            self.filter()
                        }),
                        w - 31
                    )
                ),
                p.accent,
            )
        } else if !status.is_empty()
            && (error
                || self.status_at.elapsed().as_secs() < 7
                || session.test_result_at.elapsed().as_secs() < 7)
        {
            (
                format!(" {}{status}", if error { "! F4 • " } else { "" }),
                if error { p.error } else { p.warning },
            )
        } else if self.busy() {
            (" Pracuji…".into(), p.accent)
        } else if self.dialog.is_some() {
            (
                " Tab další   Shift+Tab zpět   Esc odložit   F4 zprávy".into(),
                p.accent,
            )
        } else if self.table_overlay {
            (" ↑↓ ←→ posun   End konec DDL   Esc zavřít".into(), p.accent)
        } else if self.detail_focus && self.page != DATABASES {
            (
                " ↑↓ / PgUp PgDn posun   Home začátek   Tab zpět".into(),
                p.accent,
            )
        } else {
            let mut hint = format!(" {}", self.shortcuts());
            while hint.chars().count() > w {
                let Some((short, _)) = hint.rsplit_once("   ") else {
                    break;
                };
                hint = short.into();
            }
            (hint, p.accent)
        };
        frame.render_widget(
            Paragraph::new(clip(&safe_text(&message), w)).style(p.base.fg(color)),
            slots[3],
        );
        let mut hints = vec![
            (":", "Akce"),
            ("?", "Pomoc"),
            ("F3", "Profily"),
            ("F5", "Obnovit"),
        ];
        if self.filterable() {
            hints.insert(1, ("/", "Filtr"));
        }
        let running = session.has_pending_jobs();
        if running {
            hints.insert(0, ("8", "Úloha běží"));
        }
        hints.extend([("F2", "SQL"), ("[]", "Strany"), ("F10", "Menu")]);
        if !running {
            hints.push(("^C", "Konec"));
        }
        hints.push(("F4", "Zprávy"));
        let mut spans = Vec::new();
        let mut rem = w;
        for (key, label) in hints {
            let len = key.chars().count() + label.chars().count() + 3;
            if len > rem {
                break;
            }
            rem -= len;
            spans.push(Span::styled(format!(" {key} "), p.selected));
            spans.push(Span::raw(format!("{label} ")));
        }
        frame.render_widget(Paragraph::new(Line::from(spans)).style(p.menu), slots[4]);
        slots[2]
    }

    fn command_rows(&self) -> Vec<(&'static str, Option<Action>)> {
        let query = fold(&self.ui.commands);
        let mut items = menu_items(self.page);
        if !query.trim().is_empty() {
            items.retain(|(label, action)| {
                let mut label = fold(label);
                if let Some(Action::Page(i)) = action {
                    label.push(' ');
                    label.push_str(&fold(PAGES[*i]));
                }
                action.is_some() && query.split_whitespace().all(|word| label.contains(word))
            });
            // An exact screen name should beat an unrelated action on this page.
            items.sort_by_key(|(label, action)| {
                !(matches!(action, Some(Action::Page(_))) && fold(label).starts_with(query.trim()))
            });
        }
        items
    }

    pub(super) fn draw_commands(&self, frame: &mut Frame, p: Palette, index: usize) {
        let area = centered(frame.area(), 68, 23);
        frame.render_widget(Clear, area);
        let block = self.block(
            format!(" Akce • {} • pište pro hledání ", PAGES[self.page]),
            p,
        );
        let slots = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(block.inner(area));
        frame.render_widget(block, area);
        let query = input_tail(&safe_text(&self.ui.commands), area.width as usize - 6);
        frame.render_widget(
            Paragraph::new(format!(" : {query}_")).style(p.base.fg(p.accent)),
            slots[0],
        );
        let rows = self.command_rows();
        if rows.is_empty() {
            frame.render_widget(
                Paragraph::new(" Nic nenalezeno. Ctrl+U vymaže hledání.").style(p.base),
                slots[1],
            );
        } else {
            let mut state = ListState::default().with_selected(Some(index));
            let items = rows.iter().map(|(label, action)| {
                ListItem::new(*label).style(if action.is_none() {
                    p.base.fg(p.muted)
                } else {
                    p.base
                })
            });
            frame.render_stateful_widget(
                List::new(items)
                    .highlight_symbol("> ")
                    .highlight_style(p.selected),
                slots[1],
                &mut state,
            );
        }
        frame.render_widget(
            Paragraph::new(format!(
                " {} voleb   ↑↓ výběr   Enter otevřít   Esc zpět",
                rows.len() - usize::from(self.ui.commands.trim().is_empty())
            ))
            .style(p.menu),
            slots[2],
        );
    }

    pub(super) fn command_key(&mut self, key: KeyEvent, index: usize) {
        let rows = self.command_rows();
        let last = rows.len().saturating_sub(1);
        match key.code {
            K::Esc => self.menu = None,
            K::Home => self.menu = Some(0),
            K::End => self.menu = Some(last),
            K::Up => self.menu = Some(index.saturating_sub(1)),
            K::Down => self.menu = Some((index + 1).min(last)),
            K::PageUp => self.menu = Some(index.saturating_sub(8)),
            K::PageDown => self.menu = Some((index + 8).min(last)),
            K::Enter => {
                if let Some((_, Some(action))) = rows.get(index) {
                    self.menu = None;
                    self.ui.commands.clear();
                    self.help = false;
                    self.ui.messages = false;
                    self.run(*action);
                }
            }
            _ if edit(&mut self.ui.commands, key) => self.menu = Some(0),
            _ => (),
        }
    }

    pub(super) fn draw_help(&self, frame: &mut Frame, p: Palette) {
        let area = centered(frame.area(), 82, 30);
        frame.render_widget(Clear, area);
        let block = self.block(
            format!(" Nápověda • {} • ↑↓ PgDn • Esc zavře ", PAGES[self.page]),
            p,
        );
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let mut lines = vec![Line::styled(self.shortcuts(), p.base.fg(p.accent))];
        for (keys, description) in HELP {
            lines.push(Line::from(vec![
                Span::styled(
                    format!(" {keys:<13}"),
                    p.base.fg(p.accent).add_modifier(Modifier::BOLD),
                ),
                Span::raw(*description),
            ]));
        }
        self.draw_scrollable(frame, inner, p, Paragraph::new(lines));
    }

    pub(super) fn draw_messages(&self, frame: &mut Frame, p: Palette) {
        let area = centered(frame.area(), 88, 23);
        frame.render_widget(Clear, area);
        let block = self.block(" Zprávy • ↑↓ PgDn • Esc zavře ", p);
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let mut lines = vec![format!("Stav: {}", safe_text(&self.session.status))];
        for (label, entry) in [
            ("Chyba", self.session.error.as_deref()),
            (
                "Hostitel",
                self.session
                    .host_error
                    .as_deref()
                    .or(self.session.host_message.as_deref()),
            ),
            ("Test", self.session.test_result.as_deref()),
            ("Harbor", Some(self.status.as_str())),
        ] {
            if let Some(text) = entry.filter(|s| !s.is_empty()) {
                lines.push(format!("{label}: {}", safe_text(text)));
            }
        }
        if !self.session.change_output.is_empty() {
            lines.push("\nVýstup poslední změny:".into());
            lines.extend(self.session.change_output.iter().map(|s| safe_text(s)));
        }
        self.draw_scrollable(frame, inner, p, Paragraph::new(lines.join("\n")));
    }
    fn draw_scrollable(&self, frame: &mut Frame, inner: Rect, p: Palette, text: Paragraph<'_>) {
        let text = text.wrap(Wrap { trim: false });
        self.ui.help_end.set(
            text.line_count(inner.width)
                .saturating_sub(inner.height as usize)
                .min(u16::MAX as usize),
        );
        let offset = self.ui.help_scroll.min(self.ui.help_end.get());
        frame.render_widget(text.scroll((offset as u16, 0)).style(p.base), inner);
    }

    fn filterable(&self) -> bool {
        !matches!(self.page, SERVER | SETTINGS)
    }
    fn table_mode(&self) -> bool {
        self.page == DATABASES && self.detail_focus
    }

    pub(super) fn filter_key(&mut self, key: KeyEvent) -> bool {
        if self.ui.filter_before.is_none() {
            return false;
        }
        if self.table_mode() {
            match key.code {
                K::Esc => {
                    if let Some((text, row, _)) = self.ui.filter_before.take() {
                        self.ui.table_filter = text;
                        self.table_cursor = row;
                    }
                }
                K::Enter => self.ui.filter_before = None,
                K::Up => self.table_cursor = self.table_cursor.saturating_sub(1),
                K::Down => {
                    self.table_cursor =
                        (self.table_cursor + 1).min(self.visible_tables().len().saturating_sub(1))
                }
                _ if edit(&mut self.ui.table_filter, key) => self.table_cursor = 0,
                _ => (),
            }
            return true;
        }
        match key.code {
            K::Esc => {
                if let Some((text, row, id)) = self.ui.filter_before.take() {
                    self.filters[self.page] = text;
                    self.selected = row;
                    self.selected_key = id;
                    self.reconcile_selection();
                }
            }
            K::Enter => self.ui.filter_before = None,
            K::Up => self.selected = self.selected.saturating_sub(1),
            K::Down => self.selected = (self.selected + 1).min(self.row_count().saturating_sub(1)),
            _ if edit(&mut self.filters[self.page], key) => self.selected = 0,
            _ => (),
        }
        true
    }

    pub(super) fn shortcut(&mut self, key: KeyEvent) -> bool {
        use Action::*;
        if key.modifiers.intersects(M::CONTROL | M::ALT) {
            return false;
        }
        let action = match (self.page, key.code) {
            (_, K::Char(':')) => {
                self.ui.commands.clear();
                self.menu = Some(0);
                return true;
            }
            (_, K::Char('?')) => Help,
            (DATABASES, K::Char('/')) if self.table_mode() => {
                self.ui.filter_before =
                    Some((self.ui.table_filter.clone(), self.table_cursor, None));
                return true;
            }
            (DATABASES, K::Char('x')) if self.table_mode() => {
                self.ui.table_filter.clear();
                self.table_cursor = 0;
                return true;
            }
            (_, K::Char('/')) if self.filterable() => {
                self.ui.filter_before = Some((
                    self.filter().into(),
                    self.selected,
                    self.selected_key.clone(),
                ));
                self.detail_focus = false;
                self.horizontal = 0;
                self.detail_scroll = 0;
                return true;
            }
            (_, K::Char('x')) if self.filterable() => {
                self.filters[self.page].clear();
                match self.page {
                    PROCESSES => {
                        self.ui.active_only = false;
                        self.long = false;
                    }
                    HEALTH => self.ui.severity_only = false,
                    SERVICE => self.log_level = 0,
                    VARIABLES => {
                        self.changed_only = false;
                        self.key_only = false;
                    }
                    _ => (),
                }
                self.reset_cursor();
                return true;
            }
            (_, K::Char('v')) => Page(PERFORMANCE),
            (_, K::Char('r')) => Page(REPLICATION),
            (_, K::Char('=')) => Page(COMPARE),
            (_, K::F(2)) => Page(CONSOLE),
            (_, K::F(5)) => Refresh,
            (SERVER, K::Char('z')) => {
                self.locks_view = false;
                ToggleLocks
            }
            (PROCESSES, K::Char('z')) => ToggleLocks,
            (PROCESSES, K::Char('d')) if !self.locks_view => ToggleLong,
            (PROCESSES, K::Char('b')) if self.locks_view => {
                self.jump_blocker();
                return true;
            }
            (PROCESSES, K::Char('a')) if !self.locks_view => {
                self.ui.active_only = !self.ui.active_only;
                self.reset_cursor();
                return true;
            }
            (DATABASES, K::Char('s')) => {
                self.ui.by_size = !self.ui.by_size;
                self.reset_cursor();
                return true;
            }
            (DATABASES, K::Char('t')) => ToggleSystem,
            (ACCOUNTS, K::Char('u')) => EditPrivileges,
            (ACCOUNTS, K::Char('n')) => CreateAccount,
            (PROFILES, K::Char('n')) => NewProfile,
            (HEALTH, K::Char('h')) => {
                self.ui.severity_only = !self.ui.severity_only;
                self.reset_cursor();
                return true;
            }
            (VARIABLES, K::Char('k')) => ToggleKeyVariables,
            (VARIABLES, K::Char('m')) => ToggleChangedVariables,
            (VARIABLES, K::Char('e')) => SetVariable,
            (SERVICE, K::Char('l')) => LogsLevel,
            (SERVICE, K::Char('j')) => LogsSource,
            (BACKUPS, K::Char('p')) => BackupCheck,
            (BACKUPS, K::Char('o')) => BackupVerify,
            (BACKUPS, K::Char('n')) => BackupStart,
            (PERFORMANCE, K::Char('s')) => {
                self.ui.performance_sort = (self.ui.performance_sort + 1) % 4;
                self.reset_cursor();
                return true;
            }
            (PERFORMANCE, K::Char('e')) => ExplainSample,
            (CONSOLE, K::Char('c')) => ConsoleExport,
            (CONSOLE, K::F(6)) => ConsoleCancel,
            (COMPARE, K::Char('n')) => CompareRun,
            (COMPARE, K::Char('c')) => CompareExport,
            _ => return false,
        };
        self.run(action);
        true
    }

    pub(super) fn reset_cursor(&mut self) {
        self.ui.pending_thread = None;
        self.ui.pending_channel = None;
        self.ui.table_filter.clear();
        self.selected = 0;
        self.selected_key = None;
        self.detail_focus = false;
        self.detail_scroll = 0;
        self.horizontal = 0;
        self.table_cursor = 0;
        self.table_overlay = false;
    }

    pub(super) fn refresh_current(&mut self) {
        if self.page == BACKUPS {
            self.reload_backups();
        }
        if self.page == SERVICE {
            self.run(Action::HostRefresh);
        }
        if self.session.snapshot.is_none() {
            if !matches!(self.page, BACKUPS | SERVICE) {
                self.say("F3 • Vyberte připojení.");
            }
            return;
        }
        self.session.request(Operation::Refresh);
        let operation = match self.page {
            VARIABLES => Operation::Variables,
            HEALTH => Operation::Health,
            PROCESSES if self.locks_view => {
                self.locks_requested = Some(Instant::now());
                Operation::Locks
            }
            PERFORMANCE => {
                self.session.host_slow_log = None;
                Operation::Performance
            }
            REPLICATION => Operation::Replication,
            DATABASES | ACCOUNTS => {
                self.enter();
                return;
            }
            _ => return,
        };
        self.session.request(operation);
    }

    fn jump_blocker(&mut self) {
        let thread = self.transactions().get(self.selected).map(|t| t.thread);
        let Some(locks) = &self.session.locks else {
            return;
        };
        let target = locks
            .waits
            .iter()
            .find(|w| Some(w.waiting_thread) == thread)
            .map(|w| w.blocking_thread);
        if let Some(id) = target.filter(|id| locks.transactions.iter().any(|t| t.thread == *id)) {
            self.focus_thread(id);
        } else {
            self.say("Pro tuto transakci není ve výpisu blokující spojení.");
        }
    }
}

fn edit(text: &mut String, key: KeyEvent) -> bool {
    match key.code {
        K::Char('u') if key.modifiers.contains(M::CONTROL) => text.clear(),
        K::Backspace => {
            text.pop();
        }
        K::Char(c) if !c.is_control() && !key.modifiers.intersects(M::CONTROL | M::ALT) => {
            text.push(c)
        }
        _ => return false,
    }
    true
}

pub(super) const HELP: &[(&str, &str)] = &[
    (": / F10", "Akce: hledejte i bez diakritiky"),
    ("F9 / Alt+M", "Další zkratky pro nabídku"),
    ("/", "Živý filtr • Enter uložit, Esc vrátit"),
    ("Ctrl+U / x", "Smazat vstup / zrušit filtry seznamu"),
    ("↑↓ PgUp PgDn", "Výběr • Home a End skok na kraj"),
    ("Tab / ←→", "Seznam a detail / posun do stran"),
    ("F5", "Obnovit data stránky, nespouští SQL znovu"),
    ("F4", "Zprávy, chyby a výstup poslední změny"),
    ("1 2 3 4 5", "Server, databáze, účty, spojení, proměnné"),
    ("6 7 8 9 0", "Doktor, služba, zálohy, profily, vzhled"),
    ("[ ]", "Předchozí / další stránka"),
    ("v r F2 =", "Výkon, replikace, SQL, porovnání"),
    ("F3", "Profily • Shift+Tab → Připojit"),
    ("Esc", "Zpět • formulář lze obnovit přes F10"),
    ("Ctrl+C", "Ukončit po dokončení zápisů a úloh záloh"),
    ("Server", "Enter otevře cíl, Tab popis a omezení"),
    ("Spojení", "a aktivní, d dlouhé, z zámky, b blokátor"),
    ("Databáze", "s řazení, t systémové, Tab → Enter DDL"),
    ("Proměnné", "k klíčové, m změněné, e změna do restartu"),
    ("Účty", "u oprávnění, mezerník přepne volbu"),
    ("Výkon", "s čas/průměr/počet/řádky, e EXPLAIN"),
    ("Zálohy", "p kontrola obnovy bez zápisu, o ověřit"),
    ("SQL", "Ctrl+P/N historie v poli SQL, F6 zrušit"),
    ("Potvrzení", "Tab volba, ↑↓ náhled, výchozí zrušit"),
    ("DEMO", "Simulace • žádné připojení k databázi"),
];
