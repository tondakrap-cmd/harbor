use crossterm::event::{KeyCode as K, KeyEvent, KeyEventKind, KeyModifiers as M};
use harbor_core::*;
use harbor_themes::{rgb, terminal, ThemeId};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Borders, Clear, List, ListItem, ListState, Paragraph, Sparkline, Wrap,
    },
    Frame,
};
use std::collections::BTreeSet;
use std::time::Instant;
use zeroize::Zeroizing;

mod cockpit;
mod workbench;
use workbench::{clip, input_tail, Workbench};

const PAGES: [&str; 14] = [
    "Server",
    "Databáze",
    "Účty",
    "Spojení",
    "Proměnné",
    "Doktor",
    "Služba",
    "Zálohy",
    "Profily",
    "Nastavení",
    "Výkon",
    "Replikace",
    "Konzole",
    "Porovnání",
];
const SERVER: usize = 0;
const DATABASES: usize = 1;
const ACCOUNTS: usize = 2;
const PROCESSES: usize = 3;
const VARIABLES: usize = 4;
const HEALTH: usize = 5;
const SERVICE: usize = 6;
const BACKUPS: usize = 7;
const PROFILES: usize = 8;
const SETTINGS: usize = 9;
const PERFORMANCE: usize = 10;
const REPLICATION: usize = 11;
const CONSOLE: usize = 12;
const COMPARE: usize = 13;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Page(usize),
    Help,
    Refresh,
    NewProfile,
    Demo,
    Disconnect,
    CreateDatabase,
    DropDatabase,
    TableDetail,
    Maintenance,
    CreateAccount,
    CreateRole,
    ChangePassword,
    EditPrivileges,
    Template,
    AccountProperties,
    RoleMembership,
    DefaultRole,
    DropAccount,
    KillQuery,
    SetVariable,
    RunHealth,
    ToggleLocks,
    KillConnection,
    PerformanceReload,
    EnableSlowLog,
    ResetStats,
    ExplainSample,
    ReplicationReload,
    ReplicaStart,
    ReplicaStop,
    PurgeBinlogs,
    CompareRun,
    CompareExport,
    ConsoleRun,
    ConsoleCancel,
    ConsoleExport,
    HostRefresh,
    ServiceStart,
    ServiceRestart,
    ServiceStop,
    LogsSource,
    LogsLevel,
    ConfigRemove,
    VariableToConfig,
    BackupStart,
    BackupVerify,
    BackupCheck,
    BackupRestore,
    BackupDelete,
    JobCancel,
    ScheduleCreate,
    ScheduleRemove,
    Search,
    ToggleSystem,
    ToggleLong,
    ToggleKeyVariables,
    ToggleChangedVariables,
    NextTheme,
    ResumeDraft,
    DeleteProfile,
    RetryPasswordRemovals,
    Quit,
    CheckUpdate,
    InstallUpdate,
}
const MENU: &[(&str, Action)] = &[
    ("Server (1)", Action::Page(SERVER)),
    ("Databáze (2)", Action::Page(DATABASES)),
    ("Uživatelé (3)", Action::Page(ACCOUNTS)),
    ("Spojení (4)", Action::Page(PROCESSES)),
    ("Proměnné (5)", Action::Page(VARIABLES)),
    ("Doktor (6)", Action::Page(HEALTH)),
    ("Služba a logy (7)", Action::Page(SERVICE)),
    ("Zálohy (8)", Action::Page(BACKUPS)),
    ("Profily (9, F3)", Action::Page(PROFILES)),
    ("Nastavení (0)", Action::Page(SETTINGS)),
    ("Výkon a dotazy (v)", Action::Page(PERFORMANCE)),
    ("Replikace (r)", Action::Page(REPLICATION)),
    ("SQL konzole (F2)", Action::Page(CONSOLE)),
    ("Porovnání serverů (=)", Action::Page(COMPARE)),
    ("Nápověda", Action::Help),
    ("Obnovit", Action::Refresh),
    ("Nový profil", Action::NewProfile),
    ("Otevřít DEMO", Action::Demo),
    ("Odpojit / zrušit připojování", Action::Disconnect),
    ("Databáze: vytvořit", Action::CreateDatabase),
    ("Databáze: smazat vybranou…", Action::DropDatabase),
    ("Tabulka: struktura a DDL", Action::TableDetail),
    (
        "Tabulka: údržba (ANALYZE/CHECK/OPTIMIZE/REPAIR)",
        Action::Maintenance,
    ),
    ("Účet: vytvořit", Action::CreateAccount),
    ("Role: vytvořit", Action::CreateRole),
    ("Účet: změnit heslo", Action::ChangePassword),
    ("Účet: upravit oprávnění…", Action::EditPrivileges),
    ("Účet: šablona oprávnění…", Action::Template),
    ("Účet: zámek, TLS a limity…", Action::AccountProperties),
    ("Účet: přidělit / odebrat roli…", Action::RoleMembership),
    ("Účet: výchozí role…", Action::DefaultRole),
    ("Účet / role: smazat…", Action::DropAccount),
    ("Spojení: ukončit vybraný dotaz", Action::KillQuery),
    ("Spojení: ukončit celé spojení…", Action::KillConnection),
    ("Spojení: transakce a zámky ano/ne", Action::ToggleLocks),
    ("Výkon: načíst znovu", Action::PerformanceReload),
    ("Výkon: zapnout log pomalých dotazů…", Action::EnableSlowLog),
    ("Výkon: vynulovat statistiky…", Action::ResetStats),
    ("Výkon: EXPLAIN vzorku v konzoli", Action::ExplainSample),
    ("Replikace: načíst znovu", Action::ReplicationReload),
    ("Replikace: spustit vybrané spojení", Action::ReplicaStart),
    ("Replikace: zastavit vybrané spojení…", Action::ReplicaStop),
    ("Binlogy: smazat starší než vybraný…", Action::PurgeBinlogs),
    ("Porovnání: spustit…", Action::CompareRun),
    ("Porovnání: uložit do CSV…", Action::CompareExport),
    ("Konzole: spustit dotaz…", Action::ConsoleRun),
    ("Konzole: zrušit běžící dotaz", Action::ConsoleCancel),
    ("Konzole: uložit výsledek do CSV…", Action::ConsoleExport),
    ("Proměnná: změnit hodnotu (SET GLOBAL)", Action::SetVariable),
    ("Doktor: spustit kontrolu", Action::RunHealth),
    (
        "Služba: obnovit stav, konfiguraci a log",
        Action::HostRefresh,
    ),
    ("Služba: spustit", Action::ServiceStart),
    ("Služba: restartovat…", Action::ServiceRestart),
    ("Služba: zastavit…", Action::ServiceStop),
    ("Log: události / error log", Action::LogsSource),
    ("Log: vše / varování a chyby / chyby", Action::LogsLevel),
    ("Konfigurace: odebrat volbu Harboru…", Action::ConfigRemove),
    ("Proměnná: uložit do konfigurace…", Action::VariableToConfig),
    ("Záloha: vytvořit…", Action::BackupStart),
    ("Záloha: ověřit vybranou", Action::BackupVerify),
    ("Záloha: kontrola obnovy bez zápisu", Action::BackupCheck),
    ("Záloha: obnovit vybranou…", Action::BackupRestore),
    ("Záloha: smazat vybraný soubor…", Action::BackupDelete),
    ("Úloha: zrušit běžící", Action::JobCancel),
    ("Plán záloh: vytvořit…", Action::ScheduleCreate),
    ("Plán záloh: odebrat…", Action::ScheduleRemove),
    ("Hledat", Action::Search),
    ("Systémové databáze ano/ne", Action::ToggleSystem),
    ("Jen dlouhé dotazy ano/ne", Action::ToggleLong),
    ("Jen klíčové proměnné ano/ne", Action::ToggleKeyVariables),
    (
        "Jen změněné proměnné ano/ne",
        Action::ToggleChangedVariables,
    ),
    ("Další motiv (zachová formulář)", Action::NextTheme),
    ("Rozpracovaný formulář", Action::ResumeDraft),
    ("Odstranit vybraný uložený profil", Action::DeleteProfile),
    (
        "Dokončit odstranění hesel smazaných profilů",
        Action::RetryPasswordRemovals,
    ),
    ("Konec", Action::Quit),
    ("Aktualizace: zkontrolovat vydání", Action::CheckUpdate),
    (
        "Aktualizace: nainstalovat novější verzi…",
        Action::InstallUpdate,
    ),
];
/// Actions of a screen, offered first in the menu (F10) on that screen.
fn page_actions(page: usize) -> &'static [Action] {
    match page {
        DATABASES => &[
            Action::CreateDatabase,
            Action::TableDetail,
            Action::Maintenance,
            Action::DropDatabase,
            Action::Search,
            Action::ToggleSystem,
        ],
        ACCOUNTS => &[
            Action::EditPrivileges,
            Action::Template,
            Action::ChangePassword,
            Action::AccountProperties,
            Action::RoleMembership,
            Action::DefaultRole,
            Action::CreateAccount,
            Action::CreateRole,
            Action::DropAccount,
            Action::Search,
        ],
        PROCESSES => &[
            Action::ToggleLocks,
            Action::KillQuery,
            Action::KillConnection,
            Action::Search,
            Action::ToggleLong,
        ],
        PERFORMANCE => &[
            Action::PerformanceReload,
            Action::ExplainSample,
            Action::EnableSlowLog,
            Action::ResetStats,
            Action::Search,
        ],
        REPLICATION => &[
            Action::ReplicationReload,
            Action::ReplicaStart,
            Action::ReplicaStop,
            Action::PurgeBinlogs,
        ],
        COMPARE => &[Action::CompareRun, Action::CompareExport, Action::Search],
        CONSOLE => &[
            Action::ConsoleRun,
            Action::ConsoleCancel,
            Action::ConsoleExport,
        ],
        VARIABLES => &[
            Action::SetVariable,
            Action::VariableToConfig,
            Action::Search,
            Action::ToggleKeyVariables,
            Action::ToggleChangedVariables,
        ],
        HEALTH => &[Action::RunHealth, Action::Search],
        SERVICE => &[
            Action::HostRefresh,
            Action::ServiceStart,
            Action::ServiceRestart,
            Action::ServiceStop,
            Action::LogsSource,
            Action::LogsLevel,
            Action::ConfigRemove,
            Action::Search,
        ],
        BACKUPS => &[
            Action::BackupStart,
            Action::BackupVerify,
            Action::BackupCheck,
            Action::BackupRestore,
            Action::BackupDelete,
            Action::JobCancel,
            Action::ScheduleCreate,
            Action::ScheduleRemove,
        ],
        PROFILES => &[
            Action::NewProfile,
            Action::DeleteProfile,
            Action::RetryPasswordRemovals,
            Action::Demo,
        ],
        SETTINGS => &[Action::CheckUpdate, Action::InstallUpdate],
        _ => &[Action::Refresh, Action::Demo, Action::Disconnect],
    }
}
/// Menu rows: this screen's actions, a separator (None), then everything else.
fn menu_items(page: usize) -> Vec<(&'static str, Option<Action>)> {
    let first = page_actions(page);
    let label = |action: Action| {
        MENU.iter()
            .find(|(_, a)| *a == action)
            .map(|(l, _)| *l)
            .unwrap_or("")
    };
    let mut items: Vec<(&'static str, Option<Action>)> =
        first.iter().map(|a| (label(*a), Some(*a))).collect();
    items.push(("────────── všechny akce ──────────", None));
    items.extend(
        MENU.iter()
            .filter(|(_, a)| !first.contains(a))
            .map(|(l, a)| (*l, Some(*a))),
    );
    items
}
/// Values are wiped on drop; dialogs are moved (suspended/restored), never cloned, so a
/// typed password exists in one buffer only.
struct Field {
    label: String,
    value: Zeroizing<String>,
    secret: bool,
    cursor: Option<usize>,
}
impl Field {
    fn new(label: &str, value: &str) -> Self {
        Self {
            label: label.into(),
            value: Zeroizing::new(value.into()),
            secret: false,
            cursor: None,
        }
    }
    fn password() -> Self {
        Self {
            label: "Heslo (pouze v paměti)".into(),
            value: Zeroizing::new(String::new()),
            secret: true,
            cursor: None,
        }
    }
    fn secret(&self) -> Secret {
        Secret(self.value.clone())
    }
    fn hidden(label: &str) -> Self {
        Self {
            label: label.into(),
            value: Zeroizing::new(String::new()),
            secret: true,
            cursor: None,
        }
    }
    /// Secret or None when left empty.
    fn optional_secret(&self) -> Option<Secret> {
        (!self.value.is_empty()).then(|| self.secret())
    }
    fn edit(&mut self, key: KeyEvent) {
        let at = self.cursor.unwrap_or(self.value.len());
        let previous = || {
            self.value[..at]
                .char_indices()
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        let next = || at + self.value[at..].chars().next().map_or(0, char::len_utf8);
        match key.code {
            K::Char('u') if key.modifiers.contains(M::CONTROL) => {
                self.value = Zeroizing::new(String::new());
                self.cursor = None;
            }
            K::Left => self.cursor = Some(previous()),
            K::Right => self.cursor = Some(next()),
            K::Home => self.cursor = Some(0),
            K::End => self.cursor = None,
            K::Backspace if at > 0 => {
                let prev = previous();
                self.value.remove(prev);
                self.cursor = Some(prev);
            }
            K::Delete if at < self.value.len() => {
                self.value.remove(at);
            }
            K::Char(c) if !c.is_control() && !key.modifiers.intersects(M::CONTROL | M::ALT) => {
                self.value.insert(at, c);
                self.cursor = Some(at + c.len_utf8());
            }
            _ => (),
        }
    }
    fn display(&self, focused: bool, width: usize) -> String {
        let mask = |s: &str| {
            if self.secret {
                "*".repeat(s.chars().count())
            } else {
                safe_text(s)
            }
        };
        if !focused {
            return clip(&mask(&self.value), width);
        }
        let (before, after) = self.value.split_at(self.cursor.unwrap_or(self.value.len()));
        let before = input_tail(&mask(before), width.saturating_sub(2));
        let room = width.saturating_sub(Line::from(before.as_str()).width() + 1);
        format!(
            "{before}{}{}",
            if after.is_empty() { "_" } else { "│" },
            clip(&mask(after), room)
        )
    }
}
/// Selected row identity; the index follows it when a refresh reorders the list.
#[derive(Clone, PartialEq, Debug)]
enum RowKey {
    Incident(String, Option<u64>, Option<String>),
    Database(String),
    Account(Account),
    Process(u64),
    Variable(String),
    Finding(String),
    Backup(std::path::PathBuf),
    Log(usize),
    Profile(String),
    Statement(String, String),
}
enum Outcome {
    Keep,
    Close,
    Suspend,
}
#[derive(Clone)]
enum Kind {
    /// Id of the saved profile being edited; None = new profile.
    Profile(Option<String>),
    Database,
    Account,
    Password(Account),
    Role,
    RoleMembership(Account),
    DefaultRole(Account),
    Template(Account),
    Properties(Account),
    /// Maintenance of a table in this database.
    Maintenance(String),
    Variable(Variable),
    Backup,
    Verify(std::path::PathBuf),
    Restore {
        path: std::path::PathBuf,
        check: bool,
    },
    Schedule,
    Unschedule,
    /// Value of this option in Harbor's option file.
    ConfigValue(String),
    Console,
    ConsoleExport,
    Compare,
    CompareExport,
    ConfigRemove,
    /// Search for the list on this page.
    Search(usize),
}
impl Kind {
    fn account(&self) -> Option<&Account> {
        match self {
            Self::Password(a)
            | Self::RoleMembership(a)
            | Self::DefaultRole(a)
            | Self::Template(a)
            | Self::Properties(a) => Some(a),
            _ => None,
        }
    }
    /// Bound to objects of the connected server (dropped on a server switch).
    fn server_bound(&self) -> bool {
        self.account().is_some()
            || matches!(
                self,
                Self::Maintenance(_)
                    | Self::Console
                    | Self::Compare
                    | Self::Database
                    | Self::Account
                    | Self::Role
                    | Self::Variable(_)
                    | Self::Backup
                    | Self::Schedule
                    | Self::Restore { .. }
                    | Self::ConfigValue(_)
                    | Self::ConfigRemove
            )
    }
}
struct Dialog {
    kind: Kind,
    fields: Vec<Field>,
    focus: usize,
}
/// Checkbox list of an account's privileges at one scope.
struct PrivilegePicker {
    account: Account,
    /// Scope picked from the existing grants (keeps wildcard patterns verbatim).
    fixed: Option<GrantScope>,
    scope_text: String,
    loaded_for: Option<GrantScope>,
    wanted: BTreeSet<String>,
    /// 0 = scope line, 1..=n privileges, then the two buttons.
    cursor: usize,
}
impl PrivilegePicker {
    fn scope(&self) -> Result<GrantScope> {
        match &self.fixed {
            Some(scope) => Ok(scope.clone()),
            None => GrantScope::parse(&self.scope_text),
        }
    }
    fn options(&self) -> Vec<&'static str> {
        match self.scope() {
            Ok(scope) => scope
                .privileges()
                .iter()
                .copied()
                .chain([GRANT_OPTION])
                .collect(),
            Err(_) => Vec::new(),
        }
    }
}
fn scope_text(scope: &GrantScope) -> String {
    match scope {
        GrantScope::Global => "*.*".into(),
        GrantScope::Database(db) => format!("{db}.*"),
        GrantScope::DatabasePattern(p) => format!("{p}.*"),
        GrantScope::Table(db, t) => format!("{db}.{t}"),
    }
}
// At most one confirmation exists at a time; boxing would only add indirection.
#[allow(clippy::large_enum_variant)]
enum Pending {
    Server(Change),
    DeleteProfile {
        id: String,
    },
    Restore(RestoreRequest),
    DeleteBackup(std::path::PathBuf),
    Schedule(schedule::Schedule),
    Unschedule(String),
    /// Action and the service unit (typed to confirm a stop).
    Service(ServiceAction, String),
    /// The complete new content of Harbor's option file.
    WriteConfig(Vec<(String, String)>),
    /// A console statement that writes: (database, SQL).
    ConsoleWrite(String, String),
    /// Install a newer Harbor package after the user confirms.
    Update(UpdateOffer),
}
struct Confirmation {
    action: Pending,
    yes: bool,
    scroll: u16,
    /// A target that went stale must be reviewed again, even after reconnection.
    invalid: Option<&'static str>,
    /// Name typed to unlock a destructive change.
    typed: String,
}
impl Confirmation {
    fn new(action: Pending) -> Self {
        Self {
            action,
            yes: false,
            scroll: 0,
            invalid: None,
            typed: String::new(),
        }
    }
    fn required_name(&self) -> Option<&str> {
        match &self.action {
            Pending::Server(change) => change.destructive_name(),
            Pending::Restore(r) if r.replace => Some(&r.target),
            Pending::Service(ServiceAction::Stop, unit) => Some(unit),
            _ => None,
        }
    }
    fn blocked(&self, session: &Session) -> Option<&'static str> {
        if self.invalid.is_some() {
            return self.invalid;
        }
        if !matches!(
            self.action,
            Pending::Server(_)
                | Pending::Restore(_)
                | Pending::ConsoleWrite(..)
                | Pending::Service(..)
                | Pending::WriteConfig(_)
        ) {
            return None;
        }
        if session.read_only() {
            return Some("Profil je jen pro čtení. Zápis nebyl proveden.");
        }
        if session.restore_blocks_writes() {
            return Some("Zápis odmítnut. Vyčkejte na dokončení obnovy a nový snímek serveru.");
        }
        if let Pending::Service(ServiceAction::Start, unit) = &self.action {
            // A stopped database cannot refresh its SQL snapshot. Only the
            // independently verified host status may authorize this exception.
            let same_unit = session
                .profile
                .as_ref()
                .is_some_and(|p| &p.host.service == unit);
            return (!same_unit || !session.can_start_service()).then_some(
                "Spuštění nelze ověřit. Na stránce Služba stiskněte F5 a zkontrolujte stav.",
            );
        }
        let Some(snapshot) = session
            .snapshot
            .as_ref()
            .filter(|_| !session.stale && session.profile.is_some())
        else {
            return Some("Neaktuální snímek. Zápis odmítnut. Obnovte spojení a znovu ověřte cíl.");
        };
        if let Pending::Server(Change::KillQuery { target } | Change::KillConnection { target }) =
            &self.action
        {
            let same = snapshot.processes.iter().any(|p| {
                p.id == target.id
                    && p.id != snapshot.source
                    && p.command != "Harbor"
                    && p.id != 0
                    && p.user == target.user
                    && p.host == target.host
                    && p.database == target.database
                    && p.query_id == target.query_id
                    && p.query == target.query
                    && p.command == target.command
                    && p.seconds >= target.seconds
                    && (!matches!(p.command.as_str(), "Query" | "Execute") || p.query_id != 0)
            });
            if !same
                || matches!(self.action, Pending::Server(Change::KillQuery { .. }))
                    && !target.running_query()
            {
                return Some("Cíl KILL se změnil nebo zmizel. Zkontrolujte znovu spojení.");
            }
        }
        None
    }
    /// Server changes and restores return to their suspended form when cancelled.
    fn returns_to_form(&self) -> bool {
        if matches!(self.action, Pending::Unschedule(_)) {
            return false;
        }
        !matches!(
            self.action,
            Pending::DeleteProfile { .. }
                | Pending::DeleteBackup(_)
                | Pending::Service(..)
                | Pending::Update(_)
        )
    }
}
pub struct App {
    session: Session,
    ui: Workbench,
    settings: Settings,
    store: Option<ConfigStore>,
    theme: ThemeId,
    colors: String,
    ascii: bool,
    page: usize,
    selected: usize,
    selected_key: Option<RowKey>,
    horizontal: usize,
    detail_scroll: u16,
    detail_focus: bool,
    /// Table under the cursor in the database detail (detail focus on Databáze).
    table_cursor: usize,
    /// Table structure overlay is open.
    table_overlay: bool,
    overlay_scroll: u16,
    menu: Option<usize>,
    help: bool,
    dialog: Option<Dialog>,
    suspended: Option<Dialog>,
    picker: Option<PrivilegePicker>,
    confirm: Option<Confirmation>,
    /// One search per page, like the desktop.
    filters: [String; 14],
    system: bool,
    long: bool,
    key_only: bool,
    changed_only: bool,
    status: String,
    status_at: std::time::Instant,
    /// Worker generation the selection and account-bound drafts belong to.
    scope_generation: u64,
    loaded_variables: Option<u64>,
    loaded_health: Option<u64>,
    backups: Vec<BackupFile>,
    backups_loaded: bool,
    jobs_finished_seen: usize,
    /// Installed timers; read with the backup list (asks systemctl), not per frame.
    schedules: Vec<schedule::InstalledSchedule>,
    /// Spojení shows open transactions and locks instead of the process list.
    locks_view: bool,
    locks_requested: Option<std::time::Instant>,
    loaded_performance: Option<u64>,
    loaded_replication: Option<u64>,
    log_from_file: bool,
    /// 0 = all, 1 = warnings and errors, 2 = errors.
    log_level: u8,
    updates: UpdateSession,
    pub quit: bool,
}
#[derive(Clone, Copy)]
struct Palette {
    base: Style,
    menu: Style,
    selected: Style,
    border: Color,
    accent: Color,
    error: Color,
    warning: Color,
    success: Color,
    muted: Color,
    panel: Color,
}
impl App {
    pub fn new(args: &[String]) -> Self {
        let store = ConfigStore::standard().ok();
        let loaded = store.as_ref().map(ConfigStore::load).transpose();
        let status = loaded
            .as_ref()
            .err()
            .map(ToString::to_string)
            .unwrap_or_default();
        let settings = loaded.ok().flatten().unwrap_or_default();
        let colors = args
            .iter()
            .find_map(|a| a.strip_prefix("--colors="))
            .unwrap_or(&settings.terminal_colors)
            .to_string();
        let ascii = args.iter().any(|a| a == "--ascii") || settings.ascii;
        let mut app = Self {
            theme: ThemeId::parse(&settings.tui_theme).unwrap_or(ThemeId::TurboClassic),
            colors,
            ascii,
            session: Session::default(),
            ui: Workbench::default(),
            settings,
            store,
            page: PROFILES,
            selected: 0,
            selected_key: None,
            horizontal: 0,
            detail_scroll: 0,
            detail_focus: false,
            table_cursor: 0,
            table_overlay: false,
            overlay_scroll: 0,
            menu: None,
            help: false,
            dialog: None,
            suspended: None,
            picker: None,
            confirm: None,
            filters: Default::default(),
            system: false,
            long: false,
            key_only: true,
            changed_only: false,
            status,
            status_at: std::time::Instant::now(),
            scope_generation: 0,
            loaded_variables: None,
            loaded_health: None,
            backups: Vec::new(),
            backups_loaded: false,
            jobs_finished_seen: 0,
            schedules: Vec::new(),
            locks_view: false,
            locks_requested: None,
            loaded_performance: None,
            loaded_replication: None,
            log_from_file: false,
            log_level: 0,
            updates: if cfg!(test) {
                UpdateSession::with_lookup(
                    Product::Tui,
                    std::sync::Arc::new(StaticReleaseLookup::default()),
                )
            } else {
                UpdateSession::new(Product::Tui)
            },
            quit: false,
        };
        if args.iter().any(|a| a == "--demo") {
            app.session.connect(
                Profile {
                    name: "Ukázkový server".into(),
                    ..Default::default()
                },
                Secret::default(),
                true,
            );
            app.page = SERVER;
        }
        app.scope_generation = app.session.worker.generation();
        app
    }
    fn recheck_confirmation(&mut self) {
        if let Some(confirm) = &mut self.confirm {
            confirm.invalid = confirm.blocked(&self.session);
        }
    }
    pub fn tick(&mut self) {
        self.session.tick(self.settings.refresh_seconds);
        let update_busy = self.updates.busy;
        self.updates.poll();
        if update_busy && !self.updates.busy {
            self.say(self.updates.message.clone());
        }
        self.sync_server_scope();
        self.recheck_confirmation();
        if !self.session.stale && self.session.snapshot.is_some() {
            self.ui.sample_at = Some(self.session.last_refresh);
        }
        self.reconcile_selection();
        self.autoload();
        self.host_autoload();
        self.follow_drilldown();
    }
    pub fn wakeup(&self) -> std::time::Duration {
        if self.updates.busy {
            std::time::Duration::from_millis(100)
        } else {
            self.session.next_wakeup(self.settings.refresh_seconds)
        }
    }
    pub fn finish_jobs(&mut self) {
        while self.session.has_pending_jobs()
            || self.session.has_unfinished_writes()
            || self.updates.installing()
        {
            self.session.tick(300);
            self.updates.poll();
            if self.session.has_pending_jobs()
                || self.session.has_unfinished_writes()
                || self.updates.installing()
            {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }
    /// Suppress repeated requests while a read is pending or has failed. Once a
    /// result arrives the cache itself is the marker: a restore may clear it
    /// without changing the server generation.
    fn autoload(&mut self) {
        let finished = self.session.jobs.iter().filter(|j| j.finished()).count();
        if self.page == BACKUPS && (!self.backups_loaded || finished != self.jobs_finished_seen) {
            self.jobs_finished_seen = finished;
            self.reload_backups();
        }
        let stale = self.session.stale;
        if stale || self.session.health.is_some() {
            self.loaded_health = None;
        }
        if stale || self.session.performance.is_some() {
            self.loaded_performance = None;
        }
        if stale || self.session.replication.is_some() {
            self.loaded_replication = None;
        }
        if stale || self.session.snapshot.is_none() {
            return;
        }
        let generation = self.session.worker.generation();
        if self.page == VARIABLES
            && self.session.variables.is_none()
            && self.loaded_variables != Some(generation)
        {
            self.loaded_variables = Some(generation);
            self.session.request(Operation::Variables);
        }
        if self.page == HEALTH
            && self.session.health.is_none()
            && self.loaded_health != Some(generation)
        {
            self.loaded_health = Some(generation);
            self.session.request(Operation::Health);
        }
        if self.page == PERFORMANCE
            && self.session.performance.is_none()
            && self.loaded_performance != Some(generation)
        {
            self.loaded_performance = Some(generation);
            self.session.request(Operation::Performance);
        }
        if self.page == REPLICATION
            && self.session.replication.is_none()
            && self.loaded_replication != Some(generation)
        {
            self.loaded_replication = Some(generation);
            self.session.request(Operation::Replication);
        }
        if self.page == PROCESSES
            && self.locks_view
            && self
                .locks_requested
                .is_none_or(|at| at.elapsed().as_secs() >= self.settings.refresh_seconds.max(2))
        {
            self.locks_requested = Some(std::time::Instant::now());
            self.session.request(Operation::Locks);
        }
    }
    fn reload_backups(&mut self) {
        if self.page == BACKUPS {
            self.remember_selection();
        }
        self.backups = try_list_backups(&self.settings.backup_dir()).unwrap_or_else(|e| {
            self.say(e.to_string());
            Vec::new()
        });
        self.schedules = schedule::try_list().unwrap_or_else(|e| {
            self.say(e.to_string());
            Vec::new()
        });
        self.backups_loaded = true;
        if self.page == BACKUPS {
            self.reconcile_selection();
        }
    }
    fn selected_backup(&mut self) -> Option<BackupFile> {
        let file = (self.page == BACKUPS)
            .then(|| self.archives().get(self.selected).copied().cloned())
            .flatten();
        if file.is_none() {
            self.say("Zálohu vyberte na obrazovce Zálohy (8).");
        }
        file
    }
    /// Loads the service page's data from the host, one command at a time.
    fn host_autoload(&mut self) {
        if self.session.host.is_none()
            || self.session.host_busy()
            || self.session.host_error.is_some()
        {
            return;
        }
        let snapshot = self.session.snapshot.clone();
        let datadir = snapshot
            .as_ref()
            .map(|s| s.datadir.clone())
            .unwrap_or_default();
        if self.page == SERVICE {
            if self.session.host_status.is_none() {
                self.session.host_request(HostRequest::Status { datadir });
            } else if self.session.host_config.is_none() {
                self.session.host_request(HostRequest::ReadConfig);
            } else if self.session.host_logs.is_none() {
                let file = snapshot.map(|s| s.log_error.clone()).filter(|f| {
                    (f.starts_with('/') || std::path::Path::new(f).is_absolute())
                        && self.log_from_file
                });
                self.session.host_request(HostRequest::Logs {
                    source: file.map(LogSource::File).unwrap_or(LogSource::Journal),
                    lines: 500,
                });
            }
        } else if self.page == VARIABLES && self.session.host_config.is_none() {
            self.session.host_request(HostRequest::ReadConfig);
        } else if self.page == PERFORMANCE && self.session.host_slow_log.is_none() {
            if let Some(Some(StatsSource::SlowLogFile(path))) =
                self.session.performance.as_ref().map(|p| p.source.clone())
            {
                self.session.host_request(HostRequest::SlowLog { path });
            }
        }
    }
    fn log_lines(&self) -> Vec<&String> {
        self.session
            .host_logs
            .as_ref()
            .map(|lines| {
                lines
                    .iter()
                    .filter(|l| {
                        let level = match self.log_level {
                            1 => l.contains("ERROR") || l.contains("[Warning]"),
                            2 => l.contains("ERROR"),
                            _ => true,
                        };
                        level && matches_filter(&self.filters[SERVICE], &[l])
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
    fn service_text(&self) -> String {
        let mut lines = Vec::new();
        if let Some(error) = &self.session.host_error {
            lines.push(format!("! {}", safe_text(error)));
        }
        if let Some(message) = &self.session.host_message {
            lines.push(safe_text(message));
        }
        match &self.session.host_status {
            Some(st) => {
                lines.push(format!(
                    "{} {} ({}) • PID {} • od {} • po startu: {}",
                    safe_text(&st.unit),
                    if st.running() { "BĚŽÍ" } else { "NEBĚŽÍ" },
                    safe_text(&st.sub),
                    st.pid,
                    safe_text(&st.since),
                    safe_text(&st.enabled)
                ));
                if let Some(disk) = &st.disk {
                    lines.push(format!(
                        "Disk {}: {} % obsazeno, volno {}{}",
                        safe_text(&disk.mount),
                        disk.used_percent(),
                        human_bytes(disk.available_kib * 1024),
                        if disk.used_percent() >= 85 {
                            " • DISK TÉMĚŘ PLNÝ"
                        } else {
                            ""
                        }
                    ));
                }
            }
            None if self.session.host.is_some() => lines.push("Zjišťuji stav služby…".into()),
            None => lines.push(
                if cfg!(windows) {
                    "F3 → profil → LOCAL pro Windows, SSH pro Linux."
                } else {
                    "Profil nemá přístup k serveru: F3 → profil → Přístup LOCAL nebo SSH."
                }
                .into(),
            ),
        }
        if let Some(config) = &self.session.host_config {
            lines.push(format!("Konfigurace Harboru: {}", safe_text(&config.path)));
            if config.entries.is_empty() {
                lines.push(
                    "  (prázdná; hodnoty ukládá Proměnné → F10 → uložit do konfigurace)".into(),
                );
            }
            for (name, value) in &config.entries {
                lines.push(format!("  {} = {}", safe_text(name), safe_text(value)));
            }
        }
        lines.push(format!(
            "Log: {} • {}",
            if self.log_from_file {
                "error log"
            } else {
                "události"
            },
            ["vše", "varování a chyby", "jen chyby"][self.log_level as usize % 3]
        ));
        lines.join("\n")
    }
    /// Harbor's option file with `name = value` set, checked against the variable.
    fn config_change(&self, name: &str, value: &str) -> Result<Vec<(String, String)>> {
        let config = self.session.host_config.as_ref().ok_or_else(|| {
            Error::Validation("Konfigurace serveru se ještě načítá; zkuste to za chvíli.".into())
        })?;
        if let Some(variable) = self
            .session
            .variables
            .as_ref()
            .and_then(|list| list.iter().find(|v| v.name == name))
        {
            let mut check = variable.clone();
            check.read_only = false;
            check.literal(value)?;
        }
        let entry = host::config_entry(name, value)?;
        let mut entries: Vec<(String, String)> = config
            .entries
            .iter()
            .filter(|(n, _)| *n != entry.0)
            .cloned()
            .collect();
        entries.push(entry);
        Ok(entries)
    }
    /// Statement statistics shown on Výkon (database source or the slow log file).
    fn statements(&self) -> Vec<StatementStat> {
        let mut items: Vec<_> = match self
            .session
            .performance
            .as_ref()
            .and_then(|p| p.source.clone())
        {
            Some(StatsSource::SlowLogFile(_)) => {
                self.session.host_slow_log.clone().unwrap_or_default()
            }
            _ => self
                .session
                .performance
                .as_ref()
                .map(|p| p.statements.clone())
                .unwrap_or_default(),
        }
        .into_iter()
        .filter(|s| matches_filter(&self.filters[PERFORMANCE], &[&s.query, &s.schema]))
        .collect();
        items.sort_by(|a, b| match self.ui.performance_sort {
            1 => b.average_ms().total_cmp(&a.average_ms()),
            2 => b.count.cmp(&a.count),
            3 => b.rows_examined.cmp(&a.rows_examined),
            _ => b.total_seconds.total_cmp(&a.total_seconds),
        });
        items
    }
    fn transactions(&self) -> Vec<Transaction> {
        self.session
            .locks
            .as_ref()
            .map(|r| {
                r.transactions
                    .iter()
                    .filter(|t| {
                        matches_filter(
                            &self.filters[PROCESSES],
                            &[
                                &format!("#{}", t.thread),
                                &t.user,
                                &t.database,
                                &t.host,
                                &t.command,
                                &t.query,
                                &t.state,
                            ],
                        )
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }
    /// Rows of Replikace: replication channels first, then binary logs.
    fn replication_rows(&self) -> Vec<(String, String)> {
        let Some(r) = &self.session.replication else {
            return Vec::new();
        };
        let mut rows: Vec<(String, String)> = r
            .channels
            .iter()
            .map(|c| {
                (
                    format!("channel:{}", c.name),
                    format!(
                        "{} Replikace {} z {} • IO {} SQL {} • zpoždění {}",
                        if c.healthy() { "●" } else { "✗" },
                        safe_text(&c.label()),
                        safe_text(&c.master),
                        safe_text(&c.io_running),
                        safe_text(&c.sql_running),
                        c.seconds_behind
                            .map(|s| format!("{s} s"))
                            .unwrap_or_else(|| "—".into())
                    ),
                )
            })
            .collect();
        rows.extend(r.binlogs.iter().map(|b| {
            (
                format!("binlog:{}", b.name),
                format!(
                    "  Binlog {:<28} {:>12}",
                    safe_text(&b.name),
                    human_bytes(b.bytes)
                ),
            )
        }));
        rows.retain(|(_, text)| matches_filter(&self.filters[REPLICATION], &[text]));
        rows
    }
    fn replication_text(&self) -> String {
        let Some(r) = &self.session.replication else {
            return "Načítám…".into();
        };
        let mut lines = vec![format!(
            "server_id {} • read_only {} • binlog {} {} • GTID binlog {} • GTID repliky {}",
            r.server_id,
            if r.read_only { "ano" } else { "ne" },
            if r.log_bin { "ZAP" } else { "VYP" },
            safe_text(&r.binlog_format),
            safe_text(&r.gtid_binlog_pos),
            safe_text(&r.gtid_slave_pos)
        )];
        if r.log_bin {
            lines.push(format!(
                "Binární logy: {} souborů, {} • automatické mazání {}",
                r.binlogs.len(),
                human_bytes(r.binlog_bytes()),
                if r.expire_seconds > 0.0 {
                    format!("po {:.1} dnech", r.expire_seconds / 86_400.0)
                } else {
                    "VYPNUTÉ".into()
                }
            ));
        }
        if !r.replicas.is_empty() {
            lines.push(format!(
                "Připojené repliky: {}",
                safe_text(&r.replicas.join(", "))
            ));
        }
        if let Some(g) = &r.galera {
            lines.push(format!(
                "Galera {}: uzel {} {} • cluster {} ({} uzlů) • flow control {:.1} %",
                safe_text(&g.cluster_name),
                safe_text(&g.node_name),
                safe_text(&g.local_state),
                safe_text(&g.cluster_status),
                g.cluster_size,
                g.flow_control_paused * 100.0
            ));
        }
        let rows = self.replication_rows();
        if let Some((key, _)) = rows.get(self.selected) {
            if let Some(name) = key.strip_prefix("channel:") {
                if let Some(c) = r.channels.iter().find(|c| c.name == name) {
                    lines.push(format!("Stav: {}", safe_text(&c.state)));
                    for error in [&c.last_io_error, &c.last_sql_error] {
                        if !error.is_empty() {
                            lines.push(format!("! {}", safe_text(error)));
                        }
                    }
                    lines.push("F10: spustit / zastavit replikaci".into());
                }
            } else {
                lines.push("F10: smazat starší binární logy než vybraný".into());
            }
        }
        lines.extend(r.notes.iter().map(|n| safe_text(n)));
        lines.join("\n")
    }
    fn differences(&self) -> Vec<Difference> {
        self.session
            .compare
            .as_ref()
            .and_then(|c| c.result())
            .and_then(|r| r.ok())
            .map(|r| {
                r.differences
                    .into_iter()
                    .filter(|d| {
                        matches_filter(&self.filters[COMPARE], &[&d.object, &d.left, &d.right])
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
    fn compare_text(&self) -> String {
        let Some(job) = &self.session.compare else {
            return "Porovná proměnné, účty s oprávněními a schémata (tabulky, sloupce, indexy)."
                .into();
        };
        match job.result() {
            None => format!("{} ({} s)", job.phase(), job.started.elapsed().as_secs()),
            Some(Err(error)) => format!("! {}", safe_text(&error)),
            Some(Ok(result)) => {
                let mut lines = vec![format!(
                    "Vlevo {} • vpravo {} • {} rozdílů • {} vždy odlišných proměnných vynecháno",
                    safe_text(&result.left),
                    safe_text(&result.right),
                    result.differences.len(),
                    result.ignored
                )];
                lines.extend(
                    result
                        .warnings
                        .iter()
                        .map(|w| format!("! {}", safe_text(w))),
                );
                if let Some(d) = self.differences().get(self.selected) {
                    lines.push(format!(
                        "{} • {} • {}",
                        d.area.label(),
                        d.kind.label(),
                        safe_text(&d.object)
                    ));
                    lines.push(format!(
                        "  vlevo:  {}",
                        if d.left.is_empty() {
                            "— neexistuje —".into()
                        } else {
                            safe_text(&d.left)
                        }
                    ));
                    lines.push(format!(
                        "  vpravo: {}",
                        if d.right.is_empty() {
                            "— neexistuje —".into()
                        } else {
                            safe_text(&d.right)
                        }
                    ));
                }
                lines.join("\n")
            }
        }
    }
    fn console_match(&self, row: &[Option<String>]) -> bool {
        let query = &self.filters[CONSOLE];
        query.is_empty()
            || row
                .iter()
                .any(|cell| matches_filter(query, &[cell.as_deref().unwrap_or("NULL")]))
    }
    fn console_grid(&self) -> (String, Vec<String>) {
        let Some(job) = &self.session.console else {
            return Default::default();
        };
        match job.result() {
            None => (
                String::new(),
                vec![format!(
                    "Běží {} s… (F6 zrušit)",
                    job.started.elapsed().as_secs()
                )],
            ),
            Some(Err(error)) => (String::new(), vec![format!("! {}", safe_text(&error))]),
            Some(Ok(result)) => {
                if let Some(n) = result.affected {
                    return (
                        String::new(),
                        vec![format!("Změněné řádky: {n} • {} ms", result.elapsed_ms)],
                    );
                }
                let widths: Vec<usize> = (0..result.columns.len())
                    .map(|c| {
                        result
                            .rows
                            .iter()
                            .map(|r| r[c].as_deref().unwrap_or("NULL").chars().count())
                            .chain([result.columns[c].chars().count()])
                            .max()
                            .unwrap_or(4)
                            .min(30)
                    })
                    .collect();
                let format_row = |values: Vec<&str>| {
                    values
                        .iter()
                        .zip(&widths)
                        .map(|(v, w)| {
                            let v: String = safe_text(v).chars().take(*w).collect();
                            format!("{v:<w$}", w = *w)
                        })
                        .collect::<Vec<_>>()
                        .join(" │ ")
                };
                let header = format_row(result.columns.iter().map(String::as_str).collect());
                let rows = result
                    .rows
                    .iter()
                    .filter(|row| self.console_match(row))
                    .map(|r| format_row(r.iter().map(|v| v.as_deref().unwrap_or("NULL")).collect()))
                    .collect();
                (header, rows)
            }
        }
    }
    fn console_text(&self) -> String {
        let Some(job) = &self.session.console else {
            return "F10 → Konzole: spustit dotaz… (jeden příkaz; čtení v transakci READ ONLY, zápis po potvrzení)".into();
        };
        let mut lines = vec![format!(
            "DB: {} • SQL: {}",
            if self.ui.console_db.is_empty() {
                "—".into()
            } else {
                safe_text(&self.ui.console_db)
            },
            safe_text(&job.statement)
        )];
        match job.result() {
            Some(Err(error)) => lines.push(format!("! {}", safe_text(&error))),
            Some(Ok(result)) => {
                if result.affected.is_none() {
                    lines.push(format!(
                        "Řádky: {}{} • {} ms • CSV: celý výsledek",
                        result.rows.len(),
                        if result.truncated {
                            " (prvních 1000)"
                        } else {
                            ""
                        },
                        result.elapsed_ms
                    ));
                    if let Some(row) = result
                        .rows
                        .iter()
                        .filter(|row| self.console_match(row))
                        .nth(self.selected)
                    {
                        for (column, value) in result.columns.iter().zip(row) {
                            lines.push(format!(
                                "{}: {}",
                                safe_text(column),
                                value
                                    .as_deref()
                                    .map(safe_text)
                                    .unwrap_or_else(|| "NULL".into())
                            ));
                        }
                    }
                }
            }
            None => (),
        }
        lines.join("\n")
    }
    fn performance_hint(&self) -> String {
        match self.session.performance.as_ref().and_then(|p| p.source.clone()) {
            Some(StatsSource::Off) => "Server nesbírá statistiky dotazů. F10 → Výkon: zapnout log pomalých dotazů (platí do restartu), nebo trvale performance_schema = ON v konfiguraci.".into(),
            Some(StatsSource::SlowLogFile(file)) if self.session.host.is_none() => format!(
                "Slow log je soubor {} na serveru: nastavte v profilu přístup k serveru, nebo log_output = TABLE.",
                safe_text(&file)
            ),
            Some(StatsSource::SlowLogFile(_)) => self
                .session
                .host_error
                .clone()
                .unwrap_or_else(|| "Čtu slow log ze serveru…".into()),
            _ => String::new(),
        }
    }
    fn locks_text(&self) -> String {
        let Some(report) = &self.session.locks else {
            return String::new();
        };
        let mut lines: Vec<String> = report
            .notes
            .iter()
            .map(|n| format!("! {}", safe_text(n)))
            .collect();
        if !report.waits.is_empty() {
            lines.push(format!(
                "Čekání na zámek: {} • kořenová blokující spojení (!): {}",
                report.waits.len(),
                report
                    .root_blockers
                    .iter()
                    .map(|t| format!("#{t}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        for w in &report.metadata_waits {
            lines.push(format!(
                "Čeká na zámek metadat: #{} {} s {}",
                w.thread,
                w.seconds,
                safe_text(&w.query)
            ));
        }
        if let Some(t) = self.transactions().get(self.selected) {
            lines.push(format!(
                "#{} {}@{} db {} • {} • {} s • zamčeno {} změněno {} • {}",
                t.thread,
                safe_text(&t.user),
                safe_text(&t.host),
                safe_text(&t.database),
                if t.idle() {
                    "nečinná relace s otevřenou transakcí".into()
                } else {
                    safe_text(&t.state)
                },
                t.seconds,
                t.rows_locked,
                t.rows_modified,
                safe_text(&t.isolation)
            ));
            if !t.query.is_empty() {
                lines.push(safe_text(&t.query));
            }
            for wait in report.waits.iter().filter(|w| w.waiting_thread == t.thread) {
                lines.push(format!(
                    "  čeká na #{} • {} s • {} {} • b přejít",
                    wait.blocking_thread,
                    wait.waiting_seconds,
                    safe_text(&wait.lock_table),
                    safe_text(&wait.lock_mode)
                ));
            }
            for w in report
                .waits
                .iter()
                .filter(|w| w.blocking_thread == t.thread)
            {
                lines.push(format!(
                    "  blokuje #{} ({} s, {} {}): {}",
                    w.waiting_thread,
                    w.waiting_seconds,
                    safe_text(&w.lock_table),
                    safe_text(&w.lock_mode),
                    safe_text(&w.waiting_query)
                ));
            }
            lines.push("F10: ukončit dotaz nebo celé spojení".into());
        }
        lines.join("\n")
    }
    fn filter(&self) -> &str {
        &self.filters[self.page]
    }
    fn row_keys(&self) -> Vec<RowKey> {
        match self.page {
            SERVER => self
                .session
                .triage()
                .findings
                .into_iter()
                .map(|i| RowKey::Incident(i.title, i.thread, i.channel))
                .collect(),
            DATABASES => self
                .databases()
                .iter()
                .map(|d| RowKey::Database(d.name.clone()))
                .collect(),
            ACCOUNTS => self
                .accounts()
                .iter()
                .map(|a| RowKey::Account((*a).clone()))
                .collect(),
            PROCESSES if self.locks_view => self
                .transactions()
                .iter()
                .map(|t| RowKey::Process(t.thread))
                .collect(),
            PROCESSES => self
                .processes()
                .iter()
                .map(|p| RowKey::Process(p.id))
                .collect(),
            PERFORMANCE => self
                .statements()
                .into_iter()
                .map(|s| RowKey::Statement(s.schema, s.query))
                .collect(),
            REPLICATION => self
                .replication_rows()
                .into_iter()
                .map(|(k, _)| RowKey::Variable(k))
                .collect(),
            // SQL results never reorder; do not copy the entire result for each keystroke.
            CONSOLE => Vec::new(),
            COMPARE => self
                .differences()
                .into_iter()
                .map(|d| RowKey::Variable(d.object))
                .collect(),
            VARIABLES => self
                .variables()
                .iter()
                .map(|v| RowKey::Variable(v.name.clone()))
                .collect(),
            HEALTH => self
                .findings()
                .iter()
                .map(|f| RowKey::Finding(f.title.clone()))
                .collect(),
            BACKUPS => self
                .archives()
                .iter()
                .map(|b| RowKey::Backup(b.path.clone()))
                .collect(),
            SERVICE => (0..self.log_lines().len()).map(RowKey::Log).collect(),
            PROFILES => self
                .profiles()
                .iter()
                .map(|p| RowKey::Profile(p.id.clone()))
                .collect(),
            _ => Vec::new(),
        }
    }
    fn remember_selection(&mut self) {
        self.selected_key = self.row_keys().get(self.selected).cloned();
    }
    /// After a refresh the list can reorder (processes sort by time): keep the cursor
    /// on the same row instead of the same index, so actions hit what the user chose.
    fn reconcile_selection(&mut self) {
        let keys = self.row_keys();
        if keys.is_empty() {
            if !matches!(self.page, SETTINGS | CONSOLE) {
                self.selected = 0;
                self.selected_key = None;
            }
            return;
        }
        if let Some(index) = self
            .selected_key
            .as_ref()
            .and_then(|key| keys.iter().position(|k| k == key))
        {
            self.selected = index;
            return;
        }
        self.selected = self
            .selected
            .min(keys.len() - usize::from(self.page != PROFILES));
        self.selected_key = keys.get(self.selected).cloned();
    }
    /// Selection, details and account-bound drafts belong to one server; after a
    /// connect/demo/disconnect they would silently target the new server.
    fn sync_server_scope(&mut self) {
        let generation = self.session.worker.generation();
        let switched = generation != self.scope_generation;
        if switched {
            self.scope_generation = generation;
            self.selected = 0;
            self.selected_key = None;
            self.horizontal = 0;
            self.ui = Workbench::default();
            self.status.clear();
            self.filters = Default::default();
            self.session.console_history.clear();
            self.locks_view = false;
            self.locks_requested = None;
            self.long = false;
            self.detail_focus = false;
            self.detail_scroll = 0;
            self.table_cursor = 0;
            self.table_overlay = false;
            self.confirm = None;
        }
        let missing = |a: &Account| {
            self.session
                .snapshot
                .as_ref()
                .is_some_and(|s| !s.accounts.contains(a))
        };
        let stale =
            |kind: &Kind| (switched && kind.server_bound()) || kind.account().is_some_and(missing);
        let mut dropped = false;
        for slot in [&mut self.dialog, &mut self.suspended] {
            if slot.as_ref().is_some_and(|d| stale(&d.kind)) {
                *slot = None;
                dropped = true;
            }
        }
        if self
            .picker
            .as_ref()
            .is_some_and(|p| switched || missing(&p.account))
        {
            self.picker = None;
            dropped = true;
        }
        if let Some(Pending::Server(change)) = self.confirm.as_ref().map(|c| &c.action) {
            let account = match change {
                Change::ChangePassword { account, .. }
                | Change::Privileges { account, .. }
                | Change::RoleMembership { account, .. }
                | Change::DefaultRole { account, .. }
                | Change::AlterAccount { account, .. }
                | Change::DropAccount { account } => Some(account),
                _ => None,
            };
            if account.is_some_and(missing) {
                self.confirm = None;
                dropped = true;
            }
        }
        if dropped {
            self.say(
                "Rozpracovaná změna byla zahozena: patří jinému serveru nebo cíl už neexistuje.",
            );
        }
    }
    fn say(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_at = std::time::Instant::now();
    }
    /// The newest of: own status, session error, connection test result. A stale error
    /// or test result must not hide newer messages such as form validation errors.
    fn status_line(&self) -> &str {
        let session = &self.session;
        [
            Some((self.status_at, self.status.as_str())),
            session.error.as_deref().map(|e| (session.error_at, e)),
            session
                .test_result
                .as_deref()
                .map(|t| (session.test_result_at, t)),
        ]
        .into_iter()
        .flatten()
        .filter(|(_, text)| !text.is_empty())
        .max_by_key(|(at, _)| *at)
        .map(|(_, text)| text)
        .unwrap_or("")
    }
    fn try_save<T>(&mut self, change: impl FnOnce(&mut Settings) -> Result<T>) -> Result<T> {
        let (settings, value) = self
            .store
            .as_ref()
            .ok_or_else(|| Error::Config("Úložiště není dostupné.".into()))?
            .try_update(change)?;
        self.settings = settings;
        Ok(value)
    }
    fn save(&mut self, change: impl FnOnce(&mut Settings)) {
        match self
            .store
            .as_ref()
            .ok_or_else(|| Error::Config("Úložiště není dostupné.".into()))
            .and_then(|s| s.update(change))
        {
            Ok(settings) => self.settings = settings,
            Err(e) => self.say(e.to_string()),
        }
    }
    fn next_theme(&mut self) {
        let i = ThemeId::TERMINAL
            .iter()
            .position(|t| *t == self.theme)
            .unwrap_or(0);
        self.theme = ThemeId::TERMINAL[(i + 1) % ThemeId::TERMINAL.len()];
        let key = self.theme.key();
        self.save(|s| s.tui_theme = key.into());
    }
    fn palette(&self) -> Palette {
        let mode = if self.colors == "auto" {
            if std::env::var_os("NO_COLOR").is_some() {
                "mono"
            } else if std::env::var("COLORTERM").is_ok_and(|v| v == "truecolor" || v == "24bit") {
                "truecolor"
            } else {
                "16"
            }
        } else {
            &self.colors
        };
        if mode == "mono" {
            return Palette {
                base: Style::default(),
                menu: Style::default().add_modifier(Modifier::REVERSED),
                selected: Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD),
                border: Color::Reset,
                accent: Color::Reset,
                error: Color::Reset,
                warning: Color::Reset,
                success: Color::Reset,
                muted: Color::Reset,
                panel: Color::Reset,
            };
        }
        let colors = terminal(self.theme, mode == "16");
        let c = |role: &str| -> Color {
            let value = &colors[role];
            if value.starts_with('#') {
                let [r, g, b] = rgb(value);
                Color::Rgb(r, g, b)
            } else {
                match value.as_str() {
                    "White" => Color::White,
                    "Black" => Color::Black,
                    "DarkGrey" => Color::DarkGray,
                    "Grey" => Color::Gray,
                    "DarkBlue" => Color::Blue,
                    "DarkCyan" => Color::Cyan,
                    "DarkGreen" => Color::Green,
                    "DarkRed" => Color::Red,
                    "Cyan" => Color::LightCyan,
                    "Green" => Color::LightGreen,
                    "Yellow" => Color::Yellow,
                    "Red" => Color::LightRed,
                    _ => Color::White,
                }
            }
        };
        Palette {
            base: Style::default().fg(c("foreground")).bg(c("background")),
            menu: Style::default()
                .fg(c("menu_foreground"))
                .bg(c("menu_background")),
            selected: Style::default()
                .fg(c("selected_foreground"))
                .bg(c("selected_background"))
                .add_modifier(Modifier::BOLD),
            border: c("border"),
            accent: c("accent"),
            error: c("error"),
            warning: c("warning"),
            success: c("success"),
            muted: c("muted"),
            panel: c("panel"),
        }
    }
    fn block<'a>(&self, title: impl Into<Line<'a>>, p: Palette) -> Block<'a> {
        let block = Block::default()
            .title(title)
            .borders(Borders::ALL)
            .title_style(p.base.fg(p.accent).add_modifier(Modifier::BOLD))
            .border_type(BorderType::Plain)
            .border_style(Style::default().fg(p.border))
            .style(p.base);
        if self.ascii {
            block.border_set(ratatui::symbols::border::Set {
                top_left: "+",
                top_right: "+",
                bottom_left: "+",
                bottom_right: "+",
                vertical_left: "|",
                vertical_right: "|",
                horizontal_top: "-",
                horizontal_bottom: "-",
            })
        } else {
            block
        }
    }
    pub fn draw(&self, frame: &mut Frame) {
        let area = frame.area();
        let p = self.palette();
        frame.render_widget(Block::default().style(p.base), area);
        if !Self::fits(area) {
            frame.render_widget(
                Paragraph::new(if self.session.has_pending_jobs() {
                    "Harbor • Zvětšete terminál na 56 × 16. Probíhá úloha, vyčkejte."
                } else {
                    "Harbor • Zvětšete terminál na 56 × 16. Ctrl+C ukončí aplikaci."
                })
                .wrap(Wrap { trim: false })
                .style(p.base),
                area,
            );
            return;
        }
        let body = self.chrome(frame, area, p);
        let profile = self
            .session
            .profile
            .as_ref()
            .map(|p| p.name.as_str())
            .unwrap_or("bez spojení");
        match self.page {
            SERVER => self.overview(frame, body, p),
            SETTINGS => self.draw_settings(frame, body, p),
            _ => self.draw_list(frame, body, p),
        }
        if self.table_overlay {
            self.draw_table_overlay(frame, p);
        }
        if let Some(dialog) = &self.dialog {
            self.draw_dialog(frame, dialog, p);
        }
        if let Some(picker) = &self.picker {
            self.draw_picker(frame, picker, p);
        }
        if self.ui.messages {
            self.draw_messages(frame, p);
        } else if self.help {
            self.draw_help(frame, p);
        }
        if let Some(index) = self.menu {
            self.draw_commands(frame, p, index);
        }
        if let Some(confirm) = &self.confirm {
            self.draw_confirm(frame, confirm, profile, p);
        }
    }
    fn draw_confirm(&self, frame: &mut Frame, confirm: &Confirmation, profile: &str, p: Palette) {
        let mut lines: Vec<String> = Vec::new();
        match &confirm.action {
            Pending::Server(change) => {
                lines.push(format!("Server: {}", safe_text(profile)));
                lines.push(safe_text(&change.summary()));
                if let Change::KillQuery { target } | Change::KillConnection { target } = change {
                    lines.push(format!(
                        "#{} {}@{} • {} s • {}",
                        target.id,
                        safe_text(&target.user),
                        safe_text(&target.host),
                        target.seconds,
                        safe_text(&target.query)
                    ));
                }
                match preview(change) {
                    Ok(sql) => {
                        lines.push("Provede se:".into());
                        lines.extend(sql.lines().map(|l| format!("  {}", safe_text(l))));
                    }
                    Err(error) => lines.push(format!("NELZE PROVÉST: {error}")),
                }
                lines.push(
                    if self.session.snapshot.as_ref().is_some_and(|s| s.demo) {
                        "DEMO • pouze paměť"
                    } else {
                        "Změna na připojeném serveru"
                    }
                    .into(),
                );
            }
            Pending::DeleteProfile { id } => {
                lines.push(format!(
                    "Odstranit uložený profil „{}“?",
                    self.settings
                        .profile(id)
                        .map(|p| safe_text(&p.name))
                        .unwrap_or_else(|| "(už neexistuje)".into())
                ));
                lines.push("Změní se jen konfigurace Harboru, server ne.".into());
            }
            Pending::Restore(r) => {
                lines.push(format!("Server: {}", safe_text(profile)));
                lines.push(safe_text(&JobSpec::Restore(r.clone()).title()));
                lines.push(
                    "Nejdřív se ověří kontrolní součet, pak se databáze vytvoří a naplní.".into(),
                );
                lines.push(if r.replace {
                    "Stávající databáze se nejdřív SMAŽE.".into()
                } else {
                    "Cílová databáze nesmí existovat.".into()
                });
                if let Some(manifest) = self
                    .backups
                    .iter()
                    .find(|b| b.path == r.path)
                    .and_then(|b| b.manifest.as_ref().ok())
                {
                    lines.extend(
                        manifest
                            .restore_warnings()
                            .into_iter()
                            .map(|w| format!("! {w}")),
                    );
                }
            }
            Pending::DeleteBackup(path) => {
                lines.push(format!(
                    "Smazat soubor zálohy {}?",
                    safe_text(&path.display().to_string())
                ));
            }
            Pending::Schedule(plan) => {
                if let Some(profile) = &self.session.profile {
                    lines.push(format!(
                        "Cíl: {} • {}",
                        workbench::endpoint(profile),
                        profile.security_label()
                    ));
                }
                lines.push(format!(
                    "Naplánovat zálohu profilu {} ({}), uchovávat {}:",
                    safe_text(&plan.profile_name),
                    safe_text(&plan.calendar),
                    plan.keep
                ));
                match schedule::current_binary()
                    .and_then(|binary| schedule::render_units(plan, &binary))
                {
                    Ok((service, timer)) => {
                        lines.extend(
                            service
                                .lines()
                                .chain(timer.lines())
                                .filter(|l| {
                                    cfg!(windows)
                                        || l.starts_with("ExecStart")
                                        || l.starts_with("OnCalendar")
                                })
                                .map(|l| format!("  {}", safe_text(l))),
                        );
                        #[cfg(unix)]
                        lines.push(format!("Soubory: {}", schedule::unit_dir().display()));
                    }
                    Err(error) => lines.push(format!("NELZE: {error}")),
                }
            }
            Pending::Unschedule(name) => {
                lines.push(schedule::removal_prompt(name, &self.settings));
            }
            Pending::Service(action, unit) => {
                lines.push(format!(
                    "Server: {} • služba {}",
                    safe_text(profile),
                    safe_text(unit)
                ));
                if let Some(target) = &self.session.profile {
                    if target.host.enabled() {
                        lines.push(safe_text(&target.host.label()));
                    }
                }
                lines.push(match action {
                    ServiceAction::Start
                        if self.session.stale && self.session.can_start_service() =>
                    {
                        "SQL není aktuální. Hostitel hlásí zastavenou službu. Spustit ji?"
                            .to_string()
                    }
                    ServiceAction::Start => "Služba se spustí.".to_string(),
                    _ => format!(
                        "{}: všech {} spojení se přeruší, běžící transakce se vrátí zpět.",
                        if *action == ServiceAction::Stop {
                            "ZASTAVENÍ"
                        } else {
                            "Restart"
                        },
                        self.session.snapshot.as_ref().map_or(0, |s| s.connections)
                    ),
                });
            }
            Pending::ConsoleWrite(database, sql) => {
                lines.push(format!(
                    "Server: {} • databáze {}",
                    safe_text(profile),
                    if database.is_empty() {
                        "—".to_string()
                    } else {
                        safe_text(database)
                    }
                ));
                lines.push("Zápisový příkaz se provede tak, jak je napsaný:".into());
                lines.push(format!("  {}", safe_text(sql)));
            }
            Pending::Update(offer) => {
                lines.push(offer.summary());
                lines.push(
                    "Balíček se stáhne z GitHub Releases a nainstaluje. Poté Harbor ukončete a spusťte znovu."
                        .into(),
                );
            }
            Pending::WriteConfig(entries) => {
                lines.push(
                    "Nový obsah souboru Harboru (ověří se binárkou serveru nanečisto):".into(),
                );
                match host::render_config(entries, "…") {
                    Ok(text) => lines.extend(
                        text.lines()
                            .filter(|l| !l.starts_with('#'))
                            .map(|l| format!("  {}", safe_text(l))),
                    ),
                    Err(error) => lines.push(format!("NELZE: {error}")),
                }
                lines.push("Projeví se po restartu; předchozí soubor zůstane jako .bak.".into());
            }
        }
        let width = frame.area().width.min(92);
        let preview = Paragraph::new(lines.join("\n"))
            .wrap(Wrap { trim: false })
            .style(p.base);
        let height = preview
            .line_count(width - 2)
            .min(usize::from(u16::MAX - 10)) as u16;
        let mut controls = Vec::new();
        let blocked = confirm.blocked(&self.session);
        if let Some(reason) = blocked {
            controls.push(Line::styled(format!("! {reason}"), p.base.fg(p.error)));
        } else if let Some(name) = confirm.required_name() {
            controls.push(Line::styled(
                format!("NEVRATNÉ • opište: {}", safe_text(name)),
                p.base.fg(p.warning),
            ));
            controls.push(Line::from(format!(
                "> {}_",
                input_tail(&safe_text(&confirm.typed), width as usize - 6)
            )));
        }
        controls.push(Line::styled(
            if blocked.is_some() {
                "[ ZPĚT ]      Zápis zablokován"
            } else if confirm.yes {
                "  Zrušit       [ PROVÉST ZMĚNU ]"
            } else {
                "[ ZRUŠIT ]      Provést změnu"
            },
            if confirm.yes && blocked.is_none() {
                p.base.fg(p.error).add_modifier(Modifier::BOLD)
            } else {
                p.selected
            },
        ));
        controls.push(Line::from(if blocked.is_some() {
            "↑↓ náhled • Enter / Esc zpět"
        } else {
            "Tab volba • ↑↓ náhled • Enter potvrdit • Esc zpět"
        }));
        let controls = Paragraph::new(controls)
            .style(p.base)
            .wrap(Wrap { trim: false });
        let footer = controls.line_count(width - 2) as u16;
        let area = centered(
            frame.area(),
            width,
            height
                .saturating_add(footer)
                .saturating_add(3)
                .min(frame.area().height - 4),
        );
        frame.render_widget(Clear, area);
        let block = self
            .block(" Potvrzení změny ", p)
            .border_style(p.base.fg(p.warning));
        let [body, buttons] = Layout::vertical([Constraint::Min(1), Constraint::Length(footer)])
            .areas(block.inner(area));
        let end = height.saturating_sub(body.height);
        self.ui.preview_end.set(end);
        let offset = confirm.scroll.min(end);
        frame.render_widget(
            if end > 0 {
                block.title_bottom(format!(" Náhled {offset}/{end} • PgUp/PgDn "))
            } else {
                block
            },
            area,
        );
        frame.render_widget(preview.scroll((offset, 0)), body);
        frame.render_widget(controls, buttons);
    }
    fn databases(&self) -> Vec<&Database> {
        let mut items: Vec<_> = self
            .session
            .snapshot
            .as_ref()
            .map(|s| {
                s.databases
                    .iter()
                    .filter(|d| {
                        (self.system || !d.system())
                            && matches_filter(self.filter(), &[&d.name, &d.charset, &d.collation])
                    })
                    .collect()
            })
            .unwrap_or_default();
        if self.ui.by_size {
            items.sort_by_key(|d| std::cmp::Reverse(d.bytes));
        }
        items
    }
    fn profiles(&self) -> Vec<&Profile> {
        self.settings
            .profiles
            .iter()
            .filter(|pr| {
                matches_filter(
                    &self.filters[PROFILES],
                    &[
                        &pr.name,
                        &pr.user,
                        &workbench::endpoint(pr),
                        pr.security_label(),
                    ],
                )
            })
            .collect()
    }
    fn archives(&self) -> Vec<&BackupFile> {
        let query = &self.filters[BACKUPS];
        self.backups
            .iter()
            .filter(|file| {
                matches_filter(query, &[&file.name()])
                    || file.manifest.as_ref().is_ok_and(|m| {
                        matches_filter(query, &[&m.profile, &m.created_utc])
                            || m.databases
                                .iter()
                                .any(|db| matches_filter(query, &[&db.name]))
                    })
            })
            .collect()
    }
    fn accounts(&self) -> Vec<&Account> {
        self.session
            .snapshot
            .as_ref()
            .map(|s| {
                s.accounts
                    .iter()
                    .filter(|a| matches_filter(self.filter(), &[&a.user, &a.host, &a.plugin]))
                    .collect()
            })
            .unwrap_or_default()
    }
    fn processes(&self) -> Vec<&Process> {
        self.session
            .snapshot
            .as_ref()
            .map(|s| {
                s.processes
                    .iter()
                    .filter(|p| {
                        (!self.long || p.long_query())
                            && (!self.ui.active_only
                                || (p.id != s.source
                                    && matches!(p.command.as_str(), "Query" | "Execute")))
                            && matches_filter(
                                self.filter(),
                                &[
                                    &format!("#{}", p.id),
                                    &p.user,
                                    &p.host,
                                    &p.database,
                                    &p.command,
                                    &p.query,
                                    &p.state,
                                ],
                            )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
    fn variables(&self) -> Vec<&Variable> {
        self.session
            .variables
            .as_ref()
            .map(|list| {
                list.iter()
                    .filter(|v| {
                        (!self.key_only || v.key_description().is_some())
                            && (!self.changed_only || v.changed())
                            && matches_filter(
                                &self.filters[VARIABLES],
                                &[&v.name, &v.value, &v.comment],
                            )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
    fn findings(&self) -> Vec<&Finding> {
        self.session
            .health
            .as_ref()
            .map(|(_, list)| {
                list.iter()
                    .filter(|f| {
                        (!self.ui.severity_only || f.severity != Severity::Info)
                            && matches_filter(
                                &self.filters[HEALTH],
                                &[&f.title, &f.detail, &f.recommendation, f.severity.label()],
                            )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
    fn list_rows(&self) -> Vec<String> {
        match self.page {
            DATABASES => self
                .databases()
                .iter()
                .map(|d| {
                    format!(
                        "{:<22} {:>5} tab. {:>14}  {}  {}",
                        safe_text(&d.name),
                        d.tables,
                        bytes_label(d.bytes),
                        safe_text(&d.charset),
                        safe_text(&d.collation)
                    )
                })
                .collect(),
            ACCOUNTS => self
                .accounts()
                .iter()
                .map(|a| {
                    format!(
                        "{:<24} {:<24} {}",
                        safe_text(&a.user),
                        if a.is_role() {
                            "(role)".into()
                        } else {
                            safe_text(&a.host)
                        },
                        safe_text(&a.plugin)
                    )
                })
                .collect(),
            PROCESSES if self.locks_view => {
                let roots = self
                    .session
                    .locks
                    .as_ref()
                    .map(|r| r.root_blockers.clone())
                    .unwrap_or_default();
                self.transactions()
                    .iter()
                    .map(|t| {
                        format!(
                            "{}#{:<7} {:<16} {:<10} {:>5}s zamčeno {:>6} {}",
                            if roots.contains(&t.thread) { "!" } else { " " },
                            t.thread,
                            safe_text(&t.user),
                            if t.idle() {
                                "nečinná".to_string()
                            } else {
                                safe_text(&t.state)
                            },
                            t.seconds,
                            t.rows_locked,
                            safe_text(&t.query)
                        )
                    })
                    .collect()
            }
            PERFORMANCE => self
                .statements()
                .iter()
                .map(|s| {
                    format!(
                        "{:>8.1} s {:>7}× {:>7.0} ms  {}",
                        s.total_seconds,
                        s.count,
                        s.average_ms(),
                        safe_text(&s.query)
                    )
                })
                .collect(),
            REPLICATION => self
                .replication_rows()
                .into_iter()
                .map(|(_, r)| r)
                .collect(),
            CONSOLE => self.console_grid().1,
            COMPARE => self
                .differences()
                .iter()
                .map(|d| {
                    format!(
                        "{:<9} {:<10} {}",
                        d.area.label(),
                        d.kind.label(),
                        safe_text(&d.object)
                    )
                })
                .collect(),
            PROCESSES => self
                .processes()
                .iter()
                .map(|p| {
                    format!(
                        "#{:<7} {:>5}s {:<8} {:<13} {:<20} {:<12} {}",
                        p.id,
                        p.seconds,
                        safe_text(&p.command),
                        clip(&safe_text(&p.user), 13),
                        clip(&safe_text(&p.host), 20),
                        clip(&safe_text(&p.database), 12),
                        safe_text(&p.query)
                    )
                })
                .collect(),
            VARIABLES => self
                .variables()
                .iter()
                .map(|v| {
                    format!(
                        "{:<34} {:<26} {}",
                        safe_text(&v.name),
                        safe_text(&v.value),
                        if v.runtime_only() {
                            "ZMĚNĚNO ZA BĚHU"
                        } else if v.changed() {
                            "nastaveno"
                        } else {
                            ""
                        }
                    )
                })
                .collect(),
            HEALTH => self
                .findings()
                .iter()
                .map(|f| format!("[{:<8}] {}", f.severity.label(), safe_text(&f.title)))
                .collect(),
            BACKUPS => self
                .archives()
                .iter()
                .map(|b| match &b.manifest {
                    Ok(m) => format!(
                        "{:<34} {} {:>10}  {}{}",
                        safe_text(&b.name()),
                        safe_text(&m.created_utc),
                        human_bytes(b.bytes),
                        safe_text(
                            &m.databases
                                .iter()
                                .map(|d| d.name.as_str())
                                .collect::<Vec<_>>()
                                .join(",")
                        ),
                        if m.encrypted { " [šifr.]" } else { "" }
                    ),
                    Err(_) => format!(
                        "{:<34} nečitelná / není záloha Harboru",
                        safe_text(&b.name())
                    ),
                })
                .collect(),
            SERVICE => self.log_lines().iter().map(|l| safe_text(l)).collect(),
            PROFILES => self
                .profiles()
                .iter()
                .map(|p| {
                    format!(
                        "{:<22} {:<12} {}",
                        safe_text(&p.name),
                        if p.read_only {
                            "JEN ČTENÍ"
                        } else {
                            "ČTENÍ/ZÁPIS"
                        },
                        workbench::endpoint(p)
                    )
                })
                .chain(std::iter::once("+ Nový profil (Enter)".into()))
                .collect(),
            _ => Vec::new(),
        }
    }
    fn empty_hint(&self) -> Option<&'static str> {
        if self.session.snapshot.is_none() && !matches!(self.page, BACKUPS | SERVICE | PROFILES) {
            return Some(if self.session.profile.is_some() && self.busy() {
                "Připojuji k MariaDB…"
            } else {
                "Bez připojení. F3 → vyberte profil, nebo :demo pro simulaci."
            });
        }
        if self.session.error.is_some()
            && !self.busy()
            && !matches!(self.page, BACKUPS | SERVICE | PROFILES)
        {
            return Some("! Data nejsou dostupná • viz chyba dole • F5 opakovat.");
        }
        if self.session.stale
            && matches!(
                self.page,
                HEALTH | PERFORMANCE | REPLICATION | VARIABLES | PROCESSES
            )
        {
            return Some("Čekám na aktuální snímek serveru. F5 obnovit.");
        }
        if !self.filter().is_empty() && !self.busy() {
            return Some("Filtru nic neodpovídá. x zruší filtry.");
        }
        match self.page {
            DATABASES => Some("Žádné viditelné databáze. t zahrne i systémové."),
            ACCOUNTS => Some("Bez viditelných účtů. Zkontrolujte oprávnění."),
            VARIABLES if self.session.variables.is_none() => Some("Načítám proměnné…"),
            VARIABLES => Some("Žádná odpovídající proměnná. x ukáže všechny."),
            HEALTH if self.session.health.is_none() => Some("Probíhá kontrola…"),
            HEALTH if self.ui.severity_only => {
                Some("Bez zobrazených varování. h ukáže i informace.")
            }
            HEALTH if self.findings().is_empty() => Some("Bez nálezů."),
            PROCESSES if self.locks_view && self.session.locks.is_none() => {
                Some("Načítám transakce…")
            }
            PROCESSES if self.locks_view && self.transactions().is_empty() => {
                Some("Žádná viditelná transakce InnoDB. Viz detail a omezení.")
            }
            PROCESSES => Some("Žádné odpovídající spojení. x zruší filtry."),
            PERFORMANCE if self.session.performance.is_none() => Some("Načítám statistiky…"),
            PERFORMANCE if self.statements().is_empty() => {
                Some("Žádné statistiky dotazů (viz detail).")
            }
            REPLICATION if self.session.replication.is_none() => Some("Načítám…"),
            REPLICATION => Some("Bez viditelných kanálů a binlogů. Viz stav v detailu."),
            CONSOLE if self.session.console.is_none() => {
                Some("Enter nebo F10 → Konzole: spustit dotaz…")
            }
            CONSOLE => Some("Dotaz nevrátil žádné řádky."),
            COMPARE if self.session.compare.is_none() => {
                Some("Enter nebo F10 → Porovnání: spustit… (připojený server vs. uložený profil)")
            }
            COMPARE => Some(
                match self.session.compare.as_ref().and_then(|c| c.result()) {
                    None => "Porovnávám servery…",
                    Some(Err(_)) => "! Porovnání selhalo. Viz detail.",
                    Some(Ok(_)) => "Bez rozdílů v porovnaných datech. Viz případná omezení.",
                },
            ),
            SERVICE if self.session.host.is_none() => {
                Some("Profil nemá přístup k serveru (F3 → profil → Přístup k serveru).")
            }
            SERVICE if self.session.host_error.is_some() => Some("! Chyba hostitele. F5 opakovat."),
            SERVICE if self.session.host_logs.is_none() => Some("Načítám log…"),
            SERVICE => Some("Žádné odpovídající záznamy. l změní úroveň logu."),
            BACKUPS if self.backups.is_empty() => Some("Žádné zálohy. F10 → Záloha: vytvořit…"),
            _ => None,
        }
    }
    /// Text of the detail pane for the current page.
    fn detail_text(&self) -> String {
        match self.page {
            ACCOUNTS => {
                let account = self.accounts().get(self.selected).copied();
                let mut text = match &self.session.account {
                    Some(detail) if account.is_some() && detail.account.as_ref()==account => account_text(detail),
                    _ if self.session.grants_for.as_ref()==account && self.busy() => "Načítám oprávnění…".into(),
                    _ => "Enter: načíst oprávnění vybraného účtu.".into(),
                };
                if let Some(reason) = self.session.snapshot.as_ref().and_then(|s|s.accounts_limited.as_ref()) {
                    text.insert_str(0,&format!("! {}\n",safe_text(reason)));
                }
                text
            },
            VARIABLES => match self.variables().get(self.selected).copied() {
                Some(v) => variable_text(v),
                None => String::new(),
            },
            BACKUPS => self.backups_text(),
            SERVICE => self.service_text(),
            REPLICATION => self.replication_text(),
            CONSOLE => self.console_text(),
            COMPARE => self.compare_text(),
            PERFORMANCE => match self.statements().get(self.selected) {
                Some(s) => format!(
                    "{}\nschéma {} • {}× • celkem {:.2} s • průměr {:.1} ms • max {:.2} s\nŘádky prohledané/vrácené {}/{} • bez indexu: {} • naposledy: {}{}",
                    safe_text(&s.query),
                    safe_text(&s.schema),
                    s.count,
                    s.total_seconds,
                    s.average_ms(),
                    s.max_seconds,
                    s.rows_examined,
                    s.rows_sent,
                    if self.session.performance.as_ref().is_some_and(|perf|perf.source==Some(StatsSource::PerformanceSchema)) {s.no_index.to_string()} else {"—".into()},
                    safe_text(&s.last_seen),
                    s.sample
                        .as_ref()
                        .map(|x| format!("\nNejpomalejší spuštění: {}", safe_text(x)))
                        .unwrap_or_default()
                ),
                None => self.performance_hint(),
            },
            PROCESSES if self.locks_view => self.locks_text(),
            PROCESSES => self.processes().get(self.selected).map(|pr|format!(
                "#{} • {}@{} • DB {} • {} {} s • ID dotazu {}\n{}\n{}",
                pr.id,safe_text(&pr.user),safe_text(&pr.host),safe_text(&pr.database),safe_text(&pr.command),pr.seconds,pr.query_id,
                safe_text(&pr.state),if pr.query.is_empty() {"Bez viditelného SQL.".into()} else {safe_text(&pr.query)}
            )).unwrap_or_default(),
            PROFILES => match self.profiles().get(self.selected) {
                Some(pr) => format!("{}\n{} • {}\nSpráva hostitele: {}\nEnter → upravit nebo Shift+Tab → Připojit",
                    workbench::endpoint(pr),pr.security_label(), if pr.read_only {"JEN ČTENÍ"} else {"ČTENÍ/ZÁPIS"},
                    match &pr.host.access { HostAccess::None => "vypnutá".into(),HostAccess::Local=>"místní".into(),
                        HostAccess::Ssh{target,port}=>format!("SSH {}:{port}",safe_text(target))}),
                #[cfg(windows)]
                None => "Enter → nový profil  •  :demo → vyzkoušet simulaci\nTCP s ověřením TLS. Pro dohled zvolte Jen pro čtení.".into(),
                #[cfg(unix)]
                None => "Enter → nový profil  •  :demo → vyzkoušet simulaci\nTCP s ověřením TLS nebo místní Unix socket.\nPřístup SSH k hostiteli je volitelný. Pro dohled zvolte Jen pro čtení.".into(),
            },
            HEALTH => match self.findings().get(self.selected) {
                Some(f) => format!(
                    "{} • {}\n{}\nDoporučení: {}",
                    f.severity.label(),
                    safe_text(&f.title),
                    safe_text(&f.detail),
                    safe_text(&f.recommendation)
                ),
                None => String::new(),
            },
            _ => String::new(),
        }
    }
    fn backups_text(&self) -> String {
        let mut lines = Vec::new();
        for job in self.session.jobs.iter().rev().take(4) {
            let progress = job.progress();
            lines.push(match &progress.result {
                None => format!(
                    "▶ {} • {} • {} %{}",
                    safe_text(&job.title),
                    safe_text(&progress.phase),
                    (progress.fraction() * 100.0) as u32,
                    if job.cancel_requested() {
                        " • ruší se"
                    } else {
                        ""
                    }
                ),
                Some(result) => job_result(&job.title, result),
            });
        }
        if let Some(file) = self.archives().get(self.selected) {
            match &file.manifest {
                Ok(m) => {
                    lines.push(format!(
                        "{} • server {} • profil {} • {}{}",
                        safe_text(&file.name()),
                        safe_text(&m.server_version),
                        safe_text(&m.profile),
                        if m.consistent {
                            "konzistentní snímek"
                        } else {
                            "netransakční tabulky mimo snímek"
                        },
                        if m.encrypted { " • šifrováno" } else { "" }
                    ));
                    for db in &m.databases {
                        lines.push(format!(
                            "  {} • {} tabulek • {} řádků • SQL {}",
                            safe_text(&db.name),
                            db.tables,
                            db.rows,
                            human_bytes(db.bytes)
                        ));
                    }
                    lines.extend(
                        m.restore_warnings()
                            .iter()
                            .map(|w| format!("  ! {}", safe_text(w))),
                    );
                }
                Err(error) => {
                    lines.push(format!("{}: {}", safe_text(&file.name()), safe_text(error)))
                }
            }
        }
        lines.push(format!("Adresář: {}", self.settings.backup_dir().display()));
        for (index, installed) in self.schedules.iter().enumerate() {
            lines.push(format!(
                "Plán {} • {} • {} • {} • {}",
                index + 1,
                installed.label(&self.settings),
                safe_text(&installed.name),
                safe_text(&installed.calendar),
                match installed.active {
                    Some(true) => "aktivní",
                    Some(false) => "neaktivní",
                    None => "stav neznámý",
                }
            ));
        }
        lines.join("\n")
    }
    fn draw_list(&self, frame: &mut Frame, area: Rect, p: Palette) {
        let (header, rows_text) = if self.page == CONSOLE {
            self.console_grid()
        } else {
            (String::new(), self.list_rows())
        };
        let count = rows_text.len();
        let wide =
            area.width >= 138 && !matches!(self.page, DATABASES | CONSOLE | SERVICE | BACKUPS);
        let rows = if wide {
            Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)]).split(area)
        } else {
            let top = if self.detail_focus {
                5
            } else {
                (area.height.saturating_mul(3) / 5)
                    .min(count.min(usize::from(u16::MAX - 3)) as u16 + 3)
                    .max(5)
            };
            Layout::vertical([Constraint::Length(top), Constraint::Min(5)]).split(area)
        };
        let caption = self.list_caption(count);
        let block = self.block(
            format!(" {} ", clip(&caption, rows[0].width as usize - 4)),
            p,
        );
        let inner = block.inner(rows[0]);
        frame.render_widget(block, rows[0]);
        if count == 0 {
            frame.render_widget(
                Paragraph::new(self.empty_hint().unwrap_or("Žádné záznamy."))
                    .style(p.base.fg(p.muted))
                    .wrap(Wrap { trim: false }),
                inner,
            );
        } else {
            let columns = match self.page {
                DATABASES => {
                    "Databáze                Tabulky       Velikost  Znaková sada / kolace"
                }
                ACCOUNTS => "Uživatel                 Hostitel                 Ověření",
                PROCESSES if self.locks_view => {
                    " ID        Uživatel         Stav         Čas   Zamčené řádky  SQL"
                }
                PROCESSES => "ID          Čas Příkaz   Uživatel      Databáze     SQL",
                VARIABLES => "Proměnná                           Hodnota                    Stav",
                HEALTH => "Závažnost  Nález",
                PERFORMANCE => "    Celkem    Počet     Průměr    SQL",
                BACKUPS => {
                    "Soubor                             Vytvořeno (UTC)          Velikost  Databáze"
                }
                PROFILES => "Profil                 Režim        Cíl",
                COMPARE => "Oblast    Rozdíl     Objekt",
                CONSOLE => header.as_str(),
                _ => "",
            };
            let [head, body] = Layout::vertical([
                Constraint::Length(u16::from(!columns.is_empty())),
                Constraint::Min(1),
            ])
            .areas(inner);
            let skip = |r: &str| r.chars().skip(self.horizontal).collect::<String>();
            frame.render_widget(
                Paragraph::new(format!("  {}", skip(columns))).style(p.menu),
                head,
            );
            let list = rows_text.iter().map(|r| {
                let color =
                    if r.starts_with("[KRITICKÉ") || r.starts_with('✗') || r.contains("[ERROR]")
                    {
                        p.error
                    } else if r.starts_with("[VAROVÁNÍ")
                        || r.starts_with("!#")
                        || r.contains("[Warning]")
                    {
                        p.warning
                    } else {
                        p.base.fg.unwrap_or(Color::Reset)
                    };
                ListItem::new(skip(r)).style(p.base.fg(color))
            });
            let mut state = ListState::default().with_selected(Some(self.selected));
            frame.render_stateful_widget(
                List::new(list)
                    .highlight_style(if self.detail_focus {
                        p.menu
                    } else {
                        p.selected
                    })
                    .highlight_symbol("> "),
                body,
                &mut state,
            );
        }
        let focus = if self.detail_focus {
            "> Detail • Tab zpět"
        } else {
            "Detail • Tab"
        };
        if self.page == DATABASES {
            self.draw_database_detail(frame, rows[1], p, focus);
            return;
        }
        let context = if self.page == ACCOUNTS {
            self.accounts()
                .get(self.selected)
                .map(|a| format!("{} • ", safe_text(&a.label())))
                .unwrap_or_default()
        } else {
            String::new()
        };
        self.draw_detail(
            frame,
            rows[1],
            p,
            format!(" {context}{focus} "),
            self.detail_text(),
        );
    }
    fn list_caption(&self, count: usize) -> String {
        let mut text = format!(
            "{}  {}/{}",
            PAGES[self.page],
            (self.selected + 1).min(count),
            count
        );
        if !self.filter().is_empty() {
            text.push_str(&format!("  /{}  x zrušit", safe_text(self.filter())));
        }
        let state = match self.page {
            DATABASES => format!(
                "{} • {}",
                if self.ui.by_size {
                    "velikost ↓"
                } else {
                    "výchozí pořadí"
                },
                if self.system {
                    "včetně systémových"
                } else {
                    "uživatelské"
                }
            ),
            VARIABLES => format!(
                "{}{} • F5 načíst",
                if self.key_only { "klíčové" } else { "vše" },
                if self.changed_only {
                    " • změněné"
                } else {
                    ""
                }
            ),
            PROCESSES if self.locks_view => format!(
                "Zámky • čekání: {} • ! blokátor",
                self.session.locks.as_ref().map_or(0, |r| r.waits.len())
            ),
            PROCESSES => format!(
                "{} na serveru · {} zobrazeno · {}",
                self.session.snapshot.as_ref().map_or(0, |s| s.connections),
                self.processes().len(),
                if self.long {
                    "dlouhé ≥30 s"
                } else if self.ui.active_only {
                    "jen aktivní"
                } else {
                    "včetně Harboru"
                }
            ),
            HEALTH => self
                .session
                .health
                .as_ref()
                .map(|(at, _)| {
                    format!(
                        "kontrola před {} s{}",
                        at.elapsed().as_secs(),
                        if self.ui.severity_only {
                            " • bez info"
                        } else {
                            ""
                        }
                    )
                })
                .unwrap_or_default(),
            SERVICE => format!(
                "{} • {}",
                if self.log_from_file {
                    "error log"
                } else {
                    "události"
                },
                ["vše", "varování a chyby", "chyby"][self.log_level as usize]
            ),
            PERFORMANCE => format!(
                "{} ↓ • {} • F5 načíst",
                ["celkový čas", "průměr", "počet", "prohledané řádky"][self.ui.performance_sort],
                match self
                    .session
                    .performance
                    .as_ref()
                    .and_then(|v| v.source.as_ref())
                {
                    Some(StatsSource::PerformanceSchema) => "performance_schema",
                    Some(StatsSource::SlowLogTable) => "slow_log",
                    Some(StatsSource::SlowLogFile(_)) => "slow log (soubor)",
                    _ => "bez statistik",
                }
            ),
            BACKUPS => format!(
                "plány: {} • běžící úlohy: {}",
                self.schedules.len(),
                self.session.jobs.iter().filter(|j| !j.finished()).count()
            ),
            REPLICATION => "kanály a binlogy • F5 načíst".into(),
            _ => String::new(),
        };
        if !state.is_empty() {
            text.push_str("   ");
            text.push_str(&state);
        }
        text
    }
    fn draw_database_detail(&self, frame: &mut Frame, area: Rect, p: Palette, focus: &str) {
        let tables = self.visible_tables();
        let filter = if self.ui.table_filter.is_empty() {
            String::new()
        } else {
            format!(" /{} • x zrušit", safe_text(&self.ui.table_filter))
        };
        let title = format!(
            " {}{}{} ",
            self.databases()
                .get(self.selected)
                .map(|db| format!("Databáze {} • ", safe_text(&db.name)))
                .unwrap_or_default(),
            if self.detail_focus {
                "> Tabulky"
            } else {
                focus
            },
            filter
        );
        let block = self.block(title, p);
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let Some(detail) = self.current_database() else {
            frame.render_widget(
                Paragraph::new(if self.session.tables_for.is_some() && self.busy() {
                    "Načítám…"
                } else {
                    "Enter: načíst tabulky a velikosti vybrané databáze."
                })
                .style(p.base),
                inner,
            );
            return;
        };
        let mut summary = vec![format!(
            "{} tab. • {} pohl. • {} proc. • {} trig. • data {} • indexy {} • nevyužito {}",
            detail.base_tables().count(),
            detail.views,
            detail.routines,
            detail.triggers,
            human_bytes(detail.data_bytes()),
            human_bytes(detail.index_bytes()),
            human_bytes(detail.free_bytes())
        )];
        summary.extend(
            detail
                .warnings()
                .iter()
                .map(|w| format!("! {}", safe_text(w))),
        );
        let parts = Layout::vertical([
            Constraint::Length(summary.len().min(3) as u16),
            Constraint::Min(1),
        ])
        .split(inner);
        frame.render_widget(Paragraph::new(summary.join("\n")).style(p.base), parts[0]);
        if tables.is_empty() {
            frame.render_widget(
                Paragraph::new(if self.ui.table_filter.is_empty() {
                    "Bez viditelných tabulek."
                } else {
                    "Filtru nic neodpovídá. x zruší filtr tabulek."
                })
                .style(p.base.fg(p.muted)),
                parts[1],
            );
            return;
        }
        let items: Vec<_> = tables
            .iter()
            .map(|t| {
                ListItem::new(if t.view() {
                    format!("{:<28} pohled", safe_text(&t.name))
                } else {
                    format!(
                        "{:<28} {:<7} ≈{:>10} ř. {:>10} {}",
                        safe_text(&t.name),
                        safe_text(&t.engine),
                        t.rows,
                        human_bytes(t.bytes()),
                        t.warnings().join(", ")
                    )
                })
            })
            .collect();
        let mut state = ListState::default().with_selected(
            self.detail_focus
                .then_some(self.table_cursor.min(tables.len().saturating_sub(1))),
        );
        frame.render_stateful_widget(
            List::new(items)
                .highlight_style(p.selected)
                .highlight_symbol("> ")
                .style(p.base),
            parts[1],
            &mut state,
        );
    }
    fn draw_table_overlay(&self, frame: &mut Frame, p: Palette) {
        let area = centered(
            frame.area(),
            frame.area().width,
            frame.area().height.saturating_sub(4),
        );
        frame.render_widget(Clear, area);
        let (title, text) = match (&self.session.table, &self.session.table_for) {
            (Some(detail), Some((db, table)))
                if &detail.database == db && &detail.table == table =>
            {
                (
                    format!(
                        " {}.{} ",
                        safe_text(&detail.database),
                        safe_text(&detail.table)
                    ),
                    table_text(detail),
                )
            }
            (_, Some((db, t))) => (
                format!(" {}.{} ", safe_text(db), safe_text(t)),
                if self.busy() {
                    "Načítám…".into()
                } else {
                    "! Strukturu se nepodařilo načíst.".into()
                },
            ),
            _ => (" Tabulka ".into(), "Vyberte tabulku.".into()),
        };
        let end = text
            .lines()
            .count()
            .saturating_sub(area.height as usize - 2)
            .min(u16::MAX as usize) as u16;
        self.ui.preview_end.set(end);
        frame.render_widget(
            Paragraph::new(text)
                .scroll((
                    self.overlay_scroll.min(end),
                    self.horizontal.min(65535) as u16,
                ))
                .block(self.block(
                    format!("{title}• šipky posouvají • F10 údržba • Esc zavře "),
                    p,
                ))
                .style(p.base),
            area,
        );
    }
    fn draw_settings(&self, frame: &mut Frame, area: Rect, p: Palette) {
        let items = [
            format!("Motiv: {} (Enter přepíná)", self.theme.label()),
            format!("Barvy: {} (auto / truecolor / 16 / mono)", self.colors),
            format!("Rámečky ASCII: {}", if self.ascii { "ano" } else { "ne" }),
            format!("Obnovování: {} sekund", self.settings.refresh_seconds),
            format!("Běžící verze: {}", self.updates.running()),
            format!(
                "Aktualizace: {} (Enter zkontroluje)",
                safe_text(&self.updates.message)
            ),
            if self.updates.offer().is_some_and(UpdateOffer::can_install) {
                "Nainstalovat novější vydání… (vyžaduje potvrzení)".into()
            } else if self.updates.offer().is_some() {
                if cfg!(windows) {
                    "Chybí MSI pro Windows x64 nebo SHA256SUMS."
                } else {
                    "Pro tento systém není k dispozici balíček DEB ani RPM."
                }
                .into()
            } else {
                "Instalace až po kontrole a potvrzení.".into()
            },
        ];
        let mut state = ListState::default().with_selected(Some(self.selected.min(6)));
        frame.render_stateful_widget(
            List::new(items.map(ListItem::new))
                .block(self.block(" Nastavení • Enter změní / šipky vyberou ", p))
                .highlight_style(p.selected)
                .highlight_symbol("> "),
            area,
            &mut state,
        );
    }
    fn draw_dialog(&self, frame: &mut Frame, d: &Dialog, p: Palette) {
        let area = centered(
            frame.area(),
            76,
            ((d.fields.len() * 2 + 6) as u16).min(frame.area().height - 4),
        );
        frame.render_widget(Clear, area);
        let title = match d.kind {
            Kind::Profile(_) => "Profil • Shift+Tab → Připojit • Ctrl+U vymazat",
            Kind::Restore { check: true, .. } => "Kontrola archivu a cíle • bez zápisu",
            Kind::Restore { check: false, .. } => "Obnova • další krok zobrazí potvrzení",
            Kind::Console => "SQL • Ctrl+P/N historie • Ctrl+U vymazat",
            _ => "Formulář • Tab / Shift+Tab • Esc odložit",
        };
        let block = self.block(format!(" {title} "), p);
        let inner = block.inner(area);
        frame.render_widget(block, area);
        // Long forms (profile) scroll so the focused field and the buttons stay visible.
        let capacity = ((inner.height as usize).saturating_sub(3) / 2).max(1);
        let start = if d.focus < d.fields.len() {
            d.focus.saturating_sub(capacity - 1)
        } else {
            d.fields.len().saturating_sub(capacity)
        };
        let end = (start + capacity).min(d.fields.len());
        let mut lines = Vec::new();
        if start > 0 {
            lines.push(Line::from(format!("  ↑ další pole ({start})")));
        }
        for (i, field) in d.fields.iter().enumerate().take(end).skip(start) {
            lines.push(Line::from(format!(
                "{}{}",
                if i == d.focus { "> " } else { "  " },
                safe_text(&field.label)
            )));
            let text = field.display(i == d.focus, inner.width as usize - 2);
            lines.push(Line::styled(
                format!("  {text}"),
                if i == d.focus { p.selected } else { p.base },
            ));
        }
        if end < d.fields.len() {
            lines.push(Line::from(format!(
                "  ↓ další pole ({})",
                d.fields.len() - end
            )));
        } else {
            lines.push(Line::from(""));
        }
        let buttons = if matches!(d.kind, Kind::Profile(_)) {
            vec!["Zrušit", "Uložit", "Test", "Připojit"]
        } else if matches!(d.kind, Kind::Restore { check: true, .. }) {
            vec!["Zrušit", "Ověřit bez zápisu"]
        } else if matches!(d.kind, Kind::Console) {
            vec!["Zrušit", "Spustit / náhled zápisu"]
        } else {
            vec!["Zrušit", "Zkontrolovat"]
        };
        lines.push(Line::from(
            buttons
                .iter()
                .enumerate()
                .map(|(i, b)| {
                    if d.focus == d.fields.len() + i {
                        format!("[ {b} ]")
                    } else {
                        format!("  {b}  ")
                    }
                })
                .collect::<Vec<_>>()
                .join(" "),
        ));
        frame.render_widget(Paragraph::new(lines).style(p.base), inner);
    }
    fn draw_picker(&self, frame: &mut Frame, picker: &PrivilegePicker, p: Palette) {
        let area = centered(frame.area(), 76, frame.area().height.saturating_sub(2));
        frame.render_widget(Clear, area);
        let block = self.block(
            format!(
                " Oprávnění {} • mezerník přepíná • Esc zavře ",
                safe_text(&picker.account.label())
            ),
            p,
        );
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let mut items = vec![ListItem::new(match (&picker.fixed, picker.scope()) {
            (Some(scope), _) => format!(
                "Rozsah: {}  (←/→ jiný existující, psaním nový)",
                safe_text(&scope.label())
            ),
            (None, Ok(_)) => format!(
                "Rozsah: {}_  (*.*, db.*, db.tabulka)",
                safe_text(&picker.scope_text)
            ),
            (None, Err(error)) => format!("Rozsah: {}_  ! {error}", safe_text(&picker.scope_text)),
        })];
        for privilege in picker.options() {
            items.push(ListItem::new(format!(
                "[{}] {privilege}",
                if picker.wanted.contains(privilege) {
                    "x"
                } else {
                    " "
                }
            )));
        }
        items.push(ListItem::new("  Zrušit"));
        items.push(ListItem::new("  Zkontrolovat změnu…"));
        let mut state = ListState::default().with_selected(Some(picker.cursor));
        frame.render_stateful_widget(
            List::new(items)
                .highlight_style(p.selected)
                .highlight_symbol("> ")
                .style(p.base),
            inner,
            &mut state,
        );
    }
    pub fn key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }
        let before = (self.page, self.selected);
        self.handle_key(key);
        // Remember a stale target at opening, even if the next poll recovers.
        self.recheck_confirmation();
        if before != (self.page, self.selected) {
            self.detail_scroll = 0;
            self.table_cursor = 0;
            self.ui.table_filter.clear();
        }
        self.remember_selection();
    }
    fn handle_key(&mut self, key: KeyEvent) {
        if key.code == K::Char('c') && key.modifiers.contains(M::CONTROL) {
            self.request_quit();
            return;
        }
        if self.confirm.is_some() {
            self.confirm_key(key);
            return;
        }
        if self.filter_key(key) {
            return;
        }
        if is_menu_key(&key) {
            self.ui.commands.clear();
            self.menu = if self.menu.is_some() { None } else { Some(0) };
            return;
        }
        if let Some(index) = self.menu {
            self.command_key(key, index);
            return;
        }
        if self.ui.messages || self.help {
            let offset = &mut self.ui.help_scroll;
            *offset = (*offset).min(self.ui.help_end.get());
            match key.code {
                K::Esc | K::F(1) | K::F(4) | K::Enter | K::Char('?') => {
                    self.help = false;
                    self.ui.messages = false;
                }
                K::Up => *offset = offset.saturating_sub(1),
                K::Down => *offset += 1,
                K::PageUp => *offset = offset.saturating_sub(8),
                K::PageDown => *offset += 8,
                K::Home => *offset = 0,
                K::End => *offset = self.ui.help_end.get(),
                _ => (),
            };
            return;
        }
        if matches!(key.code, K::F(1) | K::F(4)) {
            self.ui.help_scroll = 0;
            self.help = key.code == K::F(1);
            self.ui.messages = !self.help;
            return;
        }
        if self.dialog.is_some() {
            self.dialog_key(key);
            return;
        }
        if self.picker.is_some() {
            self.picker_key(key);
            return;
        }
        if self.table_overlay {
            self.overlay_scroll = self.overlay_scroll.min(self.ui.preview_end.get());
            match key.code {
                K::Esc | K::Enter => {
                    self.table_overlay = false;
                    self.horizontal = 0;
                }
                K::Down => self.overlay_scroll = self.overlay_scroll.saturating_add(1),
                K::Up => self.overlay_scroll = self.overlay_scroll.saturating_sub(1),
                K::PageDown => self.overlay_scroll = self.overlay_scroll.saturating_add(10),
                K::PageUp => self.overlay_scroll = self.overlay_scroll.saturating_sub(10),
                K::Home => self.overlay_scroll = 0,
                K::End => self.overlay_scroll = self.ui.preview_end.get(),
                K::Right => self.horizontal = self.horizontal.saturating_add(8),
                K::Left => self.horizontal = self.horizontal.saturating_sub(8),
                _ => (),
            }
            return;
        }
        if self.shortcut(key) {
            return;
        }
        self.detail_scroll = self.detail_scroll.min(self.ui.detail_end.get());
        match key.code {
            K::Char(c @ '1'..='9') if key.modifiers.is_empty() => {
                self.run(Action::Page(c as usize - '1' as usize));
            }
            K::Char('0') if key.modifiers.is_empty() => self.run(Action::Page(SETTINGS)),
            K::Char(']') => self.run(Action::Page((self.page + 1) % PAGES.len())),
            K::Char('[') => self.run(Action::Page((self.page + PAGES.len() - 1) % PAGES.len())),
            K::F(3) => self.run(Action::Page(PROFILES)),
            K::Tab | K::BackTab if self.page != SETTINGS => {
                self.detail_focus = !self.detail_focus;
            }
            K::Home if self.detail_focus => {
                self.table_cursor = 0;
                self.detail_scroll = 0;
            }
            K::End if self.detail_focus && self.page == DATABASES => {
                self.table_cursor = self.visible_tables().len().saturating_sub(1)
            }
            K::End if self.detail_focus => self.detail_scroll = self.ui.detail_end.get(),
            K::Home => {
                self.selected = 0;
                self.horizontal = 0;
            }
            K::End if !self.detail_focus => self.selected = self.row_count().saturating_sub(1),
            K::Down if self.detail_focus && self.page == DATABASES => {
                let count = self.visible_tables().len();
                self.table_cursor = (self.table_cursor + 1).min(count.saturating_sub(1));
            }
            K::Up if self.detail_focus && self.page == DATABASES => {
                self.table_cursor = self.table_cursor.saturating_sub(1)
            }
            K::PageDown if self.detail_focus && self.page == DATABASES => {
                let count = self.visible_tables().len();
                self.table_cursor = (self.table_cursor + 8).min(count.saturating_sub(1));
            }
            K::PageUp if self.detail_focus && self.page == DATABASES => {
                self.table_cursor = self.table_cursor.saturating_sub(8)
            }
            K::Enter if self.detail_focus && self.page == DATABASES => {
                self.run(Action::TableDetail)
            }
            K::Down if self.detail_focus => {
                self.detail_scroll = self.detail_scroll.saturating_add(1)
            }
            K::Up if self.detail_focus => self.detail_scroll = self.detail_scroll.saturating_sub(1),
            K::PageDown if self.detail_focus => {
                self.detail_scroll = self.detail_scroll.saturating_add(8)
            }
            K::PageUp if self.detail_focus => {
                self.detail_scroll = self.detail_scroll.saturating_sub(8)
            }
            K::Up => self.selected = self.selected.saturating_sub(1),
            K::Down => self.selected = (self.selected + 1).min(self.row_count().saturating_sub(1)),
            K::PageUp => self.selected = self.selected.saturating_sub(8),
            K::PageDown => {
                self.selected = (self.selected + 8).min(self.row_count().saturating_sub(1))
            }
            K::Right => self.horizontal = self.horizontal.saturating_add(8),
            K::Left => self.horizontal = self.horizontal.saturating_sub(8),
            K::Enter => self.enter(),
            K::Esc if self.detail_focus => self.detail_focus = false,
            K::Esc => self.run(Action::Page(SERVER)),
            _ => (),
        }
    }
    fn row_count(&self) -> usize {
        match self.page {
            SETTINGS => 7,
            SERVER => self.session.triage().findings.len(),
            _ => self.list_rows().len(),
        }
    }
    fn enter(&mut self) {
        self.detail_scroll = 0;
        match self.page {
            SERVER => self.open_incident(),
            DATABASES => {
                if let Some(db) = self.databases().get(self.selected) {
                    let name = db.name.clone();
                    if self.session.tables_for.as_ref() != Some(&name) {
                        self.table_cursor = 0;
                    }
                    self.session.request(Operation::Tables(name));
                }
            }
            ACCOUNTS => {
                if let Some(account) = self.accounts().get(self.selected) {
                    let account = (*account).clone();
                    self.session.request(Operation::Grants(account));
                }
            }
            CONSOLE => self.run(Action::ConsoleRun),
            COMPARE if self.session.compare.is_none() => self.run(Action::CompareRun),
            COMPARE | PERFORMANCE | REPLICATION | PROCESSES | VARIABLES | HEALTH | BACKUPS
            | SERVICE => self.detail_focus = true,
            PROFILES => self.profile_dialog(self.profiles().get(self.selected).copied().cloned()),
            SETTINGS => match self.selected.min(6) {
                0 => self.next_theme(),
                1 => {
                    let choices = ["auto", "truecolor", "16", "mono"];
                    let index = choices.iter().position(|c| *c == self.colors).unwrap_or(0);
                    self.colors = choices[(index + 1) % 4].into();
                    let colors = self.colors.clone();
                    self.save(|s| s.terminal_colors = colors);
                }
                2 => {
                    self.ascii = !self.ascii;
                    let ascii = self.ascii;
                    self.save(|s| s.ascii = ascii);
                }
                3 => {
                    let refresh = match self.settings.refresh_seconds {
                        1 => 5,
                        5 => 10,
                        10 => 30,
                        _ => 1,
                    };
                    self.save(|s| s.refresh_seconds = refresh);
                }
                4 | 5 => self.run(Action::CheckUpdate),
                _ => self.run(Action::InstallUpdate),
            },
            _ => (),
        }
    }
    /// Account loaded in the detail pane, if it is the selected one on Uživatelé.
    fn selected_account(&mut self) -> Option<Account> {
        if self.page != ACCOUNTS {
            self.say("Nejprve vyberte účet na obrazovce Uživatelé (3).");
            return None;
        }
        let account = self.accounts().get(self.selected).map(|a| (*a).clone());
        if account.is_none() {
            self.say("Nejprve vyberte účet na obrazovce Uživatelé (3).");
        }
        account
    }
    /// Detail of `account` if it is loaded (Enter on the account).
    fn loaded_detail(&mut self, account: &Account) -> Option<AccountDetail> {
        let detail = self
            .session
            .account
            .clone()
            .filter(|d| d.account.as_ref() == Some(account));
        if detail.is_none() {
            self.session.request(Operation::Grants(account.clone()));
            self.say("Načítám detail účtu; akci zopakujte, až se zobrazí.");
        }
        detail
    }
    fn current_database(&self) -> Option<&DatabaseDetail> {
        let db = self.session.database.as_ref()?;
        (self.page == DATABASES && self.databases().get(self.selected)?.name == db.name)
            .then_some(db)
    }
    fn request_quit(&mut self) {
        if self.updates.installing() {
            self.say("Instalace aktualizace ještě běží. Počkejte na dokončení.");
        } else if self.session.has_pending_jobs() || self.session.has_unfinished_writes() {
            self.say("Zápis ještě běží. Počkejte na dokončení.");
        } else {
            self.quit = true;
        }
    }
    /// Lock metadata and process lists are separate snapshots: never resolve an
    /// action by row number, or accept a different owner reusing the same ID.
    fn process_target(&self) -> Option<Process> {
        if self.page != PROCESSES {
            return None;
        }
        if !self.locks_view {
            return self.processes().get(self.selected).copied().cloned();
        }
        let transactions = self.transactions();
        let t = transactions.get(self.selected)?;
        self.session
            .snapshot
            .as_ref()?
            .processes
            .iter()
            .find(|pr| {
                pr.id == t.thread
                    && pr.user == t.user
                    && pr.host == t.host
                    && pr.database == t.database
                    && pr.command == t.command
                    && pr.query == t.query
            })
            .cloned()
    }

    fn schedule_profile(&self) -> Result<&Profile> {
        let live = self
            .session
            .profile
            .as_ref()
            .filter(|_| {
                !self.session.stale && self.session.snapshot.as_ref().is_some_and(|s| !s.demo)
            })
            .ok_or_else(|| {
                Error::Validation(
                    "Pro plán se připojte ke skutečnému serveru s aktuálním snímkem.".into(),
                )
            })?;
        let settings = self
            .store
            .as_ref()
            .ok_or_else(|| Error::Config("Úložiště profilů není dostupné.".into()))?
            .load()?;
        if !settings
            .profile(&live.id)
            .is_some_and(|saved| live.matches_saved_connection(saved))
        {
            return Err(Error::Validation("Uložený profil neodpovídá živému připojení. Uložte nastavení a připojte se znovu (F3).".into()));
        }
        Ok(live)
    }
    fn validate_schedule(&self, plan: &schedule::Schedule) -> Result<()> {
        let live = self.schedule_profile()?;
        if live.id != plan.profile_id || live.name != plan.profile_name {
            return Err(Error::Validation(
                "Profil plánu se změnil. Připravte nový plán.".into(),
            ));
        }
        Ok(())
    }
    fn visible_tables(&self) -> Vec<&TableInfo> {
        self.current_database()
            .into_iter()
            .flat_map(|db| db.tables.iter())
            .filter(|table| {
                matches_filter(
                    &self.ui.table_filter,
                    &[&table.name, &table.engine, &table.kind, &table.comment],
                )
            })
            .collect()
    }
    fn selected_table(&mut self) -> Option<(String, TableInfo)> {
        let found = self.current_database().and_then(|d| {
            self.visible_tables()
                .get(self.table_cursor)
                .map(|t| (d.name.clone(), (*t).clone()))
        });
        if found.is_none() {
            self.say("Vyberte databázi (Enter), pak Tab a tabulku šipkami.");
        }
        found
    }
    fn run(&mut self, action: Action) {
        if let Action::Page(page) = action {
            self.page = page;
            self.reset_cursor();
            self.autoload();
            return;
        }
        if action == Action::NextTheme {
            self.next_theme();
            return;
        }
        if let Some(d) = self.dialog.take() {
            self.suspended = Some(d);
        }
        let dialog = |kind: Kind, fields: Vec<Field>| {
            Some(Dialog {
                kind,
                fields,
                focus: 0,
            })
        };
        match action {
            Action::Help => {
                self.ui.help_scroll = 0;
                self.help = true;
            }
            Action::Refresh => self.refresh_current(),
            Action::NewProfile => self.profile_dialog(None),
            Action::Demo => {
                self.session.connect(
                    Profile {
                        name: "Ukázkový server".into(),
                        ..Default::default()
                    },
                    Secret::default(),
                    true,
                );
                self.page = SERVER;
            }
            Action::Disconnect => {
                self.session.disconnect();
                self.run(Action::Page(PROFILES));
            }
            Action::CreateDatabase => {
                self.dialog = dialog(
                    Kind::Database,
                    vec![
                        Field::new("Název databáze", ""),
                        Field::new("Kolace (ověří server)", "utf8mb4_unicode_ci"),
                    ],
                )
            }
            Action::DropDatabase => {
                let name = (self.page == DATABASES)
                    .then(|| self.databases().get(self.selected).map(|d| d.name.clone()))
                    .flatten();
                match name {
                    Some(name) if !Database::system_name(&name) => {
                        self.confirm =
                            Some(Confirmation::new(Pending::Server(Change::DropDatabase {
                                name,
                            })))
                    }
                    Some(_) => self.say("Systémovou databázi Harbor nesmaže."),
                    None => self.say("Databázi ke smazání vyberte na obrazovce Databáze (2)."),
                }
            }
            Action::TableDetail => {
                if let Some((database, table)) = self.selected_table() {
                    self.session.request(Operation::Table {
                        database,
                        table: table.name,
                    });
                    self.overlay_scroll = 0;
                    self.horizontal = 0;
                    self.table_overlay = true;
                }
            }
            Action::Maintenance => {
                let target = if self.table_overlay {
                    self.session.table_for.clone()
                } else {
                    self.selected_table().map(|(db, t)| (db, t.name))
                };
                if let Some((database, table)) = target {
                    self.table_overlay = false;
                    self.dialog = dialog(
                        Kind::Maintenance(database),
                        vec![
                            Field::new("Tabulka", &table),
                            Field::new("Akce: ANALYZE / CHECK / OPTIMIZE / REPAIR", "ANALYZE"),
                        ],
                    );
                }
            }
            Action::CreateAccount => {
                self.dialog = dialog(
                    Kind::Account,
                    vec![
                        Field::new("Uživatel", ""),
                        Field::new("Hostitel účtu (% = odkudkoli)", "localhost"),
                        Field::password(),
                    ],
                )
            }
            Action::CreateRole => {
                self.dialog = dialog(Kind::Role, vec![Field::new("Název role", "")])
            }
            Action::ChangePassword => {
                if let Some(account) = self.selected_account() {
                    if account.is_role() {
                        self.say("Role nemá heslo.");
                    } else {
                        self.dialog = dialog(Kind::Password(account), vec![Field::password()]);
                    }
                }
            }
            Action::EditPrivileges => {
                if let Some(account) = self.selected_account() {
                    if let Some(detail) = self.loaded_detail(&account) {
                        let fixed = detail.privileges.first().map(|s| s.scope.clone());
                        self.picker = Some(PrivilegePicker {
                            account,
                            scope_text: if fixed.is_none() {
                                "*.*".into()
                            } else {
                                String::new()
                            },
                            fixed,
                            loaded_for: None,
                            wanted: BTreeSet::new(),
                            cursor: 0,
                        });
                        self.load_picker();
                    }
                }
            }
            Action::Template => {
                if let Some(account) = self.selected_account() {
                    self.dialog = dialog(
                        Kind::Template(account),
                        vec![
                            Field::new("Šablona: READONLY / APP / BACKUP / MONITOR", "READONLY"),
                            Field::new(
                                "Databáze (pro READONLY a APP)",
                                self.session.tables_for.as_deref().unwrap_or(""),
                            ),
                        ],
                    );
                }
            }
            Action::AccountProperties => {
                if let Some(account) = self.selected_account() {
                    if account.is_role() {
                        self.say("Role nemá vlastnosti přihlášení.");
                    } else if let Some(detail) = self.loaded_detail(&account) {
                        match detail.properties {
                            Some(props) => {
                                let yes = |b: bool| if b { "ANO" } else { "NE" };
                                self.dialog = dialog(
                                    Kind::Properties(account),
                                    vec![
                                        Field::new("Zamčen: ANO / NE", yes(props.locked)),
                                        Field::new("Nechat heslo vypršet: ANO / NE", "NE"),
                                        Field::new(
                                            "TLS: NONE / SSL / X509 (KEEP = neměnit)",
                                            match props.tls {
                                                TlsRequirement::None => "NONE",
                                                TlsRequirement::Ssl => "SSL",
                                                TlsRequirement::X509 => "X509",
                                                TlsRequirement::Specified => "KEEP",
                                            },
                                        ),
                                        Field::new(
                                            "Dotazy za hodinu (0 = bez limitu)",
                                            &props.limits.queries_per_hour.to_string(),
                                        ),
                                        Field::new(
                                            "Změny za hodinu",
                                            &props.limits.updates_per_hour.to_string(),
                                        ),
                                        Field::new(
                                            "Připojení za hodinu",
                                            &props.limits.connections_per_hour.to_string(),
                                        ),
                                        Field::new(
                                            "Souběžná spojení",
                                            &props.limits.user_connections.to_string(),
                                        ),
                                    ],
                                );
                            }
                            None => self.say(
                                "Vlastnosti účtu nejsou dostupné (chybí právo čtení mysql.*).",
                            ),
                        }
                    }
                }
            }
            Action::RoleMembership => {
                if let Some(account) = self.selected_account() {
                    self.dialog = dialog(
                        Kind::RoleMembership(account),
                        vec![
                            Field::new("Role", ""),
                            Field::new("Akce: GRANT / REVOKE", "GRANT"),
                        ],
                    );
                }
            }
            Action::DefaultRole => {
                if let Some(account) = self.selected_account() {
                    if account.is_role() {
                        self.say("Výchozí roli lze nastavit jen účtu.");
                    } else {
                        let current = self
                            .session
                            .account
                            .as_ref()
                            .filter(|d| d.account.as_ref() == Some(&account))
                            .and_then(|d| d.default_role.clone())
                            .unwrap_or_default();
                        self.dialog = dialog(
                            Kind::DefaultRole(account),
                            vec![Field::new("Výchozí role (prázdné = žádná)", &current)],
                        );
                    }
                }
            }
            Action::DropAccount => {
                if let Some(account) = self.selected_account() {
                    self.confirm = Some(Confirmation::new(Pending::Server(Change::DropAccount {
                        account,
                    })));
                }
            }
            Action::KillQuery => {
                let target = self.process_target();
                if let Some(target) = target.filter(|p| p.running_query()) {
                    self.confirm = Some(Confirmation::new(Pending::Server(Change::KillQuery {
                        target,
                    })));
                } else {
                    self.say("Vyberte běžící dotaz na obrazovce Spojení (4).");
                }
            }
            Action::SetVariable => {
                let variable = (self.page == VARIABLES)
                    .then(|| self.variables().get(self.selected).map(|v| (*v).clone()))
                    .flatten();
                match variable {
                    Some(v) if v.settable() => {
                        let value = v.value.clone();
                        self.dialog = dialog(
                            Kind::Variable(v),
                            vec![Field::new(
                                "Nová hodnota (velikosti lze s příponou K/M/G)",
                                &value,
                            )],
                        );
                    }
                    Some(v) => self.say(format!(
                        "{} nelze měnit za běhu; patří do konfiguračního souboru.",
                        v.name
                    )),
                    None => self.say("Proměnnou vyberte na obrazovce Proměnné (5)."),
                }
            }
            Action::RunHealth => {
                self.session.request(Operation::Health);
                self.page = HEALTH;
            }
            Action::ToggleLocks => {
                self.locks_view = !self.locks_view;
                self.locks_requested = None;
                self.run(Action::Page(PROCESSES));
            }
            Action::KillConnection => match self.process_target() {
                Some(target) if target.command == "Harbor" => {
                    self.say("Vlastní monitorovací spojení nelze ukončit.")
                }
                Some(target) => {
                    self.confirm =
                        Some(Confirmation::new(Pending::Server(Change::KillConnection {
                            target,
                        })))
                }
                None => self.say("Spojení vyberte na obrazovce Spojení (4)."),
            },
            Action::PerformanceReload => {
                self.session.request(Operation::Performance);
                self.session.host_slow_log = None;
                self.page = PERFORMANCE;
            }
            Action::EnableSlowLog => {
                match self
                    .session
                    .variables
                    .as_ref()
                    .and_then(|v| v.iter().find(|v| v.name == "slow_query_log"))
                    .cloned()
                {
                    Some(variable) => {
                        self.confirm = Some(Confirmation::new(Pending::Server(Change::SetGlobal {
                            variable,
                            value: "ON".into(),
                        })))
                    }
                    None => {
                        self.session.request(Operation::Variables);
                        self.say("Načítám proměnné serveru; akci zopakujte.");
                    }
                }
            }
            Action::ResetStats => {
                if self
                    .session
                    .performance
                    .as_ref()
                    .is_some_and(|p| p.performance_schema)
                {
                    self.confirm = Some(Confirmation::new(Pending::Server(
                        Change::ResetStatementStats,
                    )));
                } else {
                    self.say("Vynulovat lze jen statistiky performance_schema.");
                }
            }
            Action::ExplainSample => {
                let stat = (self.page == PERFORMANCE)
                    .then(|| self.statements().get(self.selected).cloned())
                    .flatten();
                match stat.and_then(|s| s.sample.map(|sample| (s.schema, sample))) {
                    Some((schema, sample)) => {
                        self.page = CONSOLE;
                        self.ui.history = None;
                        self.dialog = dialog(
                            Kind::Console,
                            vec![
                                Field::new("Databáze (prázdné = žádná)", &schema),
                                Field::new("SQL (jeden příkaz)", &format!("EXPLAIN {sample}")),
                            ],
                        );
                    }
                    None => {
                        self.say("Vyberte dotaz se vzorkem (jen ze slow logu) na obrazovce Výkon.")
                    }
                }
            }
            Action::ReplicationReload => {
                self.session.request(Operation::Replication);
                self.page = REPLICATION;
            }
            Action::ReplicaStart | Action::ReplicaStop => {
                let key = (self.page == REPLICATION)
                    .then(|| {
                        self.replication_rows()
                            .get(self.selected)
                            .map(|(k, _)| k.clone())
                    })
                    .flatten();
                match key.as_deref().and_then(|k| k.strip_prefix("channel:")) {
                    Some(name) => {
                        self.confirm =
                            Some(Confirmation::new(Pending::Server(Change::ReplicaControl {
                                connection: name.to_string(),
                                start: action == Action::ReplicaStart,
                            })))
                    }
                    None => self.say("Vyberte replikační spojení na obrazovce Replikace."),
                }
            }
            Action::PurgeBinlogs => {
                let key = (self.page == REPLICATION)
                    .then(|| {
                        self.replication_rows()
                            .get(self.selected)
                            .map(|(k, _)| k.clone())
                    })
                    .flatten();
                match key.as_deref().and_then(|k| k.strip_prefix("binlog:")) {
                    Some(name) => {
                        self.confirm =
                            Some(Confirmation::new(Pending::Server(Change::PurgeBinlogs {
                                to: name.to_string(),
                            })))
                    }
                    None => self.say("Vyberte binární log na obrazovce Replikace."),
                }
            }
            Action::CompareRun => {
                let current = self
                    .session
                    .profile
                    .as_ref()
                    .map(|p| p.id.clone())
                    .unwrap_or_default();
                let first = self
                    .settings
                    .profiles
                    .iter()
                    .find(|p| p.id != current)
                    .map(|p| p.name.clone());
                match first {
                    Some(name) if self.session.snapshot.is_some() => {
                        self.page = COMPARE;
                        self.dialog = dialog(
                            Kind::Compare,
                            vec![
                                Field::new("Porovnat s profilem (název)", &name),
                                Field::hidden("Heslo (prázdné = uložené v úložišti)"),
                                Field::new("Oblasti: VŠE nebo PROMĚNNÉ,ÚČTY,SCHÉMA", "VŠE"),
                            ],
                        );
                    }
                    Some(_) => self.say("Nejprve se připojte k serveru, který chcete porovnat."),
                    None => self.say("Pro porovnání uložte alespoň jeden další profil (F3)."),
                }
            }
            Action::CompareExport => {
                if self
                    .session
                    .compare
                    .as_ref()
                    .and_then(|c| c.result())
                    .is_some_and(|r| r.is_ok())
                {
                    let home = std::env::home_dir()
                        .unwrap_or_default()
                        .display()
                        .to_string();
                    let stamp: String = utc_timestamp(std::time::SystemTime::now())
                        .chars()
                        .filter(|c| c.is_ascii_digit())
                        .collect();
                    self.dialog = dialog(
                        Kind::CompareExport,
                        vec![Field::new(
                            "Soubor CSV",
                            &format!("{home}/harbor-porovnani-{stamp}.csv"),
                        )],
                    );
                } else {
                    self.say("Nejdřív dokončete porovnání.");
                }
            }
            Action::ConsoleRun => {
                self.ui.history = None;
                let (database, sql) = self
                    .session
                    .console
                    .as_ref()
                    .map(|c| (self.ui.console_db.clone(), c.statement.clone()))
                    .unwrap_or_else(|| {
                        (
                            self.session.tables_for.clone().unwrap_or_default(),
                            String::new(),
                        )
                    });
                self.page = CONSOLE;
                self.dialog = dialog(
                    Kind::Console,
                    vec![
                        Field::new("Databáze (prázdné = žádná)", &database),
                        Field::new("SQL (jeden příkaz)", &sql),
                    ],
                );
            }
            Action::ConsoleCancel => match &self.session.console {
                Some(job) if job.running() => {
                    job.cancel();
                    self.say("Ruším dotaz…");
                }
                _ => self.say("Žádný dotaz neběží."),
            },
            Action::ConsoleExport => {
                if self
                    .session
                    .console
                    .as_ref()
                    .and_then(|c| c.result())
                    .is_some_and(|r| r.is_ok())
                {
                    let home = std::env::home_dir()
                        .unwrap_or_default()
                        .display()
                        .to_string();
                    let stamp: String = utc_timestamp(std::time::SystemTime::now())
                        .chars()
                        .filter(|c| c.is_ascii_digit())
                        .collect();
                    self.dialog = dialog(
                        Kind::ConsoleExport,
                        vec![Field::new(
                            "Soubor CSV",
                            &format!("{home}/harbor-export-{stamp}.csv"),
                        )],
                    );
                } else {
                    self.say("Nejdřív spusťte dotaz s výsledkem.");
                }
            }
            Action::HostRefresh => {
                self.session.host_status = None;
                self.session.host_config = None;
                self.session.host_logs = None;
                self.session.host_error = None;
                self.page = SERVICE;
            }
            Action::ServiceStart | Action::ServiceRestart | Action::ServiceStop => {
                let Some(unit) = self
                    .session
                    .profile
                    .as_ref()
                    .filter(|p| p.host.enabled() || self.session.host.is_some())
                    .map(|p| p.host.service.clone())
                    .filter(|_| self.session.host.is_some())
                else {
                    self.say("Profil nemá přístup k serveru (F3 → profil → Přístup k serveru).");
                    return;
                };
                let service_action = match action {
                    Action::ServiceStart => ServiceAction::Start,
                    Action::ServiceRestart => ServiceAction::Restart,
                    _ => ServiceAction::Stop,
                };
                self.confirm = Some(Confirmation::new(Pending::Service(service_action, unit)));
            }
            Action::LogsSource => {
                self.log_from_file = !self.log_from_file;
                self.session.host_logs = None;
                self.selected = 0;
            }
            Action::LogsLevel => {
                self.log_level = (self.log_level + 1) % 3;
                self.selected = 0;
            }
            Action::ConfigRemove => match &self.session.host_config {
                Some(config) if !config.entries.is_empty() => {
                    let first = config.entries[0].0.clone();
                    self.dialog = dialog(
                        Kind::ConfigRemove,
                        vec![Field::new("Volba k odebrání z konfigurace Harboru", &first)],
                    );
                }
                Some(_) => self.say("Konfigurace Harboru je prázdná."),
                None => self.say("Konfigurace se načítá na obrazovce Služba (7)."),
            },
            Action::VariableToConfig => {
                if self.session.host.is_none() {
                    self.say("Profil nemá přístup k serveru (F3 → profil → Přístup k serveru).");
                    return;
                }
                let variable = (self.page == VARIABLES)
                    .then(|| self.variables().get(self.selected).map(|v| (*v).clone()))
                    .flatten();
                match variable {
                    Some(v) => {
                        let current = self
                            .session
                            .host_config
                            .as_ref()
                            .and_then(|c| c.entries.iter().find(|(n, _)| *n == v.name))
                            .map(|(_, value)| value.clone())
                            .unwrap_or_else(|| v.value.clone());
                        self.dialog = dialog(
                            Kind::ConfigValue(v.name.clone()),
                            vec![Field::new(
                                &format!("Hodnota {} v konfiguraci (po restartu)", v.name),
                                &current,
                            )],
                        );
                    }
                    None => self.say("Proměnnou vyberte na obrazovce Proměnné (5)."),
                }
            }
            Action::BackupStart => {
                if self.session.snapshot.as_ref().is_none_or(|s| s.demo) {
                    self.say("Zálohovat lze jen připojený skutečný server (ne demo).");
                    return;
                }
                if self.session.restore_blocks_writes() || self.session.has_pending_jobs() {
                    self.say("Před zálohou vyčkejte na dokončení obnovy a nový snímek.");
                    return;
                }
                self.dialog = dialog(
                    Kind::Backup,
                    vec![
                        Field::new(
                            "Databáze oddělené čárkou (prázdné = všechny uživatelské)",
                            self.session.tables_for.as_deref().unwrap_or(""),
                        ),
                        Field::new("Adresář", &self.settings.backup_dir().display().to_string()),
                        Field::hidden("Heslo pro šifrování (prázdné = bez šifrování)"),
                        Field::hidden("Heslo znovu"),
                    ],
                );
            }
            Action::BackupVerify => {
                if let Some(file) = self.selected_backup() {
                    if file.manifest.as_ref().is_ok_and(|m| m.encrypted) {
                        self.dialog =
                            dialog(Kind::Verify(file.path), vec![Field::hidden("Heslo zálohy")]);
                    } else {
                        self.session.start_job(JobSpec::Verify {
                            path: file.path,
                            encryption: None,
                        });
                    }
                }
            }
            Action::BackupRestore | Action::BackupCheck => {
                if let Some(file) = self.selected_backup() {
                    if self.session.snapshot.as_ref().is_none_or(|s| s.demo) {
                        self.say("Obnovit lze jen do připojeného skutečného serveru.");
                        return;
                    }
                    match &file.manifest {
                        Ok(m) => {
                            let first = m
                                .databases
                                .first()
                                .map(|d| d.name.clone())
                                .unwrap_or_default();
                            self.dialog = dialog(
                                Kind::Restore {
                                    path: file.path.clone(),
                                    check: action == Action::BackupCheck,
                                },
                                vec![
                                    Field::new(
                                        &format!(
                                            "Databáze ze zálohy ({})",
                                            m.databases
                                                .iter()
                                                .map(|d| d.name.as_str())
                                                .collect::<Vec<_>>()
                                                .join(", ")
                                        ),
                                        &first,
                                    ),
                                    Field::new("Obnovit do databáze (nový název = kopie)", &first),
                                    Field::new("Nahradit existující databázi: ANO / NE", "NE"),
                                    Field::hidden("Heslo zálohy (jen u šifrované)"),
                                ],
                            );
                        }
                        Err(error) => self.say(format!("Zálohu nelze číst: {error}")),
                    }
                }
            }
            Action::BackupDelete => {
                if let Some(file) = self.selected_backup() {
                    self.confirm = Some(Confirmation::new(Pending::DeleteBackup(file.path)));
                }
            }
            Action::JobCancel => match self.session.jobs.iter().rev().find(|j| !j.finished()) {
                Some(job) => {
                    job.cancel();
                    self.say(format!("Ruším: {}", job.title));
                }
                None => self.say("Žádná úloha neběží."),
            },
            Action::ScheduleCreate => {
                if let Err(error) = self.schedule_profile() {
                    self.say(error.to_string());
                    return;
                }
                self.dialog = dialog(
                    Kind::Schedule,
                    vec![
                        Field::new(schedule::TIME_LABEL, schedule::DEFAULT_TIME),
                        Field::new("Uchovávat záloh", "7"),
                        Field::new("Databáze (prázdné = všechny uživatelské)", ""),
                        Field::new("Adresář", &self.settings.backup_dir().display().to_string()),
                        Field::new(schedule::PASSWORD_LABEL, ""),
                        Field::new("Soubor s heslem šifrování (volitelné)", ""),
                    ],
                );
            }
            Action::ScheduleRemove => {
                let first = self.schedules.first().map(|s| s.name.clone());
                match first {
                    Some(name) => {
                        self.dialog = dialog(
                            Kind::Unschedule,
                            vec![Field::new("Název nebo číslo plánu", &name)],
                        )
                    }
                    None => self.say("Žádný plán zálohy není nastaven."),
                }
            }
            Action::Search => {
                self.dialog = dialog(
                    Kind::Search(self.page),
                    vec![Field::new("Hledat", self.filter())],
                )
            }
            Action::ToggleSystem => {
                self.system = !self.system;
                self.reset_cursor();
            }
            Action::ToggleLong => {
                self.long = !self.long;
                self.reset_cursor();
            }
            Action::ToggleKeyVariables => {
                self.key_only = !self.key_only;
                self.selected = 0;
            }
            Action::ToggleChangedVariables => {
                self.changed_only = !self.changed_only;
                self.selected = 0;
            }
            Action::ResumeDraft => self.dialog = self.suspended.take(),
            Action::DeleteProfile => {
                if self.page != PROFILES {
                    self.say("Profil k odstranění vyberte na obrazovce Profily.");
                    return;
                }
                if let Some(profile) = self.profiles().get(self.selected) {
                    self.confirm = Some(Confirmation::new(Pending::DeleteProfile {
                        id: profile.id.clone(),
                    }));
                }
            }
            Action::RetryPasswordRemovals => {
                let ids = self.settings.pending_password_removals.clone();
                if ids.is_empty() {
                    self.say("Žádné uložené heslo nečeká na odstranění.");
                    return;
                }
                let (done, error) = secrets::retry_removals(&ids);
                if !done.is_empty() {
                    if let Err(error) = self.try_save(|s| {
                        s.pending_password_removals.retain(|id| !done.contains(id));
                        Ok(())
                    }) {
                        self.say(error.to_string());
                        return;
                    }
                }
                match error {
                    Some(error) => self.say(error.to_string()),
                    None => self.say("Uložená hesla odstraněných profilů jsou odstraněna."),
                }
            }
            Action::CheckUpdate => {
                if !self.updates.start_check() {
                    self.say("Kontrola aktualizace už běží.");
                } else {
                    self.say(self.updates.message.clone());
                }
            }
            Action::InstallUpdate => {
                if self.updates.busy {
                    self.say("Kontrola nebo instalace aktualizace ještě běží.");
                } else if let Some(offer) = self.updates.offer().cloned() {
                    if offer.can_install() {
                        self.confirm = Some(Confirmation::new(Pending::Update(offer)));
                    } else {
                        self.say(offer.summary());
                    }
                } else {
                    self.say("Nejdřív zkontrolujte aktualizace.");
                }
            }
            Action::Quit => self.request_quit(),
            Action::Page(_) | Action::NextTheme => unreachable!(),
        }
    }
    fn profile_dialog(&mut self, profile: Option<Profile>) {
        let original_id = profile.as_ref().map(|p| p.id.clone());
        let profile = profile.unwrap_or_default();
        let (ssh_target, ssh_port) = match &profile.host.access {
            HostAccess::Ssh { target, port } => (target.clone(), port.to_string()),
            _ => (String::new(), "22".to_string()),
        };
        let (host, port, socket) = match profile.transport.clone() {
            Transport::Tcp { host, port } => (host, port.to_string(), String::new()),
            Transport::Unix { path } => ("localhost".into(), "3306".into(), path),
        };
        self.dialog = Some(Dialog {
            kind: Kind::Profile(original_id),
            fields: vec![
                Field::new("Název profilu", &profile.name),
                Field::new("Hostitel TCP", &host),
                Field::new("Port", &port),
                Field::new("Uživatel", &profile.user),
                Field::password(),
                Field::new(
                    if cfg!(windows) {
                        "Unix socket (ve Windows ponechte prázdné)"
                    } else {
                        "Unix socket (prázdné = TCP)"
                    },
                    &socket,
                ),
                Field::new("CA soubor (volitelné)", profile.ca.as_deref().unwrap_or("")),
                Field::new(
                    "TLS: VERIFY / INSECURE_TEST_ONLY",
                    if profile.tls == TlsMode::VerifyIdentity {
                        "VERIFY"
                    } else {
                        "INSECURE_TEST_ONLY"
                    },
                ),
                Field::new(
                    if cfg!(windows) {
                        "Přístup: NONE / LOCAL (Windows) / SSH (Linux)"
                    } else {
                        "Přístup k serveru: NONE / LOCAL / SSH"
                    },
                    match profile.host.access {
                        HostAccess::None => "NONE",
                        HostAccess::Local => "LOCAL",
                        HostAccess::Ssh { .. } => "SSH",
                    },
                ),
                Field::new("SSH cíl (uživatel@hostitel)", &ssh_target),
                Field::new("SSH port", &ssh_port),
                Field::new(
                    if cfg!(windows) {
                        "Práva: NONE (Windows) / SUDO (SSH)"
                    } else {
                        "Práva správce: SUDO / PKEXEC / NONE"
                    },
                    match profile.host.elevation {
                        Elevation::Sudo => "SUDO",
                        Elevation::Pkexec => "PKEXEC",
                        Elevation::None => "NONE",
                    },
                ),
                Field::new("Název služby", &profile.host.service),
                Field::new(
                    "Adresář konfigurace (!includedir)",
                    &profile.host.config_dir,
                ),
                Field::new(
                    "Jen pro čtení (produkce): ANO / NE",
                    if profile.read_only { "ANO" } else { "NE" },
                ),
                Field::new(
                    "Zapamatovat heslo v systémovém úložišti: ANO / NE",
                    if profile.remember_password {
                        "ANO"
                    } else {
                        "NE"
                    },
                ),
            ],
            focus: 0,
        });
    }
    /// Current privileges of the picker's account at `scope` (GRANT OPTION included).
    fn current_privileges(&self, account: &Account, scope: &GrantScope) -> BTreeSet<String> {
        self.session
            .account
            .as_ref()
            .filter(|d| d.account.as_ref() == Some(account))
            .and_then(|d| d.privileges_at(scope))
            .map(|set| {
                let mut all = set.privileges.clone();
                if set.grantable {
                    all.insert(GRANT_OPTION.into());
                }
                all
            })
            .unwrap_or_default()
    }
    /// Initialise the checkboxes whenever the picker's scope changes.
    fn load_picker(&mut self) {
        let Some(picker) = &self.picker else {
            return;
        };
        let Ok(scope) = picker.scope() else {
            return;
        };
        if picker.loaded_for.as_ref() == Some(&scope) {
            return;
        }
        let wanted = self.current_privileges(&picker.account, &scope);
        let picker = self.picker.as_mut().expect("checked above");
        picker.wanted = wanted;
        picker.loaded_for = Some(scope);
    }
    fn picker_key(&mut self, key: KeyEvent) {
        let Some(mut picker) = self.picker.take() else {
            return;
        };
        let options = picker.options();
        let total = options.len() + 3;
        match key.code {
            K::Esc => return,
            K::Down | K::Tab => picker.cursor = (picker.cursor + 1) % total,
            K::Up | K::BackTab => picker.cursor = (picker.cursor + total - 1) % total,
            K::PageDown => picker.cursor = (picker.cursor + 8).min(total - 1),
            K::PageUp => picker.cursor = picker.cursor.saturating_sub(8),
            K::Left | K::Right if picker.cursor == 0 => {
                let scopes: Vec<GrantScope> = self
                    .session
                    .account
                    .as_ref()
                    .filter(|d| d.account.as_ref() == Some(&picker.account))
                    .map(|d| d.privileges.iter().map(|s| s.scope.clone()).collect())
                    .unwrap_or_default();
                if !scopes.is_empty() {
                    let at = picker
                        .fixed
                        .as_ref()
                        .and_then(|f| scopes.iter().position(|s| s == f));
                    let next = match (at, key.code) {
                        (Some(i), K::Right) => (i + 1) % scopes.len(),
                        (Some(i), _) => (i + scopes.len() - 1) % scopes.len(),
                        (None, _) => 0,
                    };
                    picker.fixed = Some(scopes[next].clone());
                }
            }
            K::Char(c) if picker.cursor == 0 && !key.modifiers.intersects(M::CONTROL | M::ALT) => {
                if let Some(fixed) = picker.fixed.take() {
                    picker.scope_text = scope_text(&fixed);
                }
                picker.scope_text.push(c);
            }
            K::Backspace if picker.cursor == 0 => {
                if let Some(fixed) = picker.fixed.take() {
                    picker.scope_text = scope_text(&fixed);
                }
                picker.scope_text.pop();
            }
            K::Char(' ') | K::Enter if (1..=options.len()).contains(&picker.cursor) => {
                let privilege = options[picker.cursor - 1].to_string();
                if !picker.wanted.remove(&privilege) {
                    picker.wanted.insert(privilege);
                }
            }
            K::Enter if picker.cursor == options.len() + 1 => return,
            K::Enter if picker.cursor == options.len() + 2 => match picker.scope() {
                Ok(scope) => {
                    let current = self.current_privileges(&picker.account, &scope);
                    let (grant, revoke) = privilege_diff(&current, &picker.wanted);
                    let change = Change::Privileges {
                        account: picker.account.clone(),
                        scope,
                        grant,
                        revoke,
                    };
                    match preview(&change) {
                        Ok(_) => {
                            self.confirm = Some(Confirmation::new(Pending::Server(change)));
                            self.picker = Some(picker);
                            return;
                        }
                        Err(error) => self.say(error.to_string()),
                    }
                }
                Err(error) => self.say(error.to_string()),
            },
            _ => (),
        }
        self.picker = Some(picker);
        self.load_picker();
        if let Some(picker) = &mut self.picker {
            picker.cursor = picker.cursor.min(picker.options().len() + 2);
        }
    }
    fn dialog_key(&mut self, key: KeyEvent) {
        let Some(mut d) = self.dialog.take() else {
            return;
        };
        let total = d.fields.len()
            + if matches!(d.kind, Kind::Profile(_)) {
                4
            } else {
                2
            };
        match key.code {
            K::Esc => {
                self.suspended = Some(d);
                self.say("Formulář zůstal rozpracovaný. Otevřete ho přes nabídku.");
                return;
            }
            K::Tab | K::Down => d.focus = (d.focus + 1) % total,
            K::BackTab | K::Up => d.focus = (d.focus + total - 1) % total,
            K::Char(c @ ('p' | 'n'))
                if key.modifiers.contains(M::CONTROL)
                    && matches!(d.kind, Kind::Console)
                    && d.focus == 1 =>
            {
                let history = &self.session.console_history;
                let end = history.len();
                let pos = self.ui.history.unwrap_or(end);
                if self.ui.history.is_none() {
                    self.ui.sql_draft = d.fields[1].value.clone();
                }
                let next = if c == 'p' {
                    pos.saturating_sub(1)
                } else {
                    (pos + 1).min(end)
                };
                self.ui.history = (next < end).then_some(next);
                d.fields[1].value = history
                    .get(next)
                    .map(|s| Zeroizing::new(s.clone()))
                    .unwrap_or_else(|| self.ui.sql_draft.clone());
                d.fields[1].cursor = None;
            }
            K::Enter if d.focus < d.fields.len() => d.focus += 1,
            K::Enter if d.focus == d.fields.len() => {
                self.suspended = Some(d);
                self.say("Formulář ponechán rozpracovaný.");
                return;
            }
            K::Enter => {
                let button = d.focus - d.fields.len();
                match self.submit(&mut d, button) {
                    Ok(Outcome::Close) => return,
                    Ok(Outcome::Suspend) => {
                        self.suspended = Some(d);
                        return;
                    }
                    Ok(Outcome::Keep) => (),
                    Err(error) => self.say(error.to_string()),
                }
            }
            _ if d.focus < d.fields.len() => d.fields[d.focus].edit(key),
            _ => (),
        }
        self.dialog = Some(d);
    }
    fn submit(&mut self, d: &mut Dialog, button: usize) -> Result<Outcome> {
        let v = |i: usize| d.fields[i].value.trim().to_string();
        let yes_no = |value: String, what: &str| match value.to_ascii_uppercase().as_str() {
            "ANO" | "A" | "YES" => Ok(true),
            "NE" | "N" | "NO" => Ok(false),
            _ => Err(Error::Validation(format!("{what}: zadejte ANO nebo NE."))),
        };
        let number = |value: String, what: &str| {
            value
                .parse::<u64>()
                .map_err(|_| Error::Validation(format!("{what}: zadejte nezáporné celé číslo.")))
        };
        let change = match &d.kind {
            Kind::Search(page) => {
                self.filters[*page] = d.fields[0].value.to_string();
                if *page == self.page {
                    self.selected = 0;
                }
                return Ok(Outcome::Close);
            }
            Kind::Profile(original_id) => {
                let tls = match v(7).as_str() {
                    "VERIFY" => TlsMode::VerifyIdentity,
                    "INSECURE_TEST_ONLY" => TlsMode::InsecureTestOnly,
                    _ => {
                        return Err(Error::Validation(
                            "TLS musí být VERIFY nebo výslovné INSECURE_TEST_ONLY.".into(),
                        ))
                    }
                };
                let profile = Profile {
                    id: original_id.clone().unwrap_or_default(),
                    name: d.fields[0].value.to_string(),
                    user: d.fields[3].value.to_string(),
                    tls,
                    ca: (!v(6).is_empty()).then(|| v(6)),
                    transport: if v(5).is_empty() {
                        Transport::Tcp {
                            host: v(1),
                            port: v(2)
                                .parse()
                                .map_err(|_| Error::Validation("Neplatný port.".into()))?,
                        }
                    } else {
                        Transport::Unix { path: v(5) }
                    },
                    host: HostSettings {
                        access: match v(8).to_ascii_uppercase().as_str() {
                            "NONE" | "" => HostAccess::None,
                            "LOCAL" => HostAccess::Local,
                            "SSH" => HostAccess::Ssh {
                                target: v(9),
                                port: v(10)
                                    .parse()
                                    .map_err(|_| Error::Validation("Neplatný SSH port.".into()))?,
                            },
                            _ => {
                                return Err(Error::Validation(
                                    "Přístup k serveru musí být NONE, LOCAL nebo SSH.".into(),
                                ))
                            }
                        },
                        elevation: match v(11).to_ascii_uppercase().as_str() {
                            "SUDO" => Elevation::Sudo,
                            "PKEXEC" => Elevation::Pkexec,
                            "NONE" | "" => Elevation::None,
                            _ => {
                                return Err(Error::Validation(
                                    "Práva správce musí být SUDO, PKEXEC nebo NONE.".into(),
                                ))
                            }
                        },
                        service: if v(12).is_empty() {
                            "mariadb".into()
                        } else {
                            v(12)
                        },
                        config_dir: v(13),
                    },
                    read_only: yes_no(v(14), "Jen pro čtení")?,
                    remember_password: yes_no(v(15), "Zapamatovat heslo")?,
                    // upsert_profile keeps unknown fields of the stored profile.
                    extra: Default::default(),
                };
                profile.validate()?;
                if button == 1 {
                    let mut profile = profile;
                    // Only a profile that remembered its password asks the keyring.
                    let forget = !profile.remember_password
                        && self
                            .settings
                            .profile(&profile.id)
                            .is_some_and(|stored| stored.remember_password);
                    // If the password cannot be removed, the profile keeps remembering it
                    // so that saving again finishes the removal.
                    let failed = forget
                        .then(|| secrets::delete_password(&profile.id).err())
                        .flatten();
                    if failed.is_some() {
                        profile.remember_password = true;
                        d.fields[15].value = Zeroizing::new("ANO".into());
                        d.fields[15].cursor = None;
                    }
                    let previous = profile.id.clone();
                    let id = self.try_save(|s| s.upsert_profile(profile))?;
                    let changed_login = !previous.is_empty() && previous != id;
                    // A second save of the same form updates this profile, not a new one.
                    d.kind = Kind::Profile(Some(id));
                    match failed {
                        Some(error) => self.say(format!(
                            "Profil uložen, ale uložené heslo se nepodařilo odstranit: {error}. \
                             Zapamatování zůstává zapnuté; zkuste to znovu po odemknutí úložiště."
                        )),
                        None if changed_login => self.say("Přihlášení se změnilo. Zadejte nové heslo a zkontrolujte plány záloh. Původní heslo lze odstranit přes F10."),
                        None => self.say("Profil uložen. Heslo není součástí konfigurace."),
                    }
                    #[cfg(windows)]
                    if changed_login {
                        match schedule::previous_task(&previous) {
                            Ok(Some(name)) => {
                                self.confirm = Some(Confirmation::new(Pending::Unschedule(name)))
                            }
                            Ok(None) => (),
                            Err(e) => {
                                self.say(format!("Profil uložen. Původní plán nelze ověřit. {e}"))
                            }
                        }
                    }
                    return Ok(Outcome::Keep);
                }
                if button == 2 {
                    self.session.request(Operation::TestConnection {
                        profile,
                        password: d.fields[4].secret(),
                    });
                    return Ok(Outcome::Keep);
                }
                self.session.connect(profile, d.fields[4].secret(), false);
                self.page = SERVER;
                return Ok(Outcome::Close);
            }
            Kind::Database => {
                identifier(&v(0))?;
                Change::CreateDatabase {
                    name: v(0),
                    collation: v(1),
                }
            }
            Kind::Account => Change::CreateAccount {
                user: v(0),
                host: v(1),
                password: d.fields[2].secret(),
            },
            Kind::Password(account) => Change::ChangePassword {
                account: account.clone(),
                password: d.fields[0].secret(),
            },
            Kind::Role => Change::CreateRole { name: v(0) },
            Kind::RoleMembership(account) => Change::RoleMembership {
                role: v(0),
                account: account.clone(),
                grant: match v(1).to_ascii_uppercase().as_str() {
                    "GRANT" => true,
                    "REVOKE" => false,
                    _ => return Err(Error::Validation("Akce musí být GRANT nebo REVOKE.".into())),
                },
            },
            Kind::DefaultRole(account) => Change::DefaultRole {
                account: account.clone(),
                role: (!v(0).is_empty()).then(|| v(0)),
            },
            Kind::Template(account) => {
                let template = Template::parse(&v(0)).ok_or_else(|| {
                    Error::Validation("Šablona musí být READONLY, APP, BACKUP nebo MONITOR.".into())
                })?;
                template.change(account.clone(), &v(1))?
            }
            Kind::Properties(account) => Change::AlterAccount {
                account: account.clone(),
                locked: yes_no(v(0), "Zamčen")?,
                expire_password: yes_no(v(1), "Vypršení hesla")?,
                tls: match v(2).to_ascii_uppercase().as_str() {
                    "NONE" => Some(TlsRequirement::None),
                    "SSL" => Some(TlsRequirement::Ssl),
                    "X509" => Some(TlsRequirement::X509),
                    "KEEP" | "" => None,
                    _ => {
                        return Err(Error::Validation(
                            "TLS musí být NONE, SSL, X509 nebo KEEP.".into(),
                        ))
                    }
                },
                limits: Limits {
                    queries_per_hour: number(v(3), "Dotazy za hodinu")?,
                    updates_per_hour: number(v(4), "Změny za hodinu")?,
                    connections_per_hour: number(v(5), "Připojení za hodinu")?,
                    user_connections: number(v(6), "Souběžná spojení")?,
                },
            },
            Kind::Maintenance(database) => Change::Maintenance {
                database: database.clone(),
                table: v(0),
                action: Maintenance::parse(&v(1)).ok_or_else(|| {
                    Error::Validation("Akce musí být ANALYZE, CHECK, OPTIMIZE nebo REPAIR.".into())
                })?,
            },
            Kind::Variable(variable) => Change::SetGlobal {
                variable: variable.clone(),
                value: v(0),
            },
            Kind::Backup => {
                let profile = self
                    .session
                    .profile
                    .clone()
                    .filter(|_| self.session.snapshot.as_ref().is_some_and(|s| !s.demo))
                    .ok_or_else(|| Error::Validation("Připojte skutečný server.".into()))?;
                let mut databases: Vec<String> = v(0)
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                if databases.is_empty() {
                    databases = self
                        .session
                        .snapshot
                        .as_ref()
                        .map(|s| {
                            s.databases
                                .iter()
                                .filter(|d| !d.system())
                                .map(|d| d.name.clone())
                                .collect()
                        })
                        .unwrap_or_default();
                }
                if databases.is_empty() {
                    return Err(Error::Validation(
                        "Server nemá žádnou uživatelskou databázi; zadejte názvy.".into(),
                    ));
                }
                if d.fields[2].value != d.fields[3].value {
                    return Err(Error::Validation(
                        "Hesla pro šifrování se neshodují.".into(),
                    ));
                }
                if v(1).is_empty() {
                    return Err(Error::Validation("Zadejte adresář záloh.".into()));
                }
                let spec = JobSpec::Backup(BackupRequest {
                    path: std::path::PathBuf::from(v(1)).join(backup_file_name(
                        &profile.name,
                        std::time::SystemTime::now(),
                    )),
                    profile: profile.name,
                    databases,
                    encryption: d.fields[2].optional_secret(),
                });
                if !self.session.start_job(spec) {
                    return Err(Error::Validation(
                        "Jiná operace právě běží; zkuste to za chvíli.".into(),
                    ));
                }
                self.page = BACKUPS;
                return Ok(Outcome::Close);
            }
            Kind::Verify(path) => {
                self.session.start_job(JobSpec::Verify {
                    path: path.clone(),
                    encryption: d.fields[0].optional_secret(),
                });
                return Ok(Outcome::Close);
            }
            Kind::Restore { path, check } => {
                let request = RestoreRequest {
                    path: path.clone(),
                    encryption: d.fields[3].optional_secret(),
                    database: v(0),
                    target: v(1),
                    replace: yes_no(v(2), "Nahradit")?,
                };
                request.validate_target()?;
                if *check {
                    if !self.session.start_job(JobSpec::Preflight(request)) {
                        return Err(Error::Validation(
                            "Jiná operace právě běží; opakujte kontrolu.".into(),
                        ));
                    }
                    self.say("Kontrola archivu a cíle bez zápisu. Nezaručuje úspěšnou obnovu.");
                    return Ok(Outcome::Close);
                }
                self.confirm = Some(Confirmation::new(Pending::Restore(request)));
                return Ok(Outcome::Suspend);
            }
            Kind::Schedule => {
                let profile = self.schedule_profile()?;
                let file =
                    |text: String| (!text.is_empty()).then(|| std::path::PathBuf::from(text));
                let plan = schedule::Schedule {
                    profile_id: profile.id.clone(),
                    profile_name: profile.name.clone(),
                    calendar: v(0),
                    keep: v(1).parse().map_err(|_| {
                        Error::Validation("Uchovávat: zadejte kladné číslo.".into())
                    })?,
                    databases: v(2)
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect(),
                    dir: std::path::PathBuf::from(v(3)),
                    password_file: file(v(4)),
                    encryption_file: file(v(5)),
                };
                schedule::render_units(&plan, &schedule::current_binary()?)?;
                self.confirm = Some(Confirmation::new(Pending::Schedule(plan)));
                return Ok(Outcome::Suspend);
            }
            Kind::ConfigValue(name) => {
                let entries = self.config_change(name, &v(0))?;
                self.confirm = Some(Confirmation::new(Pending::WriteConfig(entries)));
                return Ok(Outcome::Suspend);
            }
            Kind::Console => {
                let database = v(0);
                let sql = d.fields[1].value.to_string();
                match self.session.console(&database, &sql, false)? {
                    ConsoleKind::Write => {
                        self.confirm =
                            Some(Confirmation::new(Pending::ConsoleWrite(database, sql)));
                        return Ok(Outcome::Suspend);
                    }
                    ConsoleKind::Read => {
                        self.ui.console_db = database;
                        self.filters[CONSOLE].clear();
                        self.reset_cursor();
                        return Ok(Outcome::Close);
                    }
                }
            }
            Kind::Compare => {
                let name = v(0);
                let right = self
                    .settings
                    .profiles
                    .iter()
                    .find(|p| p.name.trim().eq_ignore_ascii_case(name.trim()))
                    .cloned()
                    .ok_or_else(|| {
                        Error::Validation(format!("Profil {} neexistuje.", safe_text(&name)))
                    })?;
                let text = v(2).to_uppercase();
                let areas = if text == "VŠE" || text.is_empty() {
                    Areas::default()
                } else {
                    Areas {
                        variables: text.contains("PROMĚNN"),
                        accounts: text.contains("ÚČT") || text.contains("UCT"),
                        schema: text.contains("SCHÉM") || text.contains("SCHEM"),
                    }
                };
                self.session
                    .compare_with(right, d.fields[1].secret(), areas)?;
                self.selected = 0;
                return Ok(Outcome::Close);
            }
            Kind::CompareExport => {
                let result = self
                    .session
                    .compare
                    .as_ref()
                    .and_then(|c| c.result())
                    .and_then(|r| r.ok())
                    .ok_or_else(|| Error::Validation("Žádný výsledek k uložení.".into()))?;
                use std::io::Write;
                let path = v(0);
                let mut file =
                    create_private_file(&path).map_err(|e| Error::File(format!("{path}: {e}")))?;
                file.write_all(result.csv().as_bytes())
                    .map_err(|e| Error::File(format!("{path}: {e}")))?;
                self.say(format!("Uloženo do {path}."));
                return Ok(Outcome::Close);
            }
            Kind::ConsoleExport => {
                let result = self
                    .session
                    .console
                    .as_ref()
                    .and_then(|c| c.result())
                    .and_then(|r| r.ok())
                    .ok_or_else(|| Error::Validation("Žádný výsledek k uložení.".into()))?;
                use std::io::Write;
                let path = v(0);
                let mut file =
                    create_private_file(&path).map_err(|e| Error::File(format!("{path}: {e}")))?;
                file.write_all(result.csv().as_bytes())
                    .map_err(|e| Error::File(format!("{path}: {e}")))?;
                self.say(format!("Uloženo do {path}."));
                return Ok(Outcome::Close);
            }
            Kind::ConfigRemove => {
                let config = self
                    .session
                    .host_config
                    .as_ref()
                    .ok_or_else(|| Error::Validation("Konfigurace se ještě načítá.".into()))?;
                let name = v(0).to_ascii_lowercase().replace('-', "_");
                if !config.entries.iter().any(|(n, _)| *n == name) {
                    return Err(Error::Validation(format!(
                        "Volba {} v konfiguraci Harboru není.",
                        safe_text(&name)
                    )));
                }
                let rest = config
                    .entries
                    .iter()
                    .filter(|(n, _)| *n != name)
                    .cloned()
                    .collect();
                self.confirm = Some(Confirmation::new(Pending::WriteConfig(rest)));
                return Ok(Outcome::Suspend);
            }
            Kind::Unschedule => {
                let value = v(0);
                let name = if let Ok(number) = value.parse::<usize>() {
                    number
                        .checked_sub(1)
                        .and_then(|idx| self.schedules.get(idx))
                        .ok_or_else(|| Error::Validation("Neplatné číslo plánu.".into()))?
                        .name
                        .clone()
                } else {
                    value
                };
                self.confirm = Some(Confirmation::new(Pending::Unschedule(name)));
                return Ok(Outcome::Close);
            }
        };
        // Invalid input is reported in the form, not in an unusable confirmation.
        preview(&change)?;
        self.confirm = Some(Confirmation::new(Pending::Server(change)));
        // The caller moves the dialog to `suspended` (no copy of a typed password).
        Ok(Outcome::Suspend)
    }
    fn confirm_key(&mut self, key: KeyEvent) {
        let Some(mut confirm) = self.confirm.take() else {
            return;
        };
        let from_form = confirm.returns_to_form();
        confirm.scroll = confirm.scroll.min(self.ui.preview_end.get());
        let restore = |app: &mut Self| {
            if from_form {
                app.dialog = app.suspended.take();
            }
        };
        match key.code {
            K::Esc => {
                restore(self);
                return;
            }
            K::Tab | K::BackTab | K::Left | K::Right => confirm.yes = !confirm.yes,
            K::Up => confirm.scroll = confirm.scroll.saturating_sub(1),
            K::Down => confirm.scroll = confirm.scroll.saturating_add(1),
            K::PageUp => confirm.scroll = confirm.scroll.saturating_sub(6),
            K::PageDown => confirm.scroll = confirm.scroll.saturating_add(6),
            K::Home => confirm.scroll = 0,
            K::End => confirm.scroll = self.ui.preview_end.get(),
            K::Char(c)
                if confirm.required_name().is_some()
                    && !key.modifiers.intersects(M::CONTROL | M::ALT) =>
            {
                confirm.typed.push(c);
            }
            K::Backspace => {
                confirm.typed.pop();
            }
            K::Enter => {
                if let Some(reason) = confirm.blocked(&self.session) {
                    self.say(reason);
                    restore(self);
                    return;
                }
                if !confirm.yes {
                    restore(self);
                    return;
                }
                if confirm
                    .required_name()
                    .is_some_and(|name| name != confirm.typed)
                {
                    self.say("Pro potvrzení přesně opište název objektu.");
                    self.confirm = Some(confirm);
                    return;
                }
                let change = match &confirm.action {
                    Pending::DeleteProfile { id } => {
                        let id = id.clone();
                        // The password goes first; if that fails the profile is removed
                        // anyway and its id stays recorded for a later removal.
                        let failed = self
                            .settings
                            .profile(&id)
                            .is_some_and(|p| p.remember_password)
                            .then(|| secrets::delete_password(&id).err())
                            .flatten();
                        let left = failed.is_some();
                        match self.try_save(|s| s.remove_profile_keeping(&id, left)) {
                            Ok(profile) => {
                                let name = safe_text(&profile.name);
                                match failed {
                                    Some(error) => self.say(format!(
                                        "Profil „{name}“ odstraněn, ale uložené heslo se \
                                         nepodařilo odstranit: {error}. Po odemknutí úložiště \
                                         použijte F10 → Dokončit odstranění hesel."
                                    )),
                                    None => self.say(format!("Profil „{name}“ odstraněn.")),
                                }
                                self.selected = 0;
                            }
                            Err(error) => self.say(error.to_string()),
                        }
                        return;
                    }
                    Pending::Restore(request) => {
                        if self.session.start_job(JobSpec::Restore(request.clone())) {
                            self.suspended = None;
                            return;
                        }
                        self.say("Jiná operace právě běží; potvrzení zůstává otevřené.");
                        self.confirm = Some(confirm);
                        return;
                    }
                    Pending::DeleteBackup(path) => {
                        match std::fs::remove_file(path) {
                            Ok(()) => self.say("Soubor zálohy smazán."),
                            Err(error) => self.say(format!("Soubor nelze smazat: {error}")),
                        }
                        self.reload_backups();
                        return;
                    }
                    Pending::Schedule(plan) => {
                        if let Err(error) = self.validate_schedule(plan) {
                            self.say(error.to_string());
                            restore(self);
                            return;
                        }
                        match schedule::current_binary()
                            .and_then(|binary| schedule::install(plan, &binary))
                        {
                            Ok(note) => {
                                self.suspended = None;
                                self.say(note);
                            }
                            Err(error) => self.say(error.to_string()),
                        }
                        self.reload_backups();
                        return;
                    }
                    Pending::Service(action, _) => {
                        if !self.session.host_request(HostRequest::Control(*action)) {
                            self.say("Na serveru právě běží jiný příkaz.");
                        }
                        return;
                    }
                    Pending::ConsoleWrite(database, sql) => {
                        match self.session.console(database, sql, true) {
                            Ok(_) => {
                                self.ui.console_db = database.clone();
                                self.filters[CONSOLE].clear();
                                self.suspended = None;
                                self.reset_cursor();
                            }
                            Err(error) => self.say(error.to_string()),
                        }
                        return;
                    }
                    Pending::WriteConfig(entries) => {
                        let profile = self
                            .session
                            .profile
                            .as_ref()
                            .map(|p| p.name.clone())
                            .unwrap_or_default();
                        if self.session.host_request(HostRequest::WriteConfig {
                            entries: entries.clone(),
                            profile,
                        }) {
                            self.suspended = None;
                        } else {
                            self.say("Na serveru právě běží jiný příkaz.");
                        }
                        return;
                    }
                    Pending::Unschedule(name) => {
                        match schedule::remove(name) {
                            Ok(()) => self.say("Plán odebrán."),
                            Err(error) => self.say(error.to_string()),
                        }
                        self.reload_backups();
                        return;
                    }
                    Pending::Update(offer) => {
                        self.updates.start_install_confirmed(offer);
                        self.say(self.updates.message.clone());
                        return;
                    }
                    Pending::Server(change) => change.clone(),
                };
                if self.session.request(Operation::Apply(change)) {
                    self.suspended = None;
                    self.picker = None;
                    return;
                }
                self.say("Jiná operace právě běží; potvrzení zůstává otevřené.");
            }
            _ => (),
        }
        self.confirm = Some(confirm);
    }
}
fn account_text(detail: &AccountDetail) -> String {
    let mut lines = Vec::new();
    if let Some(props) = &detail.properties {
        lines.push(format!(
            "{} • {} • heslo {} • TLS {}",
            safe_text(&props.plugin),
            if props.locked { "ZAMČEN" } else { "odemčen" },
            if props.password_expired {
                "VYPRŠELO"
            } else {
                "platné"
            },
            props.tls.label()
        ));
        let l = props.limits;
        lines.push(format!(
            "Limity: dotazy/h {} • změny/h {} • připojení/h {} • souběžně {} (0 = bez limitu)",
            l.queries_per_hour, l.updates_per_hour, l.connections_per_hour, l.user_connections
        ));
    }
    lines.push(format!(
        "Role: {} • výchozí: {}",
        if detail.roles.is_empty() {
            "žádné".into()
        } else {
            safe_text(&detail.roles.join(", "))
        },
        detail
            .default_role
            .as_deref()
            .map(safe_text)
            .unwrap_or_else(|| "žádná".into())
    ));
    for set in &detail.privileges {
        lines.push(format!(
            "{}: {}{}",
            safe_text(&set.scope.label()),
            if set.privileges.is_empty() {
                "USAGE".into()
            } else {
                set.privileges
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            },
            if set.grantable { " + GRANT OPTION" } else { "" }
        ));
    }
    for column in &detail.columns {
        lines.push(format!("Sloupec: {}", safe_text(column)));
    }
    lines.push("— SHOW GRANTS —".into());
    lines.extend(detail.grants.iter().map(|g| safe_text(g)));
    lines.join("\n")
}
fn variable_text(v: &Variable) -> String {
    let mut lines = Vec::new();
    if let Some(description) = v.key_description() {
        lines.push(description.to_string());
    }
    if !v.comment.is_empty() {
        lines.push(safe_text(&v.comment));
    }
    let human = v
        .value
        .parse::<u64>()
        .ok()
        .filter(|n| v.var_type.contains("INT") && *n >= 1_048_576)
        .map(|n| format!(" ({})", human_bytes(n)))
        .unwrap_or_default();
    lines.push(format!("Hodnota: {}{human}", safe_text(&v.value)));
    lines.push(format!(
        "Výchozí: {} • původ: {} • typ: {}",
        v.default
            .as_deref()
            .map(safe_text)
            .unwrap_or_else(|| "—".into()),
        safe_text(&v.origin),
        safe_text(&v.var_type)
    ));
    if v.min.is_some() || v.max.is_some() {
        lines.push(format!(
            "Rozsah: {} až {}",
            v.min.as_deref().unwrap_or("?"),
            v.max.as_deref().unwrap_or("?")
        ));
    }
    if !v.allowed.is_empty() {
        lines.push(format!("Povolené: {}", safe_text(&v.allowed.join(", "))));
    }
    lines.push(if v.settable() {
        "Změna: F10 → Proměnná: změnit hodnotu (platí do restartu serveru)".into()
    } else {
        "Nelze měnit za běhu; patří do konfiguračního souboru.".into()
    });
    lines.join("\n")
}
fn table_text(t: &TableDetail) -> String {
    let mut lines = vec!["SLOUPCE".to_string()];
    for c in &t.columns {
        lines.push(format!(
            "  {:<24} {:<24} {:<4} {:<4} {}{}",
            safe_text(&c.name),
            safe_text(&c.column_type),
            if c.nullable { "NULL" } else { "" },
            safe_text(&c.key),
            safe_text(&c.extra),
            c.default
                .as_deref()
                .map(|d| format!(" default {}", safe_text(d)))
                .unwrap_or_default()
        ));
    }
    if !t.indexes.is_empty() {
        lines.push("INDEXY".into());
        for i in &t.indexes {
            lines.push(format!(
                "  {}{} ({}) {} ≈{}",
                safe_text(&i.name),
                if i.unique { " UNIQUE" } else { "" },
                safe_text(&i.columns.join(", ")),
                safe_text(&i.index_type),
                i.cardinality
            ));
        }
    }
    if !t.foreign_keys.is_empty() {
        lines.push("CIZÍ KLÍČE".into());
        for fk in &t.foreign_keys {
            lines.push(format!(
                "  {} ({}) → {} ({}) ON DELETE {} ON UPDATE {}",
                safe_text(&fk.name),
                safe_text(&fk.columns.join(", ")),
                safe_text(&fk.referenced_table),
                safe_text(&fk.referenced_columns.join(", ")),
                safe_text(&fk.on_delete),
                safe_text(&fk.on_update)
            ));
        }
    }
    lines.push("DEFINICE".into());
    lines.extend(t.create_sql.lines().map(|l| format!("  {}", safe_text(l))));
    lines.join("\n")
}
/// Page names for the top line; scrolls so the current page stays visible.
fn page_bar(page: usize, width: usize) -> String {
    let keys = [
        "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "v", "r", "F2", "=",
    ];
    let tabs: Vec<_> = PAGES
        .iter()
        .enumerate()
        .map(|(i, name)| {
            if i == page {
                format!("{}[{name}]", keys[i])
            } else {
                format!("{} {name}", keys[i])
            }
        })
        .collect();
    let mut start = 0;
    while start < page && tabs[start..=page].join("  ").chars().count() + 4 > width {
        start += 1;
    }
    let mut text = if start > 0 {
        "‹ ".to_string()
    } else {
        " ".to_string()
    };
    for (i, tab) in tabs.iter().enumerate().skip(start) {
        let space = if i == start { "" } else { "  " };
        if text.chars().count() + space.len() + tab.chars().count() + 2 > width {
            text.push_str(" ›");
            break;
        }
        text.push_str(space);
        text.push_str(tab);
    }
    text
}
/// Ctrl+M is not usable: terminals send it as CR, which crossterm reports as Enter.
/// F9 and Alt+M are alternatives for terminals that capture F10 (e.g. GNOME Terminal).
fn is_menu_key(key: &KeyEvent) -> bool {
    matches!(key.code, K::F(10) | K::F(9))
        || (matches!(key.code, K::Char('m') | K::Char('M')) && key.modifiers.contains(M::ALT))
}
fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

fn job_result(title: &str, result: &std::result::Result<String, String>) -> String {
    let (mark, text) = match result {
        Ok(summary) => ("✓", summary),
        Err(error) => ("✗", error),
    };
    format!("{mark} {}: {}", safe_text(title), safe_text(text))
}

#[cfg(test)]
mod tests;
