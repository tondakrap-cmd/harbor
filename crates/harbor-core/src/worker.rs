use crate::*;
use std::{
    collections::VecDeque,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
use tokio::sync::{mpsc as async_mpsc, watch};

pub enum Operation {
    TestConnection {
        profile: Profile,
        password: Secret,
    },
    Connect {
        profile: Profile,
        password: Secret,
        demo: bool,
    },
    Disconnect,
    Refresh,
    /// Detail of a database (tables, sizes, object counts).
    Tables(String),
    /// Columns, indexes, foreign keys and DDL of one table.
    Table {
        database: String,
        table: String,
    },
    /// Grants, roles and properties of an account or role.
    Grants(Account),
    Variables,
    Health,
    Apply(Change),
    /// Backup or restore in the background with its own connection.
    StartJob(JobSpec),
    Locks,
    Performance,
    Replication,
    /// Compares the connected server with another saved profile.
    Compare {
        left_name: String,
        right: Profile,
        password: Secret,
        areas: Areas,
    },
    /// One console statement (already classified) on its own connection.
    Console {
        database: String,
        statement: String,
        kind: ConsoleKind,
    },
}
/// Which request a response answers; decides whether a failure means lost connectivity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperationKind {
    TestConnection,
    Connect,
    Disconnect,
    Refresh,
    Tables,
    Table,
    Grants,
    Variables,
    Health,
    Apply,
    StartJob,
    Locks,
    Performance,
    Replication,
    Console,
    Compare,
}
impl Operation {
    fn writes(&self) -> bool {
        matches!(
            self,
            Self::Apply(_)
                | Self::Console {
                    kind: ConsoleKind::Write,
                    ..
                }
        ) || matches!(self, Self::StartJob(spec) if spec.is_restore())
    }

    pub fn kind(&self) -> OperationKind {
        match self {
            Self::TestConnection { .. } => OperationKind::TestConnection,
            Self::Connect { .. } => OperationKind::Connect,
            Self::Disconnect => OperationKind::Disconnect,
            Self::Refresh => OperationKind::Refresh,
            Self::Tables(_) => OperationKind::Tables,
            Self::Table { .. } => OperationKind::Table,
            Self::Grants(_) => OperationKind::Grants,
            Self::Variables => OperationKind::Variables,
            Self::Health => OperationKind::Health,
            Self::Apply(_) => OperationKind::Apply,
            Self::StartJob(_) => OperationKind::StartJob,
            Self::Locks => OperationKind::Locks,
            Self::Performance => OperationKind::Performance,
            Self::Replication => OperationKind::Replication,
            Self::Console { .. } => OperationKind::Console,
            Self::Compare { .. } => OperationKind::Compare,
        }
    }
}
pub enum Response {
    ConnectionTested(Result<()>),
    Snapshot(Snapshot),
    Tables(DatabaseDetail),
    Table(TableDetail),
    Grants(AccountDetail),
    Variables(Vec<Variable>),
    Health(Vec<Finding>),
    /// Server messages of the change (maintenance output); usually empty.
    Changed(Vec<String>),
    JobStarted(Job),
    Locks(LockReport),
    Performance(Performance),
    Replication(Replication),
    ConsoleStarted(ConsoleJob),
    CompareStarted(CompareJob),
    Disconnected,
}
/// Reads must finish quickly; table maintenance (OPTIMIZE of a large table) may not.
fn timeout(kind: OperationKind, maintenance: bool) -> Duration {
    match kind {
        OperationKind::Apply if maintenance => Duration::from_secs(30 * 60),
        OperationKind::Health => Duration::from_secs(60),
        _ => Duration::from_secs(15),
    }
}
struct Request {
    generation: u64,
    operation: Operation,
    invalidate_sizes: bool,
    job_profile: Option<Profile>,
}
// Keep the optional analysis and snapshot in the same generation-checked message
// without changing the public Response::Snapshot payload.
struct Completed {
    generation: u64,
    kind: OperationKind,
    result: Result<Response>,
    triage: Option<Triage>,
    job_profile: Option<Profile>,
}
enum RestorePhase {
    Idle,
    Starting,
    Running(Job),
    AwaitingSnapshot,
}
pub struct Worker {
    tx: async_mpsc::UnboundedSender<Request>,
    rx: mpsc::Receiver<Completed>,
    triage: Option<Triage>,
    cancel: watch::Sender<u64>,
    generation: u64,
    profile: Option<Profile>,
    pub busy: bool,
    write_in_flight: bool,
    starting_jobs: usize,
    restore: RestorePhase,
    invalidate_sizes: bool,
    stale: bool,
}
impl Default for Worker {
    fn default() -> Self {
        Self::new()
    }
}
impl Worker {
    pub fn new() -> Self {
        // Unbounded: at most one read/write is in flight (busy flag), so the queue only
        // grows by user-initiated server switches. A bounded queue could refuse a switch
        // after its cancellation was already published.
        let (tx, mut requests) = async_mpsc::unbounded_channel::<Request>();
        let (results, rx) = mpsc::channel();
        let (cancel, mut cancellation) = watch::channel(0u64);
        std::thread::spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(_) => {
                    let _ = results.send(Completed {
                        generation: 0,
                        kind: OperationKind::Connect,
                        result: Err(Error::Network),
                        triage: None,
                        job_profile: None,
                    });
                    return;
                }
            };
            runtime.block_on(async move {
                let mut backend: Option<Backend> = None;
                while let Some(request) = requests.recv().await {
                    let kind = request.operation.kind();
                    // An accepted job owns the backend preceding the next switch
                    // in this FIFO. Always deliver its handle (or start error).
                    if kind != OperationKind::StartJob && request.generation != *cancellation.borrow_and_update() { continue; }
                    if request.invalidate_sizes {
                        if let Some(b) = &mut backend {
                            b.invalidate_sizes();
                        }
                    }
                    let limit = timeout(kind, matches!(request.operation, Operation::Apply(Change::Maintenance { .. })));
                    let mut triage = None;
                    let result = tokio::select! {
                        biased;
                        _ = cancellation.changed(), if kind != OperationKind::StartJob => { backend = None; continue; },
                        result = tokio::time::timeout(limit, execute(&mut backend, request.operation, &mut triage)) => result.unwrap_or(Err(Error::Timeout)),
                    };
                    if results.send(Completed { generation: request.generation, kind, result, triage, job_profile: request.job_profile }).is_err() { break; }
                }
            });
        });
        Self {
            tx,
            rx,
            triage: None,
            cancel,
            generation: 0,
            profile: None,
            busy: false,
            write_in_flight: false,
            starting_jobs: 0,
            restore: RestorePhase::Idle,
            invalidate_sizes: false,
            stale: true,
        }
    }
    pub fn send(&mut self, operation: Operation) -> bool {
        self.try_send(operation).is_ok()
    }
    /// Like `send`, but a refused operation is handed back so it can be queued.
    pub fn try_send(&mut self, operation: Operation) -> std::result::Result<(), Box<Operation>> {
        let switch = matches!(
            &operation,
            Operation::Connect { .. } | Operation::Disconnect
        );
        if switch && self.switch_blocked() {
            return Err(Box::new(operation));
        }
        if self.busy && !switch {
            return Err(Box::new(operation));
        }
        if operation.writes()
            && (self.stale
                || !matches!(self.restore, RestorePhase::Idle)
                || self.profile.as_ref().is_some_and(|p| p.read_only))
        {
            return Err(Box::new(operation));
        }
        if matches!(&operation, Operation::StartJob(spec) if spec.needs_server())
            && !matches!(self.restore, RestorePhase::Idle)
        {
            return Err(Box::new(operation));
        }
        if switch {
            self.generation += 1;
            self.profile = match &operation {
                Operation::Connect { profile, .. } => Some(profile.clone()),
                _ => None,
            };
            self.triage = None;
            self.restore = RestorePhase::Idle;
            self.invalidate_sizes = false;
            self.stale = true;
            self.cancel.send_replace(self.generation);
        }
        let start = matches!(&operation, Operation::StartJob(_));
        let restore = start && operation.writes();
        let writing = operation.writes() && !start;
        let invalidate_sizes = self.invalidate_sizes && matches!(&operation, Operation::Refresh);
        match self.tx.send(Request {
            generation: self.generation,
            operation,
            invalidate_sizes,
            job_profile: if start { self.profile.clone() } else { None },
        }) {
            Ok(()) => {
                if restore {
                    self.restore = RestorePhase::Starting;
                }
                self.starting_jobs += usize::from(start);
                if invalidate_sizes {
                    self.invalidate_sizes = false;
                }
                self.busy = true;
                self.write_in_flight = writing;
                Ok(())
            }
            // Only when the worker thread is gone; nothing is in flight any more.
            Err(error) => {
                self.busy = false;
                self.write_in_flight = false;
                Err(Box::new(error.0.operation))
            }
        }
    }
    /// Changes whenever the target server changes (connect, demo, disconnect).
    /// UIs compare it to drop selections and drafts bound to the previous server.
    pub fn generation(&self) -> u64 {
        self.generation
    }
    fn switch_blocked(&self) -> bool {
        self.write_in_flight
            || matches!(
                self.restore,
                RestorePhase::Starting | RestorePhase::Running(_)
            )
    }
    fn require_post_restore_snapshot(&mut self) {
        self.stale = true;
        self.invalidate_sizes = true;
        self.restore = RestorePhase::AwaitingSnapshot;
    }
    pub fn poll(&mut self) -> Option<(OperationKind, Result<Response>)> {
        // A standalone worker has no Session::finish_jobs to schedule a refresh.
        if matches!(&self.restore, RestorePhase::Running(job) if job.finished()) {
            self.require_post_restore_snapshot();
        }
        self.poll_with_generation(false)
            .map(|reply| (reply.kind, reply.result))
    }
    fn poll_with_generation(&mut self, include_old_jobs: bool) -> Option<Completed> {
        loop {
            match self.rx.try_recv() {
                Ok(mut completed) => {
                    let job = completed.kind == OperationKind::StartJob;
                    if job {
                        self.starting_jobs -= 1;
                    }
                    if completed.generation == self.generation {
                        self.busy = false;
                        self.write_in_flight = false;
                        if job && matches!(self.restore, RestorePhase::Starting) {
                            self.restore = match &completed.result {
                                Ok(Response::JobStarted(job)) => RestorePhase::Running(job.clone()),
                                _ => RestorePhase::Idle,
                            };
                        }
                        // A restore may have finished after this read was issued.
                        // Do not repopulate invalidated data from a late answer.
                        if self.invalidate_sizes
                            && matches!(
                                &completed.result,
                                Ok(Response::Snapshot(_)
                                    | Response::Tables(_)
                                    | Response::Table(_)
                                    | Response::Grants(_)
                                    | Response::Health(_)
                                    | Response::Locks(_)
                                    | Response::Performance(_)
                                    | Response::Replication(_))
                            )
                        {
                            continue;
                        }
                        if matches!(
                            completed.kind,
                            OperationKind::Connect | OperationKind::Refresh
                        ) {
                            self.stale = completed.result.is_err();
                            if !self.stale && matches!(self.restore, RestorePhase::AwaitingSnapshot)
                            {
                                self.restore = RestorePhase::Idle;
                            }
                        } else if matches!(completed.result, Err(Error::Network)) {
                            self.stale = true;
                        }
                        if completed.triage.is_some() {
                            self.triage = completed.triage.take();
                        }
                    } else if !(include_old_jobs && job) {
                        continue;
                    }
                    return Some(completed);
                }
                Err(mpsc::TryRecvError::Empty) => return None,
                // The worker thread ended (e.g. a panic): report it once instead of
                // leaving the UI "busy" forever.
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.starting_jobs = 0;
                    if matches!(self.restore, RestorePhase::Starting) {
                        self.restore = RestorePhase::Idle;
                    }
                    self.stale = true;
                    if !self.busy {
                        return None;
                    }
                    self.busy = false;
                    self.write_in_flight = false;
                    return Some(Completed {
                        generation: self.generation,
                        kind: OperationKind::Connect,
                        result: Err(Error::Worker),
                        triage: None,
                        job_profile: None,
                    });
                }
            }
        }
    }
}
async fn execute(
    backend: &mut Option<Backend>,
    operation: Operation,
    triage: &mut Option<Triage>,
) -> Result<Response> {
    match operation {
        Operation::TestConnection { profile, password } => {
            let result = async {
                let password = stored_password(&profile, password).await?;
                Backend::connect(&profile, password).await.map(|_| ())
            }
            .await;
            Ok(Response::ConnectionTested(result))
        }
        Operation::Connect {
            profile,
            password,
            demo,
        } => {
            *backend = None;
            let typed = !password.0.is_empty();
            let mut notice = None;
            *backend = Some(if demo {
                Backend::demo()
            } else {
                let password = stored_password(&profile, password).await?;
                let connected = Backend::connect(&profile, password.clone()).await?;
                // Only a password that just worked is remembered.
                if typed && profile.remember_password && !profile.id.is_empty() {
                    let login = profile.clone();
                    let stored = tokio::task::spawn_blocking(move || {
                        secrets::remember_login(&login, &password)
                    })
                    .await
                    .unwrap_or(Err(Error::Worker));
                    notice = Some(match stored {
                        Ok(()) => "Heslo je uložené v systémovém úložišti hesel.".to_string(),
                        Err(error) => format!("Heslo se nepodařilo zapamatovat: {error}"),
                    });
                }
                connected
            });
            let (mut snapshot, report) = backend
                .as_mut()
                .expect("connected")
                .snapshot_with_triage()
                .await?;
            *triage = Some(report);
            if let Some(notice) = notice {
                snapshot.notices.insert(0, notice);
            }
            Ok(Response::Snapshot(snapshot))
        }
        Operation::Disconnect => {
            *backend = None;
            Ok(Response::Disconnected)
        }
        operation => {
            let backend = backend.as_mut().ok_or_else(|| {
                Error::Validation("Nejprve připojte server nebo otevřete demo.".into())
            })?;
            match operation {
                Operation::Refresh => {
                    let (snapshot, report) = backend.snapshot_with_triage().await?;
                    *triage = Some(report);
                    Ok(Response::Snapshot(snapshot))
                }
                Operation::Tables(db) => Ok(Response::Tables(backend.database_detail(&db).await?)),
                Operation::Table { database, table } => Ok(Response::Table(
                    backend.table_detail(&database, &table).await?,
                )),
                Operation::Grants(account) => {
                    Ok(Response::Grants(backend.account_detail(&account).await?))
                }
                Operation::Variables => Ok(Response::Variables(backend.variables().await?)),
                Operation::Health => Ok(Response::Health(backend.health().await?)),
                Operation::Apply(change) => Ok(Response::Changed(backend.apply(change).await?)),
                Operation::Locks => Ok(Response::Locks(backend.locks().await?)),
                Operation::Performance => Ok(Response::Performance(backend.performance().await?)),
                Operation::Replication => Ok(Response::Replication(backend.replication().await?)),
                Operation::Console {
                    database,
                    statement,
                    kind,
                } => {
                    if kind == ConsoleKind::Write && backend.job_options().is_none() {
                        return Err(Error::Unsupported(
                            "Demo zápisové příkazy konzole neprovádí.".into(),
                        ));
                    }
                    Ok(Response::ConsoleStarted(crate::console::spawn(
                        backend.job_options(),
                        database,
                        statement,
                        kind,
                    )))
                }
                Operation::Compare {
                    left_name,
                    right,
                    password,
                    areas,
                } => Ok(Response::CompareStarted(crate::compare::spawn(
                    backend.job_options(),
                    left_name,
                    right,
                    password,
                    areas,
                ))),
                Operation::StartJob(spec) => {
                    if spec.needs_server() && backend.job_options().is_none() {
                        return Err(Error::Unsupported(
                            "Zálohy a obnova vyžadují skutečný server; demo nemá data.".into(),
                        ));
                    }
                    Ok(Response::JobStarted(crate::backup::spawn(
                        spec,
                        backend.job_options(),
                    )))
                }
                _ => unreachable!(),
            }
        }
    }
}
/// The typed password, or the stored one for profiles that remember it. The secret
/// service may ask the user to unlock it, so this runs off the async worker loop.
async fn stored_password(profile: &Profile, typed: Secret) -> Result<Secret> {
    if !typed.0.is_empty() || !profile.remember_password {
        return Ok(typed);
    }
    let profile = profile.clone();
    tokio::task::spawn_blocking(move || secrets::password_for(&profile, typed))
        .await
        .unwrap_or(Err(Error::Worker))
}
struct TrackedJob {
    job: Job,
    generation: u64,
    profile: Option<Profile>,
}
// Shared live data; navigation, forms and theme selection remain in each UI.
pub struct Session {
    pub worker: Worker,
    /// Shared, so UIs can hold it across a frame without copying all rows.
    pub snapshot: Option<Arc<Snapshot>>,
    /// Detail of `tables_for` (tables, sizes, object counts).
    pub database: Option<DatabaseDetail>,
    /// Database whose detail is in `database` (or is being loaded).
    pub tables_for: Option<String>,
    /// Detail of `table_for` (columns, indexes, foreign keys, DDL).
    pub table: Option<TableDetail>,
    pub table_for: Option<(String, String)>,
    /// Detail of `grants_for` (grants, roles, properties).
    pub account: Option<AccountDetail>,
    /// Account whose detail is in `account` (or is being loaded).
    pub grants_for: Option<Account>,
    pub variables: Option<Vec<Variable>>,
    /// Last health check result and when it ran.
    pub health: Option<(Instant, Vec<Finding>)>,
    /// Output of the last change (e.g. CHECK TABLE messages).
    pub change_output: Vec<String>,
    /// Background jobs (backups, restores, verifications), newest last. They keep
    /// running across server switches; each has its own connection.
    pub jobs: Vec<Job>,
    // Completion tracking is independent of the removable UI history.
    tracked_jobs: Vec<TrackedJob>,
    /// Commands on the server machine (service, logs, configuration); None when the
    /// profile has no host access.
    pub host: Option<HostWorker>,
    pub host_status: Option<ServiceStatus>,
    pub host_logs: Option<Vec<String>>,
    pub host_config: Option<HarborConfig>,
    /// Last host error (shown on the service page, not as a session error).
    pub host_error: Option<String>,
    /// Result of the last service action or configuration write.
    pub host_message: Option<String>,
    /// Statement statistics aggregated from the slow log file (read via host access).
    pub host_slow_log: Option<Vec<StatementStat>>,
    pub locks: Option<LockReport>,
    pub performance: Option<Performance>,
    pub replication: Option<Replication>,
    /// The last console statement and its (pending) result.
    pub console: Option<ConsoleJob>,
    /// Console statements of this session, newest last (memory only).
    pub console_history: Vec<String>,
    /// The last server comparison.
    pub compare: Option<CompareJob>,
    /// Read-only for UIs; set through the session so `error_at` stays in sync.
    pub error: Option<String>,
    pub error_at: Instant,
    pub test_result: Option<String>,
    pub test_result_at: Instant,
    test_seq: u64,
    latest_test: u64,
    outstanding_tests: VecDeque<u64>,
    pub status: String,
    pub stale: bool,
    pub history: VecDeque<f64>,
    pub qps: Option<f64>,
    pub profile: Option<Profile>,
    pub last_refresh: Instant,
    rate: Rate,
    /// Connectivity errors clear on the next good snapshot; operation errors (a refused
    /// write, missing privilege) stay until the user's next action.
    error_is_connectivity: bool,
    /// User-requested reads that arrived while the worker was busy (at most one per
    /// kind), tagged with the worker generation so none runs against another server.
    pending: VecDeque<(u64, Operation)>,
}
impl Default for Session {
    fn default() -> Self {
        Self {
            worker: Worker::new(),
            snapshot: None,
            database: None,
            tables_for: None,
            table: None,
            table_for: None,
            account: None,
            grants_for: None,
            variables: None,
            health: None,
            change_output: Vec::new(),
            jobs: Vec::new(),
            tracked_jobs: Vec::new(),
            host: None,
            host_status: None,
            host_logs: None,
            host_config: None,
            host_error: None,
            host_message: None,
            host_slow_log: None,
            locks: None,
            performance: None,
            replication: None,
            console: None,
            console_history: Vec::new(),
            compare: None,
            error: None,
            error_at: Instant::now(),
            test_result: None,
            test_result_at: Instant::now(),
            test_seq: 0,
            latest_test: 0,
            outstanding_tests: VecDeque::new(),
            status: "Odpojeno".into(),
            stale: false,
            history: VecDeque::new(),
            qps: None,
            profile: None,
            last_refresh: Instant::now(),
            rate: Rate::default(),
            error_is_connectivity: false,
            pending: VecDeque::new(),
        }
    }
}
impl Session {
    /// Analysis of the last successful refresh; never triggers a database read.
    pub fn triage(&self) -> Triage {
        if self.snapshot.is_none() {
            return Triage::unavailable("Chybí snímek serveru.");
        }
        if self.stale {
            return Triage::unavailable("Data nejsou aktuální. Ověřte spojení a obnovte snímek.");
        }
        self.worker
            .triage
            .clone()
            .unwrap_or_else(|| Triage::unavailable("Chybí měření serveru."))
    }

    fn clear_details(&mut self) {
        self.clear_database_details();
        self.variables = None;
        self.host_status = None;
        self.host_logs = None;
        self.host_config = None;
        self.host_error = None;
        self.host_message = None;
        self.console = None;
    }
    fn clear_database_details(&mut self) {
        self.database = None;
        self.tables_for = None;
        self.table = None;
        self.table_for = None;
        self.account = None;
        self.grants_for = None;
        self.health = None;
        self.change_output.clear();
        self.host_slow_log = None;
        self.locks = None;
        self.performance = None;
        self.replication = None;
        self.compare = None;
    }
    /// Compares the connected server with a saved profile (password typed or stored).
    pub fn compare_with(&mut self, right: Profile, password: Secret, areas: Areas) -> Result<()> {
        if self.compare.as_ref().is_some_and(CompareJob::running) {
            return Err(Error::Validation("Porovnání už běží.".into()));
        }
        let left = self
            .profile
            .clone()
            .ok_or_else(|| Error::Validation("Nejprve se připojte k serveru.".into()))?;
        if !areas.variables && !areas.accounts && !areas.schema {
            return Err(Error::Validation("Vyberte, co porovnat.".into()));
        }
        if self.request(Operation::Compare {
            left_name: left.name,
            right,
            password,
            areas,
        }) {
            Ok(())
        } else {
            Err(Error::Validation(
                "Jiná operace právě běží; zkuste to za chvíli.".into(),
            ))
        }
    }
    /// True when the connected profile forbids changes (production safety).
    pub fn read_only(&self) -> bool {
        self.profile.as_ref().is_some_and(|p| p.read_only)
    }
    /// Includes the handoff, replay, and the first successful refresh after replay.
    pub fn restore_blocks_writes(&self) -> bool {
        !matches!(self.worker.restore, RestorePhase::Idle)
    }
    pub fn write_in_flight(&self) -> bool {
        self.worker.write_in_flight
    }
    /// Apply, write console, host changes, restore, or a backup still in flight.
    /// Periodic reads and local Verify do not count.
    pub fn has_unfinished_writes(&self) -> bool {
        self.write_in_flight()
            || self.restore_blocks_writes()
            || self
                .console
                .as_ref()
                .is_some_and(|job| job.running() && job.write)
            || self
                .host
                .as_ref()
                .is_some_and(|host| host.busy && host.write)
            || self
                .tracked_jobs
                .iter()
                .any(|tracked| !tracked.job.finished() && tracked.job.title.starts_with("Záloha"))
    }
    fn server_job_blocks(&self) -> bool {
        self.restore_blocks_writes()
            || self.worker.starting_jobs > 0
            || self
                .tracked_jobs
                .iter()
                .any(|tracked| !tracked.job.finished() && !tracked.job.title.starts_with("Ověření"))
    }
    fn write_guard(&self) -> Result<()> {
        if self.read_only() {
            return Err(Error::Validation(
                "Profil je jen pro čtení: změny, obnova a zápisy jsou zakázané.".into(),
            ));
        }
        if self.restore_blocks_writes() {
            return Err(Error::Validation(
                "Vyčkejte na dokončení obnovy a nový snímek serveru.".into(),
            ));
        }
        if self.stale
            || self.snapshot.is_none()
            || self.worker.stale
            || self.worker.profile != self.profile
        {
            return Err(Error::Validation(
                "Snímek serveru není aktuální. Před zápisem obnovte spojení a ověřte cíl.".into(),
            ));
        }
        Ok(())
    }
    /// Runs one console statement. Writes need `allow_write` (the UI confirmed) and a
    /// profile that is not read-only.
    pub fn console(&mut self, database: &str, sql: &str, allow_write: bool) -> Result<ConsoleKind> {
        let (statement, kind) = console_statement(sql)?;
        if kind == ConsoleKind::Write {
            self.write_guard()?;
            if !allow_write {
                return Ok(kind);
            }
        }
        if self.console.as_ref().is_some_and(ConsoleJob::running) {
            return Err(Error::Validation("Předchozí dotaz ještě běží.".into()));
        }
        if !database.is_empty() {
            identifier(database)?;
        }
        if self.console_history.last() != Some(&statement) {
            self.console_history.push(statement.clone());
            if self.console_history.len() > 50 {
                self.console_history.remove(0);
            }
        }
        if self.request(Operation::Console {
            database: database.to_string(),
            statement,
            kind,
        }) {
            Ok(kind)
        } else {
            Err(Error::Validation(
                "Jiná operace právě běží; zkuste to za chvíli.".into(),
            ))
        }
    }
    /// Start is the only write that can recover a stopped server with stale SQL
    /// data. The UI must still ask for confirmation before submitting Control.
    pub fn can_start_service(&self) -> bool {
        let (Some(host), Some(profile), Some(status)) =
            (&self.host, &self.profile, &self.host_status)
        else {
            return false;
        };
        !profile.read_only
            && !self.restore_blocks_writes()
            && host.verified_stop(self.worker.generation(), profile, status, Instant::now())
    }
    /// Sends a host command; false while another one runs or without host access.
    pub fn host_request(&mut self, request: HostRequest) -> bool {
        if matches!(request, HostRequest::Control(ServiceAction::Start)) {
            if !self.can_start_service() {
                self.host_error = Some("Spuštění vyžaduje aktuální potvrzení zastavené služby a profil povolující zápis. Obnovte stav služby.".into());
                return false;
            }
        } else if matches!(
            request,
            HostRequest::Control(_) | HostRequest::WriteConfig { .. }
        ) {
            if let Err(error) = self.write_guard() {
                self.host_error = Some(error.to_string());
                return false;
            }
        }
        match &mut self.host {
            Some(host) => {
                if host.send(request) {
                    self.host_error = None;
                    true
                } else {
                    false
                }
            }
            None => {
                self.host_error = Some(
                    "Profil nemá nastavený přístup k serveru (Připojení → Přístup k serveru)."
                        .into(),
                );
                false
            }
        }
    }
    pub fn host_busy(&self) -> bool {
        self.host.as_ref().is_some_and(|h| h.busy)
    }
    /// Starts a background job: a verification runs locally at once, backup and
    /// restore go through the worker (they need the connected server's settings).
    pub fn start_job(&mut self, spec: JobSpec) -> bool {
        if spec.needs_server() {
            return self.request(Operation::StartJob(spec));
        }
        let job = crate::backup::spawn(spec, None);
        self.register_job(job, self.worker.generation(), self.profile.clone());
        true
    }
    fn register_job(&mut self, job: Job, generation: u64, profile: Option<Profile>) {
        if generation == self.worker.generation() && profile == self.profile {
            self.status = format!("Spuštěno: {}", job.title);
        }
        self.tracked_jobs.push(TrackedJob {
            job: job.clone(),
            generation,
            profile,
        });
        self.jobs.push(job);
    }
    /// True while any background job is still running.
    pub fn jobs_running(&self) -> bool {
        self.tracked_jobs.iter().any(|t| !t.job.finished())
    }
    /// Includes the handoff to the worker, before a Job handle exists, as
    /// well as jobs from previously connected servers.
    pub fn has_pending_jobs(&self) -> bool {
        self.worker.starting_jobs > 0 || self.jobs_running()
    }
    /// Tables of the open database (empty when none is loaded).
    pub fn tables(&self) -> &[TableInfo] {
        self.database.as_ref().map_or(&[], |d| &d.tables)
    }
    /// SHOW GRANTS lines of the open account (empty when none is loaded).
    pub fn grants(&self) -> &[String] {
        self.account.as_ref().map_or(&[], |a| &a.grants)
    }
    /// When the UI should run `tick` again: soon while work is in flight, otherwise
    /// when the next periodic refresh is due (at most 1 s, so timers stay current).
    pub fn next_wakeup(&self, refresh_seconds: u64) -> Duration {
        if self.worker.busy || !self.pending.is_empty() {
            return Duration::from_millis(100);
        }
        if self.has_pending_jobs() || self.host_busy() {
            return Duration::from_millis(250);
        }
        if self.snapshot.is_none() {
            return Duration::from_secs(1);
        }
        Duration::from_secs(refresh_seconds.clamp(1, 300))
            .saturating_sub(self.last_refresh.elapsed())
            .clamp(Duration::from_millis(100), Duration::from_secs(1))
    }
    fn set_error(&mut self, message: String, connectivity: bool) {
        self.error = Some(message);
        self.error_at = Instant::now();
        self.error_is_connectivity = connectivity;
    }
    fn set_test_result(&mut self, message: String) {
        self.test_result = Some(message);
        self.test_result_at = Instant::now();
    }
    fn begin_connection_test(&mut self) {
        self.test_seq += 1;
        self.latest_test = self.test_seq;
        if self.worker.busy || !self.outstanding_tests.is_empty() {
            self.outstanding_tests.truncate(1);
        } else {
            self.outstanding_tests.clear();
        }
        self.outstanding_tests.push_back(self.latest_test);
        self.test_result = None;
    }
    fn finish_connection_test(&mut self, message: String) {
        let Some(id) = self.outstanding_tests.pop_front() else {
            return;
        };
        if id == self.latest_test {
            self.set_test_result(message);
        }
    }
    /// True while a user read waits for the running operation to finish.
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }
    /// Queue a read for when the worker is free; a newer read of the same kind
    /// replaces an older one (the user changed their mind).
    fn enqueue(&mut self, operation: Operation) {
        let generation = self.worker.generation();
        self.pending
            .retain(|(g, queued)| *g == generation && queued.kind() != operation.kind());
        self.pending.push_back((generation, operation));
    }
    /// Entry point for user actions. Reads that arrive while the worker is busy are
    /// queued and sent as soon as it is free, instead of being dropped. Writes are
    /// never queued: returns false so the UI keeps its confirmation open.
    pub fn request(&mut self, operation: Operation) -> bool {
        if !self.error_is_connectivity {
            self.error = None;
        }
        if let Operation::StartJob(spec) = &operation {
            if spec.needs_server() && self.server_job_blocks() {
                self.set_error(
                    "Před další zálohou nebo obnovou vyčkejte na dokončení úlohy a nový snímek."
                        .into(),
                    false,
                );
                return false;
            }
        }
        if operation.writes() {
            if let Err(error) = self.write_guard() {
                self.set_error(error.to_string(), self.stale);
                return false;
            }
            if matches!(operation, Operation::StartJob(_))
                && (self.host_busy() || self.console.as_ref().is_some_and(ConsoleJob::running))
            {
                self.set_error("Před obnovou vyčkejte na dokončení příkazu.".into(), false);
                return false;
            }
        }
        let kind = operation.kind();
        if kind == OperationKind::TestConnection {
            self.begin_connection_test();
        }
        match &operation {
            Operation::Tables(database) => {
                if self.tables_for.as_ref() != Some(database) {
                    self.table = None;
                    self.table_for = None;
                }
                self.tables_for = Some(database.clone());
            }
            Operation::Table { database, table } => {
                self.table_for = Some((database.clone(), table.clone()))
            }
            Operation::Grants(account) => self.grants_for = Some(account.clone()),
            _ => (),
        }
        let queueable = !matches!(
            kind,
            OperationKind::Apply
                | OperationKind::Console
                | OperationKind::Compare
                | OperationKind::StartJob
                | OperationKind::Connect
                | OperationKind::Disconnect
        );
        match self.worker.try_send(operation) {
            Ok(()) => true,
            Err(_) if !queueable => false,
            Err(operation) => {
                // A queued detail/test is followed by the periodic refresh anyway.
                if kind != OperationKind::Refresh || self.pending.is_empty() {
                    self.enqueue(*operation);
                }
                true
            }
        }
    }
    pub fn connect(&mut self, profile: Profile, password: Secret, demo: bool) {
        if self.worker.switch_blocked() {
            self.set_error(
                "Probíhá zápis. Vyčkejte na výsledek před změnou serveru.".into(),
                false,
            );
            return;
        }
        if self.worker.send(Operation::Connect {
            profile: profile.clone(),
            password,
            demo,
        }) {
            self.snapshot = None;
            self.history.clear();
            self.clear_details();
            self.rate = Rate::default();
            self.qps = None;
            self.host = (demo || profile.host.enabled())
                .then(|| HostWorker::for_session(&profile, demo, self.worker.generation()));
            self.profile = Some(profile);
            self.error = None;
            self.test_result = None;
            self.outstanding_tests.clear();
            self.pending.clear();
            self.status = "Připojuji…".into();
        } else {
            self.set_error(Error::Worker.to_string(), false);
        }
    }
    pub fn disconnect(&mut self) {
        if self.worker.switch_blocked() {
            self.set_error(
                "Probíhá zápis. Vyčkejte na výsledek před odpojením.".into(),
                false,
            );
            return;
        }
        if !self.worker.send(Operation::Disconnect) {
            self.set_error(Error::Worker.to_string(), false);
            return;
        }
        self.pending.clear();
        self.clear_details();
        self.host = None;
        self.snapshot = None;
        self.profile = None;
        self.history.clear();
        self.qps = None;
        self.status = "Odpojeno".into();
    }
    fn failed(&mut self, kind: OperationKind, error: Error) {
        let connectivity = matches!(
            kind,
            OperationKind::Connect | OperationKind::Refresh | OperationKind::Disconnect
        ) || matches!(error, Error::Network);
        match kind {
            // A worker-level timeout of a test is still just a test result.
            OperationKind::TestConnection => {
                self.finish_connection_test(format!("Test spojení selhal: {error}"));
                return;
            }
            OperationKind::Tables => self.database = None,
            OperationKind::Table => self.table = None,
            OperationKind::Grants => self.account = None,
            _ => (),
        }
        let message = match kind {
            OperationKind::Apply => format!("Změna nebyla potvrzena: {error}"),
            OperationKind::StartJob => format!("Úlohu nelze spustit: {error}"),
            _ => error.to_string(),
        };
        self.set_error(message, connectivity);
        if connectivity {
            self.stale = true;
            self.worker.stale = true;
            self.status = "CHYBA • data nejsou aktuální".into();
            self.last_refresh = Instant::now();
            self.rate = Rate::default();
            self.qps = None;
        }
    }
    fn finish_jobs(&mut self) {
        let mut invalidate = false;
        let mut jobs = std::mem::take(&mut self.tracked_jobs);
        jobs.retain(|tracked| {
            let Some(result) = tracked.job.progress().result else {
                return true;
            };
            tracked.job.take_finished_report();
            if tracked.generation != self.worker.generation() || tracked.profile != self.profile {
                if matches!(&self.worker.restore, RestorePhase::Running(job) if job.id == tracked.job.id) {
                    self.worker.restore = RestorePhase::Idle;
                }
                return false;
            }
            // Restore DDL isn't atomic: an error or cancellation can arrive
            // after DROP, CREATE or part of replay. Never infer safety from text.
            invalidate |= tracked.job.restore;
            match result {
                Ok(summary) => self.status = summary,
                Err(error) => self.set_error(format!("{}: {error}", tracked.job.title), false),
            }
            false
        });
        self.tracked_jobs = jobs;
        if invalidate && self.snapshot.is_some() {
            self.clear_database_details();
            self.stale = true;
            self.worker.require_post_restore_snapshot();
            self.pending
                .retain(|(_, op)| !matches!(op, Operation::Refresh));
            self.pending
                .push_front((self.worker.generation(), Operation::Refresh));
        }
    }
    pub fn tick(&mut self, refresh_seconds: u64) {
        while let Some(Completed {
            generation,
            kind,
            result,
            job_profile,
            ..
        }) = self.worker.poll_with_generation(true)
        {
            match result {
                Ok(Response::JobStarted(job)) => {
                    self.register_job(job, generation, job_profile);
                }
                Err(error) if kind == OperationKind::StartJob => {
                    if generation == self.worker.generation() && job_profile == self.profile {
                        self.failed(kind, error);
                    }
                }
                Ok(Response::ConnectionTested(result)) => {
                    self.finish_connection_test(match result {
                        Ok(()) => "Test spojení uspěl.".into(),
                        Err(error) => format!("Test spojení selhal: {error}"),
                    })
                }
                Ok(Response::Snapshot(snapshot)) => {
                    let now = Instant::now();
                    self.qps =
                        self.rate
                            .sample(snapshot.questions, snapshot.uptime, snapshot.source, now);
                    if let Some(qps) = self.qps {
                        if self.history.len() == 120 {
                            self.history.pop_front();
                        }
                        self.history.push_back(qps);
                    } else {
                        self.history.clear();
                    }
                    self.status = if snapshot.demo {
                        "DEMO • ukázková data"
                    } else {
                        "Připojeno"
                    }
                    .into();
                    self.snapshot = Some(Arc::new(snapshot));
                    self.last_refresh = now;
                    self.stale = false;
                    if self.error_is_connectivity {
                        self.error = None;
                        self.error_is_connectivity = false;
                    }
                }
                // A late answer for a detail the user already left is not shown.
                Ok(Response::Tables(detail)) => {
                    if self.tables_for.as_ref() == Some(&detail.name) {
                        self.database = Some(detail);
                    }
                }
                Ok(Response::Table(detail)) => {
                    if self.table_for.as_ref()
                        == Some(&(detail.database.clone(), detail.table.clone()))
                    {
                        self.table = Some(detail);
                    }
                }
                Ok(Response::Grants(detail)) => {
                    if detail.account.is_none() || detail.account == self.grants_for {
                        self.account = Some(detail);
                    }
                }
                Ok(Response::Variables(variables)) => self.variables = Some(variables),
                Ok(Response::Health(findings)) => self.health = Some((Instant::now(), findings)),
                Ok(Response::Changed(output)) => {
                    self.status = "Změna provedena".into();
                    self.error = None;
                    self.change_output = output;
                    self.worker.send(Operation::Refresh);
                    // Open details would otherwise keep showing the state before the change.
                    let reloads: Vec<Operation> = [
                        self.grants_for.clone().map(Operation::Grants),
                        self.tables_for.clone().map(Operation::Tables),
                        self.table_for
                            .clone()
                            .map(|(database, table)| Operation::Table { database, table }),
                        self.variables.is_some().then_some(Operation::Variables),
                        self.locks.is_some().then_some(Operation::Locks),
                        self.replication.is_some().then_some(Operation::Replication),
                        self.performance.is_some().then_some(Operation::Performance),
                    ]
                    .into_iter()
                    .flatten()
                    .collect();
                    for reload in reloads {
                        self.enqueue(reload);
                    }
                }
                Ok(Response::Locks(report)) => self.locks = Some(report),
                Ok(Response::Performance(performance)) => self.performance = Some(performance),
                Ok(Response::Replication(replication)) => self.replication = Some(replication),
                Ok(Response::ConsoleStarted(job)) => self.console = Some(job),
                Ok(Response::CompareStarted(job)) => self.compare = Some(job),
                Ok(Response::Disconnected) => self.status = "Odpojeno".into(),
                Err(error) => self.failed(kind, error),
            }
        }
        let host_result = self.host.as_mut().and_then(HostWorker::poll);
        match host_result {
            Some(Ok(HostResponse::Status(status))) => self.host_status = Some(status),
            Some(Ok(HostResponse::Logs(lines))) => self.host_logs = Some(lines),
            Some(Ok(HostResponse::Config(config))) => self.host_config = Some(config),
            Some(Ok(HostResponse::SlowLog(stats))) => self.host_slow_log = Some(stats),
            Some(Ok(HostResponse::Controlled(message))) => {
                self.host_message = Some(message);
                // The service changed: refresh its state and reconnect the monitoring.
                self.host_status = None;
                self.worker.send(Operation::Refresh);
            }
            Some(Ok(HostResponse::ConfigWritten(config))) => {
                self.host_message = Some(format!(
                    "Konfigurace uložena do {}; projeví se po restartu serveru.",
                    config.path
                ));
                self.host_config = Some(config);
            }
            Some(Err(error)) => self.host_error = Some(error.to_string()),
            None => (),
        }
        self.finish_jobs();
        if !self.worker.busy {
            while let Some((generation, operation)) = self.pending.pop_front() {
                if generation != self.worker.generation() {
                    continue;
                }
                if let Err(operation) = self.worker.try_send(operation) {
                    self.pending.push_front((generation, *operation));
                }
                break;
            }
        }
        if self.snapshot.is_some()
            && self.last_refresh.elapsed() >= Duration::from_secs(refresh_seconds.clamp(1, 300))
        {
            self.worker.send(Operation::Refresh);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(session: &mut Session) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            session.tick(300);
            if !session.worker.busy
                && !session.host_busy()
                && !session.has_pending()
                && !session.has_pending_jobs()
                && session.tracked_jobs.is_empty()
            {
                return;
            }
            assert!(Instant::now() < deadline, "worker/job did not settle");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn restore() -> RestoreRequest {
        RestoreRequest {
            path: "missing-archive.zip".into(),
            encryption: None,
            database: "source".into(),
            target: "existing".into(),
            replace: true,
        }
    }

    #[test]
    fn start_is_bound_to_a_recent_verified_stop_not_to_sql_freshness() {
        let mut session = Session::default();
        session.connect(Profile::default(), Secret::default(), true);
        settle(&mut session);
        let status = || HostRequest::Status {
            datadir: String::new(),
        };
        let start = || HostRequest::Control(ServiceAction::Start);
        assert!(!session.host_request(start()));
        assert!(session.host_request(status()));
        settle(&mut session);
        assert!(!session.can_start_service());
        assert!(session.host_request(HostRequest::Control(ServiceAction::Stop)));
        settle(&mut session);
        session.failed(OperationKind::Refresh, Error::Network);
        assert!(!session.can_start_service());
        assert!(session.host_request(status()));
        settle(&mut session);
        assert!(session.stale && session.can_start_service());
        assert!(!session.host_request(HostRequest::Control(ServiceAction::Restart)));
        assert!(!session.host_request(HostRequest::WriteConfig {
            entries: vec![],
            profile: "demo".into(),
        }));
        let profile = session.profile.clone();
        session.profile.as_mut().unwrap().read_only = true;
        assert!(!session.host_request(start()));
        session.profile = profile.clone();
        session.profile.as_mut().unwrap().host.access = HostAccess::Local;
        assert!(!session.host_request(start()));
        session.profile = profile;
        session.host_status.as_mut().unwrap().unit = "other".into();
        assert!(!session.host_request(start()));
        session.host_status.as_mut().unwrap().unit = "mariadb".into();
        let host = session
            .host
            .replace(HostWorker::new(HostSettings::default(), true))
            .unwrap();
        assert!(!host.verified_stop(
            session.worker.generation(),
            session.profile.as_ref().unwrap(),
            session.host_status.as_ref().unwrap(),
            Instant::now() + Duration::from_secs(31)
        ));
        assert!(!session.host_request(start()));
        session.host = Some(host);
        assert!(session.host_request(status()));
        settle(&mut session);
        session.worker.restore = RestorePhase::Starting;
        assert!(!session.host_request(start()));
        session.worker.restore = RestorePhase::Idle;
        assert!(session.host_request(start()));
        assert!(!session.can_start_service());
        settle(&mut session);
        assert!(!session.can_start_service());
        assert!(session.host_request(status()));
        settle(&mut session);
        assert!(session.host_status.unwrap().running());
    }

    fn assert_restore_exclusive(session: &mut Session) {
        let generation = session.worker.generation();
        assert!(session.restore_blocks_writes());
        session.connect(session.profile.clone().unwrap(), Secret::default(), true);
        session.disconnect();
        assert_eq!(generation, session.worker.generation());
        assert!(!session.worker.send(Operation::Disconnect));
        assert!(!session.start_job(JobSpec::Restore(restore())));
        assert!(!session.request(Operation::Apply(Change::ResetStatementStats)));
        assert!(!session
            .worker
            .send(Operation::Apply(Change::ResetStatementStats)));
        assert!(session.console("", "DELETE FROM t", true).is_err());
        assert!(!session.host_request(HostRequest::Control(ServiceAction::Stop)));
    }

    #[test]
    fn restore_is_exclusive_until_a_post_completion_snapshot() {
        let mut session = Session::default();
        session.connect(Profile::default(), Secret::default(), true);
        settle(&mut session);
        assert!(session.start_job(JobSpec::Restore(restore())));
        assert_restore_exclusive(&mut session);
        assert!(session.request(Operation::Refresh));
        settle(&mut session); // Demo rejects the start before creating a job.
        assert!(!session.has_pending_jobs() && !session.restore_blocks_writes());

        let job = crate::backup::spawn(JobSpec::Restore(restore()), None);
        session.worker.restore = RestorePhase::Running(job.clone());
        session.register_job(
            job.clone(),
            session.worker.generation(),
            session.profile.clone(),
        );
        assert_restore_exclusive(&mut session);
        assert!(session.request(Operation::Tables("commerce".into())));
        job.cancel();
        assert!(job.wait(|_| {}).is_err());
        assert_restore_exclusive(&mut session);
        session.finish_jobs();
        assert!(session.restore_blocks_writes() && session.stale);
        assert!(!session.request(Operation::Apply(Change::ResetStatementStats)));
        session.failed(OperationKind::Refresh, Error::Network);
        assert!(session.restore_blocks_writes());
        settle(&mut session);
        assert!(session.database.is_none(), "late detail must stay invalid");
        assert!(!session.restore_blocks_writes() && !session.stale);
        assert!(session.request(Operation::Apply(Change::ResetStatementStats)));
        settle(&mut session);
    }

    #[test]
    fn stale_session_rejects_writes_until_a_new_snapshot() {
        let mut session = Session::default();
        session.connect(Profile::default(), Secret::default(), true);
        settle(&mut session);
        session.failed(OperationKind::Refresh, Error::Network);
        let write = || Operation::Apply(Change::ResetStatementStats);
        assert!(!session.request(write()));
        assert!(!session.worker.send(write()));
        assert!(!session.start_job(JobSpec::Restore(restore())));
        assert!(session.console("", "DELETE FROM t", true).is_err());
        assert!(!session.request(Operation::Console {
            database: String::new(),
            statement: "DELETE FROM t".into(),
            kind: ConsoleKind::Write,
        }));
        assert!(!session.host_request(HostRequest::Control(ServiceAction::Stop)));
        assert!(!session.has_pending_jobs());
        assert!(session.request(Operation::Refresh));
        settle(&mut session);
        assert!(session.request(write()));
        settle(&mut session);
        assert!(!session.stale);
    }

    #[test]
    fn accepted_job_survives_switch_and_does_not_report_to_the_new_server() {
        let mut session = Session::default();
        session.connect(Profile::default(), Secret::default(), true);
        settle(&mut session);
        assert!(session.request(Operation::StartJob(JobSpec::Verify {
            path: restore().path,
            encryption: None,
        })));
        assert!(session.has_pending_jobs());
        session.connect(Profile::default(), Secret::default(), true);
        assert!(session.has_pending_jobs());
        settle(&mut session);
        assert_eq!(session.jobs.len(), 1);
        assert!(session.jobs[0].progress().result.unwrap().is_err());
        assert!(session.error.is_none());
        assert!(!session.has_pending_jobs());
        // A refused start produces no handle, but must also release the guard.
        assert!(session.start_job(JobSpec::Preflight(restore())));
        assert!(session.has_pending_jobs());
        settle(&mut session);
        assert!(session.error.is_some());
        assert_eq!(session.jobs.len(), 1);
        assert!(!session.has_pending_jobs());
    }

    #[test]
    fn failed_restore_invalidates_only_the_matching_generation_and_profile() {
        for (switch, changed) in [(true, false), (false, true), (false, false)] {
            let mut session = Session::default();
            session.connect(Profile::default(), Secret::default(), true);
            settle(&mut session);
            let job = crate::backup::spawn(JobSpec::Restore(restore()), None);
            assert!(job.wait(|_| {}).is_err());
            session.register_job(job, session.worker.generation(), session.profile.clone());
            if switch {
                session.connect(Profile::default(), Secret::default(), true);
            } else if changed {
                session.profile.as_mut().unwrap().name.push('2');
            }
            session.table = Some(TableDetail::default());
            session.database = Some(DatabaseDetail::default());
            session.jobs.clear(); // Trimming the UI history must not lose the invalidation.
            session.finish_jobs();
            let matching = !switch && !changed;
            assert_eq!(session.error.is_some(), matching);
            assert_eq!(session.table.is_none(), matching);
            assert_eq!(session.database.is_none(), matching);
            assert_eq!(session.stale, matching);
            assert_eq!(session.worker.invalidate_sizes, matching);
            settle(&mut session);
            assert!(!session.stale);
            assert!(!session.worker.invalidate_sizes);
        }
    }

    #[tokio::test]
    #[ignore = "requires a guarded private HARBOR_AUTOCOMMIT_TEST_SOCKET with --autocommit=0"]
    async fn restore_refreshes_cached_sizes_and_discards_old_details() -> Result<()> {
        use sqlx::ConnectOptions;
        let path = std::env::var("HARBOR_AUTOCOMMIT_TEST_SOCKET").unwrap();
        let source = new_profile_id();
        let target = new_profile_id();
        let archive = std::env::temp_dir().join(format!("{source}.zip"));
        let profile = Profile {
            user: std::env::var("USER").unwrap(),
            transport: Transport::Unix { path },
            ..Default::default()
        };
        let options = crate::backend::connect_options(&profile, &Secret::default())?;
        let mut conn = options.connect().await?;
        let guard: String = sqlx::query_scalar(
            "SELECT marker FROM harbor_test_guard.instance WHERE @@skip_networking=1 AND @@autocommit=0",
        ).fetch_one(&mut conn).await?;
        assert_eq!(guard, "isolated-harbor-integration");
        sqlx::raw_sql(&format!(
            "CREATE DATABASE `{source}`; CREATE TABLE `{source}`.t(id INT PRIMARY KEY) ENGINE=InnoDB; \
             INSERT INTO `{source}`.t VALUES (1); COMMIT;"
        )).execute(&mut conn).await?;
        let mut session = Session::default();
        session.connect(profile.clone(), Secret::default(), false);
        settle(&mut session);
        assert!(session.request(Operation::Tables(source.clone())));
        settle(&mut session);
        assert!(session.database.is_some());
        assert!(session.start_job(JobSpec::Backup(BackupRequest {
            profile: profile.name,
            databases: vec![source.clone()],
            path: archive.clone(),
            encryption: None,
        })));
        assert!(session.has_pending_jobs());
        settle(&mut session);
        assert!(session.error.is_none(), "{:?}", session.error);
        assert!(session.database.is_some());
        assert!(session.start_job(JobSpec::Restore(RestoreRequest {
            database: source.clone(),
            target: target.clone(),
            path: archive.clone(),
            replace: false,
            encryption: None,
        })));
        assert!(session.restore_blocks_writes());
        settle(&mut session);
        assert!(!session.restore_blocks_writes());
        assert!(session.error.is_none(), "{:?}", session.error);
        assert!(session.database.is_none() && !session.stale);
        let snapshot = session.snapshot.unwrap();
        let restored = snapshot
            .databases
            .iter()
            .find(|db| db.name == target)
            .unwrap();
        assert_eq!(restored.tables, 1);
        assert!(restored.bytes > 0);
        sqlx::raw_sql(&format!(
            "DROP DATABASE `{source}`; DROP DATABASE `{target}`"
        ))
        .execute(&mut conn)
        .await?;
        std::fs::remove_file(archive).unwrap();
        Ok(())
    }

    #[test]
    fn triage_belongs_to_the_successful_refresh_and_current_generation() {
        let mut session = Session::default();
        assert!(!session.triage().gaps.is_empty());
        session.connect(Profile::default(), Secret::default(), true);
        let deadline = Instant::now() + Duration::from_secs(3);
        while session.worker.busy && Instant::now() < deadline {
            session.tick(60);
            std::thread::yield_now();
        }
        assert_eq!(session.triage().blocked, 1);
        session.failed(OperationKind::Refresh, Error::Network);
        assert!(session.triage().findings.is_empty());
        assert!(!session.triage().gaps.is_empty());
        session.disconnect();
        assert!(session.worker.triage.is_none());
        assert!(session.triage().utilization.is_none());
    }

    #[test]
    fn read_only_profile_allows_preflight_but_never_restore() {
        let mut session = Session::default();
        session.connect(
            Profile {
                read_only: true,
                ..Profile::default()
            },
            Secret::default(),
            true,
        );
        settle(&mut session);
        let request = RestoreRequest {
            path: "unused.zip".into(),
            encryption: None,
            database: "source".into(),
            target: "existing".into(),
            replace: true,
        };
        assert!(!session.start_job(JobSpec::Restore(request.clone())));
        assert!(session.error.as_deref().unwrap().contains("jen pro čtení"));
        assert!(!session
            .worker
            .send(Operation::StartJob(JobSpec::Restore(request.clone()))));
        assert!(!session
            .worker
            .send(Operation::Apply(Change::ResetStatementStats)));
        assert!(session.start_job(JobSpec::Preflight(request)));
        assert!(session.error.is_none());
    }

    fn backup_spec() -> JobSpec {
        JobSpec::Backup(BackupRequest {
            profile: "demo".into(),
            databases: vec!["commerce".into()],
            path: "backup-during-restore.zip".into(),
            encryption: None,
        })
    }

    #[test]
    fn backup_and_restore_refuse_each_other_until_a_fresh_snapshot() {
        let mut session = Session::default();
        session.connect(Profile::default(), Secret::default(), true);
        settle(&mut session);

        let restore_job = crate::backup::spawn(JobSpec::Restore(restore()), None);
        session.worker.restore = RestorePhase::Running(restore_job.clone());
        session.register_job(
            restore_job.clone(),
            session.worker.generation(),
            session.profile.clone(),
        );
        assert!(!session.worker.busy);
        assert!(!session.start_job(backup_spec()));
        assert!(session.start_job(JobSpec::Verify {
            path: "missing.zip".into(),
            encryption: None,
        }));
        restore_job.cancel();
        let _ = restore_job.wait(|_| {});
        settle(&mut session);

        let backup = crate::backup::spawn(backup_spec(), None);
        session.register_job(
            backup.clone(),
            session.worker.generation(),
            session.profile.clone(),
        );
        assert!(!session.start_job(JobSpec::Restore(restore())));
        backup.cancel();
        let _ = backup.wait(|_| {});
        settle(&mut session);
        assert!(session.start_job(backup_spec()) || session.error.is_some());
    }

    #[test]
    fn connection_test_result_belongs_to_the_latest_request() {
        let mut session = Session::default();
        let socket = std::env::var("HARBOR_TEST_SOCKET").unwrap_or_else(|_| {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../.test-data/dev-db/mariadb.sock")
                .display()
                .to_string()
        });
        if !std::path::Path::new(&socket).exists() {
            return;
        }
        let user = std::env::var("USER").unwrap_or_else(|_| "ubuntu".into());
        let good = Profile {
            name: "A".into(),
            user: user.clone(),
            transport: Transport::Unix {
                path: socket.clone(),
            },
            ..Default::default()
        };
        let bad = Profile {
            name: "B".into(),
            user: "harbor_missing_user".into(),
            transport: Transport::Unix { path: socket },
            ..Default::default()
        };
        assert!(session.request(Operation::TestConnection {
            profile: good,
            password: Secret::default(),
        }));
        assert!(session.request(Operation::TestConnection {
            profile: bad,
            password: Secret::default(),
        }));
        let deadline = Instant::now() + Duration::from_secs(5);
        while session.test_result.is_none() && Instant::now() < deadline {
            session.tick(300);
            std::thread::sleep(Duration::from_millis(5));
        }
        let result = session.test_result.clone().unwrap_or_default();
        assert!(
            result.contains("selhal"),
            "stale success from A must not win: {result}"
        );
        assert!(!result.contains("uspěl"), "{result}");
    }
}
