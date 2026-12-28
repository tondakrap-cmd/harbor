use eframe::egui::{self, Color32, FontFamily, FontId, RichText, Stroke, Vec2};
use harbor_core::*;
use harbor_themes::{desktop, rgb, ThemeId};
use std::collections::BTreeSet;
use zeroize::Zeroizing;

mod design;
mod jobs;
mod overview;
mod profiles;
mod workspace;
use design::*;
use workspace::{endpoint, Workspace};

const PAGES: [&str; 14] = [
    "Přehled serveru",
    "Databáze",
    "Uživatelé a oprávnění",
    "Aktivní spojení",
    "Proměnné",
    "Doktor",
    "Služba a logy",
    "Zálohy",
    "Připojení",
    "Nastavení",
    "Výkon a dotazy",
    "Replikace",
    "SQL konzole",
    "Porovnání serverů",
];
const OVERVIEW: usize = 0;
const DATABASES: usize = 1;
const ACCOUNTS: usize = 2;
const PROCESSES: usize = 3;
const VARIABLES: usize = 4;
const HEALTH: usize = 5;
const SERVICE: usize = 6;
const BACKUPS: usize = 7;
const CONNECTION: usize = 8;
const SETTINGS: usize = 9;
const PERFORMANCE: usize = 10;
const REPLICATION: usize = 11;
const CONSOLE: usize = 12;
const COMPARE: usize = 13;
/// Order of the pages in the sidebar (indices into PAGES).
const NAV: [usize; 14] = [
    OVERVIEW,
    PROCESSES,
    PERFORMANCE,
    HEALTH,
    REPLICATION,
    DATABASES,
    CONSOLE,
    ACCOUNTS,
    VARIABLES,
    SERVICE,
    BACKUPS,
    COMPARE,
    CONNECTION,
    SETTINGS,
];

/// Forms that prepare one change; the change itself is confirmed in a modal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Draft {
    CreateDatabase,
    CreateAccount,
    ChangePassword,
    CreateRole,
    RoleMembership,
    DefaultRole,
    SetVariable,
}
impl Draft {
    /// Drafts that target the selected account (dropped when it disappears).
    fn account_bound(self) -> bool {
        matches!(
            self,
            Self::ChangePassword | Self::RoleMembership | Self::DefaultRole
        )
    }
}
/// Checkbox editor of an account's privileges at one scope.
struct PrivilegeEditor {
    account: Account,
    /// Scope picked from the existing grants (keeps wildcard patterns verbatim).
    fixed: Option<GrantScope>,
    scope_text: String,
    /// Scope the checkboxes were initialised for.
    loaded_for: Option<GrantScope>,
    wanted: BTreeSet<String>,
}
impl PrivilegeEditor {
    fn scope(&self) -> Result<GrantScope> {
        match &self.fixed {
            Some(scope) => Ok(scope.clone()),
            None => GrantScope::parse(&self.scope_text),
        }
    }
}
struct PropertiesEditor {
    account: Account,
    locked: bool,
    expire: bool,
    tls: TlsRequirement,
    limits: Limits,
}
/// Confirmations of file and job actions (not server changes).
#[derive(Clone)]
enum Ask {
    Restore(RestoreRequest),
    DeleteBackup(std::path::PathBuf),
    Unschedule(String),
    Service(ServiceAction),
    /// A console statement that writes: (database, SQL).
    ConsoleWrite(String, String),
    /// The complete new content of Harbor's option file.
    WriteConfig(Vec<(String, String)>),
    /// Install a newer Harbor package after the user confirms.
    Update(UpdateOffer),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TableSort {
    Name,
    Rows,
    Size,
    Free,
}
pub struct Harbor {
    jobs: jobs::Jobs,
    workspace: Workspace,
    session: Session,
    store: Option<ConfigStore>,
    settings: Settings,
    theme: ThemeId,
    page: usize,
    /// One search per list page (index = page), so typing on one page does not
    /// filter another.
    filters: [String; 14],
    system: bool,
    long_only: bool,
    key_only: bool,
    changed_only: bool,
    selected_db: Option<String>,
    selected_table: Option<String>,
    table_sort: TableSort,
    selected_account: Option<Account>,
    selected_process: Option<Process>,
    selected_variable: Option<String>,
    profile: Profile,
    /// Saved-profile id waiting for delete confirmation.
    delete_profile: Option<String>,
    /// Worker generation the selections and drafts below belong to.
    scope_generation: u64,
    host: String,
    port: u16,
    socket: String,
    unix: bool,
    password: Zeroizing<String>,
    draft: Option<Draft>,
    change_db_name: String,
    change_user: String,
    change_host: String,
    change_password: Zeroizing<String>,
    collation: String,
    role_name: String,
    role_grant: bool,
    variable_value: String,
    privilege_editor: Option<PrivilegeEditor>,
    properties_editor: Option<PropertiesEditor>,
    /// Slider value while it is being dragged; persisted only on release.
    refresh_draft: Option<u64>,
    /// Theme whose egui style is currently installed (style is set only on change).
    styled: Option<ThemeId>,
    confirmation: Option<Change>,
    confirmation_focus: bool,
    /// Typed name that unlocks a destructive change.
    confirm_text: String,
    message: String,
    /// Generation for which the variables / health pages already loaded their data.
    loaded_variables: Option<u64>,
    loaded_health: Option<u64>,
    backups: Vec<BackupFile>,
    backups_loaded: bool,
    jobs_finished_seen: usize,
    selected_backup: Option<std::path::PathBuf>,
    /// Databases of the next backup (and of a schedule).
    backup_selection: BTreeSet<String>,
    backup_dir_text: String,
    encrypt: bool,
    encryption: Zeroizing<String>,
    encryption_again: Zeroizing<String>,
    /// Password of the selected encrypted archive (verify / restore).
    archive_password: Zeroizing<String>,
    restore_open: bool,
    restore_db: String,
    restore_target: String,
    restore_replace: bool,
    ask: Option<Ask>,
    ask_text: String,
    schedules: Vec<schedule::InstalledSchedule>,
    schedule_calendar: String,
    schedule_keep: u32,
    schedule_password_file: String,
    schedule_encryption_file: String,
    schedule_preview: Option<(String, String)>,
    selected_finding: Option<String>,
    backup_form_open: bool,
    schedule_open: bool,
    log_from_file: bool,
    log_lines: u32,
    /// 0 = all, 1 = errors, 2 = warnings and errors.
    log_level: u8,
    /// Variable whose value is being saved into Harbor's option file.
    config_variable: Option<String>,
    config_value: String,
    /// Last SSH settings typed in the profile form (kept when switching access type).
    ssh_target: String,
    ssh_port: u16,
    /// Aktivní spojení shows transactions and locks instead of the process list.
    locks_view: bool,
    locks_requested: Option<std::time::Instant>,
    selected_trx: Option<u64>,
    selected_stat: Option<(String, String)>,
    incident_channel: Option<String>,
    selected_binlog: Option<String>,
    loaded_performance: Option<u64>,
    loaded_replication: Option<u64>,
    console_sql: String,
    console_db: String,
    console_export: String,
    compare_target: String,
    compare_password: Zeroizing<String>,
    compare_areas: Areas,
    compare_filter: Option<Area>,
    selected_diff: Option<String>,
    compare_export: String,
    updates: UpdateSession,
}
#[derive(Clone, Copy)]
struct Palette {
    bg: Color32,
    surface: Color32,
    side: Color32,
    ink: Color32,
    muted: Color32,
    border: Color32,
    accent: Color32,
    bright: Color32,
    good: Color32,
    tint: Color32,
    warn: Color32,
    radius: u8,
    terra: bool,
    clarity: bool,
}
impl Palette {
    fn new(theme: ThemeId) -> Self {
        let d = desktop(theme);
        let c = |key: &str| {
            let [r, g, b] = rgb(&d.colors[key]);
            Color32::from_rgb(r, g, b)
        };
        Self {
            bg: c("bg"),
            surface: c("surface"),
            side: c("side"),
            ink: c("ink"),
            muted: mix(c("muted"), c("ink"), 0.18),
            border: c("border"),
            accent: c("accent"),
            bright: c("bright"),
            good: c("good"),
            tint: c("tint"),
            warn: d
                .colors
                .get("warn")
                .map(|w| {
                    let [r, g, b] = rgb(w);
                    Color32::from_rgb(r, g, b)
                })
                .unwrap_or(Color32::from_rgb(0xB0, 0x5A, 0x00)),
            radius: d.shape.card_radius,
            terra: theme == ThemeId::Terra,
            clarity: theme == ThemeId::Clarity,
        }
    }
    /// Background of selected rows and hovered controls: the theme's tint when text
    /// stays readable on it, otherwise a light accent wash.
    fn highlight(&self) -> Color32 {
        if contrast(self.ink, self.tint) >= 4.5 {
            self.tint
        } else {
            let mix = |a: u8, b: u8| ((a as f32) * 0.84 + (b as f32) * 0.16) as u8;
            Color32::from_rgb(
                mix(self.surface.r(), self.accent.r()),
                mix(self.surface.g(), self.accent.g()),
                mix(self.surface.b(), self.accent.b()),
            )
        }
    }
    fn severity(&self, severity: Severity) -> Color32 {
        match severity {
            Severity::Critical if self.ink.r() > 200 => Color32::from_rgb(255, 144, 147),
            Severity::Critical => Color32::from_rgb(0xC0, 0x23, 0x23),
            Severity::Warning => self.warn,
            Severity::Info => self.muted,
        }
    }
}
/// Light text on the dark Original sidebar: the navigation buttons must get dark fills too,
/// otherwise egui's light-theme button background makes them white on white.
const SIDEBAR_TEXT: Color32 = Color32::from_rgb(220, 238, 239);
fn dark_sidebar(v: &mut egui::Visuals, p: Palette) {
    v.override_text_color = Some(SIDEBAR_TEXT);
    let idle = Color32::from_rgb(0x1E, 0x3B, 0x44);
    for (widget, fill) in [
        (&mut v.widgets.inactive, idle),
        (&mut v.widgets.hovered, p.tint),
        (&mut v.widgets.active, p.tint),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1.0, p.tint);
        widget.fg_stroke.color = SIDEBAR_TEXT;
    }
    // Darker than the accent so the light label keeps WCAG AA contrast.
    v.selection.bg_fill = Color32::from_rgb(0x06, 0x66, 0x5E);
    v.selection.stroke = Stroke::new(1.0, SIDEBAR_TEXT);
}
/// WCAG contrast ratio of two colours.
fn contrast(a: Color32, b: Color32) -> f32 {
    let lum = |c: Color32| {
        let ch = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}
fn card<R>(ui: &mut egui::Ui, p: Palette, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(p.radius)
        .shadow(if p.clarity {
            egui::epaint::Shadow {
                offset: [0, 4],
                blur: 16,
                spread: 0,
                color: Color32::from_black_alpha(12),
            }
        } else {
            egui::epaint::Shadow::NONE
        })
        .inner_margin(20.0)
        .show(ui, add)
        .inner
}
impl Harbor {
    pub fn new(ctx: &egui::Context, demo: bool) -> Self {
        let mut fonts = egui::FontDefinitions::default();
        for (name, bytes) in [
            (
                "Harbor Sans",
                include_bytes!("../assets/LiberationSans-Regular.ttf").as_slice(),
            ),
            (
                "Harbor Bold",
                include_bytes!("../assets/LiberationSans-Bold.ttf").as_slice(),
            ),
            (
                "Harbor Serif",
                include_bytes!("../assets/LiberationSerif-Regular.ttf").as_slice(),
            ),
            (
                "Harbor Mono",
                include_bytes!("../assets/LiberationMono-Regular.ttf").as_slice(),
            ),
        ] {
            fonts
                .font_data
                .insert(name.into(), egui::FontData::from_static(bytes).into());
        }
        fonts
            .families
            .get_mut(&FontFamily::Proportional)
            .expect("sans")
            .insert(0, "Harbor Sans".into());
        fonts.families.insert(
            FontFamily::Name("serif".into()),
            vec!["Harbor Serif".into()],
        );
        let mut bold_fallback = fonts.families[&FontFamily::Proportional].clone();
        bold_fallback.insert(0, "Harbor Bold".into());
        fonts
            .families
            .insert(FontFamily::Name("bold".into()), bold_fallback);
        fonts
            .families
            .get_mut(&FontFamily::Monospace)
            .expect("mono")
            .insert(0, "Harbor Mono".into());
        ctx.set_fonts(fonts);
        let store = ConfigStore::standard().ok();
        let loaded = store.as_ref().map(ConfigStore::load).transpose();
        let message = loaded
            .as_ref()
            .err()
            .map(ToString::to_string)
            .unwrap_or_default();
        let settings = loaded.ok().flatten().unwrap_or_default();
        let theme = ThemeId::parse(&settings.desktop_theme)
            .filter(|t| *t != ThemeId::TurboClassic)
            .unwrap_or_default();
        let mut app = Self {
            jobs: jobs::Jobs::default(),
            workspace: Workspace::default(),
            session: Session::default(),
            store,
            settings,
            theme,
            page: if demo { OVERVIEW } else { CONNECTION },
            filters: Default::default(),
            system: false,
            long_only: false,
            key_only: true,
            changed_only: false,
            selected_db: None,
            selected_table: None,
            table_sort: TableSort::Size,
            selected_account: None,
            selected_process: None,
            selected_variable: None,
            profile: Profile::default(),
            delete_profile: None,
            scope_generation: 0,
            host: "localhost".into(),
            port: 3306,
            socket: "/run/mysqld/mysqld.sock".into(),
            unix: false,
            password: Zeroizing::new(String::new()),
            draft: None,
            change_db_name: String::new(),
            change_user: String::new(),
            change_host: "localhost".into(),
            change_password: Zeroizing::new(String::new()),
            collation: "utf8mb4_unicode_ci".into(),
            role_name: String::new(),
            role_grant: true,
            variable_value: String::new(),
            privilege_editor: None,
            properties_editor: None,
            refresh_draft: None,
            styled: None,
            confirmation: None,
            confirmation_focus: false,
            confirm_text: String::new(),
            message,
            loaded_variables: None,
            loaded_health: None,
            backups: Vec::new(),
            backups_loaded: false,
            jobs_finished_seen: 0,
            selected_backup: None,
            backup_selection: BTreeSet::new(),
            backup_dir_text: String::new(),
            encrypt: false,
            encryption: Zeroizing::new(String::new()),
            encryption_again: Zeroizing::new(String::new()),
            archive_password: Zeroizing::new(String::new()),
            restore_open: false,
            restore_db: String::new(),
            restore_target: String::new(),
            restore_replace: false,
            ask: None,
            ask_text: String::new(),
            schedules: Vec::new(),
            schedule_calendar: schedule::DEFAULT_TIME.into(),
            schedule_keep: 7,
            schedule_password_file: String::new(),
            schedule_encryption_file: String::new(),
            schedule_preview: None,
            selected_finding: None,
            backup_form_open: false,
            schedule_open: false,
            log_from_file: false,
            log_lines: 300,
            log_level: 0,
            config_variable: None,
            config_value: String::new(),
            ssh_target: String::new(),
            ssh_port: 22,
            locks_view: false,
            locks_requested: None,
            selected_trx: None,
            selected_stat: None,
            incident_channel: None,
            selected_binlog: None,
            loaded_performance: None,
            loaded_replication: None,
            console_sql: "SELECT ".into(),
            console_db: String::new(),
            console_export: String::new(),
            compare_target: String::new(),
            compare_password: Zeroizing::new(String::new()),
            compare_areas: Areas::default(),
            compare_filter: None,
            selected_diff: None,
            compare_export: String::new(),
            updates: if cfg!(test) {
                UpdateSession::with_lookup(
                    Product::Desktop,
                    std::sync::Arc::new(StaticReleaseLookup::default()),
                )
            } else {
                UpdateSession::new(Product::Desktop)
            },
        };
        app.backup_dir_text = app.settings.backup_dir().display().to_string();
        if let Some(first) = app.settings.profiles.first().cloned() {
            app.load_profile(first);
        }
        if demo {
            app.session.connect(
                Profile {
                    name: "Ukázkový server".into(),
                    ..Default::default()
                },
                Secret::default(),
                true,
            );
        }
        app.scope_generation = app.session.worker.generation();
        app
    }
    fn drop_account_drafts(&mut self) {
        self.change_password.clear();
        if self.draft.is_some_and(Draft::account_bound) {
            self.draft = None;
        }
        self.privilege_editor = None;
        self.properties_editor = None;
        if matches!(
            self.confirmation,
            Some(
                Change::ChangePassword { .. }
                    | Change::Privileges { .. }
                    | Change::RoleMembership { .. }
                    | Change::DefaultRole { .. }
                    | Change::AlterAccount { .. }
                    | Change::DropAccount { .. }
            )
        ) {
            self.confirmation = None;
        }
    }
    /// Selections and account-bound drafts belong to one server. After connect/demo/
    /// disconnect they would silently target an object on a different server.
    fn sync_server_scope(&mut self) {
        let generation = self.session.worker.generation();
        if generation != self.scope_generation {
            self.scope_generation = generation;
            self.filters = Default::default();
            self.workspace.previous_sql = None;
            self.workspace.drilling = None;
            self.workspace.refresh_host_after_busy = false;
            self.workspace.incident_index = 0;
            self.workspace.show_gaps = false;
            self.workspace.running_only = false;
            self.workspace.table_filter.clear();
            self.console_sql = "SELECT ".into();
            self.console_db.clear();
            self.session.console_history.clear();
            self.locks_requested = None;
            self.selected_trx = None;
            self.selected_stat = None;
            self.incident_channel = None;
            self.selected_binlog = None;
            self.selected_finding = None;
            self.selected_diff = None;
            self.confirm_text.clear();
            self.ask_text.clear();
            self.backup_form_open = false;
            self.schedule_open = false;
            self.schedule_preview = None;
            self.draft = None;
            self.selected_db = None;
            self.selected_table = None;
            self.selected_account = None;
            self.selected_process = None;
            self.selected_variable = None;
            self.confirmation = None;
            self.drop_account_drafts();
            // Another server has other databases; a restore targets the new one only
            // after an explicit new choice.
            self.backup_selection.clear();
            self.restore_open = false;
            self.config_variable = None;
            // Restores, service actions and configuration writes target one server.
            if matches!(
                self.ask,
                Some(
                    Ask::Restore(_) | Ask::Service(_) | Ask::WriteConfig(_) | Ask::ConsoleWrite(..)
                )
            ) {
                self.ask = None;
            }
        }
        let Some(snapshot) = self.session.snapshot.clone() else {
            return;
        };
        if let Some(old) = &self.selected_process {
            self.selected_process = snapshot
                .processes
                .iter()
                .find(|x| x.id == old.id && x.user == old.user && x.host == old.host)
                .cloned();
        }
        if self
            .selected_account
            .as_ref()
            .is_some_and(|a| !snapshot.accounts.contains(a))
        {
            self.selected_account = None;
            self.session.account = None;
            self.drop_account_drafts();
        }
        if self
            .selected_db
            .as_ref()
            .is_some_and(|name| !snapshot.databases.iter().any(|d| &d.name == name))
        {
            self.selected_db = None;
            self.selected_table = None;
            self.session.database = None;
            self.session.table = None;
            if matches!(
                self.confirmation,
                Some(Change::Maintenance { .. } | Change::DropDatabase { .. })
            ) {
                self.confirmation = None;
            }
        }
    }
    /// The variables and health pages load their data the first time they are shown
    /// for a server; afterwards only on request.
    fn autoload(&mut self) {
        if self.session.snapshot.is_none() || self.restoring() {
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
        // Locks change quickly: refresh with the normal interval while they are shown.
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
    fn detail_status(&self, pending: &'static str) -> &'static str {
        if self.session.snapshot.is_none() {
            "Nejprve se připojte k serveru."
        } else if self.session.worker.busy || self.session.has_pending() {
            pending
        } else {
            "Data nejsou k dispozici. Stiskněte F5 pro nové načtení."
        }
    }
    fn try_save<T>(&mut self, change: impl FnOnce(&mut Settings) -> Result<T>) -> Option<T> {
        match self
            .store
            .as_ref()
            .ok_or_else(|| Error::Config("Úložiště není dostupné.".into()))
            .and_then(|s| s.try_update(change))
        {
            Ok((settings, value)) => {
                self.settings = settings;
                self.message.clear();
                Some(value)
            }
            Err(error) => {
                self.message = error.to_string();
                None
            }
        }
    }
    fn save_profile(&mut self) {
        let mut profile = self.profile.clone();
        // Turning "remember" off removes what was stored (only then is the keyring asked).
        let forget = !profile.remember_password
            && self
                .settings
                .profile(&profile.id)
                .is_some_and(|stored| stored.remember_password);
        // When the password cannot be removed, the profile keeps remembering it, so saving
        // again (or "Zapomenout uložené heslo") finishes the removal.
        let failed = forget
            .then(|| secrets::delete_password(&profile.id).err())
            .flatten();
        if failed.is_some() {
            profile.remember_password = true;
            self.profile.remember_password = true;
        }
        if let Some(id) = self.try_save(move |s| s.upsert_profile(profile)) {
            if !self.profile.id.is_empty() && self.profile.id != id {
                self.message = "Přihlášení se změnilo. Zadejte nové heslo a zkontrolujte plány záloh. Původní heslo lze odstranit přes Dokončit odstranění hesel.".into();
                #[cfg(windows)]
                match schedule::previous_task(&self.profile.id) {
                    Ok(Some(name)) => {
                        self.ask_text.clear();
                        self.ask = Some(Ask::Unschedule(name));
                    }
                    Ok(None) => (),
                    Err(e) => self
                        .message
                        .push_str(&format!(" Původní plán nelze ověřit. {e}")),
                }
            }
            self.profile.id = id;
            if let Some(error) = failed {
                self.message = format!(
                    "Profil uložen, ale uložené heslo se nepodařilo odstranit: {error}. \
                     Zapamatování zůstává zapnuté; po odemknutí úložiště to zkuste znovu."
                );
            }
        }
    }
    /// Finishes removing passwords of deleted profiles that the secret service refused.
    fn retry_password_removals(&mut self) {
        let ids = self.settings.pending_password_removals.clone();
        let (done, error) = secrets::retry_removals(&ids);
        if !done.is_empty() {
            self.try_save(|s| {
                s.pending_password_removals.retain(|id| !done.contains(id));
                Ok(())
            });
        }
        self.message = match error {
            Some(error) => error.to_string(),
            None => "Uložená hesla odstraněných profilů jsou odstraněna.".into(),
        };
    }
    fn request_delete_profile(&mut self) {
        // By id of the loaded profile, never by the (possibly edited) name in the form.
        if self.settings.profile(&self.profile.id).is_some() {
            self.delete_profile = Some(self.profile.id.clone());
            self.confirmation_focus = true;
        } else {
            self.message = "Formulář neodpovídá žádnému uloženému profilu.".into();
        }
    }
    fn confirm_delete_profile(&mut self) {
        let Some(id) = self.delete_profile.take() else {
            return;
        };
        let target = id.clone();
        let remembered = self
            .settings
            .profile(&id)
            .is_some_and(|p| p.remember_password);
        // The password goes first; if that fails the profile is still removed, but its id
        // stays recorded so the removal can be finished later (Profily → Dokončit).
        let failed = remembered
            .then(|| secrets::delete_password(&id).err())
            .flatten();
        let left = failed.is_some();
        let removed = self
            .try_save(move |s| s.remove_profile_keeping(&target, left))
            .is_some();
        if let (true, Some(error)) = (removed, failed) {
            self.message = format!(
                "Profil odstraněn, ale jeho uložené heslo se nepodařilo odstranit: {error}. \
                 Po odemknutí úložiště použijte „Dokončit odstranění hesel“."
            );
        }
        if removed && self.profile.id == id {
            // The form stays filled in as an unsaved draft.
            self.profile.id.clear();
        }
    }
    fn save(&mut self, change: impl FnOnce(&mut Settings)) {
        self.try_save(|settings| {
            change(settings);
            Ok(())
        });
    }
    /// Opens the confirmation modal for a change (with its SQL preview).
    fn confirm(&mut self, change: Change) {
        self.confirm_text.clear();
        self.confirmation = Some(change);
        self.confirmation_focus = true;
    }
    fn can_write(&self) -> bool {
        self.session.snapshot.is_some()
            && !self.session.read_only()
            && !self.session.stale
            && !self.restoring()
    }
    fn current_target(&self, change: &Change) -> bool {
        let target = match change {
            Change::KillConnection { target } | Change::KillQuery { target } => target,
            _ => return true,
        };
        self.session.snapshot.as_ref().is_some_and(|s| {
            s.source != target.id
                && s.processes.iter().any(|x| {
                    x.id == target.id
                        && x.user == target.user
                        && x.host == target.host
                        && x.database == target.database
                        && x.query_id == target.query_id
                        && x.query == target.query
                        && x.command == target.command
                        && x.seconds >= target.seconds
                })
        })
    }
    fn load_profile(&mut self, profile: Profile) {
        self.workspace.host_tab = false;
        self.workspace.show_test = false;
        self.session.test_result = None;
        self.ssh_target.clear();
        self.ssh_port = 22;
        match &profile.transport {
            Transport::Tcp { host, port } => {
                self.host = host.clone();
                self.port = *port;
                self.unix = false;
            }
            Transport::Unix { path } => {
                self.socket = path.clone();
                self.unix = true;
            }
        };
        self.profile = profile;
        self.password.clear();
    }
    fn style(&self, ctx: &egui::Context, p: Palette) {
        let mut v = if self.theme == ThemeId::Nocturne {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        v.override_text_color = Some(p.ink);
        v.panel_fill = p.bg;
        v.window_fill = p.surface;
        v.extreme_bg_color = p.surface;
        v.faint_bg_color = mix(p.surface, p.ink, 0.025);
        v.window_stroke = Stroke::new(1., p.border);
        v.window_corner_radius = p.radius.into();
        v.hyperlink_color = p.accent;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1., p.border);
        v.widgets.noninteractive.fg_stroke.color = p.muted;
        v.widgets.inactive.bg_fill = p.surface;
        v.widgets.inactive.weak_bg_fill = p.surface;
        v.widgets.inactive.fg_stroke.color = p.ink;
        // Selected rows and labels keep the normal text colour, so the highlight must be
        // light on light themes (Original's tint is dark and made selections unreadable).
        v.selection.bg_fill = p.highlight();
        v.selection.stroke = Stroke::new(1.5, p.accent);
        for widget in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
        ] {
            widget.corner_radius = p.radius.min(8).into();
            widget.bg_stroke = Stroke::new(1.0, p.border);
        }
        v.widgets.hovered.bg_fill = mix(p.surface, p.ink, 0.07);
        v.widgets.hovered.weak_bg_fill = v.widgets.hovered.bg_fill;
        v.widgets.active.bg_fill = p.highlight();
        v.widgets.active.weak_bg_fill = p.highlight();
        v.widgets.hovered.fg_stroke.color = p.ink;
        v.widgets.active.fg_stroke.color = p.ink;
        v.widgets.hovered.bg_stroke = Stroke::new(1., p.accent);
        v.widgets.active.bg_stroke = Stroke::new(1., p.accent);
        v.widgets.inactive.bg_stroke = Stroke::new(1., mix(p.border, p.ink, 0.13));
        ctx.set_visuals(v);
        let mut style = (*ctx.style()).clone();
        style.spacing.window_margin = egui::Margin::same(20);
        style.spacing.item_spacing = Vec2::new(10.0, 7.0);
        style.spacing.button_padding = Vec2::new(11.0, 6.0);
        style.spacing.interact_size.y = 30.0;
        style.spacing.icon_width = 17.0;
        style.spacing.icon_width_inner = 10.0;
        style.spacing.icon_spacing = 6.0;
        // One text size for labels, buttons and table rows; headings clearly larger.
        for (text_style, size, family) in [
            (egui::TextStyle::Body, 15.0, FontFamily::Proportional),
            (egui::TextStyle::Button, 14.0, FontFamily::Proportional),
            (egui::TextStyle::Heading, 18.0, p.title(18.).family),
            (egui::TextStyle::Small, 13.5, FontFamily::Proportional),
            (egui::TextStyle::Monospace, 13.5, FontFamily::Monospace),
        ] {
            style
                .text_styles
                .insert(text_style, FontId::new(size, family));
        }
        ctx.set_style(style);
    }
    /// Two panes below the toolbar: a list on the left and the detail of the selected
    /// item on the right, each scrolling on its own. Narrow windows stack them.
    fn split(
        &mut self,
        ui: &mut egui::Ui,
        id: &str,
        list: impl FnOnce(&mut Self, &mut egui::Ui),
        detail: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        let available = ui.available_size();
        // An open table needs the detail pane wide enough for KLÍČ and EXTRA.
        // Below this width the list stacks above the column grid instead of
        // squeezing those columns off the right edge.
        let table_detail = self.page == DATABASES && self.selected_table.is_some();
        let side_by_side = available.x >= 820.0 && !(table_detail && available.x < 1100.0);
        if side_by_side {
            egui::SidePanel::left(egui::Id::new((id, "side", table_detail)))
                .resizable(true)
                .default_width(
                    available.x
                        * if matches!(self.page, PROCESSES | PERFORMANCE | VARIABLES) {
                            0.54
                        } else if self.page == BACKUPS {
                            0.58
                        } else if self.page == DATABASES {
                            if table_detail {
                                0.46
                            } else {
                                0.52
                            }
                        } else if self.page == CONNECTION {
                            0.35
                        } else {
                            0.44
                        },
                )
                .width_range(320.0..=(available.x - 360.0).max(320.0))
                .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                    right: 8,
                    ..Default::default()
                }))
                .show_inside(ui, |ui| list(self, ui));
        } else {
            egui::TopBottomPanel::top(egui::Id::new((id, "top")))
                .resizable(true)
                .default_height(if table_detail {
                    168.0
                } else {
                    available.y * 0.45
                })
                .height_range(
                    if table_detail { 120.0 } else { 160.0 }..=(available.y - 160.0).max(160.0),
                )
                .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                    bottom: 8,
                    ..Default::default()
                }))
                .show_inside(ui, |ui| list(self, ui));
        }
        // The separator line sits on the list panel's edge: equal gaps on both sides.
        let gap = if side_by_side {
            egui::Margin {
                left: 8,
                ..Default::default()
            }
        } else {
            egui::Margin {
                top: 8,
                ..Default::default()
            }
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(gap))
            .show_inside(ui, |ui| detail(self, ui));
    }
    /// Detail card: a fixed header with the item's name and its actions, then the
    /// scrolling content. Actions are never hidden below a long detail.
    fn detail_pane(
        &mut self,
        ui: &mut egui::Ui,
        p: Palette,
        id: &str,
        header: impl FnOnce(&mut Self, &mut egui::Ui),
        body: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        panel_frame(p).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.horizontal_wrapped(|ui| header(self, ui));
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt(id)
                .auto_shrink([false, false])
                .show(ui, |ui| body(self, ui));
        });
    }
    fn profile_form(&mut self, ui: &mut egui::Ui) {
        field(ui, "Název připojení", &mut self.profile.name, false);
        ui.horizontal_wrapped(|ui| {
            ui.label("Přenos");
            ui.selectable_value(&mut self.unix, false, "TCP / IP");
            #[cfg(unix)]
            ui.selectable_value(&mut self.unix, true, "Lokální Unix socket");
        });
        if self.unix {
            field(ui, "Cesta k socketu", &mut self.socket, false);
        } else {
            ui.horizontal_top(|ui| {
                let width = (ui.available_width() - 100.).max(100.);
                ui.allocate_ui_with_layout(
                    Vec2::new(width, 0.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| field(ui, "Hostitel", &mut self.host, false),
                );
                ui.vertical(|ui| {
                    ui.label(emphasis("Port"));
                    ui.add_sized(
                        [76., 32.],
                        egui::DragValue::new(&mut self.port).range(1..=65535),
                    );
                });
            });
        }
        ui.columns(2, |cols| {
            field(&mut cols[0], "Uživatel", &mut self.profile.user, false);
            if field(
                &mut cols[1],
                if self.profile.remember_password {
                    "Heslo (prázdné = uložené)"
                } else {
                    "Heslo (neukládá se)"
                },
                &mut self.password,
                true,
            )
            .changed()
            {
                self.workspace.show_test = false;
            }
        });
        ui.add_space(4.);
        ui.separator();
        ui.label(emphasis("Zabezpečení"));
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(
                &mut self.profile.remember_password,
                "Zapamatovat heslo v systémovém úložišti",
            );
            if !self.profile.id.is_empty()
                && self.profile.remember_password
                && ui.button("Zapomenout uložené heslo").clicked()
            {
                self.message = match secrets::delete_password(&self.profile.id) {
                    Ok(()) => "Uložené heslo odstraněno ze systémového úložiště.".into(),
                    Err(error) => error.to_string(),
                };
            }
        });
        let pending = self.settings.pending_password_removals.len();
        if pending > 0 {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    Palette::new(self.theme).warn,
                    format!("Odstraněné profily s neodstraněným uloženým heslem: {pending}"),
                );
                if ui.button("Dokončit odstranění hesel").clicked() {
                    self.retry_password_removals();
                }
            });
        }
        ui.checkbox(&mut self.profile.read_only, "Jen pro čtení")
            .on_hover_text("Zablokuje řízené změny, obnovu, akce služby i zápisové příkazy SQL.");
        ui.small("Heslo není součástí profilu. Režim jen pro čtení nenahrazuje oprávnění MariaDB.");
        if !self.unix {
            let mut insecure = self.profile.tls == TlsMode::InsecureTestOnly;
            ui.checkbox(
                &mut insecure,
                "Výslovně povolit nešifrované TCP pro testovací instanci",
            );
            self.profile.tls = if insecure {
                TlsMode::InsecureTestOnly
            } else {
                TlsMode::VerifyIdentity
            };
            let mut ca = self.profile.ca.clone().unwrap_or_default();
            field(ui, "Vlastní CA (volitelné, cesta PEM)", &mut ca, false);
            self.profile.ca = (!ca.is_empty()).then_some(ca);
        }
        self.profile.transport = if self.unix {
            Transport::Unix {
                path: self.socket.clone(),
            }
        } else {
            Transport::Tcp {
                host: self.host.clone(),
                port: self.port,
            }
        };
        ui.add_space(6.0);
        let p = Palette::new(self.theme);
        badge(
            ui,
            p,
            self.profile.security_label(),
            if !self.unix && self.profile.tls == TlsMode::InsecureTestOnly {
                p.warn
            } else {
                p.good
            },
        );
    }
    fn host_form(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new(
                "Volitelné: pro spouštění a zastavení služby, logy a trvalou konfiguraci.",
            )
            .small(),
        );
        let host = &mut self.profile.host;
        let mut kind = match host.access {
            HostAccess::None => 0,
            HostAccess::Local => 1,
            HostAccess::Ssh { .. } => 2,
        };
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut kind, 0, "žádný");
            ui.radio_value(&mut kind, 1, "lokálně (stejný počítač)");
            ui.radio_value(&mut kind, 2, "SSH");
        });
        let (mut target, mut port) = match &host.access {
            HostAccess::Ssh { target, port } => (target.clone(), *port),
            _ => (self.ssh_target.clone(), self.ssh_port),
        };
        if kind == 2 {
            field(
                ui,
                "SSH cíl (uživatel@hostitel; přihlášení klíčem nebo agentem)",
                &mut target,
                false,
            );
            ui.horizontal(|ui| {
                ui.label("SSH port");
                ui.add(egui::DragValue::new(&mut port).range(1..=65535));
            });
            self.ssh_target = target.clone();
            self.ssh_port = port;
        }
        host.access = match kind {
            1 => HostAccess::Local,
            2 => HostAccess::Ssh { target, port },
            _ => HostAccess::None,
        };
        if kind != 0 {
            if cfg!(windows) && kind == 1 {
                host.elevation = Elevation::None;
                ui.label("Windows používá oprávnění přihlášeného uživatele ke službě a souborům. Pro trvalé volby nastavte v my.ini direktivu !includedir.");
            } else {
                if kind == 2 && host.elevation == Elevation::Pkexec {
                    host.elevation = Elevation::None;
                }
                ui.label("Práva správce:");
                ui.horizontal_wrapped(|ui| {
                    ui.radio_value(
                        &mut host.elevation,
                        Elevation::Sudo,
                        Elevation::Sudo.label(),
                    );
                    if kind == 1 {
                        ui.radio_value(
                            &mut host.elevation,
                            Elevation::Pkexec,
                            Elevation::Pkexec.label(),
                        );
                    }
                    ui.radio_value(
                        &mut host.elevation,
                        Elevation::None,
                        Elevation::None.label(),
                    );
                });
            }
            field(ui, "Název služby", &mut host.service, false);
            field(
                ui,
                if cfg!(windows) && kind == 1 {
                    "Adresář konfigurace uvedený v !includedir"
                } else {
                    "Adresář konfigurace (prázdné = najít automaticky)"
                },
                &mut host.config_dir,
                false,
            );
            if host.elevation == Elevation::Sudo {
                ui.label("Harbor používá sudo -n. Se správcem serveru omezte oprávnění na konkrétní službu, příkazy a jejich argumenty. Nepovolujte obecné kopírování, zápis ani mazání souborů jako root.");
            }
        }
    }
    fn databases(&mut self, ui: &mut egui::Ui, p: Palette) {
        toolbar(ui, |ui| {
            search(ui, &mut self.filters[DATABASES]);
            ui.checkbox(&mut self.system, "Systémové databáze");
            if ui
                .add_enabled(self.can_write(), p.action("+ Vytvořit databázi"))
                .clicked()
            {
                self.draft = Some(Draft::CreateDatabase);
            }
        });
        let databases: Vec<Database> = self
            .session
            .snapshot
            .as_deref()
            .map(|s| {
                s.databases
                    .iter()
                    .filter(|d| self.database_visible(d))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        self.split(
            ui,
            "databases_split",
            |app, ui| {
                panel_frame(p).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    ui.label(
                        RichText::new(format!("Databáze: {}", databases.len())).color(p.muted),
                    );
                    let selected = databases
                        .iter()
                        .position(|d| app.selected_db.as_ref() == Some(&d.name));
                    if let Some(i) = data_table(
                        ui,
                        "databases",
                        &["NÁZEV", "OBJEKTY", "VELIKOST", "KOLACE"],
                        &[Some(132.0), Some(72.0), Some(88.0), Some(168.0)],
                        databases.len(),
                        selected,
                        None,
                        |ui, row, col| {
                            let d = &databases[row];
                            match col {
                                0 => cell(ui, &d.name),
                                1 => cell(ui, &d.tables.to_string()),
                                2 => cell(ui, &human_bytes(d.bytes)),
                                _ => cell(ui, &d.collation),
                            }
                        },
                    ) {
                        app.select_database(databases[i].name.clone());
                    }
                });
            },
            |app, ui| app.database_detail(ui, p),
        );
    }
    fn database_detail(&mut self, ui: &mut egui::Ui, p: Palette) {
        let Some(name) = self.selected_db.clone().filter(|name| {
            self.session.snapshot.as_ref().is_some_and(|s| {
                s.databases
                    .iter()
                    .any(|d| d.name == *name && self.database_visible(d))
            })
        }) else {
            empty_detail(ui, p, "Vyberte databázi v seznamu.");
            return;
        };
        let detail = self.session.database.clone().filter(|d| d.name == name);
        self.detail_pane(
            ui,
            p,
            "database_detail",
            |app, ui| {
                ui.heading(safe_text(&name));
                if ui.button("SQL konzole").clicked() {
                    app.open_sql(name.clone(), "SELECT ".to_string());
                }
                if ui
                    .add_enabled(
                        !Database::system_name(&name)
                            && app.session.snapshot.as_ref().is_some_and(|s| !s.demo),
                        egui::Button::new("Zálohovat…"),
                    )
                    .clicked()
                {
                    app.backup_selection = BTreeSet::from([name.clone()]);
                    app.backup_form_open = true;
                    app.page = BACKUPS;
                }
                if ui
                    .add_enabled(
                        !Database::system_name(&name) && app.can_write(),
                        p.danger("Smazat databázi…"),
                    )
                    .clicked()
                {
                    app.confirm(Change::DropDatabase { name: name.clone() });
                }
            },
            |app, ui| {
                let Some(detail) = detail else {
                    ui.label(if app.session.error.is_some() {
                        "Detail se nepodařilo načíst. Opakujte pomocí F5."
                    } else {
                        "Načítám podrobnosti…"
                    });
                    return;
                };
                if let Some(table)=app.selected_table.clone() {
                    if ui.button("← Všechny tabulky a pohledy").clicked() {
                        app.selected_table=None;
                    } else {
                        if let Some(info)=detail.tables.iter().find(|t|t.name==table) {
                            if !info.view() {
                                ui.label(RichText::new(format!(
                                    "{}  ·  ≈ {} řádků  ·  {}  ·  nevyužito {}",
                                    safe_text(&info.engine),info.rows,human_bytes(info.bytes()),human_bytes(info.free_bytes)
                                )).color(p.muted));
                            }
                            for warning in info.warnings() {ui.colored_label(p.warn,safe_text(warning));}
                            app.table_section(ui,p,&detail.name,&table);
                        } else {
                            ui.label("Tabulka už není v seznamu. Vraťte se k přehledu nebo obnovte údaje klávesou F5.");
                        }
                        return;
                    }
                }
                ui.label(format!(
                    "Kolace {} • {} tabulek • {} pohledů • {} procedur • {} triggerů • {} událostí",
                    safe_text(&detail.collation),
                    detail.base_tables().count(),
                    detail.views,
                    detail.routines,
                    detail.triggers,
                    detail.events
                ));
                ui.label(format!(
                    "Data {} • indexy {} • nevyužito {} (odhady)",
                    human_bytes(detail.data_bytes()),
                    human_bytes(detail.index_bytes()),
                    human_bytes(detail.free_bytes())
                ));
                for warning in detail.warnings() {
                    ui.label(RichText::new(format!("⚠ {}", safe_text(&warning))).color(p.warn));
                }
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut app.workspace.table_filter)
                            .desired_width(175.)
                            .margin(6.)
                            .hint_text("Filtrovat tabulky…"),
                    );
                    ui.label(RichText::new("Řadit:").color(p.muted));
                    let sorts = [
                        (TableSort::Size, "velikost"),
                        (TableSort::Rows, "řádky"),
                        (TableSort::Free, "nevyužito"),
                        (TableSort::Name, "název"),
                    ];
                    egui::ComboBox::from_id_salt("table-sort")
                        .selected_text(sorts.iter().find(|(v, _)| *v == app.table_sort).unwrap().1)
                        .show_ui(ui, |ui| {
                            for (value, label) in sorts {
                                ui.selectable_value(&mut app.table_sort, value, label);
                            }
                        });
                });
                let mut tables: Vec<&TableInfo> = detail
                    .tables
                    .iter()
                    .filter(|t| matches_filter(&app.workspace.table_filter, &[&t.name, &t.engine]))
                    .collect();
                sort_tables(&mut tables, app.table_sort);
                let selected = tables
                    .iter()
                    .position(|t| app.selected_table.as_ref() == Some(&t.name));
                if let Some(i) = data_table(
                    ui,
                    "tables",
                    &[
                        "TABULKA",
                        "ENGINE",
                        "ŘÁDKY",
                        "VELIKOST",
                        "NEVYUŽITO",
                        "UPOZORNĚNÍ",
                    ],
                    &[
                        Some(143.0),
                        Some(62.0),
                        Some(86.0),
                        Some(76.0),
                        Some(76.0),
                        None,
                    ],
                    tables.len(),
                    selected,
                    Some((ui.ctx().screen_rect().height()-430.).max(170.)),
                    |ui, row, col| {
                        let t = tables[row];
                        match (col, t.view()) {
                            (0, _) => cell(ui, &t.name),
                            (1, true) => cell(ui, "pohled"),
                            (_, true) => (),
                            (1, _) => cell(ui, &t.engine),
                            (2, _) => cell(ui, &format!("≈ {}", t.rows)),
                            (3, _) => cell(ui, &human_bytes(t.bytes())),
                            (4, _) => cell(ui, &human_bytes(t.free_bytes)),
                            _ => {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(t.warnings().join(", ")).color(p.warn),
                                    )
                                    .truncate(),
                                );
                            }
                        }
                    },
                ) {
                    let table = tables[i].name.clone();
                    if app.session.request(Operation::Table {
                        database: detail.name.clone(),
                        table: table.clone(),
                    }) {
                        app.selected_table = Some(table);
                    }
                }
            },
        );
    }
    fn table_section(&mut self, ui: &mut egui::Ui, p: Palette, database: &str, table: &str) {
        let detail = self
            .session
            .table
            .clone()
            .filter(|t| t.database == database && t.table == table);
        let view = self
            .session
            .tables()
            .iter()
            .any(|t| t.name == table && t.view());
        // Section header with the table's actions first, structure below.
        ui.horizontal_wrapped(|ui| {
            ui.heading(format!(
                "{} {}",
                if view { "Pohled" } else { "Tabulka" },
                safe_text(table)
            ));
            if ui
                .add(p.action("Náhled v SQL"))
                .on_hover_text("Připraví SELECT s limitem 100 řádků, bez spuštění.")
                .clicked()
            {
                match (identifier(database), identifier(table)) {
                    (Ok(db), Ok(name)) => self.open_sql(
                        database.into(),
                        format!("SELECT * FROM {db}.{name} LIMIT 100"),
                    ),
                    _ => self.message = "Název nelze bezpečně použít v SQL.".into(),
                }
            }
            if !view {
                for action in Maintenance::ALL {
                    if ui
                        .add_enabled(self.can_write(), egui::Button::new(action.keyword()))
                        .on_hover_text(action.description())
                        .clicked()
                    {
                        self.confirm(Change::Maintenance {
                            database: database.into(),
                            table: table.into(),
                            action,
                        });
                    }
                }
            }
        });
        if !self.session.change_output.is_empty() {
            egui::Frame::new()
                .fill(p.highlight())
                .corner_radius(4)
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.strong("Výsledek poslední operace");
                    for line in &self.session.change_output {
                        ui.monospace(safe_text(line));
                    }
                });
        }
        let Some(detail) = detail else {
            ui.label(if self.session.error.is_some() {
                "Strukturu se nepodařilo načíst. Opakujte pomocí F5."
            } else {
                "Načítám strukturu…"
            });
            return;
        };
        ui.strong("Sloupce");
        data_table(
            ui,
            "column-grid",
            &["SLOUPEC", "TYP", "NULL", "VÝCHOZÍ", "KLÍČ", "EXTRA"],
            &[
                Some(100.),
                Some(132.),
                Some(50.),
                Some(74.),
                Some(54.),
                Some(112.),
            ],
            detail.columns.len(),
            None,
            Some((ui.available_height() - 180.).clamp(160., 320.)),
            |ui, row, col| {
                let c = &detail.columns[row];
                cell(
                    ui,
                    match col {
                        0 => &c.name,
                        1 => &c.column_type,
                        2 => {
                            if c.nullable {
                                "ano"
                            } else {
                                "ne"
                            }
                        }
                        3 => c.default.as_deref().unwrap_or("—"),
                        4 => &c.key,
                        _ => &c.extra,
                    },
                );
            },
        );
        if !detail.indexes.is_empty() {
            ui.strong("Indexy");
            for index in &detail.indexes {
                ui.label(format!(
                    "{}{} ({}) • {} • kardinalita ≈ {}",
                    safe_text(&index.name),
                    if index.unique { " UNIQUE" } else { "" },
                    safe_text(&index.columns.join(", ")),
                    safe_text(&index.index_type),
                    index.cardinality
                ));
            }
        }
        if !detail.foreign_keys.is_empty() {
            ui.strong("Cizí klíče");
            for fk in &detail.foreign_keys {
                ui.label(format!(
                    "{} ({}) → {} ({}) • ON UPDATE {} • ON DELETE {}",
                    safe_text(&fk.name),
                    safe_text(&fk.columns.join(", ")),
                    safe_text(&fk.referenced_table),
                    safe_text(&fk.referenced_columns.join(", ")),
                    safe_text(&fk.on_update),
                    safe_text(&fk.on_delete)
                ));
            }
        }
        egui::CollapsingHeader::new("Definice (SHOW CREATE)")
            .id_salt("ddl")
            .show(ui, |ui| {
                if ui.button("Kopírovat definici").clicked() {
                    ui.ctx().copy_text(detail.create_sql.clone());
                }
                ui.monospace(
                    detail
                        .create_sql
                        .lines()
                        .map(safe_text)
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            });
    }
    fn accounts(&mut self, ui: &mut egui::Ui, p: Palette) {
        toolbar(ui, |ui| {
            search(ui, &mut self.filters[ACCOUNTS]);
            if ui
                .add_enabled(self.can_write(), p.action("+ Vytvořit účet"))
                .clicked()
            {
                self.draft = Some(Draft::CreateAccount);
            }
            if ui
                .add_enabled(self.can_write(), egui::Button::new("+ Vytvořit roli"))
                .clicked()
            {
                self.draft = Some(Draft::CreateRole);
            }
        });
        let accounts: Vec<Account> = self
            .session
            .snapshot
            .as_deref()
            .map(|s| {
                s.accounts
                    .iter()
                    .filter(|a| self.account_visible(a))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        self.split(
            ui,
            "accounts_split",
            |app, ui| {
                panel_frame(p).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    ui.label(
                        RichText::new(format!("{} účtů a rolí", accounts.len())).color(p.muted),
                    );
                    let selected = accounts
                        .iter()
                        .position(|a| app.selected_account.as_ref() == Some(a));
                    if let Some(i) = data_table(
                        ui,
                        "accounts",
                        &["ÚČET / ROLE", "HOSTITEL", "AUTENTIZACE"],
                        &[Some(160.0), Some(120.0), None],
                        accounts.len(),
                        selected,
                        None,
                        |ui, row, col| {
                            let a = &accounts[row];
                            match col {
                                0 => cell(ui, &a.user),
                                1 => cell(ui, if a.is_role() { "role" } else { &a.host }),
                                _ => cell(ui, &a.plugin),
                            }
                        },
                    ) {
                        let account = accounts[i].clone();
                        if app.session.request(Operation::Grants(account.clone())) {
                            if app.selected_account.as_ref() != Some(&account) {
                                app.drop_account_drafts();
                            }
                            app.selected_account = Some(account);
                        }
                    }
                });
            },
            |app, ui| app.account_detail(ui, p),
        );
    }
    fn account_detail(&mut self, ui: &mut egui::Ui, p: Palette) {
        let Some(account) = self
            .selected_account
            .clone()
            .filter(|a| self.account_visible(a))
        else {
            empty_detail(ui, p, "Vyberte účet nebo roli v seznamu.");
            return;
        };
        let detail = self
            .session
            .account
            .clone()
            .filter(|d| d.account.as_ref() == Some(&account));
        let has_properties = detail.as_ref().is_some_and(|d| d.properties.is_some());
        let header_detail = detail.clone();
        self.detail_pane(
            ui,
            p,
            "account_detail",
            |app, ui| {
                ui.heading(safe_text(&account.label()));
                if !app.can_write() {ui.disable();}
                if ui.button("Oprávnění…").clicked() {
                    let fixed = header_detail
                        .as_ref()
                        .and_then(|d| d.privileges.first())
                        .map(|s| s.scope.clone());
                    app.privilege_editor = Some(PrivilegeEditor {
                        account: account.clone(),
                        scope_text: if fixed.is_none() { "*.*".into() } else { String::new() },
                        fixed,
                        loaded_for: None,
                        wanted: BTreeSet::new(),
                    });
                }
                if !account.is_role() {
                    if ui.button("Změnit heslo…").clicked() {
                        app.draft = Some(Draft::ChangePassword);
                    }
                    if ui
                        .add_enabled(has_properties, egui::Button::new("Vlastnosti a limity…"))
                        .clicked()
                    {
                        if let Some(props) = header_detail.as_ref().and_then(|d| d.properties.clone()) {
                            app.properties_editor = Some(PropertiesEditor {
                                account: account.clone(),
                                locked: props.locked,
                                expire: false,
                                tls: props.tls,
                                limits: props.limits,
                            });
                        }
                    }
                    if ui.button("Výchozí role…").clicked() {
                        app.role_name = header_detail
                            .as_ref()
                            .and_then(|d| d.default_role.clone())
                            .unwrap_or_default();
                        app.draft = Some(Draft::DefaultRole);
                    }
                }
                if ui.button("Role…").clicked() {
                    app.draft = Some(Draft::RoleMembership);
                }
                if ui.button("Smazat…").clicked() {
                    app.confirm(Change::DropAccount {
                        account: account.clone(),
                    });
                }
            },
            |app, ui| {
                let Some(detail) = detail else {
                    ui.label("Načítám oprávnění…");
                    return;
                };
                detail_grid(ui,"account_props").show(ui, |ui| {
                    let mut row = |label: &str, value: String| {
                        ui.label(RichText::new(label).color(p.muted));
                        ui.label(value);
                        ui.end_row();
                    };
                    if let Some(props) = &detail.properties {
                        row("Autentizace", safe_text(&props.plugin));
                        row(
                            "Stav",
                            format!(
                                "{} • heslo {}",
                                if props.locked { "ZAMČEN" } else { "odemčen" },
                                if props.password_expired { "VYPRŠELO" } else { "platné" }
                            ),
                        );
                        row("TLS", props.tls.label().into());
                        let l = props.limits;
                        row(
                            "Limity",
                            format!(
                                "dotazy/h {} • změny/h {} • připojení/h {} • souběžně {} (0 = bez limitu)",
                                l.queries_per_hour, l.updates_per_hour, l.connections_per_hour, l.user_connections
                            ),
                        );
                    }
                    row(
                        "Role",
                        if detail.roles.is_empty() {
                            "žádné".into()
                        } else {
                            safe_text(&detail.roles.join(", "))
                        },
                    );
                    if !account.is_role() {
                        row(
                            "Výchozí role",
                            detail.default_role.as_deref().map(safe_text).unwrap_or_else(|| "žádná".into()),
                        );
                    }
                });
                if detail.properties.is_none() && !account.is_role() {
                    ui.label(
                        RichText::new("Vlastnosti účtu nejsou dostupné (chybí právo čtení mysql.*).")
                            .color(p.muted),
                    );
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.heading("Oprávnění");
                    ui.label(RichText::new("klepnutím na řádek je upravíte").color(p.muted));
                });
                if detail.privileges.is_empty() {
                    ui.label("Žádná přímá oprávnění (jen přes role, pokud nějaké má).");
                }
                let sets = detail.privileges.clone();
                if let Some(i) = data_table(
                    ui,
                    "privileges",
                    &["ROZSAH", "GRANT", "OPRÁVNĚNÍ"],
                    &[Some(200.0), Some(56.0), None],
                    sets.len(),
                    None,
                    Some(320.0),
                    |ui, row, col| {
                        let set = &sets[row];
                        match col {
                            0 => cell(ui, &set.scope.label()),
                            1 => cell(ui, if set.grantable { "ano" } else { "" }),
                            _ => cell(
                                ui,
                                &if set.privileges.is_empty() {
                                    "USAGE".to_string()
                                } else {
                                    set.privileges.iter().cloned().collect::<Vec<_>>().join(", ")
                                },
                            ),
                        }
                    },
                ) {
                    app.privilege_editor = Some(PrivilegeEditor {
                        account: account.clone(),
                        fixed: Some(sets[i].scope.clone()),
                        scope_text: String::new(),
                        loaded_for: None,
                        wanted: BTreeSet::new(),
                    });
                }
                for line in &detail.columns {
                    ui.label(format!("Sloupec: {}", safe_text(line)));
                }
                egui::CollapsingHeader::new("SHOW GRANTS")
                    .id_salt("show_grants")
                    .show(ui, |ui| {
                        for grant in &detail.grants {
                            ui.monospace(safe_text(grant));
                        }
                    });
            },
        );
    }
    fn processes(&mut self, ui: &mut egui::Ui, p: Palette) {
        let mut locks = self.locks_view;
        toolbar(ui, |ui| {
            ui.selectable_value(&mut locks, false, emphasis("Spojení"));
            ui.selectable_value(&mut locks, true, emphasis("Transakce a zámky"));
            ui.separator();
            search(ui, &mut self.filters[PROCESSES]);
            if !locks {
                ui.checkbox(&mut self.workspace.running_only, "Běžící dotazy");
                ui.checkbox(&mut self.long_only, "Od 30 s");
            }
        });
        if locks != self.locks_view {
            self.locks_view = locks;
            self.locks_requested = None;
        }
        if self.locks_view {
            self.locks_view(ui, p);
            return;
        }
        let mut processes: Vec<Process> = self
            .session
            .snapshot
            .as_deref()
            .map(|s| {
                s.processes
                    .iter()
                    .filter(|p| self.process_visible(p))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        processes.sort_by_key(|x| (!x.running_query(), std::cmp::Reverse(x.seconds), x.id));
        self.split(
            ui,
            "processes_split",
            |app, ui| {
                panel_frame(p).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    ui.label(
                        RichText::new(format!(
                            "Spojení na serveru: {}  ·  zobrazeno: {}{}",
                            app.session.snapshot.as_ref().map_or(0, |s| s.connections),
                            processes.len(),
                            if processes.iter().any(|x|x.command=="Harbor") {"  ·  včetně monitoru Harbor"} else {""}
                        ))
                        .color(p.muted),
                    );
                    let selected = processes
                        .iter()
                        .position(|x| app.selected_process.as_ref().map(|s| s.id) == Some(x.id));
                    // On narrower panes keep the client address readable. The
                    // selected connection's detail always includes DB and state.
                    let compact = ui.available_width() < 710.0;
                    let (headers, widths): (&[&str], &[Option<f32>]) = if compact {
                        (&["ID", "UŽIVATEL", "KLIENT", "ČAS", "PŘÍKAZ"],
                         &[Some(48.), Some(118.), None, Some(52.), Some(68.)])
                    } else {
                        (&["ID", "UŽIVATEL", "KLIENT", "DATABÁZE", "ČAS", "PŘÍKAZ", "STAV"],
                         &[Some(54.), Some(120.), Some(154.), Some(96.), Some(52.), Some(68.), None])
                    };
                    if let Some(i) = data_table(
                        ui, "processes", headers, widths,
                        processes.len(),
                        selected,
                        None,
                        |ui, row, col| {
                            let x = &processes[row];
                            let col = if compact && col >= 3 { col + 1 } else { col };
                            match col {
                                0 => cell(ui, &x.id.to_string()),
                                1 => cell(ui, &x.user),
                                2 => cell(ui, &x.host),
                                3 => cell(ui, &x.database),
                                4 if x.long_query() => {
                                    ui.label(emphasis(format!("{} s", x.seconds)).color(p.warn));
                                }
                                4 => cell(ui, &format!("{} s", x.seconds)),
                                5 => cell(ui, &x.command),
                                _ => cell(ui, &x.state),
                            }
                        },
                    ) {
                        app.selected_process = Some(processes[i].clone());
                        app.selected_trx=Some(processes[i].id);
                    }
                });
            },
            |app, ui| {
                let Some(process) = app
                    .selected_process
                    .clone()
                    .filter(|x| processes.iter().any(|p| p.id == x.id))
                else {
                    if let Some(id)=app.selected_trx.filter(|_|app.selected_process.is_none()) {
                        empty_detail(ui,p,&format!("Spojení #{id} již není viditelné. Mohlo skončit nebo se změnila oprávnění."));
                        return;
                    }
                    empty_detail(
                        ui,
                        p,
                        if processes.is_empty() {
                            "Žádná viditelná spojení pro tento výběr."
                        } else {
                            "Vyberte spojení v seznamu nebo šipkami."
                        },
                    );
                    return;
                };
                app.detail_pane(
                    ui,
                    p,
                    "process_detail",
                    |app, ui| {
                        ui.heading(format!("Spojení #{}", process.id));
                        if process.command == "Harbor" {
                            ui.label("Toto spojení slouží k monitorování serveru.");
                            return;
                        }
                        if ui
                            .add_enabled(
                                app.can_write() && process.running_query() && process.query_id != 0,
                                p.danger("Ukončit dotaz…"),
                            )
                            .clicked()
                        {
                            app.confirm(Change::KillQuery {
                                target: process.clone(),
                            });
                        }
                        if ui
                            .add_enabled(app.can_write(), p.danger("Ukončit spojení…"))
                            .clicked()
                        {
                            app.confirm(Change::KillConnection {
                                target: process.clone(),
                            });
                        }
                    },
                    |app, ui| {
                        ui.horizontal_wrapped(|ui| {
                            badge(
                                ui,
                                p,
                                &safe_text(&process.command),
                                if process.long_query() {
                                    p.warn
                                } else {
                                    p.accent
                                },
                            );
                            ui.label(emphasis(format!("{} s", process.seconds)));
                            if process.query_id != 0 {
                                ui.monospace(format!("QUERY_ID {}", process.query_id));
                            }
                        });
                        ui.label(format!(
                            "{}@{} • {} • {}",
                            safe_text(&process.user),
                            safe_text(&process.host),
                            safe_text(&process.database),
                            safe_text(&process.state)
                        ));
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Zámky spojení").clicked() {
                                app.open_thread(Some(process.id), true);
                            }
                            if !process.query.is_empty() && ui.button("Kopírovat dotaz").clicked()
                            {
                                ui.ctx().copy_text(process.query.clone());
                            }
                        });
                        ui.monospace(if process.query.is_empty() {
                            "(žádný běžící dotaz)".into()
                        } else {
                            safe_text(&process.query)
                        });
                    },
                );
            },
        );
    }
    fn variables(&mut self, ui: &mut egui::Ui, p: Palette) {
        toolbar(ui, |ui| {
            search(ui, &mut self.filters[VARIABLES]);
            ui.checkbox(&mut self.key_only, "Jen klíčové");
            ui.checkbox(&mut self.changed_only, "Jen odlišné od výchozích");
            if ui.button("Načíst znovu").clicked() {
                self.session.request(Operation::Variables);
            }
        });
        let Some(all) = self.session.variables.clone() else {
            ui.label(self.detail_status("Načítám proměnné…"));
            return;
        };
        let visible: Vec<Variable> = all
            .iter()
            .filter(|v| self.variable_visible(v))
            .cloned()
            .collect();
        let total = all.len();
        self.split(
            ui,
            "variables_split",
            |app, ui| {
                panel_frame(p).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    ui.label(RichText::new(format!("{} z {} proměnných", visible.len(), total)).color(p.muted));
                    let selected = visible
                        .iter()
                        .position(|v| app.selected_variable.as_ref() == Some(&v.name));
                    if let Some(i) = data_table(
                        ui,
                        "variables",
                        &["PROMĚNNÁ", "HODNOTA", "PŮVOD"],
                        &[Some(230.0), None, Some(120.0)],
                        visible.len(),
                        selected,
                        None,
                        |ui, row, col| {
                            let v = &visible[row];
                            match col {
                                0 => cell(ui, &v.name),
                                1 => cell(ui, &variable_value(v)),
                                _ => {
                                    let text = RichText::new(origin_label(v));
                                    ui.label(if v.runtime_only() { text.color(p.warn) } else { text });
                                }
                            }
                        },
                    ) {
                        app.selected_variable = Some(visible[i].name.clone());
                    }
                });
            },
            |app, ui| {
                let Some(variable) = app
                    .selected_variable
                    .as_ref()
                    .and_then(|name| visible.iter().find(|v| &v.name == name))
                    .cloned()
                else {
                    empty_detail(ui, p, "Vyberte proměnnou v seznamu.");
                    return;
                };
                app.detail_pane(
                    ui,
                    p,
                    "variable_detail",
                    |app, ui| {
                        ui.heading(safe_text(&variable.name));
                        if ui
                            .add_enabled(app.can_write() && variable.settable(), egui::Button::new("Změnit za běhu…"))
                            .clicked()
                        {
                            app.variable_value = variable.value.clone();
                            app.draft = Some(Draft::SetVariable);
                        }
                        if ui
                            .add_enabled(
                                app.can_write() && app.session.host.is_some(),
                                egui::Button::new("Uložit do konfigurace…"),
                            )
                            .on_disabled_hover_text("Nastavte v profilu přístup k serveru.")
                            .clicked()
                        {
                            app.config_value = app
                                .session
                                .host_config
                                .as_ref()
                                .and_then(|c| c.entries.iter().find(|(n, _)| *n == variable.name))
                                .map(|(_, v)| v.clone())
                                .unwrap_or_else(|| variable.value.clone());
                            app.config_variable = Some(variable.name.clone());
                        }
                    },
                    |app, ui| {
                        if let Some(description) = variable.key_description() {
                            ui.label(description);
                        }
                        if !variable.comment.is_empty() {
                            ui.label(RichText::new(safe_text(&variable.comment)).color(p.muted));
                        }
                        ui.add_space(6.0);
                        detail_grid(ui,"variable").show(ui, |ui| {
                            let mut row = |label: &str, value: String| {
                                ui.label(RichText::new(label).color(p.muted));
                                ui.label(value);
                                ui.end_row();
                            };
                            row("Hodnota", safe_text(&variable_value(&variable)));
                            row("Výchozí", variable.default.as_deref().map(safe_text).unwrap_or_else(|| "—".into()));
                            row("Původ", origin_label(&variable).into());
                            if let Some(config) = &app.session.host_config {
                                row(
                                    "V konfiguraci Harboru",
                                    config
                                        .entries
                                        .iter()
                                        .find(|(n, _)| *n == variable.name)
                                        .map(|(_, v)| safe_text(v))
                                        .unwrap_or_else(|| "—".into()),
                                );
                            }
                            row("Typ", safe_text(&variable.var_type));
                            if variable.min.is_some() || variable.max.is_some() {
                                row(
                                    "Rozsah",
                                    format!(
                                        "{} až {}",
                                        variable.min.as_deref().unwrap_or("?"),
                                        variable.max.as_deref().unwrap_or("?")
                                    ),
                                );
                            }
                            if !variable.allowed.is_empty() {
                                row("Povolené", safe_text(&variable.allowed.join(", ")));
                            }
                        });
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(if variable.settable() {
                                "Změna za běhu (SET GLOBAL) platí okamžitě, ale jen do restartu. Trvale ji uloží Uložit do konfigurace."
                            } else {
                                "Tuto proměnnou nelze měnit za běhu; patří do konfiguračního souboru."
                            })
                            .color(p.muted),
                        );
                    },
                );
            },
        );
    }
    fn health(&mut self, ui: &mut egui::Ui, p: Palette) {
        let findings = self.session.health.clone();
        toolbar(ui, |ui| {
            if ui.add(p.action("Spustit kontrolu")).clicked() {
                self.session.request(Operation::Health);
            }
            search(ui, &mut self.filters[HEALTH]);
            ui.checkbox(&mut self.workspace.alerts_only, "Skrýt informace");
            match &findings {
                Some((at, list)) => {
                    let count = |s: Severity| list.iter().filter(|f| f.severity == s).count();
                    ui.label(format!(
                        "Před {} s • kritické {} • varování {} • informace {}",
                        at.elapsed().as_secs(),
                        count(Severity::Critical),
                        count(Severity::Warning),
                        count(Severity::Info)
                    ));
                }
                None => {
                    ui.label(self.detail_status("Probíhá kontrola…"));
                }
            }
            ui.label(
                RichText::new("Kontrola jen čte; rozsah závisí na oprávněních účtu.")
                    .color(p.muted),
            );
        });
        let Some((_, mut findings)) = findings else {
            return;
        };
        let total = findings.len();
        findings.retain(|f| {
            (!self.workspace.alerts_only || f.severity != Severity::Info)
                && matches_filter(
                    &self.filters[HEALTH],
                    &[&f.title, &f.detail, &f.recommendation],
                )
        });
        if !findings
            .iter()
            .any(|f| self.selected_finding.as_ref() == Some(&f.title))
        {
            self.selected_finding = findings.first().map(|f| f.title.clone());
        }
        self.split(
            ui,
            "health_split",
            |app, ui| {
                panel_frame(p).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    if total == 0 {
                        ui.label("Bez nálezů: žádné kontrolované pravidlo nehlásí problém.");
                    }
                    let selected = findings
                        .iter()
                        .position(|f| app.selected_finding.as_ref() == Some(&f.title));
                    if let Some(i) = data_table(
                        ui,
                        "findings",
                        &["ZÁVAŽNOST", "NÁLEZ"],
                        &[Some(110.0), None],
                        findings.len(),
                        selected,
                        None,
                        |ui, row, col| {
                            let f = &findings[row];
                            if col == 0 {
                                ui.label(
                                    emphasis(f.severity.label()).color(p.severity(f.severity)),
                                );
                            } else {
                                cell(ui, &f.title);
                            }
                        },
                    ) {
                        app.selected_finding = Some(findings[i].title.clone());
                    }
                });
            },
            |app, ui| {
                let Some(finding) = findings
                    .iter()
                    .find(|f| app.selected_finding.as_ref() == Some(&f.title))
                    .cloned()
                else {
                    empty_detail(ui, p, "Vyberte nález v seznamu.");
                    return;
                };
                app.detail_pane(
                    ui,
                    p,
                    "finding_detail",
                    |_, ui| {
                        ui.label(
                            RichText::new(finding.severity.label())
                                .strong()
                                .color(p.severity(finding.severity)),
                        );
                        ui.heading(safe_text(&finding.title));
                    },
                    |app, ui| {
                        ui.label(safe_text(&finding.detail));
                        ui.add_space(8.0);
                        ui.label(emphasis("Doporučení"));
                        ui.label(safe_text(&finding.recommendation));
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Spojení a zámky").clicked() {
                                app.open_thread(None, false);
                            }
                            if ui.button("Proměnné").clicked() {
                                app.page = VARIABLES;
                            }
                            if ui.button("Databáze").clicked() {
                                app.page = DATABASES;
                            }
                            if ui.button("Kopírovat nález").clicked() {
                                ui.ctx().copy_text(format!(
                                    "{}\n{}\n{}",
                                    safe_text(&finding.title),
                                    safe_text(&finding.detail),
                                    safe_text(&finding.recommendation)
                                ));
                            }
                        });
                    },
                );
            },
        );
    }
    /// Loads what the service page and the variables page need from the host, one
    /// request at a time (the host worker runs a single command).
    fn host_autoload(&mut self) {
        if self.workspace.refresh_host_after_busy
            && self.page == SERVICE
            && !self.session.host_busy()
        {
            self.refresh_page();
        }
        if self.session.host.is_none()
            || self.session.host_busy()
            || self.session.host_error.is_some()
        {
            return;
        }
        let datadir = self
            .session
            .snapshot
            .as_ref()
            .map(|s| s.datadir.clone())
            .unwrap_or_default();
        if self.page == SERVICE {
            if self.session.host_status.is_none() {
                self.session.host_request(HostRequest::Status { datadir });
            } else if self.session.host_config.is_none() {
                self.session.host_request(HostRequest::ReadConfig);
            } else if self.session.host_logs.is_none() {
                let source = self.log_source();
                self.session.host_request(HostRequest::Logs {
                    source,
                    lines: self.log_lines,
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
    fn log_source(&self) -> LogSource {
        let file = self
            .session
            .snapshot
            .as_ref()
            .map(|s| s.log_error.clone())
            .filter(|f| f.starts_with('/') || std::path::Path::new(f).is_absolute());
        match file {
            Some(file) if self.log_from_file => LogSource::File(file),
            _ => LogSource::Journal,
        }
    }
    fn log_visible(&self, line: &str) -> bool {
        let level = match self.log_level {
            1 => line.contains("[ERROR]") || line.contains("ERROR"),
            2 => line.contains("[ERROR]") || line.contains("[Warning]") || line.contains("ERROR"),
            _ => true,
        };
        level && matches_filter(&self.filters[SERVICE], &[line])
    }
    fn service_page(&mut self, ui: &mut egui::Ui, p: Palette) {
        let host = self.session.profile.as_ref().map(|p| p.host.clone());
        let demo = self.session.snapshot.as_ref().is_some_and(|s| s.demo);
        if self.session.host.is_none() {
            panel_frame(p).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.heading("Přístup k serveru není nastavený");
                #[cfg(windows)]
                ui.label("V profilu zvolte místní správu služby Windows nebo SSH s klíčem pro Linux.");
                #[cfg(unix)]
                ui.label("Pro spouštění a zastavení služby, logy a trvalou konfiguraci nastavte v profilu přístup k serveru: lokálně (Harbor běží na stejném stroji) nebo přes SSH s klíčem.");
                #[cfg(unix)]
                ui.label(RichText::new("Administrativní příkazy potřebují práva správce: sudo bez hesla pro vybrané příkazy, nebo pkexec s jedním ověřením do odpojení či hodiny nečinnosti (jen lokálně).").color(p.muted));
                if ui.button("Nastavit v Připojení →").clicked() {
                    if let Some(profile) = self.session.profile.clone() {
                        self.load_profile(profile);
                    }
                    self.workspace.host_tab = true;
                    self.page = CONNECTION;
                }
            });
            return;
        }
        let busy = self.session.host_busy();
        let running = self.session.host_status.as_ref().map(|s| s.running());
        toolbar(ui, |ui| {
            if ui
                .add_enabled(!busy, egui::Button::new("Obnovit stav"))
                .clicked()
            {
                self.session.host_status = None;
                self.session.host_logs = None;
                self.session.host_config = None;
                self.session.host_error = None;
            }
            if ui
                .add_enabled(
                    !busy && self.can_start_service() && running == Some(false),
                    p.action("Spustit"),
                )
                .on_disabled_hover_text("Obnovte stav služby. Spuštění vyžaduje čerstvé potvrzení zastavené služby a profil povolující zápis.")
                .clicked()
            {
                self.ask = Some(Ask::Service(ServiceAction::Start));
            }
            if ui
                .add_enabled(
                    !busy && self.can_write() && running == Some(true),
                    p.danger("Restartovat…"),
                )
                .clicked()
            {
                self.ask_text.clear();
                self.ask = Some(Ask::Service(ServiceAction::Restart));
            }
            if ui
                .add_enabled(
                    !busy && self.can_write() && running == Some(true),
                    p.danger("Zastavit…"),
                )
                .clicked()
            {
                self.ask_text.clear();
                self.ask = Some(Ask::Service(ServiceAction::Stop));
            }
            if busy {
                ui.spinner();
                ui.label("Provádím příkaz na serveru…");
            }
            ui.label(
                RichText::new(if demo {
                    "DEMO • simulovaný hostitel".to_string()
                } else {
                    host.as_ref()
                        .map(|h| safe_text(&h.label()))
                        .unwrap_or_default()
                })
                .color(p.muted),
            );
        });
        if let Some(error) = self.session.host_error.clone() {
            if banner(ui, p, Severity::Critical, &error, Some("Zkusit znovu")) {
                self.session.host_error = None;
            }
        }
        if let Some(message) = self.session.host_message.clone() {
            if banner(ui, p, Severity::Info, &message, Some("Zavřít")) {
                self.session.host_message = None;
            }
        }
        self.split(
            ui,
            "service_split",
            |app, ui| {
                panel_frame(p).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    egui::ScrollArea::vertical().id_salt("service_left").auto_shrink([false, false]).show(ui, |ui| {
                        ui.heading("Služba");
                        match &app.session.host_status {
                            None => {
                                ui.label("Zjišťuji stav…");
                            }
                            Some(status) => {
                                let color = if status.running() {
                                    p.accent
                                } else {
                                    p.severity(Severity::Critical)
                                };
                                ui.label(
                                    RichText::new(format!(
                                        "● {} ({})",
                                        if status.running() { "běží" } else { "neběží" },
                                        safe_text(&status.sub)
                                    ))
                                    .strong()
                                    .color(color),
                                );
                                detail_grid(ui,"service_status").show(ui, |ui| {
                                    let mut row = |label: &str, value: String| {
                                        ui.label(RichText::new(label).color(p.muted));
                                        ui.label(value);
                                        ui.end_row();
                                    };
                                    row("Jednotka", safe_text(&status.unit));
                                    row("Popis", safe_text(&status.description));
                                    row("PID", if status.pid > 0 { status.pid.to_string() } else { "—".into() });
                                    row("Běží od", safe_text(&status.since));
                                    row("Po startu systému", if status.enabled == "enabled" { "spouští se".into() } else { safe_text(&status.enabled) });
                                });
                                if let Some(disk) = &status.disk {
                                    ui.add_space(8.0);
                                    ui.strong(format!("Disk s daty ({})", safe_text(&disk.mount)));
                                    let used = disk.used_percent();
                                    let fraction = used as f32 / 100.0;
                                    ui.label(format!("Obsazeno {used} % • volno {}",human_bytes(disk.available_kib * 1024)));
                                    let bar = egui::ProgressBar::new(fraction)
                                        .desired_width(ui.available_width().min(420.0));
                                    ui.add(if used >= 85 {
                                        bar.fill(p.severity(Severity::Critical))
                                    } else {
                                        bar
                                    });
                                    if used >= 85 {
                                        ui.label(RichText::new("Disk je téměř plný: zvažte smazání starých binlogů, záloh nebo zvětšení disku.").color(p.warn));
                                    }
                                }
                            }
                        }
                        ui.add_space(12.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.heading("Konfigurace Harboru");
                            ui.label(RichText::new("klepnutím na řádek volbu odeberete").color(p.muted));
                        });
                        match app.session.host_config.clone() {
                            None => {
                                ui.label("Načítám…");
                            }
                            Some(config) => {
                                ui.label(RichText::new(safe_text(&config.path)).monospace().color(p.muted));
                                if config.entries.is_empty() {
                                    ui.label("Harbor zatím nic neuložil. Hodnotu uložíte na obrazovce Proměnné → Uložit do konfigurace.");
                                }
                                let entries = config.entries.clone();
                                if let Some(i) = data_table(ui, "harbor_config", &["VOLBA", "HODNOTA"], &[Some(220.0), None], entries.len(), None, Some(240.0), |ui, row, col| {
                                    let (name, value) = &entries[row];
                                    cell(ui, if col == 0 { name } else { value });
                                }) {
                                    let mut rest = entries.clone();
                                    rest.remove(i);
                                    app.ask = Some(Ask::WriteConfig(rest));
                                }
                                ui.label(RichText::new("Změny se projeví po restartu serveru. Předchozí verze souboru zůstává jako záloha .bak.").small().color(p.muted));
                                egui::CollapsingHeader::new("Obsah souboru").id_salt("cnf_raw").show(ui, |ui| {
                                    ui.monospace(safe_text(&config.raw));
                                });
                            }
                        }
                    });
                });
            },
            |app, ui| {
                panel_frame(p).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    ui.horizontal_wrapped(|ui| {
                        ui.heading("Log");
                        let has_file = app.session.snapshot.as_ref().is_some_and(|s| s.log_error.starts_with('/') || std::path::Path::new(&s.log_error).is_absolute());
                        let before = (app.log_from_file, app.log_lines);
                        ui.radio_value(&mut app.log_from_file, false, if cfg!(windows) && app.session.profile.as_ref().is_some_and(|p|p.host.access==HostAccess::Local) {"Události Windows"} else {"journal"});
                        ui.add_enabled_ui(has_file, |ui| {
                            ui.radio_value(&mut app.log_from_file, true, "error log");
                        });
                        egui::ComboBox::from_id_salt("log_lines")
                            .selected_text(format!("{} řádků", app.log_lines))
                            .show_ui(ui, |ui| {
                                for n in [100, 300, 1000, 3000] {
                                    ui.selectable_value(&mut app.log_lines, n, format!("{n} řádků"));
                                }
                            });
                        if before != (app.log_from_file, app.log_lines) || ui.button("Načíst").clicked() {
                            app.session.host_logs = None;
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        search(ui, &mut app.filters[SERVICE]);
                        ui.radio_value(&mut app.log_level, 0, "vše");
                        ui.radio_value(&mut app.log_level, 2, "varování a chyby");
                        ui.radio_value(&mut app.log_level, 1, "jen chyby");
                    });
                    ui.separator();
                    let Some(lines) = app.session.host_logs.clone() else {
                        ui.label("Načítám log…");
                        return;
                    };
                    let visible: Vec<&String> = lines.iter().filter(|l| app.log_visible(l)).collect();
                    ui.label(RichText::new(format!("{} z {} řádků • nejnovější dole", visible.len(), lines.len())).small().color(p.muted));
                    egui::ScrollArea::both()
                        .id_salt("log_lines")
                        .auto_shrink([false, false])
                        .stick_to_bottom(true)
                        .show_rows(ui, 18.0, visible.len(), |ui, range| {
                            for line in &visible[range] {
                                let text = RichText::new(safe_text(line)).monospace();
                                // One line per entry (fixed row height); long lines scroll sideways.
                                ui.add(
                                    egui::Label::new(if line.contains("ERROR") {
                                        text.color(p.severity(Severity::Critical))
                                    } else if line.contains("[Warning]") {
                                        text.color(p.warn)
                                    } else {
                                        text
                                    })
                                    .extend(),
                                );
                            }
                        });
                });
            },
        );
    }
    fn config_window(&mut self, ctx: &egui::Context) {
        let Some(name) = self.config_variable.clone() else {
            return;
        };
        let mut open = true;
        let p = Palette::new(self.theme);
        let mut review = None;
        centered_window("Uložit do konfigurace", ctx).open(&mut open).show(ctx, |ui| {
            ui.label(format!("Volba {} v souboru {}", safe_text(&name), host::HARBOR_CONFIG_FILE));
            field(ui, "Hodnota (velikosti lze s příponou K/M/G)", &mut self.config_value, false);
            ui.label(RichText::new("Uloží se do vlastního souboru Harboru, ostatní konfigurace se nemění. Server hodnotu ověří nanečisto; projeví se po restartu.").small().color(p.muted));
            if ui.button("Zkontrolovat…").clicked() {
                review = Some(name.clone());
            }
        });
        if let Some(name) = review {
            match self.config_change(&name, &self.config_value.clone()) {
                Ok(entries) => {
                    self.ask = Some(Ask::WriteConfig(entries));
                    self.config_variable = None;
                }
                Err(error) => self.message = error.to_string(),
            }
        }
        if !open {
            self.config_variable = None;
        }
    }
    /// Harbor's option file with `name = value` set (validated against the server's
    /// metadata for the variable).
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
    /// Open transactions and lock waits (Aktivní spojení → Transakce a zámky).
    fn locks_view(&mut self, ui: &mut egui::Ui, p: Palette) {
        let Some(report) = self.session.locks.clone() else {
            ui.label(self.detail_status("Načítám transakce a zámky…"));
            return;
        };
        for note in &report.notes {
            banner(ui, p, Severity::Info, note, None);
        }
        if report.waits.is_empty()
            && report.metadata_waits.is_empty()
            && report.notes.is_empty()
            && !self.session.stale
        {
            ui.label(emphasis("V posledním měření nikdo nečeká na zámek.").color(p.good));
        } else if !report.waits.is_empty() {
            banner(
                ui,
                p,
                Severity::Warning,
                &format!(
                    "Čeká na zámek: {}. Kořenové blokující spojení: {}. Ukončení spojení vrátí jeho transakci zpět a uvolní zámky.",
                    report.waits.len(),
                    report
                        .root_blockers
                        .iter()
                        .map(|t| format!("#{t}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                None,
            );
        }
        if !report.metadata_waits.is_empty() {
            banner(
                ui,
                p,
                Severity::Warning,
                &format!(
                    "{} spojení čeká na zámek metadat (typicky ALTER TABLE za dlouhou transakcí): {}",
                    report.metadata_waits.len(),
                    report
                        .metadata_waits
                        .iter()
                        .map(|w| format!("#{} ({} s)", w.thread, w.seconds))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                None,
            );
        }
        let mut transactions = report.transactions.clone();
        transactions.retain(|t| {
            matches_filter(
                &self.filters[PROCESSES],
                &[
                    &format!("#{}", t.thread),
                    &t.user,
                    &t.database,
                    &t.host,
                    &t.query,
                    &t.state,
                ],
            )
        });
        transactions.sort_by_key(|t| {
            (
                !report.root_blockers.contains(&t.thread),
                std::cmp::Reverse(t.seconds),
            )
        });
        self.split(
            ui,
            "locks_split",
            |app, ui| {
                panel_frame(p).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    ui.label(
                        RichText::new(format!(
                            "{} otevřených transakcí InnoDB",
                            transactions.len()
                        ))
                        .color(p.muted),
                    );
                    let selected = transactions
                        .iter()
                        .position(|t| app.selected_trx == Some(t.thread));
                    if let Some(i) = data_table(
                        ui,
                        "transactions",
                        &["SPOJENÍ", "UŽIVATEL", "STAV", "TRVÁ", "ZAMČENO", "DOTAZ"],
                        &[
                            Some(72.0),
                            Some(110.0),
                            Some(90.0),
                            Some(64.0),
                            Some(72.0),
                            None,
                        ],
                        transactions.len(),
                        selected,
                        None,
                        |ui, row, col| {
                            let t = &transactions[row];
                            let blocker = report.root_blockers.contains(&t.thread);
                            match col {
                                0 => {
                                    let text = RichText::new(format!("#{}", t.thread));
                                    ui.label(if blocker {
                                        text.strong().color(p.severity(Severity::Critical))
                                    } else {
                                        text
                                    });
                                }
                                1 => cell(ui, &t.user),
                                2 => cell(ui, if t.idle() { "nečinná" } else { &t.state }),
                                3 => cell(ui, &format!("{} s", t.seconds)),
                                4 => cell(ui, &t.rows_locked.to_string()),
                                _ => cell(ui, &t.query),
                            }
                        },
                    ) {
                        app.selected_trx = Some(transactions[i].thread);
                    }
                });
            },
            |app, ui| {
                let Some(t) = transactions
                    .iter()
                    .find(|t| app.selected_trx == Some(t.thread))
                    .cloned()
                else {
                    if let Some(id) = app.selected_trx {
                        panel_frame(p).show(ui, |ui| {
                            ui.heading(format!("Spojení #{id}"));
                            ui.label(
                                "Transakce není ve výběru. Mohla již skončit nebo chybí oprávnění.",
                            );
                            if ui.button("Přejít na spojení").clicked() {
                                app.open_thread(Some(id), false);
                            }
                        });
                    } else {
                        empty_detail(ui, p, "Vyberte transakci v seznamu.");
                    }
                    return;
                };
                let process = app.session.snapshot.as_ref().and_then(|s| {
                    s.processes
                        .iter()
                        .find(|x| {
                            x.id == t.thread
                                && x.id != s.source
                                && x.user == t.user
                                && x.host == t.host
                        })
                        .cloned()
                });
                let blocks: Vec<LockWait> = report
                    .waits
                    .iter()
                    .filter(|w| w.blocking_thread == t.thread)
                    .cloned()
                    .collect();
                let waits_for: Vec<LockWait> = report
                    .waits
                    .iter()
                    .filter(|w| w.waiting_thread == t.thread)
                    .cloned()
                    .collect();
                app.detail_pane(
                    ui,
                    p,
                    "transaction_detail",
                    |app, ui| {
                        ui.heading(format!("Transakce spojení #{}", t.thread));
                        if ui.button("Detail spojení").clicked() {
                            app.open_thread(Some(t.thread), false);
                        }
                        if let Some(process) = &process {
                            if ui
                                .add_enabled(
                                    app.can_write()
                                        && process.running_query()
                                        && process.query_id != 0
                                        && t.query == process.query,
                                    p.danger("Ukončit dotaz…"),
                                )
                                .clicked()
                            {
                                app.confirm(Change::KillQuery {
                                    target: process.clone(),
                                });
                            }
                            if ui
                                .add_enabled(app.can_write(), p.danger("Ukončit spojení…"))
                                .clicked()
                            {
                                app.confirm(Change::KillConnection {
                                    target: process.clone(),
                                });
                            }
                        }
                    },
                    |app, ui| {
                        detail_grid(ui, "trx").show(ui, |ui| {
                            let mut row = |label: &str, value: String| {
                                ui.label(RichText::new(label).color(p.muted));
                                ui.label(value);
                                ui.end_row();
                            };
                            row(
                                "Účet",
                                format!("{}@{}", safe_text(&t.user), safe_text(&t.host)),
                            );
                            row("Databáze", safe_text(&t.database));
                            row(
                                "Stav",
                                format!(
                                    "{} • {}",
                                    safe_text(&t.state),
                                    if t.idle() {
                                        "relace nic nedělá (transakce zůstala otevřená)"
                                    } else {
                                        "pracuje"
                                    }
                                ),
                            );
                            row("Trvá", format!("{} s", t.seconds));
                            row(
                                "Řádky",
                                format!(
                                    "zamčeno {} • změněno {} • tabulek {}",
                                    t.rows_locked, t.rows_modified, t.tables_locked
                                ),
                            );
                            row("Izolace", safe_text(&t.isolation));
                        });
                        if !t.query.is_empty() {
                            ui.monospace(safe_text(&t.query));
                        }
                        if !blocks.is_empty() {
                            ui.add_space(8.0);
                            ui.strong(format!("Blokuje {} dotazů", blocks.len()));
                            for w in &blocks {
                                if ui
                                    .link(format!("Otevřít čekající #{} →", w.waiting_thread))
                                    .clicked()
                                {
                                    app.open_thread(Some(w.waiting_thread), true);
                                }
                                ui.label(format!(
                                    "#{} čeká {} s na {} ({}): {}",
                                    w.waiting_thread,
                                    w.waiting_seconds,
                                    safe_text(&w.lock_table),
                                    safe_text(&w.lock_mode),
                                    safe_text(&w.waiting_query)
                                ));
                            }
                        }
                        for w in &waits_for {
                            if ui
                                .link(format!("Otevřít blokující #{} →", w.blocking_thread))
                                .clicked()
                            {
                                app.open_thread(Some(w.blocking_thread), true);
                            }
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(format!(
                                    "Čeká {} s na zámek {} drženým spojením #{}",
                                    w.waiting_seconds,
                                    safe_text(&w.lock_table),
                                    w.blocking_thread
                                ))
                                .color(p.warn),
                            );
                        }
                    },
                );
            },
        );
    }
    fn performance_page(&mut self, ui: &mut egui::Ui, p: Palette) {
        let performance = self.session.performance.clone();
        toolbar(ui, |ui| {
            search(ui, &mut self.filters[PERFORMANCE]);
            if ui.button("Načíst znovu").clicked() {
                self.session.request(Operation::Performance);
                self.session.host_slow_log = None;
            }
            if let Some(perf) = &performance {
                if !perf.slow_query_log
                    && !perf.performance_schema
                    && ui
                        .add_enabled(
                            self.can_write(),
                            egui::Button::new("Zapnout log pomalých dotazů…"),
                        )
                        .clicked()
                {
                    if let Some(variable) = self
                        .session
                        .variables
                        .as_ref()
                        .and_then(|v| v.iter().find(|v| v.name == "slow_query_log"))
                        .cloned()
                    {
                        self.confirm(Change::SetGlobal {
                            variable,
                            value: "ON".into(),
                        });
                    } else {
                        self.session.request(Operation::Variables);
                        self.message = "Načítám proměnné serveru; akci zopakujte.".into();
                    }
                }
                if perf.performance_schema
                    && ui
                        .add_enabled(self.can_write(), p.danger("Vynulovat statistiky…"))
                        .clicked()
                {
                    self.confirm(Change::ResetStatementStats);
                }
                ui.label(
                    RichText::new(match &perf.source {
                        Some(StatsSource::PerformanceSchema) => {
                            "zdroj: performance_schema".to_string()
                        }
                        Some(StatsSource::SlowLogTable) => format!(
                            "zdroj: mysql.slow_log (long_query_time {} s)",
                            perf.long_query_time
                        ),
                        Some(StatsSource::SlowLogFile(file)) => format!(
                            "zdroj: soubor {} (long_query_time {} s)",
                            safe_text(file),
                            perf.long_query_time
                        ),
                        _ => "statistiky se nesbírají".into(),
                    })
                    .color(p.muted),
                );
            }
        });
        let Some(perf) = performance else {
            ui.label(self.detail_status("Načítám statistiky dotazů…"));
            return;
        };
        let mut statements = match &perf.source {
            Some(StatsSource::SlowLogFile(_)) => match &self.session.host_slow_log {
                Some(stats) => stats.clone(),
                None => {
                    if self.session.host.is_none() {
                        banner(ui, p, Severity::Info, "Log pomalých dotazů se zapisuje do souboru na serveru. Pro jeho čtení nastavte v profilu přístup k serveru, nebo přepněte log_output na TABLE (Proměnné).", None);
                    } else if let Some(error) = &self.session.host_error {
                        banner(ui, p, Severity::Critical, error, None);
                    } else {
                        ui.label("Čtu log pomalých dotazů ze serveru…");
                    }
                    Vec::new()
                }
            },
            _ => perf.statements.clone(),
        };
        statements.retain(|s| {
            matches_filter(
                &self.filters[PERFORMANCE],
                &[&s.query, &s.schema, s.sample.as_deref().unwrap_or("")],
            )
        });
        if perf.source == Some(StatsSource::Off) {
            banner(ui, p, Severity::Info, "Server nesbírá statistiky dotazů. Zapněte log pomalých dotazů (platí do restartu), nebo trvale performance_schema = ON v konfiguraci (Proměnné → Uložit do konfigurace, pak restart).", None);
            return;
        }
        self.split(
            ui,
            "performance_split",
            |app, ui| {
                panel_frame(p).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    ui.label(RichText::new(format!("{} tvarů dotazů, seřazeno podle celkového času", statements.len())).color(p.muted));
                    let selected = statements.iter().position(|s| app.stat_selected(s));
                    if let Some(i) = data_table(
                        ui,
                        "statements",
                        &["CELKEM", "POČET", "PRŮMĚR", "SCHÉMA", "DOTAZ"],
                        &[Some(80.0), Some(70.0), Some(80.0),Some(110.), None],
                        statements.len(),
                        selected,
                        None,
                        |ui, row, col| {
                            let s = &statements[row];
                            match col {
                                0 => cell(ui, &format!("{:.1} s", s.total_seconds)),
                                1 => cell(ui, &s.count.to_string()),
                                2 => cell(ui, &format!("{:.0} ms", s.average_ms())),
                                3 => cell(ui,&s.schema),
                                _ => cell(ui, &s.query),
                            }
                        },
                    ) {
                        app.selected_stat = Some((statements[i].schema.clone(),statements[i].query.clone()));
                    }
                });
            },
            |app, ui| {
                let Some(stat) = statements.iter().find(|s| app.stat_selected(s)).cloned() else {
                    empty_detail(ui, p, "Vyberte dotaz v seznamu.");
                    return;
                };
                app.detail_pane(
                    ui,
                    p,
                    "statement_detail",
                    |app, ui| {
                        ui.heading("Dotaz");
                        let explainable = stat.sample.as_deref().is_some_and(|s| {
                            matches!(console_statement(s), Ok((_, ConsoleKind::Read)))
                        });
                        if ui
                            .add_enabled(explainable, egui::Button::new("EXPLAIN vzorku v konzoli"))
                            .on_disabled_hover_text("Vzorek je k dispozici jen ze slow logu a jen pro čtecí dotazy.")
                            .clicked()
                        {
                            app.open_sql(stat.schema.clone(),format!("EXPLAIN {}",stat.sample.clone().unwrap_or_default()));
                        }
                    },
                    |_, ui| {
                        ui.monospace(safe_text(&stat.query));
                        ui.add_space(6.0);
                        detail_grid(ui,"stat").show(ui, |ui| {
                            let mut row = |label: &str, value: String| {
                                ui.label(RichText::new(label).color(p.muted));
                                ui.label(value);
                                ui.end_row();
                            };
                            row("Schéma", safe_text(&stat.schema));
                            row("Spuštění", stat.count.to_string());
                            row("Celkem", format!("{:.2} s", stat.total_seconds));
                            row("Průměr / maximum", format!("{:.1} ms / {:.2} s", stat.average_ms(), stat.max_seconds));
                            row("Řádky prohledané / vrácené", format!("{} / {}", stat.rows_examined, stat.rows_sent));
                            if stat.no_index > 0 {
                                row("Bez indexu", format!("{}×", stat.no_index));
                            }
                            row("Naposledy", safe_text(&stat.last_seen));
                        });
                        if stat.rows_examined > stat.rows_sent.max(1) * 100 {
                            ui.label(RichText::new("Dotaz prohledá stokrát víc řádků, než vrací: nejspíš mu chybí vhodný index.").color(p.warn));
                        }
                        if let Some(sample) = &stat.sample {
                            ui.add_space(6.0);
                            ui.strong("Nejpomalejší spuštění");
                            ui.monospace(safe_text(sample));
                        }
                    },
                );
            },
        );
    }
    fn stat_selected(&self, stat: &StatementStat) -> bool {
        self.selected_stat
            .as_ref()
            .is_some_and(|(schema, query)| schema == &stat.schema && query == &stat.query)
    }
    fn replication_page(&mut self, ui: &mut egui::Ui, p: Palette) {
        toolbar(ui, |ui| {
            search(ui, &mut self.filters[REPLICATION]);
            if let Some(key) = self.incident_channel.as_deref() {
                let label = if key.is_empty() {
                    "výchozí".to_owned()
                } else {
                    safe_text(key)
                };
                if ui.button(format!("Kanál: {label}  ×")).clicked() {
                    self.incident_channel = None;
                }
            }
            if ui.button("Načíst znovu").clicked() {
                self.session.request(Operation::Replication);
            }
        });
        let Some(r) = self.session.replication.clone() else {
            ui.label(self.detail_status("Načítám stav replikace…"));
            return;
        };
        for note in &r.notes {
            banner(ui, p, Severity::Info, note, None);
        }
        egui::ScrollArea::vertical().id_salt("replication").auto_shrink([false, false]).show(ui, |ui| {
            card(ui, p, |ui| {
                ui.set_min_width(ui.available_width());
                ui.heading("Tento server");
                detail_grid(ui,"repl_server").show(ui, |ui| {
                    let mut row = |label: &str, value: String| {
                        ui.label(RichText::new(label).color(p.muted));
                        ui.label(value);
                        ui.end_row();
                    };
                    row("server_id", r.server_id.to_string());
                    row("Jen pro čtení (read_only)", if r.read_only { "ano".into() } else { "ne".into() });
                    row("Binární log", if r.log_bin { format!("zapnutý • {}", safe_text(&r.binlog_format)) } else { "vypnutý".into() });
                    row("GTID binlog", safe_text(&r.gtid_binlog_pos));
                    row("GTID repliky", safe_text(&r.gtid_slave_pos));
                    if !r.replicas.is_empty() {
                        row("Připojené repliky", safe_text(&r.replicas.join(", ")));
                    }
                });
            });
            card(ui, p, |ui| {
                ui.set_min_width(ui.available_width());
                ui.heading("Replikace z jiného serveru");
                if r.channels.is_empty() && r.notes.iter().any(|n|n.contains("SLAVE MONITOR")) {
                    ui.colored_label(p.warn,"Stav kanálů nelze potvrdit. Ověřte oprávnění REPLICA / SLAVE MONITOR.");
                } else if r.channels.is_empty() {
                    ui.label("Server není replikou (žádné replikační spojení).");
                } else if self.incident_channel.as_ref().is_some_and(|key|!r.channels.iter().any(|c|&c.name==key)) {
                    ui.label("Kanál z události již není ve výsledku.");
                }
                for channel in &r.channels {
                    if self.incident_channel.as_ref().is_some_and(|key|key!=&channel.name) || !matches_filter(&self.filters[REPLICATION],&[&channel.label(),&channel.master,&channel.state]) {continue;}
                    ui.horizontal_wrapped(|ui| {
                        let ok = channel.healthy();
                        ui.label(
                            RichText::new(format!("● {}", if ok { "běží" } else { "NEBĚŽÍ" }))
                                .strong()
                                .color(if ok { p.accent } else { p.severity(Severity::Critical) }),
                        );
                        ui.strong(format!("Spojení {} z {}", safe_text(&channel.label()), safe_text(&channel.master)));
                        if ui.add_enabled(self.can_write(),egui::Button::new("Spustit")).clicked() {
                            self.confirm(Change::ReplicaControl { connection: channel.name.clone(), start: true });
                        }
                        if ui.add_enabled(self.can_write(),p.danger("Zastavit…")).clicked() {
                            self.confirm(Change::ReplicaControl { connection: channel.name.clone(), start: false });
                        }
                    });
                    ui.label(format!(
                        "IO {} • SQL {} • zpoždění {} • GTID {} ({})",
                        safe_text(&channel.io_running),
                        safe_text(&channel.sql_running),
                        channel.seconds_behind.map(|s| format!("{s} s")).unwrap_or_else(|| "—".into()),
                        safe_text(&channel.gtid_io_pos),
                        safe_text(&channel.using_gtid)
                    ));
                    ui.label(RichText::new(safe_text(&channel.state)).color(p.muted));
                    for error in [&channel.last_io_error, &channel.last_sql_error] {
                        if !error.is_empty() {
                            ui.label(RichText::new(safe_text(error)).color(p.severity(Severity::Critical)));
                        }
                    }
                    ui.separator();
                }
            });
            if let Some(g) = &r.galera {
                card(ui, p, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.heading(format!("Galera • {}", safe_text(&g.cluster_name)));
                    ui.label(format!(
                        "Uzel {} • {} • cluster {} ({} uzlů) • připraven {} • flow control {:.1} % • fronta {:.2}",
                        safe_text(&g.node_name),
                        safe_text(&g.local_state),
                        safe_text(&g.cluster_status),
                        g.cluster_size,
                        if g.ready { "ano" } else { "NE" },
                        g.flow_control_paused * 100.0,
                        g.recv_queue_avg
                    ));
                });
            }
            card(ui, p, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.heading("Binární logy");
                    let selected = self.selected_binlog.clone().filter(|b| r.binlogs.iter().any(|l| &l.name == b && matches_filter(&self.filters[REPLICATION], &[b])));
                    if ui
                        .add_enabled(self.can_write() && selected.is_some(), p.danger("Smazat starší než vybraný…"))
                        .clicked()
                    {
                        if let Some(to) = selected {
                            self.confirm(Change::PurgeBinlogs { to });
                        }
                    }
                });
                if !r.log_bin {
                    ui.label("Binární log je vypnutý.");
                    return;
                }
                ui.label(format!(
                    "{} souborů • celkem {} • automatické mazání {}",
                    r.binlogs.len(),
                    human_bytes(r.binlog_bytes()),
                    if r.expire_seconds > 0.0 { format!("po {:.1} dnech", r.expire_seconds / 86_400.0) } else { "VYPNUTÉ".into() }
                ));
                let logs:Vec<_> = r.binlogs.iter().filter(|l|matches_filter(&self.filters[REPLICATION], &[&l.name])).collect();
                let selected = logs.iter().position(|l| self.selected_binlog.as_ref() == Some(&l.name));
                if let Some(i) = data_table(ui, "binlogs", &["SOUBOR", "VELIKOST"], &[Some(240.0), None], logs.len(), selected, Some(260.0), |ui, row, col| {
                    let l = &logs[row];
                    cell(ui, &if col == 0 { l.name.clone() } else { human_bytes(l.bytes) });
                }) {
                    self.selected_binlog = Some(logs[i].name.clone());
                }
            });
        });
    }
    fn open_sql(&mut self, database: String, statement: String) {
        if !matches!(self.console_sql.trim(), "" | "SELECT")
            && self.workspace.previous_sql.is_none()
        {
            self.workspace.previous_sql = Some((self.console_db.clone(), self.console_sql.clone()));
        }
        self.console_db = database;
        self.console_sql = statement;
        self.page = CONSOLE;
    }
    fn console_page(&mut self, ui: &mut egui::Ui, p: Palette) {
        let databases: Vec<String> = self
            .session
            .snapshot
            .as_ref()
            .map(|s| s.databases.iter().map(|d| d.name.clone()).collect())
            .unwrap_or_default();
        let running = self.session.console.as_ref().is_some_and(|c| c.running());
        let ready =
            !running && !self.session.stale && !self.restoring() && self.session.snapshot.is_some();
        let mut run = !self.dialog_open()
            && ready
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
        toolbar(ui, |ui| {
            egui::ComboBox::from_id_salt("console_db")
                .selected_text(if self.console_db.is_empty() {
                    "(bez databáze)".to_string()
                } else {
                    safe_text(&self.console_db)
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.console_db, String::new(), "(bez databáze)");
                    for db in &databases {
                        ui.selectable_value(&mut self.console_db, db.clone(), safe_text(db));
                    }
                });
            if ui
                .add_enabled(ready, p.action("Spustit   Ctrl+Enter"))
                .clicked()
            {
                run = true;
            }
            if running
                && ui
                    .add_enabled(running, egui::Button::new("■ Zrušit"))
                    .clicked()
            {
                if let Some(job) = &self.session.console {
                    job.cancel();
                }
            }
            let history = self.session.console_history.clone();
            if self.workspace.previous_sql.is_some() && ui.button("Vrátit rozepsaný SQL").clicked()
            {
                (self.console_db, self.console_sql) = self.workspace.previous_sql.take().unwrap();
            }
            egui::ComboBox::from_id_salt("console_history")
                .selected_text("Historie")
                .show_ui(ui, |ui| {
                    for sql in history.iter().rev() {
                        if ui
                            .selectable_label(
                                false,
                                safe_text(&sql.chars().take(80).collect::<String>()),
                            )
                            .clicked()
                        {
                            self.console_sql = sql.clone();
                        }
                    }
                });
            ui.label(
                RichText::new(if self.session.read_only() {
                    "profil jen pro čtení: zápisy zakázané"
                } else {
                    "READ ONLY · až 1 000 řádků · SELECT / WITH do 60 s"
                })
                .color(p.muted),
            );
        });
        egui::ScrollArea::vertical()
            .id_salt("sql-editor")
            .max_height((ui.available_height() * 0.36).clamp(88., 260.))
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.console_sql)
                        .code_editor()
                        .hint_text("SELECT … (jeden příkaz)")
                        .margin(12.)
                        .desired_rows(6)
                        .desired_width(f32::INFINITY),
                );
            });
        if run && !running {
            match self
                .session
                .console(&self.console_db, &self.console_sql, false)
            {
                Ok(ConsoleKind::Write) => {
                    self.ask_text.clear();
                    self.ask = Some(Ask::ConsoleWrite(
                        self.console_db.clone(),
                        self.console_sql.clone(),
                    ));
                }
                Ok(_) => {
                    self.write_submitted();
                    self.filters[CONSOLE].clear();
                    self.message.clear();
                }
                Err(error) => self.message = error.to_string(),
            }
        }
        ui.add_space(6.0);
        let Some(job) = self.session.console.clone() else {
            panel_frame(p).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.heading("Výsledek");
                ui.label(
                    "Připravte jeden příkaz a spusťte ho pomocí Ctrl+Enter. Do SQL nepatří hesla.",
                );
                ui.horizontal_wrapped(|ui| {
                    for (label, sql) in [
                        ("Verze serveru", "SELECT VERSION()"),
                        ("Databáze", "SHOW DATABASES"),
                        ("Stav spojení", "SHOW STATUS LIKE 'Threads%'"),
                    ] {
                        if ui.button(label).clicked() {
                            self.open_sql(self.console_db.clone(), sql.to_string());
                        }
                    }
                });
            });
            return;
        };
        panel_frame(p).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            match job.result() {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(format!("Běží {} s…", job.started.elapsed().as_secs()));
                    });
                }
                Some(Err(error)) => {
                    ui.label(
                        RichText::new(safe_text(&error)).color(p.severity(Severity::Critical)),
                    );
                }
                Some(Ok(result)) => {
                    if self.console_sql.trim().trim_end_matches(';')
                        != job.statement.trim().trim_end_matches(';')
                    {
                        ui.add(
                            egui::Label::new(
                                emphasis(format!(
                                    "Výsledek předchozího příkazu: {}",
                                    safe_text(&job.statement)
                                ))
                                .color(p.warn),
                            )
                            .truncate(),
                        );
                    }
                    let rows: Vec<_> = result
                        .rows
                        .iter()
                        .filter(|row| {
                            row.iter().any(|value| {
                                matches_filter(
                                    &self.filters[CONSOLE],
                                    &[value.as_deref().unwrap_or("NULL")],
                                )
                            })
                        })
                        .collect();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(match result.affected {
                            Some(n) => {
                                format!("Provedeno: {n} řádků změněno • {} ms", result.elapsed_ms)
                            }
                            None => format!(
                                "Řádky: {} z {}{} • {} ms",
                                rows.len(),
                                result.rows.len(),
                                if result.truncated {
                                    " (zobrazeno prvních 1000)"
                                } else {
                                    ""
                                },
                                result.elapsed_ms
                            ),
                        });
                        if result.affected.is_none() {
                            search(ui, &mut self.filters[CONSOLE]);
                            ui.label("Cesta CSV");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.console_export)
                                    .hint_text("výsledek.csv")
                                    .desired_width(190.0)
                                    .margin(egui::Margin::symmetric(8, 5)),
                            );
                            if ui.button("Uložit vše do CSV").clicked() {
                                self.message =
                                    match write_private(&self.console_export, &result.csv()) {
                                        Ok(path) => format!("Uloženo do {path}."),
                                        Err(error) => error,
                                    };
                            }
                        }
                    });
                    if !result.columns.is_empty() {
                        let widths: Vec<Option<f32>> = (0..result.columns.len())
                            .map(|i| {
                                if i + 1 == result.columns.len() {
                                    None
                                } else {
                                    Some(140.0)
                                }
                            })
                            .collect();
                        let headers: Vec<&str> =
                            result.columns.iter().map(String::as_str).collect();
                        egui::ScrollArea::horizontal()
                            .id_salt("console_result")
                            .show(ui, |ui| {
                                data_table(
                                    ui,
                                    "console_rows",
                                    &headers,
                                    &widths,
                                    rows.len(),
                                    None,
                                    None,
                                    |ui, row, col| match &rows[row][col] {
                                        Some(value) => {
                                            let text = safe_text(value);
                                            let res = ui
                                                .add(
                                                    egui::Label::new(&text)
                                                        .truncate()
                                                        .sense(egui::Sense::click()),
                                                )
                                                .on_hover_text(format!(
                                                    "{text}\nKliknutím zkopírujete hodnotu."
                                                ));
                                            if res.clicked() {
                                                ui.ctx().copy_text(value.clone());
                                                self.message = "Hodnota zkopírována.".into();
                                            }
                                        }
                                        None => {
                                            ui.label(
                                                RichText::new("NULL").italics().color(p.muted),
                                            );
                                        }
                                    },
                                );
                            });
                    }
                }
            }
        });
    }
    fn compare_page(&mut self, ui: &mut egui::Ui, p: Palette) {
        let current = self
            .session
            .profile
            .as_ref()
            .map(|p| p.id.clone())
            .unwrap_or_default();
        let targets: Vec<Profile> = self
            .settings
            .profiles
            .iter()
            .filter(|x| x.id != current)
            .cloned()
            .collect();
        let running = self.session.compare.as_ref().is_some_and(|c| c.running());
        toolbar(ui, |ui| {
            ui.label("Porovnat s:");
            let selected = targets.iter().find(|t| t.id == self.compare_target);
            egui::ComboBox::from_id_salt("compare_target")
                .selected_text(
                    selected
                        .map(|t| safe_text(&t.name))
                        .unwrap_or_else(|| "vyberte profil".into()),
                )
                .show_ui(ui, |ui| {
                    for target in &targets {
                        ui.selectable_value(
                            &mut self.compare_target,
                            target.id.clone(),
                            safe_text(&target.name),
                        );
                    }
                });
            let remembers = selected.is_some_and(|t| t.remember_password);
            ui.add(
                egui::TextEdit::singleline(&mut *self.compare_password)
                    .password(true)
                    .hint_text(if remembers {
                        "heslo (prázdné = uložené)"
                    } else {
                        "heslo"
                    })
                    .desired_width(170.0)
                    .margin(egui::Margin::symmetric(8, 5)),
            );
            ui.checkbox(&mut self.compare_areas.variables, "proměnné");
            ui.checkbox(&mut self.compare_areas.accounts, "účty");
            ui.checkbox(&mut self.compare_areas.schema, "schéma");
            if ui
                .add_enabled(
                    !running && selected.is_some() && self.session.snapshot.is_some(),
                    egui::Button::new("Porovnat"),
                )
                .clicked()
            {
                if let Some(target) = selected.cloned() {
                    let password = Secret(std::mem::take(&mut self.compare_password));
                    match self
                        .session
                        .compare_with(target, password, self.compare_areas)
                    {
                        Ok(()) => self.selected_diff = None,
                        Err(error) => self.message = error.to_string(),
                    }
                }
            }
        });
        if targets.is_empty() {
            banner(
                ui,
                p,
                Severity::Info,
                "Pro porovnání uložte v Připojení alespoň jeden další profil.",
                None,
            );
            return;
        }
        let Some(job) = self.session.compare.clone() else {
            empty_detail(ui, p, "Vyberte profil a spusťte porovnání. Porovnává se připojený server (vlevo) s vybraným (vpravo).");
            return;
        };
        let result = match job.result() {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!(
                        "{} ({} s)",
                        safe_text(&job.phase()),
                        job.started.elapsed().as_secs()
                    ));
                });
                return;
            }
            Some(Err(error)) => {
                banner(ui, p, Severity::Critical, &error, None);
                return;
            }
            Some(Ok(result)) => result,
        };
        toolbar(ui, |ui| {
            ui.label(
                RichText::new(format!(
                    "Vlevo {} • vpravo {} • {} rozdílů ({})",
                    safe_text(&result.left),
                    safe_text(&result.right),
                    result.differences.len(),
                    result
                        .compared
                        .iter()
                        .map(|(area, n)| format!("{} {n}", area.label().to_lowercase()))
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
                .strong(),
            );
        });
        toolbar(ui, |ui| {
            search(ui, &mut self.filters[COMPARE]);
            ui.radio_value(&mut self.compare_filter, None, "vše");
            for area in [Area::Variables, Area::Accounts, Area::Schema] {
                ui.radio_value(&mut self.compare_filter, Some(area), area.label());
            }
            ui.label("Cesta CSV");
            ui.add(
                egui::TextEdit::singleline(&mut self.compare_export)
                    .hint_text("porovnani.csv")
                    .desired_width(220.0)
                    .margin(egui::Margin::symmetric(8, 5)),
            );
            if ui.button("Uložit CSV").clicked() {
                self.message = match write_private(&self.compare_export, &result.csv()) {
                    Ok(path) => format!("Uloženo do {path}."),
                    Err(error) => error,
                };
            }
            if result.ignored > 0 {
                ui.label(
                    RichText::new(format!(
                        "{} proměnných, které se liší vždy (cesty, id, pozice), vynecháno",
                        result.ignored
                    ))
                    .color(p.muted),
                );
            }
        });
        let visible: Vec<Difference> = result
            .differences
            .iter()
            .filter(|d| self.compare_filter.is_none_or(|a| a == d.area))
            .filter(|d| matches_filter(&self.filters[COMPARE], &[&d.object, &d.left, &d.right]))
            .cloned()
            .collect();
        for warning in &result.warnings {
            banner(ui, p, Severity::Warning, &safe_text(warning), None);
        }
        if result.differences.is_empty() {
            banner(
                ui,
                p,
                Severity::Info,
                if result.warnings.is_empty() {
                    "Servery se v porovnávaných oblastech neliší."
                } else {
                    "Mezi načtenými objekty nejsou rozdíly; porovnání ale není úplné (viz výše)."
                },
                None,
            );
            return;
        }
        let (left_name, right_name) = (result.left.clone(), result.right.clone());
        self.split(
            ui,
            "compare_split",
            |app, ui| {
                panel_frame(p).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    let selected = visible
                        .iter()
                        .position(|d| app.selected_diff.as_ref() == Some(&d.object));
                    if let Some(i) = data_table(
                        ui,
                        "differences",
                        &["OBLAST", "ROZDÍL", "OBJEKT"],
                        &[Some(90.0), Some(90.0), None],
                        visible.len(),
                        selected,
                        None,
                        |ui, row, col| {
                            let d = &visible[row];
                            match col {
                                0 => cell(ui, d.area.label()),
                                1 => {
                                    let text = RichText::new(d.kind.label());
                                    ui.label(match d.kind {
                                        DiffKind::Different => text.color(p.warn),
                                        _ => text,
                                    });
                                }
                                _ => cell(ui, &d.object),
                            }
                        },
                    ) {
                        app.selected_diff = Some(visible[i].object.clone());
                    }
                });
            },
            |app, ui| {
                let Some(d) = visible
                    .iter()
                    .find(|d| app.selected_diff.as_ref() == Some(&d.object))
                    .cloned()
                else {
                    empty_detail(ui, p, "Vyberte rozdíl v seznamu.");
                    return;
                };
                app.detail_pane(
                    ui,
                    p,
                    "difference_detail",
                    |_, ui| {
                        ui.heading(safe_text(&d.object));
                    },
                    |_, ui| {
                        ui.label(
                            RichText::new(format!("{} • {}", d.area.label(), d.kind.label()))
                                .color(p.muted),
                        );
                        ui.add_space(6.0);
                        ui.columns(2, |cols| {
                            for (col, (name, value)) in cols
                                .iter_mut()
                                .zip([(&left_name, &d.left), (&right_name, &d.right)])
                            {
                                col.strong(safe_text(name));
                                col.monospace(if value.is_empty() {
                                    "— neexistuje —".to_string()
                                } else {
                                    safe_text(value)
                                });
                            }
                        });
                    },
                );
            },
        );
    }
    fn backups_page(&mut self, ui: &mut egui::Ui, p: Palette) {
        if !self.backups_loaded {
            self.reload_backups();
        }
        let finished = self.session.jobs.iter().filter(|j| j.finished()).count();
        if finished != self.jobs_finished_seen {
            self.jobs_finished_seen = finished;
            self.reload_backups();
        }
        let dir = self.settings.backup_dir();
        toolbar(ui, |ui| {
            search(ui, &mut self.filters[BACKUPS]);
            let real = self.session.snapshot.as_ref().is_some_and(|s| !s.demo);
            if ui
                .add_enabled(real, p.action("+ Nová záloha…"))
                .on_disabled_hover_text("Připojte skutečný server (demo nemá data).")
                .clicked()
            {
                self.backup_form_open = true;
            }
            if ui.button("Plánované zálohy…").clicked() {
                self.schedule_open = true;
                self.schedules = schedule::try_list().unwrap_or_else(|e| {
                    self.message = e.to_string();
                    Vec::new()
                });
            }
            if ui.button("Načíst znovu").clicked() {
                self.reload_backups();
            }
            ui.label(RichText::new(dir.display().to_string()).color(p.muted));
        });
        if !self.session.jobs.is_empty() {
            panel_frame(p).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.strong("Úlohy");
                    if ui.button("Skrýt dokončené").clicked() {
                        self.session.jobs.retain(|j| !j.finished());
                        self.jobs_finished_seen = 0;
                    }
                });
                egui::ScrollArea::vertical()
                    .id_salt("jobs")
                    .max_height(150.0)
                    .show(ui, |ui| {
                        for job in self.session.jobs.iter().rev() {
                            let progress = job.progress();
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::ProgressBar::new(progress.fraction())
                                        .desired_width(160.0)
                                        .text(format!(
                                            "{} %",
                                            (progress.fraction() * 100.0) as u32
                                        )),
                                );
                                if !progress.finished()
                                    && ui
                                        .add_enabled(
                                            !job.cancel_requested(),
                                            egui::Button::new("Zrušit"),
                                        )
                                        .clicked()
                                {
                                    job.cancel();
                                }
                                let text = match &progress.result {
                                    None => format!("{} • {}", job.title, progress.phase),
                                    Some(Ok(summary)) => format!("{} · {summary}", job.title),
                                    Some(Err(error)) => format!("{}: {error}", job.title),
                                };
                                let full = safe_text(&text);
                                let text = RichText::new(&full);
                                ui.add(
                                    egui::Label::new(if matches!(progress.result, Some(Err(_))) {
                                        text.color(p.severity(Severity::Critical))
                                    } else {
                                        text
                                    })
                                    .truncate(),
                                )
                                .on_hover_text(full);
                            });
                        }
                    });
            });
            ui.add_space(8.0);
        }
        let files: Vec<_> = self
            .backups
            .iter()
            .filter(|f| matches_filter(&self.filters[BACKUPS], &[&f.name()]))
            .cloned()
            .collect();
        self.split(
            ui,
            "backups_split",
            |app, ui| {
                panel_frame(p).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    if app.backups.is_empty() {
                        ui.label("V adresáři zatím nejsou žádné zálohy.");
                    }
                    let selected = files
                        .iter()
                        .position(|f| app.selected_backup.as_ref() == Some(&f.path));
                    let compact = ui.available_width() < 720.;
                    let headers: &[&str] = if compact {
                        &["SOUBOR", "DATABÁZE"]
                    } else {
                        &["SOUBOR", "VYTVOŘENO (UTC)", "VELIKOST", "DATABÁZE"]
                    };
                    let widths: &[Option<f32>] = if compact {
                        &[None, Some(120.0)]
                    } else {
                        &[None, Some(150.0), Some(80.0), Some(108.0)]
                    };
                    if let Some(i) = data_table(
                        ui,
                        "backups",
                        headers,
                        widths,
                        files.len(),
                        selected,
                        None,
                        |ui, row, col| {
                            let f = &files[row];
                            let database = |manifest: &harbor_core::Manifest| {
                                format!(
                                    "{}{}",
                                    manifest
                                        .databases
                                        .iter()
                                        .map(|d| d.name.as_str())
                                        .collect::<Vec<_>>()
                                        .join(", "),
                                    if manifest.encrypted { " 🔒" } else { "" }
                                )
                            };
                            match (col, compact, &f.manifest) {
                                (0, _, _) => cell(ui, &f.name()),
                                (1, true, Ok(m)) => cell(ui, &database(m)),
                                (1, false, Ok(m)) => {
                                    cell(ui, &m.created_utc.replace('T', " ").replace('Z', ""))
                                }
                                (2, false, _) => cell(ui, &human_bytes(f.bytes)),
                                (3, false, Ok(m)) => cell(ui, &database(m)),
                                (_, _, Err(_)) => {
                                    ui.label(RichText::new("nečitelná").color(p.warn));
                                }
                                _ => (),
                            }
                        },
                    ) {
                        app.selected_backup = Some(files[i].path.clone());
                        app.archive_password.clear();
                    }
                });
            },
            |app, ui| app.backup_detail(ui, p),
        );
    }
    fn backup_detail(&mut self, ui: &mut egui::Ui, p: Palette) {
        let Some(file) = self
            .selected_backup_file()
            .filter(|f| matches_filter(&self.filters[BACKUPS], &[&f.name()]))
        else {
            empty_detail(ui, p, "Vyberte zálohu v seznamu.");
            return;
        };
        let manifest = file.manifest.clone().ok();
        let encrypted = manifest.as_ref().is_some_and(|m| m.encrypted);
        let real = self.session.snapshot.as_ref().is_some_and(|s| !s.demo);
        self.detail_pane(
            ui,
            p,
            "backup_detail",
            |app, ui| {
                ui.heading(safe_text(&file.name()));
                if ui.button("Ověřit").clicked() {
                    app.session.start_job(JobSpec::Verify {
                        path: file.path.clone(),
                        encryption: app.archive_password(encrypted),
                    });
                }
                if ui
                    .add_enabled(
                        manifest.is_some() && real,
                        egui::Button::new("Kontrola a obnova…"),
                    )
                    .on_disabled_hover_text("Obnovit lze do připojeného skutečného serveru.")
                    .clicked()
                {
                    if let Some(db) = manifest.as_ref().and_then(|m| m.databases.first()) {
                        app.restore_db = db.name.clone();
                        app.restore_target = format!("{}_kopie", db.name);
                        app.restore_replace = false;
                        app.restore_open = true;
                    }
                }
            },
            |app, ui| {
                let delete = |app: &mut Self, ui: &mut egui::Ui| {
                    ui.add_space(10.);
                    ui.separator();
                    ui.add_space(6.);
                    ui.label(RichText::new("Soubor zálohy").color(p.muted));
                    if ui
                        .add_enabled(!app.session.has_pending_jobs(), p.danger("Smazat soubor…"))
                        .clicked()
                    {
                        app.ask_text.clear();
                        app.ask = Some(Ask::DeleteBackup(file.path.clone()));
                    }
                };
                let Some(m) = &manifest else {
                    ui.label(
                        RichText::new(
                            file.manifest
                                .as_ref()
                                .err()
                                .map(|e| safe_text(e))
                                .unwrap_or_default(),
                        )
                        .color(p.warn),
                    );
                    delete(app, ui);
                    return;
                };
                if m.encrypted {
                    field(
                        ui,
                        "Heslo zálohy (pro ověření a obnovu)",
                        &mut app.archive_password,
                        true,
                    );
                }
                detail_grid(ui, "manifest").show(ui, |ui| {
                    let mut row = |label: &str, value: String| {
                        ui.label(RichText::new(label).color(p.muted));
                        ui.label(value);
                        ui.end_row();
                    };
                    row("Vytvořena", m.created_utc.clone());
                    row("Server", safe_text(&m.server_version));
                    row("Profil", safe_text(&m.profile));
                    row("Velikost", human_bytes(file.bytes));
                    row(
                        "Konzistence",
                        if m.consistent {
                            "jeden konzistentní snímek".into()
                        } else {
                            "netransakční tabulky mimo snímek".into()
                        },
                    );
                    row(
                        "Šifrování",
                        if m.encrypted {
                            "AES-256".into()
                        } else {
                            "ne".into()
                        },
                    );
                });
                ui.add_space(6.0);
                ui.strong("Databáze v záloze");
                for db in &m.databases {
                    ui.label(format!(
                        "{} • {} tabulek • {} řádků • SQL {}",
                        safe_text(&db.name),
                        db.tables,
                        db.rows,
                        human_bytes(db.bytes)
                    ));
                }
                for warning in m.restore_warnings() {
                    ui.label(RichText::new(format!("⚠ {}", safe_text(&warning))).color(p.warn));
                }
                delete(app, ui);
            },
        );
    }
    fn backup_form_window(&mut self, ctx: &egui::Context) {
        if !self.backup_form_open {
            return;
        }
        let names: Vec<String> = self
            .session
            .snapshot
            .as_ref()
            .map(|s| {
                s.databases
                    .iter()
                    .filter(|d| {
                        !["information_schema", "performance_schema"].contains(&d.name.as_str())
                    })
                    .map(|d| d.name.clone())
                    .collect()
            })
            .unwrap_or_default();
        let mut open = true;
        let p = Palette::new(self.theme);
        centered_window("Nová záloha", ctx)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.strong(format!("Databáze ({} vybráno)", self.backup_selection.len()));
                    if ui.button("Všechny uživatelské").clicked() {
                        self.backup_selection = names
                            .iter()
                            .filter(|n| !Database::system_name(n))
                            .cloned()
                            .collect();
                    }
                    if ui.button("Nic").clicked() {
                        self.backup_selection.clear();
                    }
                });
                egui::ScrollArea::vertical()
                    .id_salt("backup_dbs")
                    .max_height(220.0)
                    .show(ui, |ui| {
                        egui::Grid::new("backup_db_grid").num_columns(3).show(ui, |ui| {
                            for (i, name) in names.iter().enumerate() {
                                let mut on = self.backup_selection.contains(name);
                                if ui.checkbox(&mut on, safe_text(name)).changed() {
                                    if on {
                                        self.backup_selection.insert(name.clone());
                                    } else {
                                        self.backup_selection.remove(name);
                                    }
                                }
                                if i % 3 == 2 {
                                    ui.end_row();
                                }
                            }
                        });
                    });
                ui.separator();
                field(ui, "Adresář záloh", &mut self.backup_dir_text, false);
                if ui.button("Uložit adresář jako výchozí").clicked() {
                    let dir = self.backup_dir_text.trim().to_string();
                    self.save(move |s| s.backup_dir = dir);
                    self.backups_loaded = false;
                }
                ui.checkbox(&mut self.encrypt, "Šifrovat (AES-256; heslo se nikam neukládá)");
                if self.encrypt {
                    field(ui, "Heslo zálohy (alespoň 8 znaků)", &mut self.encryption, true);
                    field(ui, "Heslo znovu", &mut self.encryption_again, true);
                }
                ui.label(
                    RichText::new("InnoDB se čte v jednom konzistentním snímku, server běží dál. Soubor má omezená přístupová práva.")
                        .small()
                        .color(p.muted),
                );
                if ui.button("Spustit zálohu").clicked() {
                    match self.backup_request() {
                        Ok(spec) => {
                            if self.start_server_job(spec) {
                                self.encryption.clear();
                                self.encryption_again.clear();
                                self.backup_form_open = false;
                            } else {
                                self.message = "Jiná operace právě běží; zkuste to za chvíli.".into();
                            }
                        }
                        Err(message) => self.message = message,
                    }
                }
            });
        if !open {
            self.backup_form_open = false;
        }
    }
    fn schedule_window(&mut self, ctx: &egui::Context) {
        if !self.schedule_open {
            return;
        }
        let mut open = true;
        let p = Palette::new(self.theme);
        centered_window("Plánované zálohy", ctx)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Plán spouští tento program pod vaším účtem s příkazem backup. Databáze a adresář se berou z formuláře Nová záloha (žádná vybraná = všechny uživatelské).")
                        .color(p.muted),
                );
                if self.schedules.is_empty() {
                    ui.label("Zatím žádný plán.");
                }
                for installed in self.schedules.clone() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!(
                            "{} • {} • {}",
                            installed.label(&self.settings),
                            safe_text(&installed.calendar),
                            match installed.active {
                                Some(true) => "aktivní",
                                Some(false) => "neaktivní",
                                None => "stav neznámý",
                            }
                        ));
                        if ui.button("Odebrat…").clicked() {
                            self.ask_text.clear();
                            self.ask = Some(Ask::Unschedule(installed.name.clone()));
                        }
                    });
                }
                ui.separator();
                ui.strong("Nový plán pro připojený profil");
                if self.session.snapshot.as_ref().is_none_or(|s| s.demo) {
                    ui.label("Plánování je dostupné po připojení ke skutečnému serveru s uloženým profilem.");
                    return;
                }
                if let Some(profile)=self.session.profile.as_ref(){
                    ui.label(emphasis(format!("{} · {} · {}",safe_text(&profile.name),endpoint(profile),profile.security_label())));
                }
                field(ui, schedule::TIME_LABEL, &mut self.schedule_calendar, false);
                ui.horizontal(|ui| {
                    ui.label("Uchovávat záloh");
                    ui.add(egui::DragValue::new(&mut self.schedule_keep).range(1..=365));
                });
                field(ui, schedule::PASSWORD_LABEL, &mut self.schedule_password_file, false);
                field(ui, "Soubor s heslem šifrování (volitelné, soukromý soubor)", &mut self.schedule_encryption_file, false);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Náhled plánu").clicked() {
                        self.schedule_preview = match self.schedule_form().and_then(|s| {
                            let binary = schedule::current_binary().map_err(|e| e.to_string())?;
                            schedule::render_units(&s, &binary).map_err(|e| e.to_string())
                        }) {
                            Ok(units) => {self.message.clear();Some(units)},
                            Err(message) => {
                                self.message = message;
                                None
                            }
                        };
                    }
                    if ui.add_enabled(!self.session.stale && !self.restoring() && self.schedule_preview.is_some(),p.action("Naplánovat")).clicked() {
                        let result = self.schedule_form().and_then(|s| {
                            let binary = schedule::current_binary().map_err(|e| e.to_string())?;
                            let current=schedule::render_units(&s,&binary).map_err(|e|e.to_string())?;
                            if Some(&current)!=self.schedule_preview.as_ref() {return Err("Nastavení se změnilo. Vytvořte nový náhled plánu.".into());}
                            schedule::install(&s, &binary).map_err(|e| e.to_string())
                        });
                        self.message = match result {
                            Ok(note) => note,
                            Err(message) => message,
                        };
                        self.schedules = schedule::try_list().unwrap_or_else(|e|{self.message=e.to_string(); Vec::new()});
                    }
                });
                if !self.message.is_empty(){ui.label(safe_text(&self.message));}
                if let Some((service, timer)) = &self.schedule_preview {
                    egui::ScrollArea::vertical().id_salt("units").max_height(220.0).show(ui, |ui| {
                        ui.monospace(safe_text(service));
                        ui.monospace(safe_text(timer));
                    });
                }
            });
        if !open {
            self.schedule_open = false;
        }
    }
    fn settings(&mut self, ui: &mut egui::Ui, p: Palette) {
        egui::ScrollArea::vertical()
            .id_salt("settings")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                card(ui, p, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.heading("Vzhled desktopu");
                    ui.columns(4,|cols| {
                        for (ui,id) in cols.iter_mut().zip(ThemeId::DESKTOP) {
                            let theme=Palette::new(id);
                            let (r,response)=ui.allocate_exact_size(egui::vec2(ui.available_width(),96.),egui::Sense::click());
                            let border=if self.theme==id || response.hovered(){p.accent}else{p.border};
                            ui.painter().rect_filled(r,theme.radius,theme.bg);
                            ui.painter().rect_stroke(r,theme.radius,Stroke::new(if self.theme==id{2.}else{1.},border),egui::StrokeKind::Inside);
                            let tile=r.shrink(12.);
                            ui.painter().rect_filled(tile.with_max_x(tile.left()+32.),5.,theme.side);
                            crate::logo::paint(ui.painter(),egui::Rect::from_min_size(tile.min+egui::vec2(6.,7.),Vec2::splat(20.)),theme.accent);
                            ui.painter().text(tile.left_top()+egui::vec2(44.,9.),egui::Align2::LEFT_TOP,id.label(),theme.title(17.),theme.ink);
                            for (y,color) in [(42.,theme.accent),(56.,theme.border)] {
                                ui.painter().rect_filled(egui::Rect::from_min_size(tile.min+egui::vec2(44.,y),egui::vec2(tile.width()-50.,6.)),3.,color);
                            }
                            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                self.theme=id;
                                self.save(move |s| s.desktop_theme = id.key().into());
                            }
                        }
                    });
                    ui.label(
                        RichText::new(
                            "Spojení, rozpracované formuláře i výběr se při přepnutí zachovají.",
                        )
                        .color(p.muted),
                    );
                    ui.add_space(8.0);
                    ui.heading("Obnovování dat");
                    let mut refresh = self.refresh_draft.unwrap_or(self.settings.refresh_seconds);
                    let slider = ui.add(egui::Slider::new(&mut refresh, 1..=300).text("sekund"));
                    self.refresh_slider(
                        refresh,
                        slider.dragged(),
                        slider.drag_stopped(),
                        slider.changed(),
                    );
                    ui.colored_label(p.muted,"Automaticky se načítá přehled a seznam spojení. Zámky se obnovují při zobrazení, ostatní detaily klávesou F5.");
                });
                card(ui, p, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.heading("Verze a aktualizace");
                    ui.label(format!("Běžící verze: {}", self.updates.running()));
                    ui.colored_label(p.muted, safe_text(&self.updates.message));
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!self.updates.busy, egui::Button::new("Zkontrolovat aktualizace"))
                            .clicked()
                        {
                            self.updates.start_check();
                        }
                        let can_offer = !self.updates.busy
                            && self
                                .updates
                                .offer()
                                .is_some_and(UpdateOffer::can_install);
                        if ui
                            .add_enabled(can_offer, egui::Button::new("Aktualizovat…"))
                            .clicked()
                        {
                            if let Some(offer) = self.updates.offer().cloned() {
                                self.ask_text.clear();
                                self.ask = Some(Ask::Update(offer));
                            }
                        }
                    });
                    ui.colored_label(
                        p.muted,
                        "Harbor nikdy neaktualizuje sám. Instalace začne až po potvrzení.",
                    );
                });
                card(ui,p,|ui|{
                    ui.set_min_width(ui.available_width());
                    ui.heading("Klávesové zkratky");
                    egui::Grid::new("keybindings").spacing([24.,10.]).show(ui,|ui|{
                        for (keys,label) in [
                            ("Ctrl+K  /  F1","Rychlý přechod na stránku, profil nebo načtený objekt"),
                            ("Ctrl+F","Filtr aktuálního seznamu nebo výsledku SQL"),
                            ("↑  ↓  /  PgUp  PgDn","Posun výběru v seznamu"),
                            ("F3  /  F5","Připojení / obnovení aktuální stránky"),
                            ("Ctrl+Enter","Připojit profil nebo spustit příkaz v SQL konzoli"),
                            ("Alt+1 … 5","Přehled, databáze, účty, spojení, proměnné"),
                            ("Alt+6 … 0","Doktor, služba, zálohy, připojení, nastavení"),
                            ("Esc","Zavřít dialog nebo vymazat aktivní filtr"),
                        ] {
                            ui.monospace(keys);
                            ui.label(label);
                            ui.end_row();
                        }
                    });
                });
            });
    }
    fn reload_backups(&mut self) {
        self.backups = try_list_backups(&self.settings.backup_dir()).unwrap_or_else(|e| {
            self.message = e.to_string();
            Vec::new()
        });
        self.backups_loaded = true;
        if self
            .selected_backup
            .as_ref()
            .is_some_and(|p| !self.backups.iter().any(|b| &b.path == p))
        {
            self.selected_backup = None;
        }
    }
    fn selected_backup_file(&self) -> Option<BackupFile> {
        let path = self.selected_backup.as_ref()?;
        self.backups.iter().find(|b| &b.path == path).cloned()
    }
    /// The backup this form describes, or a message why it cannot start.
    fn backup_request(&self) -> std::result::Result<JobSpec, String> {
        let profile = self
            .session
            .profile
            .clone()
            .filter(|_| self.session.snapshot.as_ref().is_some_and(|s| !s.demo))
            .ok_or("Zálohovat lze jen připojený skutečný server (ne demo).")?;
        if self.backup_selection.is_empty() {
            return Err("Vyberte alespoň jednu databázi.".into());
        }
        let encryption = if self.encrypt {
            if self.encryption.chars().count() < 8 {
                return Err("Heslo pro šifrování musí mít alespoň 8 znaků.".into());
            }
            if self.encryption != self.encryption_again {
                return Err("Hesla pro šifrování se neshodují.".into());
            }
            Some(Secret(self.encryption.clone()))
        } else {
            None
        };
        let dir = std::path::PathBuf::from(self.backup_dir_text.trim());
        if self.backup_dir_text.trim().is_empty() {
            return Err("Zadejte adresář záloh.".into());
        }
        Ok(JobSpec::Backup(BackupRequest {
            path: dir.join(backup_file_name(
                &profile.name,
                std::time::SystemTime::now(),
            )),
            profile: profile.name,
            databases: self.backup_selection.iter().cloned().collect(),
            encryption,
        }))
    }
    fn archive_password(&self, encrypted: bool) -> Option<Secret> {
        (encrypted && !self.archive_password.is_empty())
            .then(|| Secret(self.archive_password.clone()))
    }
    /// Schedule for the connected, saved profile from the form.
    fn schedule_form(&self) -> std::result::Result<schedule::Schedule, String> {
        let profile = self
            .session
            .profile
            .clone()
            .ok_or("Nejprve se připojte k serveru.")?;
        if profile.id.is_empty() {
            return Err("Plán potřebuje uložený profil; uložte ho v Připojení.".into());
        }
        if self.session.stale
            || self.restoring()
            || self.session.snapshot.as_ref().is_none_or(|s| s.demo)
        {
            return Err("Pro plán je nutné aktivní spojení se skutečným serverem.".into());
        }
        let saved = self
            .store
            .as_ref()
            .ok_or("Úložiště není dostupné.")?
            .load()
            .map_err(|e| e.to_string())?;
        let saved = saved
            .profile(&profile.id)
            .ok_or("Plán potřebuje uložený profil.")?;
        if !profile.matches_saved_connection(saved) {
            return Err(format!("Uložený profil ({}) neodpovídá připojení ({}). Zkontrolujte údaje a připojte se znovu.", endpoint(saved),endpoint(&profile)));
        }
        let file = |text: &str| {
            let text = text.trim();
            (!text.is_empty()).then(|| std::path::PathBuf::from(text))
        };
        Ok(schedule::Schedule {
            profile_id: profile.id.clone(),
            profile_name: saved.name.clone(),
            calendar: self.schedule_calendar.clone(),
            keep: self.schedule_keep,
            databases: self.backup_selection.iter().cloned().collect(),
            dir: std::path::PathBuf::from(self.backup_dir_text.trim()),
            password_file: file(&self.schedule_password_file),
            encryption_file: file(&self.schedule_encryption_file),
        })
    }
    fn restore_window(&mut self, ctx: &egui::Context) {
        if !self.restore_open {
            return;
        }
        let Some(file) = self.selected_backup_file() else {
            self.restore_open = false;
            return;
        };
        let Ok(manifest) = file.manifest.clone() else {
            self.restore_open = false;
            return;
        };
        let mut open = true;
        let p = Palette::new(self.theme);
        egui::Window::new("Kontrola a obnova databáze")
            .id(egui::Id::new("restore"))
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.screen_rect().center())
            .collapsible(false)
            .default_width(560.)
            .max_height(ctx.screen_rect().height()-90.)
            .vscroll(true)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(emphasis(safe_text(&file.name())));
                if let Some(profile)=&self.session.profile {ui.label(format!("Cíl: {} · {}",safe_text(&profile.name),endpoint(profile)));}
                for warning in manifest.restore_warnings(){ui.colored_label(p.warn,safe_text(&warning));}
                let old_target=self.restore_target.clone();
                ui.label("Databáze ze zálohy:");
                for db in &manifest.databases {
                    if ui
                        .radio_value(&mut self.restore_db, db.name.clone(), safe_text(&db.name))
                        .changed()
                    {
                        self.restore_target = format!("{}_kopie",db.name);
                    }
                }
                field(
                    ui,
                    "Obnovit do databáze (nový název = kopie vedle originálu)",
                    &mut self.restore_target,
                    false,
                );
                let exists = self
                    .session
                    .snapshot
                    .as_ref()
                    .is_some_and(|s| s.databases.iter().any(|d| d.name == self.restore_target));
                if !exists || self.restore_target!=old_target {self.restore_replace=false;}
                if exists {
                    ui.checkbox(
                        &mut self.restore_replace,
                        "Databáze existuje: smazat ji a nahradit obsahem zálohy",
                    );
                }
                if manifest.encrypted {
                    field(ui, "Heslo zálohy", &mut self.archive_password, true);
                }
                let request=RestoreRequest{
                    path:file.path.clone(),encryption:self.archive_password(manifest.encrypted),
                    database:self.restore_db.clone(),target:self.restore_target.clone(),replace:exists && self.restore_replace,
                };
                let validation=request.validate_target();
                if let Err(error)=&validation {ui.colored_label(p.warn,error.to_string());}
                ui.separator();
                ui.label("Kontrola ověří archiv a cílový server bez spuštění SQL ze zálohy. Nezaručuje úspěšnou obnovu.");
                if self.session.read_only() {ui.colored_label(p.warn,"Profil jen pro čtení umožňuje pouze kontrolu.");}
                let ready=validation.is_ok() && !self.session.worker.busy && !self.session.stale && !self.switch_blocked() && !self.session.has_pending_jobs();
                ui.horizontal_wrapped(|ui|{
                    if ui.add_enabled(ready,p.action("Zkontrolovat bez zápisu")).clicked() && self.start_server_job(JobSpec::Preflight(request.clone())) {
                        self.restore_open=false;
                        self.message="Kontrola obnovy spuštěna. Výsledek najdete v panelu Úlohy.".into();
                    }
                    if ui.add_enabled(ready && self.can_write() && (!exists || request.replace), p.danger("Pokračovat k obnově…")).clicked() {
                        self.ask_text.clear();
                        self.ask=Some(Ask::Restore(request));
                    }
                });
                if self.session.worker.busy {
                    ui.label("Čekám na dokončení probíhající operace…");
                }
            });
        if !open {
            self.restore_open = false;
        }
    }
    fn can_start_service(&self) -> bool {
        !self.restoring() && !self.switch_blocked() && self.session.can_start_service()
    }
    fn ask_modal(&mut self, ctx: &egui::Context) {
        let Some(ask) = self.ask.clone() else {
            return;
        };
        let p = Palette::new(self.theme);
        egui::Modal::new(egui::Id::new("ask")).frame(panel_frame(p).inner_margin(21.)).show(ctx, |ui| {
            ui.set_width(580.);
            let (heading, lines, name, action) = match &ask {
                Ask::Restore(r) => (
                    "Obnovit databázi ze zálohy",
                    vec![
                        format!(
                            "Server: {}",
                            self.session
                                .profile
                                .as_ref()
                                .map(|p| safe_text(&p.name))
                                .unwrap_or_default()
                        ),
                        safe_text(&JobSpec::Restore(r.clone()).title()),
                        "Nejdřív se ověří kontrolní součet, pak se databáze vytvoří a naplní."
                            .into(),
                        if r.replace {
                            "NEVRATNÉ: stávající databáze se nejdřív smaže.".into()
                        } else {
                            "Cílová databáze nesmí existovat.".into()
                        },
                    ],
                    r.replace.then(|| r.target.clone()),
                    "Obnovit",
                ),
                Ask::DeleteBackup(path) => (
                    "Smazat soubor zálohy?",
                    vec![safe_text(&path.display().to_string())],
                    None,
                    "Smazat",
                ),
                Ask::Service(action) => {
                    let sessions = self.session.snapshot.as_ref().map_or(0, |s| s.connections);
                    let unit = self
                        .session
                        .profile
                        .as_ref()
                        .map(|p| p.host.service.clone())
                        .unwrap_or_default();
                    (
                        match action {
                            ServiceAction::Start => "Spustit MariaDB?",
                            ServiceAction::Restart => "Restartovat MariaDB?",
                            ServiceAction::Stop => "Zastavit MariaDB?",
                        },
                        vec![
                            format!(
                                "Server: {} • služba {}",
                                self.session
                                    .profile
                                    .as_ref()
                                    .map(|p| safe_text(&p.name))
                                    .unwrap_or_default(),
                                safe_text(&unit)
                            ),
                            match action {
                                ServiceAction::Start => "Služba se spustí.".to_string(),
                                _ => format!(
                                    "Aktuálně {sessions} spojení; všechna se přeruší a běžící transakce se vrátí zpět."
                                ),
                            },
                        ],
                        (*action != ServiceAction::Start).then_some(unit),
                        match action {
                            ServiceAction::Start => "Spustit",
                            ServiceAction::Restart => "Restartovat",
                            ServiceAction::Stop => "Zastavit",
                        },
                    )
                }
                Ask::ConsoleWrite(database, sql) => (
                    "Provést zápisový příkaz?",
                    vec![
                        format!(
                            "Server: {} • databáze {}",
                            self.session
                                .profile
                                .as_ref()
                                .map(|p| safe_text(&p.name))
                                .unwrap_or_default(),
                            if database.is_empty() { "—".to_string() } else { safe_text(database) }
                        ),
                        "Příkaz se provede tak, jak je napsaný; nelze ho vrátit tlačítkem Zpět:".into(),
                        sql.lines().map(safe_text).collect::<Vec<_>>().join("\n"),
                    ],
                    None,
                    "Provést",
                ),
                Ask::WriteConfig(entries) => {
                    let mut lines = vec![
                        "Nový obsah souboru Harboru (ověří se nanečisto binárkou serveru):".to_string(),
                    ];
                    lines.extend(
                        host::render_config(entries, "…")
                            .unwrap_or_else(|e| e.to_string())
                            .lines()
                            .filter(|l| !l.starts_with('#'))
                            .map(|l| format!("    {}", safe_text(l))),
                    );
                    lines.push("Projeví se po restartu serveru; předchozí soubor zůstane jako .bak.".into());
                    (
                        "Uložit konfiguraci na server?",
                        lines,
                        None,
                        "Uložit",
                    )
                }
                Ask::Unschedule(name) => (
                    "Odebrat plánovanou zálohu?",
                    vec![schedule::removal_prompt(name, &self.settings)],
                    None,
                    "Odebrat",
                ),
                Ask::Update(offer) => (
                    "Aktualizovat Harbor?",
                    vec![
                        offer.summary(),
                        "Balíček se stáhne z GitHub Releases a nainstaluje. Poté Harbor ukončete a spusťte znovu.".into(),
                    ],
                    None,
                    "Aktualizovat",
                ),
            };
            ui.heading(heading);
            let server = !matches!(ask,Ask::DeleteBackup(_)|Ask::Unschedule(_)|Ask::Update(_));
            let host = matches!(ask,Ask::Service(_)|Ask::WriteConfig(_));
            let allowed=match &ask {
                Ask::Service(ServiceAction::Start)=>self.can_start_service(),
                _=>!server || (self.can_write() && !self.switch_blocked() && (host || !self.session.worker.busy) && (!matches!(ask, Ask::Restore(_)) || !self.session.has_pending_jobs())),
            };
            egui::ScrollArea::vertical().max_height(ctx.screen_rect().height()*0.5).show(ui,|ui| {
                if server {
                    if let Some(profile)=&self.session.profile {
                        ui.label(emphasis(endpoint(profile)));
                        if host {ui.monospace(safe_text(&profile.host.label()));}
                    }
                }
                for (i,line) in lines.iter().enumerate() {
                    if matches!(ask,Ask::ConsoleWrite(..)) && i==2 {ui.monospace(line);}
                    else {ui.label(line);}
                }
                if matches!(ask,Ask::Restore(_)) {
                    ui.colored_label(p.warn,"Obnova není atomická. Používejte jen důvěryhodné zálohy.");
                    if let Some(manifest)=self.selected_backup_file().and_then(|f|f.manifest.ok()){
                        for warning in manifest.restore_warnings(){ui.colored_label(p.warn,safe_text(&warning));}
                    }
                }
            });
            if !allowed {ui.colored_label(p.warn,"Akce není dostupná. Ověřte režim zápisu, stav spojení a probíhající operace.");}
            if let Some(name) = &name {
                ui.label(
                    RichText::new(format!("Pro potvrzení napište název: {}", safe_text(name)))
                        .strong(),
                );
                ui.text_edit_singleline(&mut self.ask_text);
            }
            let unlocked = name.as_ref().is_none_or(|n| *n == self.ask_text);
            ui.horizontal(|ui| {
                if ui.button("Zrušit").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    self.ask = None;
                }
                if ui
                    .add_enabled(allowed && unlocked, p.danger(action))
                    .clicked()
                {
                    match ask {
                        Ask::Restore(request) => {
                            if self.start_server_job(JobSpec::Restore(request)) {
                                self.ask = None;
                                self.restore_open = false;
                            } else {
                                self.message =
                                    "Jiná operace právě běží; zkuste to za chvíli.".into();
                            }
                        }
                        Ask::DeleteBackup(path) => {
                            if let Err(error) = std::fs::remove_file(&path) {
                                self.message = format!("Soubor nelze smazat: {error}");
                            }
                            self.ask = None;
                            self.reload_backups();
                        }
                        Ask::ConsoleWrite(database, sql) => {
                            match self.session.console(&database, &sql, true) {
                                Ok(_) => {self.write_submitted();self.ask = None;},
                                Err(error) => self.message = error.to_string(),
                            }
                        }
                        Ask::Service(action) => {
                            if self.session.host_request(HostRequest::Control(action)) {
                                self.ask = None;
                            } else {
                                self.message = "Na serveru právě běží jiný příkaz.".into();
                            }
                        }
                        Ask::WriteConfig(entries) => {
                            let profile = self
                                .session
                                .profile
                                .as_ref()
                                .map(|p| p.name.clone())
                                .unwrap_or_default();
                            if self
                                .session
                                .host_request(HostRequest::WriteConfig { entries, profile })
                            {
                                self.ask = None;
                            } else {
                                self.message = "Na serveru právě běží jiný příkaz.".into();
                            }
                        }
                        Ask::Unschedule(name) => {
                            if let Err(error) = schedule::remove(&name) {
                                self.message = error.to_string();
                            }
                            self.ask = None;
                            self.schedules = schedule::try_list().unwrap_or_else(|e|{self.message=e.to_string(); Vec::new()});
                        }
                        Ask::Update(offer) => {
                            if self.updates.start_install_confirmed(&offer) {
                                self.ask = None;
                            } else {
                                self.message = self.updates.message.clone();
                            }
                        }
                    }
                }
            });
        });
    }
    fn database_visible(&self, d: &Database) -> bool {
        (self.system || !d.system())
            && matches_filter(
                &self.filters[DATABASES],
                &[&d.name, &d.charset, &d.collation],
            )
    }
    fn account_visible(&self, a: &Account) -> bool {
        matches_filter(&self.filters[ACCOUNTS], &[&a.user, &a.host, &a.plugin])
    }
    fn process_visible(&self, p: &Process) -> bool {
        let running = matches!(p.command.as_str(), "Query" | "Execute");
        (!self.workspace.running_only || running)
            && (!self.long_only || (running && p.seconds >= 30))
            && matches_filter(
                &self.filters[PROCESSES],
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
    }
    fn variable_visible(&self, v: &Variable) -> bool {
        (!self.key_only || v.key_description().is_some())
            && (!self.changed_only || v.changed())
            && matches_filter(&self.filters[VARIABLES], &[&v.name, &v.value, &v.comment])
    }
    /// Dragging only updates the draft; the config file (with fsync) is written once,
    /// on release or on a keyboard change, not for every pixel of a drag.
    fn refresh_slider(&mut self, value: u64, dragging: bool, released: bool, changed: bool) {
        if dragging && !released {
            self.refresh_draft = Some(value);
            return;
        }
        if released || changed {
            self.refresh_draft = None;
            if value != self.settings.refresh_seconds {
                self.save(move |s| s.refresh_seconds = value);
            }
        }
    }
    /// Role names on the connected server.
    fn roles(&self) -> Vec<String> {
        self.session
            .snapshot
            .as_ref()
            .map(|s| {
                s.accounts
                    .iter()
                    .filter(|a| a.is_role())
                    .map(|a| a.user.clone())
                    .collect()
            })
            .unwrap_or_default()
    }
    /// The change a draft form describes (None when it lacks its target).
    fn draft_change(&self, draft: Draft) -> Option<Change> {
        Some(match draft {
            Draft::CreateDatabase => Change::CreateDatabase {
                name: self.change_db_name.clone(),
                collation: self.collation.clone(),
            },
            Draft::CreateAccount => Change::CreateAccount {
                user: self.change_user.clone(),
                host: self.change_host.clone(),
                password: Secret(self.change_password.clone()),
            },
            Draft::ChangePassword => Change::ChangePassword {
                account: self.selected_account.clone()?,
                password: Secret(self.change_password.clone()),
            },
            Draft::CreateRole => Change::CreateRole {
                name: self.role_name.clone(),
            },
            Draft::RoleMembership => Change::RoleMembership {
                role: self.role_name.clone(),
                account: self.selected_account.clone()?,
                grant: self.role_grant,
            },
            Draft::DefaultRole => Change::DefaultRole {
                account: self.selected_account.clone()?,
                role: (!self.role_name.is_empty()).then(|| self.role_name.clone()),
            },
            Draft::SetVariable => {
                let name = self.selected_variable.as_ref()?;
                let variable = self
                    .session
                    .variables
                    .as_ref()?
                    .iter()
                    .find(|v| &v.name == name)?
                    .clone();
                Change::SetGlobal {
                    variable,
                    value: self.variable_value.clone(),
                }
            }
        })
    }
    fn draft_window(&mut self, ctx: &egui::Context, draft: Draft) {
        let title = match draft {
            Draft::CreateDatabase => "Vytvořit databázi",
            Draft::CreateAccount => "Vytvořit účet",
            Draft::ChangePassword => "Změnit heslo",
            Draft::CreateRole => "Vytvořit roli",
            Draft::RoleMembership => "Přidělit nebo odebrat roli",
            Draft::DefaultRole => "Výchozí role",
            Draft::SetVariable => "Změnit proměnnou",
        };
        let roles = self.roles();
        egui::Window::new(title)
            .id(egui::Id::new("draft"))
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.screen_rect().center())
            .collapsible(false)
            .resizable(true)
            .show(ctx, |ui| {
                match draft {
                    Draft::CreateDatabase => {
                        field(ui, "Název databáze", &mut self.change_db_name, false);
                        field(ui, "Kolace (ověří server)", &mut self.collation, false);
                    }
                    Draft::CreateAccount => {
                        field(ui, "Uživatel", &mut self.change_user, false);
                        field(
                            ui,
                            "Hostitel účtu (% = odkudkoli)",
                            &mut self.change_host,
                            false,
                        );
                        field(ui, "Heslo", &mut self.change_password, true);
                    }
                    Draft::ChangePassword => {
                        ui.label(
                            self.selected_account
                                .as_ref()
                                .map(|a| safe_text(&a.label()))
                                .unwrap_or_default(),
                        );
                        field(ui, "Nové heslo", &mut self.change_password, true);
                    }
                    Draft::CreateRole => {
                        field(ui, "Název role", &mut self.role_name, false);
                    }
                    Draft::RoleMembership | Draft::DefaultRole => {
                        ui.label(
                            self.selected_account
                                .as_ref()
                                .map(|a| safe_text(&a.label()))
                                .unwrap_or_default(),
                        );
                        if roles.is_empty() {
                            ui.label("Na serveru není žádná role (nebo ji účet nevidí).");
                        }
                        ui.horizontal_wrapped(|ui| {
                            if draft == Draft::DefaultRole {
                                ui.radio_value(&mut self.role_name, String::new(), "žádná");
                            }
                            for role in &roles {
                                ui.radio_value(&mut self.role_name, role.clone(), safe_text(role));
                            }
                        });
                        if draft == Draft::RoleMembership {
                            ui.horizontal(|ui| {
                                ui.radio_value(&mut self.role_grant, true, "Přidělit");
                                ui.radio_value(&mut self.role_grant, false, "Odebrat");
                            });
                        }
                    }
                    Draft::SetVariable => {
                        ui.label(self.selected_variable.clone().unwrap_or_default());
                        field(
                            ui,
                            "Nová hodnota (velikosti lze s příponou K/M/G)",
                            &mut self.variable_value,
                            false,
                        );
                    }
                }
                ui.horizontal(|ui| {
                    if ui.button("Ponechat rozpracované a zavřít").clicked() {
                        self.draft = None;
                    }
                    if ui.button("Zkontrolovat změnu…").clicked() {
                        match self.draft_change(draft) {
                            Some(change) => self.confirm(change),
                            None => self.message = "Formulář nemá vybraný cíl.".into(),
                        }
                    }
                });
            });
    }
    fn privilege_window(&mut self, ctx: &egui::Context) {
        let Some(mut editor) = self.privilege_editor.take() else {
            return;
        };
        let detail = self
            .session
            .account
            .clone()
            .filter(|d| d.account.as_ref() == Some(&editor.account));
        let scope = editor.scope();
        let current = |scope: &GrantScope| -> BTreeSet<String> {
            detail
                .as_ref()
                .and_then(|d| d.privileges_at(scope))
                .map(|set| {
                    let mut all = set.privileges.clone();
                    if set.grantable {
                        all.insert(GRANT_OPTION.into());
                    }
                    all
                })
                .unwrap_or_default()
        };
        if let Ok(scope) = &scope {
            if editor.loaded_for.as_ref() != Some(scope) {
                editor.wanted = current(scope);
                editor.loaded_for = Some(scope.clone());
            }
        }
        let mut open = true;
        let mut review = None;
        egui::Window::new(format!("Oprávnění • {}", safe_text(&editor.account.label())))
            .id(egui::Id::new("privileges_editor"))
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.screen_rect().center())
            .collapsible(false)
            .resizable(true)
            .open(&mut open)
            .show(ctx, |ui| {
                match &editor.fixed {
                    Some(fixed) => {
                        ui.label(format!("Rozsah: {}", safe_text(&fixed.label())));
                    }
                    None => {
                        field(
                            ui,
                            "Rozsah: *.* (server), databáze.* nebo databáze.tabulka",
                            &mut editor.scope_text,
                            false,
                        );
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label("Šablona:");
                    for template in Template::ALL {
                        if ui.button(template.label()).clicked() {
                            let target = if template.needs_database() {
                                match &scope {
                                    Ok(GrantScope::Database(db)) => {
                                        Some(GrantScope::Database(db.clone()))
                                    }
                                    _ => None,
                                }
                            } else {
                                Some(GrantScope::Global)
                            };
                            match target {
                                Some(target) => {
                                    editor.fixed = None;
                                    editor.scope_text = match &target {
                                        GrantScope::Database(db) => format!("{db}.*"),
                                        _ => "*.*".into(),
                                    };
                                    let mut wanted = current(&target);
                                    wanted.extend(template.privileges().iter().map(|p| p.to_string()));
                                    editor.wanted = wanted;
                                    editor.loaded_for = Some(target);
                                }
                                None => {
                                    self.message = "Šablona pro databázi potřebuje rozsah databáze.* (zadejte ho nahoře).".into()
                                }
                            }
                        }
                    }
                });
                match &scope {
                    Err(error) => {
                        ui.label(RichText::new(error.to_string()).color(Color32::RED));
                    }
                    Ok(scope) => {
                        let options: Vec<&str> = scope
                            .privileges()
                            .iter()
                            .copied()
                            .chain([GRANT_OPTION])
                            .collect();
                        egui::Grid::new("privilege_checkboxes")
                            .num_columns(3)
                            .show(ui, |ui| {
                                for (i, privilege) in options.iter().enumerate() {
                                    let mut on = editor.wanted.contains(*privilege);
                                    if ui.checkbox(&mut on, *privilege).changed() {
                                        if on {
                                            editor.wanted.insert(privilege.to_string());
                                        } else {
                                            editor.wanted.remove(*privilege);
                                        }
                                    }
                                    if i % 3 == 2 {
                                        ui.end_row();
                                    }
                                }
                            });
                        ui.horizontal(|ui| {
                            if ui.button("Vše").clicked() {
                                editor.wanted =
                                    options.iter().map(|p| p.to_string()).collect();
                            }
                            if ui.button("Nic").clicked() {
                                editor.wanted.clear();
                            }
                            if ui.button("Zkontrolovat změnu…").clicked() {
                                let (grant, revoke) =
                                    privilege_diff(&current(scope), &editor.wanted);
                                review = Some(Change::Privileges {
                                    account: editor.account.clone(),
                                    scope: scope.clone(),
                                    grant,
                                    revoke,
                                });
                            }
                        });
                    }
                }
            });
        if let Some(change) = review {
            match preview(&change) {
                Ok(_) => self.confirm(change),
                Err(error) => self.message = error.to_string(),
            }
        }
        if open {
            self.privilege_editor = Some(editor);
        }
    }
    fn properties_window(&mut self, ctx: &egui::Context) {
        let Some(mut editor) = self.properties_editor.take() else {
            return;
        };
        let mut open = true;
        let mut review = None;
        egui::Window::new(format!(
            "Vlastnosti účtu • {}",
            safe_text(&editor.account.label())
        ))
        .id(egui::Id::new("properties_editor"))
        .collapsible(false)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.checkbox(&mut editor.locked, "Účet zamčen (nelze se přihlásit)");
            ui.checkbox(
                &mut editor.expire,
                "Nechat heslo vypršet (uživatel ho musí změnit při přihlášení)",
            );
            ui.label("Vyžadovat TLS:");
            if editor.tls == TlsRequirement::Specified {
                ui.label("Účet má konkrétní požadavek (vydavatel/subjekt); Harbor ho nemění.");
            } else {
                ui.horizontal_wrapped(|ui| {
                    for tls in [
                        TlsRequirement::None,
                        TlsRequirement::Ssl,
                        TlsRequirement::X509,
                    ] {
                        ui.radio_value(&mut editor.tls, tls, tls.label());
                    }
                });
            }
            ui.label("Limity (0 = bez limitu):");
            egui::Grid::new("limits").show(ui, |ui| {
                for (label, value) in [
                    ("Dotazy za hodinu", &mut editor.limits.queries_per_hour),
                    ("Změny za hodinu", &mut editor.limits.updates_per_hour),
                    (
                        "Připojení za hodinu",
                        &mut editor.limits.connections_per_hour,
                    ),
                    ("Souběžná spojení", &mut editor.limits.user_connections),
                ] {
                    ui.label(label);
                    ui.add(egui::DragValue::new(value).range(0..=4_294_967_295u64));
                    ui.end_row();
                }
            });
            if ui.button("Zkontrolovat změnu…").clicked() {
                review = Some(Change::AlterAccount {
                    account: editor.account.clone(),
                    locked: editor.locked,
                    expire_password: editor.expire,
                    tls: (editor.tls != TlsRequirement::Specified).then_some(editor.tls),
                    limits: editor.limits,
                });
            }
        });
        if let Some(change) = review {
            self.confirm(change);
        }
        if open {
            self.properties_editor = Some(editor);
        }
    }
    fn dialogs(&mut self, ctx: &egui::Context) {
        let p = Palette::new(self.theme);
        if self.ask.is_none()
            && self.confirmation.is_none()
            && self.delete_profile.is_none()
            && !ctx.memory(|m| m.any_popup_open())
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.draft = None;
            self.privilege_editor = None;
            self.properties_editor = None;
            self.restore_open = false;
            self.backup_form_open = false;
            self.schedule_open = false;
            self.config_variable = None;
        }
        if let Some(draft) = self.draft {
            self.draft_window(ctx, draft);
        }
        self.privilege_window(ctx);
        self.properties_window(ctx);
        self.restore_window(ctx);
        self.backup_form_window(ctx);
        self.config_window(ctx);
        self.schedule_window(ctx);
        self.ask_modal(ctx);
        if let Some(id) = self.delete_profile.clone() {
            let name = self
                .settings
                .profile(&id)
                .map(|p| safe_text(&p.name))
                .unwrap_or_else(|| "(už neexistuje)".into());
            egui::Modal::new(egui::Id::new("confirm_profile_delete"))
                .frame(panel_frame(p).inner_margin(21.))
                .show(ctx, |ui| {
                    ui.set_width(440.);
                    ui.heading("Odstranit uložený profil?");
                    ui.label(format!(
                        "Profil „{name}“ bude odstraněn z konfigurace. Server se nemění."
                    ));
                    ui.horizontal(|ui| {
                        let cancel = ui.button("Zrušit");
                        if self.confirmation_focus {
                            cancel.request_focus();
                            self.confirmation_focus = false;
                        }
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) || cancel.clicked() {
                            self.delete_profile = None;
                        }
                        if ui.add(p.danger("Odstranit profil")).clicked() {
                            self.confirm_delete_profile();
                        }
                    });
                });
        }
        if let Some(change) = self.confirmation.clone() {
            let sql = preview(&change);
            egui::Modal::new(egui::Id::new("confirm_change")).frame(panel_frame(p).inner_margin(21.)).show(ctx, |ui| {
                ui.set_width(590.);
                ui.heading("Potvrdit změnu na serveru");
                if let Some(profile)=&self.session.profile {
                    if self.session.snapshot.as_ref().is_some_and(|s| s.demo) {
                        ui.label(emphasis("DEMO  ·  Simulace bez připojení k serveru").color(p.warn));
                    } else {
                        ui.label(emphasis(format!("{}  ·  {}",safe_text(&profile.name),endpoint(profile))));
                    }
                }
                ui.separator();
                ui.label(safe_text(&change.summary()));
                let valid = egui::ScrollArea::vertical().max_height(ctx.screen_rect().height()*0.32).show(ui,|ui| {
                if let Change::KillQuery { target } | Change::KillConnection{target} = &change {
                    ui.label(format!("{}@{}  ·  #{}  ·  {}",safe_text(&target.user),safe_text(&target.host),target.id,safe_text(&target.command)));
                    if !target.query.is_empty(){ui.monospace(safe_text(&target.query));}
                    if matches!(change,Change::KillConnection{..}){
                        ui.colored_label(p.warn,"Přeruší se celé spojení. Server vrátí případnou otevřenou transakci zpět.");
                    }
                }
                match &sql {
                    Ok(sql) => {
                        ui.label(emphasis("Náhled SQL"));
                        egui::Frame::new().inner_margin(12.).corner_radius(6.).fill(p.bg).show(ui,|ui| {
                            ui.set_min_width(ui.available_width());
                            ui.monospace(sql.lines().map(safe_text).collect::<Vec<_>>().join("\n"));
                        });
                        true
                    }
                    Err(error) => {
                        ui.label(RichText::new(error.to_string()).color(p.severity(Severity::Critical)));
                        false
                    }
                }
                }).inner;
                let current=self.current_target(&change);
                if !current {ui.colored_label(p.warn,"Cílové spojení nebo dotaz se změnil. Znovu otevřete detail.");}
                if !self.can_write(){ui.colored_label(p.warn,"Zápis není povolen. Ověřte režim profilu a stav spojení.");}
                if matches!(change, Change::Maintenance { action: Maintenance::Optimize | Maintenance::Repair, .. }) {
                    ui.label("Během údržby se data v Harboru neobnovují; velká tabulka může být po dobu operace zamčená.");
                }
                if let Some(name) = change.destructive_name() {
                    ui.label(
                        RichText::new(format!(
                            "Nevratná operace. Pro potvrzení napište název: {}",
                            safe_text(name)
                        ))
                        .strong(),
                    );
                    ui.text_edit_singleline(&mut self.confirm_text);
                }
                let unlocked = unlocked(&change, &self.confirm_text);
                let terminate=match &change {
                    Change::KillConnection{target}=>Some((std::time::Instant::now(),target.id)),
                    _=>None,
                };
                ui.horizontal(|ui| {
                    let cancel = ui.button("Zrušit");
                    if self.confirmation_focus {
                        cancel.request_focus();
                        self.confirmation_focus = false;
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) || cancel.clicked() {
                        self.confirmation = None;
                    }
                    if ui
                        .add_enabled(
                            valid
                                && unlocked
                                && !self.session.worker.busy
                                && self.can_write() && current,
                            p.danger("Provést změnu"),
                        )
                        .clicked()
                        && self.session.request(Operation::Apply(change))
                    {
                        self.jobs.terminated=terminate;
                        self.write_submitted();
                        self.confirmation = None;
                        self.confirm_text.clear();
                        self.draft = None;
                        self.privilege_editor = None;
                        self.properties_editor = None;
                        self.change_password.clear();
                    }
                });
            });
        }
    }
}
impl eframe::App for Harbor {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.render(ctx);
    }
}
impl Harbor {
    fn render(&mut self, ctx: &egui::Context) {
        self.tick();
        self.sync_server_scope();
        self.autoload();
        self.host_autoload();
        // Results arrive over a channel egui cannot see: poll quickly only while work is
        // in flight, otherwise wake for the next refresh.
        ctx.request_repaint_after(if self.updates.busy {
            std::time::Duration::from_millis(100)
        } else {
            self.session.next_wakeup(self.settings.refresh_seconds)
        });
        let p = Palette::new(self.theme);
        if self.styled != Some(self.theme) {
            self.style(ctx, p);
            self.styled = Some(self.theme);
        }
        self.shortcuts(ctx);
        self.shell(ctx, p);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.bg)
                    .inner_margin(egui::Margin::symmetric(24, 16)),
            )
            .show(ctx, |ui| {
                if self.dialog_open() {
                    ui.disable();
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(PAGES[self.page]).font(p.title(27.)));
                    if self.page == OVERVIEW {
                        if let Some(s) = &self.session.snapshot {
                            ui.label(
                                RichText::new(format!(
                                    "MariaDB {}   ·   {}",
                                    safe_text(&s.version),
                                    safe_text(&s.timezone)
                                ))
                                .color(p.muted),
                            );
                        }
                    } else {
                        ui.label(RichText::new(page_subtitle(self.page)).color(p.muted));
                    }
                });
                ui.add_space(4.);
                if self.restoring() {
                    banner(ui,p,Severity::Warning,"Probíhá obnova nebo načítání nového snímku. Zápisy jsou dočasně zablokované.",None);
                }
                if self.session.stale && self.session.snapshot.is_some() {
                    banner(
                        ui,
                        p,
                        Severity::Warning,
                        "Data nejsou aktuální — ověřte spojení.",
                        None,
                    );
                }
                if let Some(error) = self.session.error.clone() {
                    banner(ui, p, Severity::Critical, &format!("CHYBA: {error}"), None);
                }
                if !self.message.is_empty() {
                    let message = self.message.clone();
                    if banner(ui, p, Severity::Info, &message, Some("Zavřít")) {
                        self.message.clear();
                    }
                }
                ui.add_space(6.0);
                if self.pending_detail(ui,p) || (self.restoring() && !matches!(self.page,BACKUPS|SETTINGS|CONNECTION)) {
                    return;
                }
                if self.session.snapshot.is_none()
                    && !matches!(self.page, CONNECTION | SETTINGS | BACKUPS | SERVICE)
                {
                    self.offline(ui, p);
                    return;
                }
                match self.page {
                    SETTINGS => self.settings(ui, p),
                    DATABASES => self.databases(ui, p),
                    ACCOUNTS => self.accounts(ui, p),
                    PROCESSES => self.processes(ui, p),
                    VARIABLES => self.variables(ui, p),
                    HEALTH => self.health(ui, p),
                    BACKUPS => self.backups_page(ui, p),
                    SERVICE => self.service_page(ui, p),
                    PERFORMANCE => self.performance_page(ui, p),
                    REPLICATION => self.replication_page(ui, p),
                    CONSOLE => self.console_page(ui, p),
                    COMPARE => self.compare_page(ui, p),
                    CONNECTION => self.connection(ui, p),
                    _ => self.overview(ui, p),
                }
            });
        self.quick_switch(ctx, p);
        self.dialogs(ctx);
        self.protect_close(ctx);
    }
}
/// Writes a file readable by the owner only; empty path = ~/harbor-export-<time>.csv.
fn write_private(path: &str, content: &str) -> std::result::Result<String, String> {
    use std::io::Write;
    let home = || std::env::home_dir().ok_or("Domovský adresář není dostupný.");
    let path = if path.trim().is_empty() {
        let stamp: String = utc_timestamp(std::time::SystemTime::now())
            .chars()
            .filter(|c| c.is_ascii_digit())
            .collect();
        home()?
            .join(format!("harbor-export-{stamp}.csv"))
            .display()
            .to_string()
    } else if let Some(rest) = path.trim().strip_prefix("~/") {
        home()?.join(rest).display().to_string()
    } else {
        path.trim().to_string()
    };
    let mut file =
        create_private_file(&path).map_err(|e| format!("Soubor {path} nelze vytvořit: {e}"))?;
    file.write_all(content.as_bytes())
        .map_err(|e| format!("Zápis do {path} selhal: {e}"))?;
    Ok(path)
}
/// Short description under the page title.
fn page_subtitle(page: usize) -> &'static str {
    match page {
        OVERVIEW => "stav a provoz připojeného serveru",
        DATABASES => "velikosti, tabulky, struktura a údržba",
        ACCOUNTS => "účty, role a jejich oprávnění",
        PROCESSES => "kdo je připojen a co právě běží",
        VARIABLES => "parametry serveru a jejich změna za běhu",
        HEALTH => "kontrola bezpečnosti, výkonu a údržby",
        SERVICE => "spuštění a zastavení, disk, logy a trvalá konfigurace",
        PERFORMANCE => "nejnáročnější dotazy podle celkového času",
        REPLICATION => "repliky, Galera a binární logy",
        CONSOLE => "jeden příkaz SQL; čtení bezpečně, zápis po potvrzení",
        COMPARE => "proměnné, účty a schémata dvou serverů vedle sebe",
        BACKUPS => "zálohy do ZIP, obnova a plánování",
        CONNECTION => "profily serverů MariaDB",
        _ => "vzhled, chování aplikace a aktualizace",
    }
}
/// Frame of a list or detail panel.
fn panel_frame(p: Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(p.radius.min(10))
        .inner_margin(12.0)
}
/// The row of filters and page actions above the panes.
fn toolbar(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_wrapped(add);
    ui.add_space(6.0);
}
fn search(ui: &mut egui::Ui, text: &mut String) {
    let id = egui::Id::new("page-filter");
    if ui.is_enabled()
        && ui.memory(|m| m.has_focus(id) || m.had_focus_last_frame(id))
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        text.clear();
        ui.memory_mut(|m| m.surrender_focus(id));
    }
    ui.add(
        egui::TextEdit::singleline(text)
            .id(id)
            .hint_text("Filtrovat…     Ctrl+F")
            .margin(egui::Margin::symmetric(10, 7))
            .desired_width(198.0),
    );
    if !text.is_empty()
        && ui
            .button("×")
            .on_hover_text("Vymazat filtr (Esc)")
            .clicked()
    {
        text.clear();
    }
}
fn empty_detail(ui: &mut egui::Ui, p: Palette, text: &str) {
    panel_frame(p).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        ui.centered_and_justified(|ui| {
            ui.label(RichText::new(text).color(p.muted));
        });
    });
}
/// A coloured message line; returns true when its button was clicked.
fn banner(
    ui: &mut egui::Ui,
    p: Palette,
    severity: Severity,
    text: &str,
    button: Option<&str>,
) -> bool {
    let mut clicked = false;
    let color = p.severity(severity);
    egui::Frame::new()
        .fill(color.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.6)))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(RichText::new(safe_text(text)).color(p.ink)).wrap());
                if let Some(label) = button {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        clicked = ui.button(label).clicked();
                    });
                }
            });
        });
    clicked
}
/// One table cell: single line, cut with an ellipsis, full text on hover.
fn cell(ui: &mut egui::Ui, text: &str) {
    let text = safe_text(text);
    ui.add(egui::Label::new(&text).truncate())
        .on_hover_text(text);
}
/// A data table with a sticky header, resizable columns and clickable rows. Returns
/// the clicked row. `max_height` limits it inside a scrolling detail.
#[allow(clippy::too_many_arguments)]
fn data_table(
    ui: &mut egui::Ui,
    id: &str,
    headers: &[&str],
    widths: &[Option<f32>],
    rows: usize,
    selected: Option<usize>,
    max_height: Option<f32>,
    mut add_cell: impl FnMut(&mut egui::Ui, usize, usize),
) -> Option<usize> {
    use egui_extras::{Column, TableBuilder};
    if rows == 0 {
        ui.label(
            RichText::new("Žádné položky pro tento výběr.").color(ui.visuals().weak_text_color()),
        );
        return None;
    }
    let mut clicked = None;
    let focused = ui.memory(|m| m.focused());
    if max_height.is_none()
        && id != "console_rows"
        && ui.is_enabled()
        && (focused.is_none() || focused == Some(egui::Id::new("page-filter")))
    {
        use egui::Key::*;
        let step = |key| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        let page = ((ui.available_height() - 31.) / 35.).floor().max(1.) as usize;
        if step(ArrowDown) {
            clicked = Some(selected.map_or(0, |index| index + 1).min(rows - 1));
        } else if step(ArrowUp) {
            clicked = Some(selected.unwrap_or(rows).saturating_sub(1));
        } else if step(PageDown) {
            clicked = Some((selected.unwrap_or(0) + page).min(rows - 1));
        } else if step(PageUp) {
            clicked = Some(selected.unwrap_or(rows).saturating_sub(page));
        }
    }
    // Size columns against the pane, not against a guessed remainder. A
    // horizontal scroll inside a split otherwise leaves the last column clipped.
    // TableBuilder adds cell padding and a trailing inset; keep the last
    // column inside the pane instead of clipping its final glyphs.
    let available = (ui.available_width() - 28.).max(80.);
    let gaps = 9. * (headers.len().saturating_sub(1) as f32) + 10.;
    let minima: Vec<f32> = headers
        .iter()
        .map(|label| {
            let title = ui
                .painter()
                .layout_no_wrap(safe_text(label), bold(12.), Color32::WHITE);
            (title.size().x + 12.).clamp(48., 168.)
        })
        .collect();
    let mut columns: Vec<f32> = widths
        .iter()
        .zip(&minima)
        .map(|(width, min)| width.unwrap_or(96.).max(*min))
        .collect();
    let mut min_total = columns.iter().sum::<f32>() + gaps;
    // Prefer fitting readable columns over hiding the last ones behind a scroll.
    if id != "console_rows" && min_total > available + 1. {
        let floor: Vec<f32> = minima
            .iter()
            .enumerate()
            .map(|(i, min)| {
                if id == "column-grid" {
                    match i {
                        0 => 88.,
                        1 => 118.,
                        2 => 48.,
                        3 => 70.,
                        4 => 52.,
                        _ => 108.,
                    }
                } else {
                    *min
                }
            })
            .collect();
        let floor_total = floor.iter().sum::<f32>() + gaps;
        if floor_total <= available + 1. {
            let overflow = min_total - available;
            let shrinkable: f32 = columns
                .iter()
                .zip(&floor)
                .map(|(column, min)| (*column - *min).max(0.))
                .sum();
            if shrinkable > 0. {
                for (column, min) in columns.iter_mut().zip(&floor) {
                    let room = (*column - *min).max(0.);
                    *column -= overflow * (room / shrinkable);
                }
            }
            min_total = columns.iter().sum::<f32>() + gaps;
        }
    }
    let scroll = id == "console_rows" || min_total > available + 1.;
    if !scroll {
        let fixed: f32 = columns
            .iter()
            .zip(widths)
            .filter(|(_, width)| width.is_some())
            .map(|(width, _)| *width)
            .sum();
        let flexible = widths.iter().filter(|width| width.is_none()).count();
        if flexible > 0 {
            let leftover = (available - gaps - fixed).max(0.) / flexible as f32;
            for (column, width) in columns.iter_mut().zip(widths) {
                if width.is_none() {
                    *column = leftover.max(*column);
                }
            }
        } else if !columns.is_empty() {
            let extra = (available - gaps - columns.iter().sum::<f32>()).max(0.);
            *columns.last_mut().unwrap() += extra;
        }
    }
    let muted = ui.visuals().widgets.noninteractive.fg_stroke.color;
    let header_fill = ui.visuals().panel_fill;
    let accent = ui.visuals().hyperlink_color;
    let mut draw = |ui: &mut egui::Ui| {
        ui.spacing_mut().item_spacing = Vec2::new(9., 3.);
        if scroll {
            ui.set_min_width(columns.iter().sum::<f32>() + gaps);
        }
        let mut table = TableBuilder::new(ui)
            .id_salt((id, available.round() as u16))
            .striped(true)
            .resizable(true)
            .sense(if id == "console_rows" {
                egui::Sense::hover()
            } else {
                egui::Sense::click()
            })
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .auto_shrink([false, max_height.is_some()])
            .min_scrolled_height(0.0);
        if let Some(index) = clicked {
            table = table.scroll_to_row(index, None);
        }
        if let Some(height) = max_height {
            table = table.max_scroll_height(height);
        }
        for width in &columns {
            table = table.column(Column::initial(*width).at_least(40.0).clip(true));
        }
        table
            .header(31.0, |mut header| {
                for title in headers {
                    header.col(|ui| {
                        ui.painter().rect_filled(
                            ui.max_rect().expand2(Vec2::new(4., 0.)),
                            0.,
                            header_fill,
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(safe_text(title)).font(bold(12.)).color(muted),
                            )
                            .truncate(),
                        )
                        .on_hover_text(safe_text(title));
                    });
                }
            })
            .body(|body| {
                body.rows(32.0, rows, |mut row| {
                    let index = row.index();
                    row.set_selected(selected == Some(index));
                    for column in 0..headers.len() {
                        row.col(|ui| {
                            // Cell text must not capture the click (text selection cursor):
                            // the whole row selects.
                            ui.style_mut().interaction.selectable_labels = false;
                            if column == 0 && id != "console_rows" {
                                ui.style_mut().override_font_id = Some(bold(14.));
                                if selected == Some(index) {
                                    ui.visuals_mut().override_text_color = Some(accent);
                                }
                            }
                            add_cell(ui, index, column)
                        });
                    }
                    if row.response().clicked() {
                        clicked = Some(index);
                    }
                });
            });
    };
    if scroll {
        egui::ScrollArea::horizontal()
            .id_salt((id, "wide"))
            .auto_shrink([false, true])
            .show(ui, &mut draw);
    } else {
        draw(ui);
    }
    clicked
}
/// Dialog windows open in the middle of the window.
fn centered_window<'a>(title: &'a str, ctx: &egui::Context) -> egui::Window<'a> {
    egui::Window::new(title)
        .id(egui::Id::new(title))
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.screen_rect().center())
        .collapsible(false)
        .resizable(true)
        .max_height(ctx.screen_rect().height() - 90.)
        .vscroll(true)
        .default_width(580.0)
}
/// Destructive changes need the object's name typed exactly.
fn unlocked(change: &Change, typed: &str) -> bool {
    change.destructive_name().is_none_or(|name| typed == name)
}
fn sort_tables(tables: &mut [&TableInfo], sort: TableSort) {
    match sort {
        TableSort::Name => tables.sort_by(|a, b| a.name.cmp(&b.name)),
        TableSort::Rows => tables.sort_by(|a, b| b.rows.cmp(&a.rows)),
        TableSort::Size => tables.sort_by_key(|t| std::cmp::Reverse(t.bytes())),
        TableSort::Free => tables.sort_by_key(|t| std::cmp::Reverse(t.free_bytes)),
    }
}
/// Value with a readable size for large byte counts.
fn variable_value(v: &Variable) -> String {
    match v.value.parse::<u64>() {
        Ok(n) if v.var_type.contains("INT") && n >= 1_048_576 => {
            format!("{} ({})", v.value, human_bytes(n))
        }
        _ => v.value.clone(),
    }
}
fn origin_label(v: &Variable) -> &'static str {
    match v.origin.as_str() {
        "COMPILE-TIME" => "výchozí",
        "CONFIG" => "konfigurace",
        "COMMAND-LINE" => "příkazová řádka",
        "SQL" => "změněno za běhu",
        "AUTO" => "automaticky",
        "ENVIRONMENT" => "prostředí",
        _ => "—",
    }
}
fn detail_grid(ui: &egui::Ui, id: &str) -> egui::Grid {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([18., 6.])
        .max_col_width(((ui.available_width() - 24.) * 0.5).max(100.))
}
fn field(ui: &mut egui::Ui, label: &str, value: &mut String, password: bool) -> egui::Response {
    ui.label(emphasis(label));
    ui.add(
        egui::TextEdit::singleline(value)
            .password(password)
            .margin(egui::Margin::symmetric(10, 7))
            .desired_width(ui.available_width().min(780.0)),
    )
}
#[cfg(test)]
mod tests;
#[cfg(debug_assertions)]
pub mod tour;
