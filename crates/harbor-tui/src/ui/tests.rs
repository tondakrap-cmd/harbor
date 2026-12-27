use super::*;
use ratatui::{backend::TestBackend, Terminal};
#[test]
fn all_screens_themes_modes_and_sizes_render_and_keep_drafts() {
    let mut app = App::new(&[]);
    app.store = None;
    app.profile_dialog(None);
    app.dialog.as_mut().unwrap().fields[0].value = Zeroizing::new("Rozpracováno".into());
    for theme in ThemeId::TERMINAL {
        app.theme = theme;
        for colors in ["16", "mono", "truecolor"] {
            app.colors = colors.into();
            for (w, h) in [(80, 24), (120, 35), (60, 20)] {
                let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
                for page in 0..PAGES.len() {
                    app.page = page;
                    terminal.draw(|frame| app.draw(frame)).unwrap();
                }
                app.ascii = true;
                terminal.draw(|frame| app.draw(frame)).unwrap();
                app.ascii = false;
            }
        }
    }
    assert_eq!(app.dialog.unwrap().fields[0].value.as_str(), "Rozpracováno");
}
#[test]
fn input_menu_theme_keeps_form_and_confirmation_defaults_to_cancel() {
    let mut app = App::new(&[]);
    app.store = None;
    app.profile_dialog(None);
    app.key(KeyEvent::new(K::F(10), M::NONE));
    app.menu = menu_items(app.page)
        .iter()
        .position(|(_, a)| *a == Some(Action::NextTheme));
    app.key(KeyEvent::new(K::Enter, M::NONE));
    assert!(app.dialog.is_some());
    app.confirm = Some(Confirmation::new(Pending::Server(Change::CreateDatabase {
        name: "test".into(),
        collation: "utf8mb4_unicode_ci".into(),
    })));
    app.key(KeyEvent::new(K::Enter, M::NONE));
    assert!(app.confirm.is_none());
    assert!(!app.session.worker.busy);
}
#[test]
fn menu_opens_with_f10_f9_alt_m_but_not_enter() {
    let mut app = App::new(&[]);
    app.store = None;
    app.page = SERVER;
    for key in [
        KeyEvent::new(K::F(10), M::NONE),
        KeyEvent::new(K::F(9), M::NONE),
        KeyEvent::new(K::Char('m'), M::ALT),
    ] {
        app.menu = None;
        app.key(key);
        assert!(app.menu.is_some(), "{key:?}");
    }
    app.menu = None;
    app.key(KeyEvent::new(K::Enter, M::NONE));
    assert!(app.menu.is_none());
}
#[test]
fn newer_form_message_is_not_hidden_by_an_older_connection_error() {
    let mut app = App::new(&[]);
    app.store = None;
    // A refused TCP connection leaves a persistent session error (no snapshot).
    app.session.connect(
        Profile {
            transport: Transport::Tcp {
                host: "127.0.0.1".into(),
                port: 1,
            },
            tls: TlsMode::InsecureTestOnly,
            ..Default::default()
        },
        Secret::default(),
        false,
    );
    let start = std::time::Instant::now();
    while app.session.worker.busy && start.elapsed() < std::time::Duration::from_secs(20) {
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.tick();
    }
    let error = app.session.error.clone().expect("connection error");
    assert_eq!(app.status_line(), error);
    app.profile_dialog(None);
    let dialog = app.dialog.as_mut().unwrap();
    dialog.fields[2].value = Zeroizing::new("není port".into());
    dialog.focus = dialog.fields.len() + 1; // "Uložit"
    key(&mut app, K::Enter);
    assert_eq!(app.status_line(), "Neplatný vstup: Neplatný port.");
}
#[test]
fn enter_on_a_database_during_refresh_is_queued() {
    let mut app = App::new(&["--demo".to_string()]);
    app.store = None;
    wait_idle(&mut app);
    app.page = DATABASES;
    app.selected = 0;
    assert!(app.session.request(Operation::Refresh));
    assert!(app.session.worker.busy);
    key(&mut app, K::Enter);
    assert!(app.session.has_pending());
    let start = std::time::Instant::now();
    while (app.session.worker.busy || app.session.has_pending())
        && start.elapsed() < std::time::Duration::from_secs(3)
    {
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.tick();
    }
    assert!(!app.session.tables().is_empty());
}
#[test]
fn selection_follows_the_row_when_a_refresh_reorders_the_list() {
    let mut app = App::new(&["--demo".to_string()]);
    app.store = None;
    wait_idle(&mut app);
    app.page = PROCESSES;
    let target = app.processes()[1].id;
    app.selected = 1;
    app.remember_selection();
    // A new long query appears on top (processes sort by time).
    let mut snapshot = (**app.session.snapshot.as_ref().unwrap()).clone();
    let mut newcomer = snapshot.processes[0].clone();
    newcomer.id = 9999;
    newcomer.seconds = 10_000;
    snapshot.processes.insert(0, newcomer);
    app.session.snapshot = Some(std::sync::Arc::new(snapshot));
    app.reconcile_selection();
    assert_eq!(app.processes()[app.selected].id, target);
    // The row vanished: the cursor stays in range and picks a real row.
    let mut snapshot = (**app.session.snapshot.as_ref().unwrap()).clone();
    snapshot.processes.retain(|p| p.id != target);
    app.session.snapshot = Some(std::sync::Arc::new(snapshot));
    app.reconcile_selection();
    assert!(app.selected < app.processes().len());
    assert_eq!(
        app.selected_key,
        Some(RowKey::Process(app.processes()[app.selected].id))
    );
}
#[test]
fn filters_are_per_page_and_case_insensitive() {
    let mut app = App::new(&["--demo".to_string()]);
    app.store = None;
    wait_idle(&mut app);
    app.page = PROCESSES;
    app.run(Action::Search);
    app.dialog.as_mut().unwrap().fields[0].value = Zeroizing::new("SELECT DATE".into());
    app.dialog.as_mut().unwrap().focus = 2; // "Zkontrolovat"
    key(&mut app, K::Enter);
    assert_eq!(
        app.processes().len(),
        1,
        "process query matched case-insensitively"
    );
    app.page = DATABASES;
    assert!(
        !app.databases().is_empty(),
        "the database list has its own filter"
    );
    app.page = ACCOUNTS;
    app.filters[ACCOUNTS] = "ANALYTICS".into();
    assert_eq!(app.accounts().len(), 1);
}
#[test]
fn cancelled_confirmation_returns_the_same_draft_with_its_password() {
    let mut app = App::new(&["--demo".to_string()]);
    app.store = None;
    wait_idle(&mut app);
    app.run(Action::CreateAccount);
    let dialog = app.dialog.as_mut().unwrap();
    dialog.fields[0].value = Zeroizing::new("novy".into());
    dialog.fields[2].value = Zeroizing::new("tajne".into());
    dialog.focus = dialog.fields.len() + 1;
    key(&mut app, K::Enter);
    assert!(app.confirm.is_some());
    assert!(app.dialog.is_none(), "dialog moved away, not copied");
    key(&mut app, K::Esc);
    assert_eq!(
        app.dialog.as_ref().unwrap().fields[2].value.as_str(),
        "tajne"
    );
    let dialog = app.dialog.as_mut().unwrap();
    dialog.focus = dialog.fields.len() + 1;
    key(&mut app, K::Enter);
    key(&mut app, K::Tab);
    key(&mut app, K::Enter);
    assert!(app.suspended.is_none() && app.dialog.is_none());
}
fn wait_idle(app: &mut App) {
    let start = std::time::Instant::now();
    app.tick();
    while app.session.worker.busy && start.elapsed() < std::time::Duration::from_secs(3) {
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.tick();
    }
    assert!(app.session.snapshot.is_some());
}
fn key(app: &mut App, code: K) {
    app.key(KeyEvent::new(code, M::NONE));
}
#[test]
fn switching_server_drops_account_bound_drafts_and_confirmation() {
    let mut app = App::new(&["--demo".to_string()]);
    app.store = None;
    wait_idle(&mut app);
    app.page = ACCOUNTS;
    app.selected = 1;
    app.run(Action::ChangePassword);
    assert!(matches!(
        app.dialog.as_ref().unwrap().kind,
        Kind::Password(_)
    ));
    key(&mut app, K::Esc); // the draft is kept as suspended
    assert!(app.suspended.is_some());
    app.tick();
    assert!(app.suspended.is_some(), "same server keeps the draft");
    let account = app.accounts()[1].clone();
    let mut confirmation = Confirmation::new(Pending::Server(Change::ChangePassword {
        account,
        password: Secret::new("x".into()),
    }));
    confirmation.yes = true;
    app.confirm = Some(confirmation);
    app.run(Action::Demo); // open DEMO again = new server session
    app.tick();
    assert!(app.suspended.is_none());
    assert!(app.dialog.is_none());
    assert!(app.confirm.is_none());
    assert_eq!(app.selected, 0);
    assert!(app.status.contains("zahozena"));
}
#[test]
fn profiles_are_keyed_by_id_and_deletion_needs_confirmation() {
    let directory =
        std::env::temp_dir().join(format!("harbor-tui-profiles-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    let mut app = App::new(&[]);
    app.store = Some(ConfigStore::at(directory.clone()));
    app.settings = Settings::default();
    let save = |app: &mut App, name: &str, existing: Option<Profile>| {
        app.profile_dialog(existing);
        let dialog = app.dialog.as_mut().unwrap();
        dialog.fields[0].value = name.to_string().into();
        dialog.focus = dialog.fields.len() + 1; // "Uložit"
        key(app, K::Enter);
    };
    save(&mut app, "A", None);
    // Saving the same open form again must update, not duplicate.
    key(&mut app, K::Enter);
    assert_eq!(app.settings.profiles.len(), 1);
    save(&mut app, "B", None);
    assert_eq!(app.settings.profiles.len(), 2);
    let a = app.settings.profiles[0].clone();
    save(&mut app, "b", Some(a.clone()));
    assert!(app.status.contains("už existuje"), "{}", app.status);
    assert_eq!(app.settings.profiles.len(), 2);
    assert_eq!(app.settings.profile(&a.id).unwrap().name, "A");
    app.dialog = None;
    app.page = PROFILES;
    app.selected = 0;
    app.run(Action::DeleteProfile);
    assert_eq!(
        app.settings.profiles.len(),
        2,
        "nothing deleted before confirmation"
    );
    key(&mut app, K::Enter); // default is Cancel
    assert_eq!(app.settings.profiles.len(), 2);
    assert!(
        app.dialog.is_none(),
        "cancel must not reopen an unrelated draft"
    );
    app.run(Action::DeleteProfile);
    key(&mut app, K::Tab);
    key(&mut app, K::Enter);
    assert_eq!(app.settings.profiles.len(), 1);
    assert_eq!(app.settings.profiles[0].name, "B");
    std::fs::remove_dir_all(directory).unwrap();
}
fn settle(app: &mut App) {
    let start = std::time::Instant::now();
    app.tick();
    while (app.session.worker.busy || app.session.has_pending())
        && start.elapsed() < std::time::Duration::from_secs(3)
    {
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.tick();
    }
}
fn demo() -> App {
    let mut app = App::new(&["--demo".to_string()]);
    app.store = None;
    // Never use the developer's real profiles, backups or settings.
    app.settings = Settings::default();
    app.settings.backup_dir = std::env::temp_dir()
        .join(format!("harbor-tui-test-backups-{}", std::process::id()))
        .display()
        .to_string();
    wait_idle(&mut app);
    app
}
fn render(app: &App, w: u16, h: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect()
}
fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        key(app, K::Char(c));
    }
}
#[test]
fn overview_drills_into_exact_threads_and_never_kills_by_lock_row_number() {
    let mut app = demo();
    for target in [IncidentTarget::Processes, IncidentTarget::Locks] {
        key(&mut app, K::Char('1'));
        let triage = app.session.triage();
        app.selected = triage
            .findings
            .iter()
            .position(|i| i.target == target && i.thread.is_some())
            .unwrap();
        let id = triage.findings[app.selected].thread.unwrap();
        app.filters[PROCESSES] = "previous filter".into();
        let screen = render(&app, 80, 24);
        assert!(screen.contains("Incidenty") && screen.contains("Další krok"));
        key(&mut app, K::Enter);
        settle(&mut app);
        assert_eq!(app.page, PROCESSES);
        assert_eq!(app.selected_key, Some(RowKey::Process(id)));
        assert!(app.confirm.is_none() && app.filter().is_empty());
    }
    assert!(app.locks_view);
    app.run(Action::KillQuery);
    assert!(
        app.confirm.is_none(),
        "idle blocker must not target the unrelated first query"
    );
    type_text(&mut app, "/#1871");
    key(&mut app, K::Enter);
    app.run(Action::KillQuery);
    assert!(
        matches!(&app.confirm.as_ref().unwrap().action, Pending::Server(Change::KillQuery{target}) if target.id==1871)
    );
    key(&mut app, K::Esc);
    key(&mut app, K::Char('b'));
    assert_eq!(app.selected_key, Some(RowKey::Process(1842)));

    app.session
        .locks
        .as_mut()
        .unwrap()
        .transactions
        .push(Transaction {
            thread: 1900,
            user: "different owner".into(),
            ..Default::default()
        });
    app.focus_thread(1900);
    key(&mut app, K::Char('b'));
    assert_eq!(
        app.selected_key,
        Some(RowKey::Process(1900)),
        "not waiting on the first root blocker"
    );
    app.run(Action::KillConnection);
    assert!(
        app.confirm.is_none(),
        "lock owner differs from the process snapshot"
    );
}

#[test]
fn metadata_wait_focus_does_not_bounce_back_to_overview() {
    let mut app = demo();
    app.page = PROCESSES;
    app.locks_view = true;
    let snapshot = std::sync::Arc::make_mut(app.session.snapshot.as_mut().unwrap());
    snapshot.processes.push(Process {
        id: 7,
        query_id: 1,
        user: "commerce_app".into(),
        host: "localhost".into(),
        database: "commerce".into(),
        command: "Query".into(),
        seconds: 4,
        state: "Waiting for table metadata lock".into(),
        query: "ALTER TABLE orders ADD COLUMN x INT".into(),
    });
    app.session.locks = Some(LockReport {
        transactions: vec![],
        metadata_waits: vec![MetadataWait {
            thread: 7,
            seconds: 4,
            database: "commerce".into(),
            query: "ALTER TABLE orders ADD COLUMN x INT".into(),
        }],
        ..Default::default()
    });
    app.focus_thread(7);
    assert_eq!(app.page, PROCESSES);
    assert_eq!(app.selected_key, Some(RowKey::Process(7)));
    assert!(!app.status_line().contains("už není v seznamu"));
}

#[test]
fn replication_incident_follows_exact_channel_including_the_default() {
    let mut app = demo();
    for name in ["east", "", "gone"] {
        let incident = Incident {
            severity: Severity::Critical,
            title: "Replikace neběží".into(),
            target: IncidentTarget::Replication,
            channel: Some(name.into()),
            thread: None,
            next_step: String::new(),
            evidence: String::new(),
        };
        app.drilldown(&incident);
        assert_eq!(app.ui.pending_channel.as_deref(), Some(name));
        assert!(app.session.replication.is_none());
        app.session.replication = Some(Replication {
            channels: ["other", "east", ""]
                .into_iter()
                .map(|n| ReplicaChannel {
                    name: n.into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
        app.follow_drilldown();
        if name == "gone" {
            assert_eq!(app.page, SERVER);
            assert!(app.status_line().contains("kanál"));
            break;
        }
        let expected = RowKey::Variable(format!("channel:{name}"));
        assert_eq!(app.row_keys()[app.selected], expected);
        app.session
            .replication
            .as_mut()
            .unwrap()
            .channels
            .rotate_left(1);
        app.reconcile_selection();
        assert_eq!(app.row_keys()[app.selected], expected);
        app.run(Action::ReplicaStop);
        assert!(matches!(&app.confirm.as_ref().unwrap().action,
            Pending::Server(Change::ReplicaControl {connection, ..}) if connection == name));
        key(&mut app, K::Esc);
        settle(&mut app);
    }
}

fn test_restore() -> RestoreRequest {
    RestoreRequest {
        path: "does-not-exist.zip".into(),
        encryption: None,
        database: "commerce".into(),
        target: "shop".into(),
        replace: true,
    }
}

#[test]
fn quit_is_blocked_even_before_restore_job_arrives() {
    let mut app = demo();
    // The in-memory demo worker rejects the restore, but only after polling.
    assert!(app.session.start_job(JobSpec::Restore(test_restore())));
    assert!(app.session.has_pending_jobs() && app.session.jobs.is_empty());
    assert!(render(&app, 56, 16).contains("Úloha běží"));
    app.key(KeyEvent::new(K::Char('c'), M::CONTROL));
    assert!(!app.quit && app.status_line().contains("Počkejte"));
    app.run(Action::Quit);
    assert!(!app.quit);
    app.finish_jobs();
    assert!(!app.session.has_pending_jobs());
    app.run(Action::Quit);
    assert!(app.quit);
}

#[test]
fn backup_start_is_refused_while_restore_waits_for_a_snapshot() {
    let mut app = demo();
    std::sync::Arc::make_mut(app.session.snapshot.as_mut().unwrap()).demo = false;
    assert!(app.session.start_job(JobSpec::Restore(test_restore())));
    assert!(app.session.restore_blocks_writes());
    key(&mut app, K::Char('8'));
    key(&mut app, K::Char('n'));
    assert!(app.dialog.is_none());
    assert!(
        app.status_line().contains("obnov") || app.status_line().contains("úloh"),
        "{}",
        app.status_line()
    );
}

#[test]
fn quit_waits_for_apply_and_write_console_but_not_periodic_reads() {
    let mut app = demo();
    assert!(app.session.request(Operation::Refresh));
    app.run(Action::Quit);
    assert!(app.quit, "periodic reads must not block quit");

    let mut app = demo();
    assert!(app
        .session
        .request(Operation::Apply(Change::ResetStatementStats)));
    app.run(Action::Quit);
    assert!(!app.quit);
    app.finish_jobs();
    app.run(Action::Quit);
    assert!(app.quit);

    let mut app = demo();
    app.session
        .console("commerce", "DELETE FROM orders", true)
        .unwrap();
    app.run(Action::Quit);
    assert!(!app.quit);
    app.finish_jobs();
    app.run(Action::Quit);
    assert!(app.quit);
}

#[test]
fn accepted_restore_blocks_another_restore_and_all_other_server_writes() {
    let mut app = demo();
    // The demo rejects a restore at poll time; until then it is an accepted job.
    assert!(app.session.start_job(JobSpec::Restore(test_restore())));
    assert!(app.session.restore_blocks_writes());
    for action in [
        Pending::Restore(test_restore()),
        Pending::Server(Change::ResetStatementStats),
        Pending::ConsoleWrite("commerce".into(), "DELETE FROM orders".into()),
        Pending::Service(ServiceAction::Start, "mariadb".into()),
        Pending::Service(ServiceAction::Restart, "mariadb".into()),
        Pending::WriteConfig(Vec::new()),
    ] {
        let mut confirm = Confirmation::new(action);
        confirm.yes = true;
        confirm.typed = "shop".into();
        app.confirm = Some(confirm);
        assert!(render(&app, 80, 24).contains("Zápis zablokován"));
        key(&mut app, K::Enter);
        assert!(app.status_line().contains("dokončení obnovy"));
        assert!(app.confirm.is_none() && !app.session.host_busy());
    }
    settle(&mut app);
    assert!(
        !app.session.restore_blocks_writes(),
        "no job started in demo"
    );
}

#[test]
fn restore_cache_invalidation_reloads_pages_and_incident_links_without_f5() {
    let mut app = demo();
    let generation = app.session.worker.generation();
    let pages = [
        (HEALTH, IncidentTarget::Health),
        (PERFORMANCE, IncidentTarget::Performance),
        (REPLICATION, IncidentTarget::Replication),
    ];
    for (page, _) in pages {
        app.run(Action::Page(page));
        settle(&mut app);
    }
    for via_incident in [false, true] {
        assert!(app.session.health.is_some());
        assert!(app.session.performance.is_some());
        assert!(app.session.replication.is_some());
        // Model the same-generation invalidation in Session::finish_jobs.
        // Include in-flight autoload markers whose old replies get discarded.
        app.session.health = None;
        app.session.performance = None;
        app.session.replication = None;
        app.loaded_health = Some(generation);
        app.loaded_performance = Some(generation);
        app.loaded_replication = Some(generation);
        app.session.stale = true;
        app.autoload();
        assert!(!app.busy());
        assert_eq!(
            (
                app.loaded_health,
                app.loaded_performance,
                app.loaded_replication
            ),
            (None, None, None)
        );
        app.session.stale = false;
        settle(&mut app);
        assert!(app.session.replication.is_some(), "refresh the open page");
        for (page, target) in pages {
            if via_incident {
                app.run(Action::Page(SERVER));
                let mut incident = app.session.triage().findings.remove(0);
                incident.target = target;
                incident.thread = None;
                incident.channel = (target == IncidentTarget::Replication).then(String::new);
                app.drilldown(&incident);
            } else {
                app.run(Action::Page(page));
            }
            settle(&mut app);
            assert_eq!(app.page, page);
            assert_eq!(app.session.worker.generation(), generation);
            assert!(match page {
                HEALTH => app.session.health.is_some(),
                PERFORMANCE => app.session.performance.is_some(),
                REPLICATION => app.session.replication.is_some(),
                _ => unreachable!(),
            });
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn quit_waits_for_an_already_running_local_job() {
    let mut app = demo();
    let path = std::env::temp_dir().join(format!("harbor-tui-verify-{}.fifo", std::process::id()));
    // Hold the verifier at open(2) until a writer appears, without timing races.
    assert!(std::process::Command::new("mkfifo")
        .arg(&path)
        .status()
        .unwrap()
        .success());
    assert!(app.session.start_job(JobSpec::Verify {
        path: path.clone(),
        encryption: None
    }));
    assert!(app.session.jobs_running());
    app.key(KeyEvent::new(K::Char('c'), M::CONTROL));
    app.run(Action::Quit);
    assert!(!app.quit && !app.session.jobs[0].cancel_requested());
    let writer = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    app.finish_jobs();
    drop(writer);
    std::fs::remove_file(path).unwrap();
    app.key(KeyEvent::new(K::Char('c'), M::CONTROL));
    assert!(app.quit);
}

#[test]
fn stale_data_blocks_open_confirmations_even_after_recovery() {
    let mut app = demo();
    for action in [
        Pending::Server(Change::CreateDatabase {
            name: "shop".into(),
            collation: "utf8mb4_unicode_ci".into(),
        }),
        Pending::Restore(test_restore()),
        Pending::ConsoleWrite("commerce".into(), "DELETE FROM orders".into()),
        Pending::Service(ServiceAction::Restart, "mariadb".into()),
        Pending::WriteConfig(vec![("max_connections".into(), "200".into())]),
    ] {
        let mut confirm = Confirmation::new(action);
        confirm.yes = true;
        confirm.typed = "shop".into();
        assert!(confirm.blocked(&app.session).is_none());
        app.confirm = Some(confirm);
        app.session.stale = true;
        app.tick();
        app.session.stale = false;
        let preview = render(&app, 56, 16);
        assert!(preview.contains("Zápis zablokován") && !preview.contains("PROVÉST"));
        key(&mut app, K::Enter);
        assert!(app.confirm.is_none() && app.status_line().contains("Neaktuální"));
        assert!(!app.busy() && !app.session.has_pending_jobs() && app.session.console.is_none());
    }
    app.confirm = Some(Confirmation::new(Pending::Restore(test_restore())));
    type_text(&mut app, "shop");
    key(&mut app, K::Tab);
    app.session.stale = true;
    key(&mut app, K::Enter); // No tick between going stale and pressing Enter.
    assert!(!app.session.has_pending_jobs() && app.status_line().contains("Neaktuální"));
}

#[test]
fn kill_checks_the_target_again_on_enter() {
    for action in [Action::KillQuery, Action::KillConnection] {
        let mut app = demo();
        app.run(Action::Page(PROCESSES));
        app.focus_thread(1900);
        app.run(action);
        key(&mut app, K::Tab);
        fn process(app: &mut App) -> &mut Process {
            let snapshot = std::sync::Arc::make_mut(app.session.snapshot.as_mut().unwrap());
            snapshot
                .processes
                .iter_mut()
                .find(|p| p.id == 1900)
                .unwrap()
        }
        process(&mut app).seconds += 1;
        assert!(app
            .confirm
            .as_ref()
            .unwrap()
            .blocked(&app.session)
            .is_none());
        if action == Action::KillQuery {
            process(&mut app).query_id += 1;
        } else {
            process(&mut app).host = "another host".into();
        }
        key(&mut app, K::Enter);
        assert!(!app.busy() && app.confirm.is_none() && app.status_line().contains("Cíl KILL"));
    }
}

#[test]
fn schedule_preview_names_endpoint_and_rechecks_disk_at_install() {
    let mut app = demo();
    let dir = std::env::temp_dir().join(format!("harbor-tui-timer-{}", std::process::id()));
    let store = ConfigStore::at(dir.clone());
    let live = Profile {
        id: "stable".into(),
        name: "A".into(),
        user: "dba".into(),
        transport: Transport::Tcp {
            host: "local.test".into(),
            port: 3310,
        },
        ..Default::default()
    };
    app.settings = store.update(|s| s.profiles = vec![live.clone()]).unwrap();
    app.store = Some(store);
    app.session.profile = Some(live);
    std::sync::Arc::make_mut(app.session.snapshot.as_mut().unwrap()).demo = false;
    app.run(Action::ScheduleCreate);
    let d = app.dialog.as_mut().unwrap();
    d.focus = d.fields.len() + 1;
    key(&mut app, K::Enter);
    assert!(render(&app, 80, 24).contains("Cíl: dba@local.test:3310"));
    let Pending::Schedule(plan) = &mut app.confirm.as_mut().unwrap().action else {
        panic!("expected schedule")
    };
    plan.keep = 0; // Even on a regression, render_units refuses installation.
    app.store
        .as_ref()
        .unwrap()
        .update(|s| {
            s.profiles[0].transport = Transport::Tcp {
                host: "different.test".into(),
                port: 3310,
            };
        })
        .unwrap();
    key(&mut app, K::Tab);
    key(&mut app, K::Enter);
    assert!(app.status_line().contains("neodpovídá") && app.dialog.is_some());
    key(&mut app, K::Enter);
    assert!(app.confirm.is_none() && app.dialog.is_some());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn archive_path_survives_f5_and_completed_job_redraw() {
    let mut app = demo();
    let dir = std::env::temp_dir().join(format!("harbor-tui-reload-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    for name in ["backup-a.zip", "backup-b.zip", "unrelated.zip"] {
        std::fs::write(dir.join(name), b"test").unwrap();
    }
    app.settings.backup_dir = dir.display().to_string();
    app.filters[BACKUPS] = "backup-".into();
    app.run(Action::Page(BACKUPS));
    for manual in [true, false] {
        app.backups.reverse();
        app.selected = 0;
        let path = app.archives()[0].path.clone();
        if manual {
            key(&mut app, K::F(5));
        } else {
            app.jobs_finished_seen = usize::MAX;
            app.autoload();
        }
        assert_eq!(app.selected, 1);
        assert_eq!(app.selected_backup().unwrap().path, path);
        assert_eq!(app.selected_key, Some(RowKey::Backup(path)));
    }
    assert_eq!(
        job_result("Obnova • profil A", &Ok("Hotovo".into())),
        "✓ Obnova • profil A: Hotovo"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn command_palette_handles_empty_matches_and_live_filter_can_be_cancelled() {
    let mut app = demo();
    type_text(&mut app, ":xyzzy");
    key(&mut app, K::End);
    key(&mut app, K::Enter);
    assert!(render(&app, 56, 16).contains("Nic nenalezeno"));
    app.key(KeyEvent::new(K::Char('u'), M::CONTROL));
    type_text(&mut app, "vykon");
    key(&mut app, K::Enter);
    settle(&mut app);
    assert_eq!(app.page, PERFORMANCE);
    key(&mut app, K::Char('s'));
    let stats = app.statements();
    assert!(stats
        .windows(2)
        .all(|pair| pair[0].average_ms() >= pair[1].average_ms()));
    type_text(&mut app, "4/#1842");
    assert_eq!(app.processes().len(), 1);
    key(&mut app, K::Enter);
    type_text(&mut app, "/xyzzy");
    assert!(render(&app, 80, 24).contains("Filtru nic"));
    key(&mut app, K::Esc);
    assert_eq!(app.filter(), "#1842");
    assert_eq!(app.selected_key, Some(RowKey::Process(1842)));
    type_text(&mut app, "xa");
    assert!(app.processes().iter().all(|p| p.running_query()));
    type_text(&mut app, "d");
    assert!(app.processes().iter().all(|p| p.long_query()));
}

#[test]
fn small_and_wide_views_keep_target_mode_staleness_and_help_visible() {
    let mut app = demo();
    app.session.profile.as_mut().unwrap().read_only = true;
    std::sync::Arc::make_mut(app.session.snapshot.as_mut().unwrap()).demo = false;
    app.session.stale = true;
    for (w, h) in [(56, 16), (80, 24), (115, 27), (155, 42)] {
        for (page, name) in PAGES.iter().enumerate() {
            app.page = page;
            let screen = render(&app, w, h);
            assert!(screen.contains("JEN ČTENÍ") && screen.contains("NEAKTUÁLNÍ"));
            assert!(!screen.contains("Živý snímek"));
            assert!(screen.contains(&format!("[{name}]")));
        }
    }
    assert!(render(&app, 55, 15).contains("56 × 16"));
    key(&mut app, K::Char('?'));
    assert!(render(&app, 56, 16).contains("Nápověda"));
    key(&mut app, K::End);
    assert!(render(&app, 56, 16).contains("Potvrzení"));
}

#[test]
fn editor_moves_over_unicode_masks_secrets_and_restores_history_draft() {
    let mut app = demo();
    app.session.console_history.push("SELECT 42".into());
    key(&mut app, K::F(2));
    key(&mut app, K::Enter);
    key(&mut app, K::Tab);
    type_text(&mut app, "SELECT 'kůň'");
    key(&mut app, K::Left);
    key(&mut app, K::Backspace);
    type_text(&mut app, "ň!");
    app.key(KeyEvent::new(K::Char('p'), M::CONTROL));
    assert_eq!(
        app.dialog.as_ref().unwrap().fields[1].value.as_str(),
        "SELECT 42"
    );
    app.key(KeyEvent::new(K::Char('n'), M::CONTROL));
    assert_eq!(
        app.dialog.as_ref().unwrap().fields[1].value.as_str(),
        "SELECT 'kůň!'"
    );
    app.profile_dialog(None);
    app.dialog.as_mut().unwrap().focus = 4;
    type_text(&mut app, "never-render-password");
    key(&mut app, K::Home);
    assert!(!render(&app, 56, 16).contains("never-render"));
    assert!(render(&app, 56, 16).contains("*****"));
    app.dialog = None;
    app.run(Action::Demo);
    app.tick();
    assert!(app.session.console_history.is_empty());
}

#[test]
fn preflight_and_restore_are_distinct_and_both_validate_the_target() {
    let mut app = demo();
    app.page = BACKUPS;
    app.backups_loaded = true;
    app.session.profile.as_mut().unwrap().read_only = true;
    std::sync::Arc::make_mut(app.session.snapshot.as_mut().unwrap()).demo = false;
    app.backups.push(BackupFile {
        path: std::path::PathBuf::from("test-only-archive.zip"),
        bytes: 1,
        modified: None,
        manifest: Ok(Manifest {
            format: "harbor-backup".into(),
            format_version: 1,
            harbor_version: String::new(),
            server_version: "11".into(),
            created_utc: String::new(),
            profile: "simulace".into(),
            encrypted: false,
            consistent: false,
            databases: vec![],
            warnings: vec!["Pozor na obsah".into()],
        }),
    });
    for action in [Action::BackupCheck, Action::BackupRestore] {
        app.run(action);
        assert_eq!(
            render(&app, 80, 24).contains("Ověřit bez zápisu"),
            action == Action::BackupCheck
        );
        let form = app.dialog.as_mut().unwrap();
        form.fields[1].value = Zeroizing::new("mysql".into());
        form.focus = form.fields.len() + 1;
        key(&mut app, K::Enter);
        assert!(app.status_line().contains("systémové"));
        assert!(app.confirm.is_none() && !app.session.worker.busy);
        app.dialog = None;
    }
    app.run(Action::BackupRestore);
    let form = app.dialog.as_mut().unwrap();
    form.fields[1].value = Zeroizing::new("new_copy".into());
    form.focus = form.fields.len() + 1;
    key(&mut app, K::Enter);
    assert!(render(&app, 80, 24).contains("Pozor na obsah"));
    key(&mut app, K::Tab);
    key(&mut app, K::Enter);
    assert!(!app.session.worker.busy && app.status_line().contains("jen pro čtení"));
}

#[test]
fn long_confirmation_keeps_controls_visible_and_scrolls_to_last_line() {
    let mut app = demo();
    app.confirm = Some(Confirmation::new(Pending::ConsoleWrite(
        "demo".into(),
        format!("UPDATE {} THE_END", "t ".repeat(800)),
    )));
    let start = render(&app, 56, 16);
    assert!(start.contains("[ ZRUŠIT ]") && !start.contains("THE_END"));
    key(&mut app, K::End);
    assert!(render(&app, 56, 16).contains("THE_END"));
    key(&mut app, K::Enter);
    assert!(app.confirm.is_none() && !app.session.worker.busy);
}
#[test]
fn number_keys_switch_pages_and_every_menu_action_is_safe_everywhere() {
    let mut app = demo();
    for (i, page) in PAGES.iter().enumerate().take(10) {
        // 1–9, then 0 for the tenth screen; the rest through [ ] (tested separately).
        key(&mut app, K::Char(char::from(b'0' + ((i + 1) % 10) as u8)));
        assert_eq!(app.page, i, "{page}");
    }
    for page in 0..PAGES.len() {
        for (label, action) in MENU {
            if *action == Action::Quit {
                continue;
            }
            app.page = page;
            app.selected = 0;
            app.run(*action);
            settle(&mut app);
            for (w, h) in [(80, 24), (120, 35)] {
                render(&app, w, h);
            }
            app.dialog = None;
            app.suspended = None;
            app.picker = None;
            app.confirm = None;
            app.table_overlay = false;
            app.help = false;
            assert!(!app.quit, "{label}");
        }
    }
}
#[test]
fn database_detail_table_overlay_and_maintenance_preview() {
    let mut app = demo();
    app.run(Action::Page(DATABASES));
    app.selected = app
        .databases()
        .iter()
        .position(|d| d.name == "commerce")
        .unwrap();
    key(&mut app, K::Enter);
    settle(&mut app);
    let screen = render(&app, 120, 35);
    assert!(
        screen.contains("bez primárního klíče"),
        "warnings in the detail"
    );
    key(&mut app, K::Tab);
    assert_eq!(app.visible_tables()[0].name, "orders (demo)");
    key(&mut app, K::Enter);
    settle(&mut app);
    let orders = render(&app, 120, 35);
    assert!(orders.contains("commerce.orders (demo)"));
    assert!(orders.contains("CREATE TABLE `orders (demo)`"));
    assert!(orders.contains("fk_customer (customer_id)"));
    assert!(!orders.contains("fk_order (order_id)"));
    key(&mut app, K::Esc);
    key(&mut app, K::Down);
    assert_eq!(app.table_cursor, 1);
    type_text(&mut app, "/order_items");
    key(&mut app, K::Enter);
    assert_eq!(app.visible_tables().len(), 1);
    assert_eq!(app.visible_tables()[0].name, "order_items (demo)");
    assert_eq!(app.table_cursor, 0);
    assert_eq!(app.filter(), "", "schema filter is independent");
    key(&mut app, K::Enter);
    settle(&mut app);
    assert!(app.table_overlay);
    let screen = render(&app, 120, 35);
    assert!(screen.contains("commerce.order_items (demo)"));
    assert!(screen.contains("CREATE TABLE `order_items (demo)`"));
    assert!(screen.contains("fk_order (order_id)"));
    assert!(!screen.contains("fk_customer") && !screen.contains("customer_id"));
    app.run(Action::Maintenance);
    assert!(!app.table_overlay && app.dialog.is_some());
    let dialog = app.dialog.as_mut().unwrap();
    dialog.fields[1].value = Zeroizing::new("check".into());
    dialog.focus = dialog.fields.len() + 1;
    key(&mut app, K::Enter);
    assert!(app.confirm.is_some());
    let screen = render(&app, 120, 35);
    assert!(
        screen.contains("CHECK TABLE `commerce`.`order_items (demo)`"),
        "SQL preview"
    );
    // Invalid input stays in the form instead of opening a confirmation.
    key(&mut app, K::Esc);
    let dialog = app.dialog.as_mut().unwrap();
    dialog.fields[1].value = Zeroizing::new("VACUUM".into());
    dialog.focus = dialog.fields.len() + 1;
    key(&mut app, K::Enter);
    assert!(app.confirm.is_none());
    assert!(app.status_line().contains("ANALYZE"));
}
#[test]
fn dropping_a_database_needs_its_typed_name() {
    let mut app = demo();
    app.run(Action::Page(DATABASES));
    app.selected = app
        .databases()
        .iter()
        .position(|d| d.name == "identity")
        .unwrap();
    app.run(Action::DropDatabase);
    key(&mut app, K::Tab); // "Provést změnu"
    key(&mut app, K::Enter);
    assert!(app.confirm.is_some(), "not without the name");
    assert!(app.status_line().contains("opište"));
    type_text(&mut app, "identit");
    key(&mut app, K::Enter);
    assert!(app.confirm.is_some(), "a prefix is not enough");
    type_text(&mut app, "y");
    key(&mut app, K::Enter);
    assert!(app.confirm.is_none());
    settle(&mut app);
    assert!(!app.databases().iter().any(|d| d.name == "identity"));
}
#[test]
fn privilege_picker_toggles_and_reviews_the_difference() {
    let mut app = demo();
    app.run(Action::Page(ACCOUNTS));
    key(&mut app, K::Enter);
    settle(&mut app);
    app.run(Action::EditPrivileges);
    let picker = app.picker.as_ref().expect("picker");
    assert_eq!(picker.fixed, Some(GrantScope::Database("analytics".into())));
    assert!(picker.wanted.contains("SELECT") && picker.wanted.contains("SHOW VIEW"));
    let insert = picker
        .options()
        .iter()
        .position(|p| *p == "INSERT")
        .unwrap()
        + 1;
    for _ in 0..insert {
        key(&mut app, K::Down);
    }
    key(&mut app, K::Char(' '));
    assert!(app.picker.as_ref().unwrap().wanted.contains("INSERT"));
    // →: the next existing scope reloads the checkboxes from the server state.
    app.picker.as_mut().unwrap().cursor = 0;
    key(&mut app, K::Right);
    assert_eq!(
        app.picker.as_ref().unwrap().fixed,
        Some(GrantScope::Table("commerce".into(), "orders".into()))
    );
    key(&mut app, K::Left);
    let review = app.picker.as_ref().unwrap().options().len() + 2;
    app.picker.as_mut().unwrap().cursor = review;
    app.picker.as_mut().unwrap().wanted.insert("INSERT".into());
    key(&mut app, K::Enter);
    let Some(Confirmation {
        action: Pending::Server(Change::Privileges { grant, revoke, .. }),
        ..
    }) = &app.confirm
    else {
        panic!("privileges confirmation");
    };
    assert_eq!(
        (grant.as_slice(), revoke.len()),
        (["INSERT".to_string()].as_slice(), 0)
    );
    assert!(render(&app, 120, 35).contains("GRANT INSERT ON `analytics`.*"));
    // Typing a new scope replaces the fixed one.
    app.confirm = None;
    app.picker.as_mut().unwrap().cursor = 0;
    key(&mut app, K::Backspace);
    assert_eq!(app.picker.as_ref().unwrap().scope_text, "analytics.");
    type_text(&mut app, "x");
    assert!(app.picker.as_ref().unwrap().scope().is_ok());
}
#[test]
fn variables_load_on_first_visit_and_values_are_validated_in_the_form() {
    let mut app = demo();
    key(&mut app, K::Char('5'));
    settle(&mut app);
    assert!(app.session.variables.is_some());
    assert!(app
        .variables()
        .iter()
        .all(|v| v.key_description().is_some()));
    app.selected = app
        .variables()
        .iter()
        .position(|v| v.name == "max_connections")
        .unwrap();
    assert!(render(&app, 120, 35).contains("Maximální počet souběžných spojení"));
    app.run(Action::SetVariable);
    let dialog = app.dialog.as_mut().unwrap();
    dialog.fields[0].value = Zeroizing::new("5".into());
    dialog.focus = dialog.fields.len() + 1;
    key(&mut app, K::Enter);
    assert!(app.confirm.is_none(), "below the minimum");
    let dialog = app.dialog.as_mut().unwrap();
    dialog.fields[0].value = Zeroizing::new("300".into());
    key(&mut app, K::Enter);
    assert!(render(&app, 120, 35).contains("SET GLOBAL max_connections = 300"));
    key(&mut app, K::Tab);
    key(&mut app, K::Enter);
    settle(&mut app);
    assert_eq!(app.session.snapshot.as_ref().unwrap().max_connections, 300);
    key(&mut app, K::Char('6'));
    settle(&mut app);
    assert!(app
        .findings()
        .iter()
        .any(|f| f.title == "Tabulky bez primárního klíče"));
}
#[test]
fn backups_page_lists_archives_and_refuses_demo_and_bad_input() {
    let mut app = demo();
    let dir = std::path::PathBuf::from(&app.settings.backup_dir);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("cizi.zip"), b"x").unwrap();
    key(&mut app, K::Char('8'));
    assert_eq!(app.page, BACKUPS);
    assert_eq!(app.backups.len(), 1);
    assert!(render(&app, 120, 35).contains("není záloha Harboru"));
    app.run(Action::BackupStart);
    assert!(app.dialog.is_none() && app.status_line().contains("demo"));
    app.run(Action::BackupRestore);
    assert!(app.status_line().contains("skutečného serveru"));
    // Verifying a foreign archive runs as a job and reports an error.
    app.run(Action::BackupVerify);
    let start = std::time::Instant::now();
    while app.session.jobs_running() && start.elapsed() < std::time::Duration::from_secs(3) {
        std::thread::sleep(std::time::Duration::from_millis(10));
        app.tick();
    }
    app.tick();
    assert!(
        app.session
            .error
            .as_deref()
            .unwrap_or("")
            .contains("Ověření"),
        "{:?}",
        app.session.error
    );
    assert!(render(&app, 120, 35).contains("✗"));
    // Deleting needs confirmation; the default is Cancel.
    app.run(Action::BackupDelete);
    key(&mut app, K::Enter);
    assert!(dir.join("cizi.zip").exists());
    app.run(Action::BackupDelete);
    key(&mut app, K::Tab);
    key(&mut app, K::Enter);
    assert!(!dir.join("cizi.zip").exists());
    app.tick();
    assert!(app.backups.is_empty());
    // A restore that replaces a database needs the typed name.
    let mut confirmation = Confirmation::new(Pending::Restore(RestoreRequest {
        path: dir.join("x.zip"),
        encryption: None,
        database: "shop".into(),
        target: "shop".into(),
        replace: true,
    }));
    assert_eq!(confirmation.required_name(), Some("shop"));
    confirmation.typed = "shop".into();
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn menu_lists_the_current_screens_actions_first() {
    let mut app = demo();
    for page in 0..PAGES.len() {
        let items = menu_items(page);
        assert_eq!(
            items.len(),
            MENU.len() + 1,
            "every action once plus the separator"
        );
        for (i, action) in page_actions(page).iter().enumerate() {
            assert_eq!(items[i].1, Some(*action));
        }
    }
    app.run(Action::Page(VARIABLES));
    key(&mut app, K::F(10));
    assert_eq!(app.menu, Some(0));
    key(&mut app, K::Enter);
    assert!(app.menu.is_none());
    // The first action on Proměnné is the value change; it needs a selected variable.
    settle(&mut app);
    assert!(app.dialog.is_some() || app.status_line().contains("Proměnn"));
    // Enter on the separator does nothing.
    let separator = menu_items(BACKUPS)
        .iter()
        .position(|(_, a)| a.is_none())
        .unwrap();
    app.run(Action::Page(BACKUPS));
    app.menu = Some(separator);
    key(&mut app, K::Enter);
    assert_eq!(app.menu, Some(separator));
}
fn settle_host(app: &mut App) {
    let start = std::time::Instant::now();
    loop {
        app.tick();
        let done = !app.session.host_busy()
            && app.session.host_status.is_some()
            && app.session.host_config.is_some()
            && app.session.host_logs.is_some();
        if done || start.elapsed() > std::time::Duration::from_secs(3) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}
#[test]
fn service_page_shows_status_logs_and_guards_a_stop() {
    let mut app = demo();
    key(&mut app, K::Char('7'));
    assert_eq!(app.page, SERVICE);
    settle_host(&mut app);
    let screen = render(&app, 120, 35);
    assert!(
        screen.contains("BĚŽÍ") && screen.contains("DISK TÉMĚŘ PLNÝ"),
        "status and disk"
    );
    assert!(screen.contains("Aborted connection"), "log lines listed");
    app.run(Action::LogsLevel);
    app.run(Action::LogsLevel);
    assert!(
        app.log_lines().iter().all(|l| l.contains("ERROR")),
        "errors only"
    );
    // Stopping needs the unit name typed.
    app.run(Action::ServiceStop);
    key(&mut app, K::Tab);
    key(&mut app, K::Enter);
    assert!(app.confirm.is_some());
    type_text(&mut app, "mariadb");
    key(&mut app, K::Enter);
    assert!(app.confirm.is_none());
    let start = std::time::Instant::now();
    while app.session.host_message.is_none() && start.elapsed() < std::time::Duration::from_secs(3)
    {
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.tick();
    }
    settle_host(&mut app);
    assert!(render(&app, 120, 35).contains("NEBĚŽÍ"));
    // The demo host is in-memory. Simulate the SQL refresh failure after Stop.
    settle(&mut app);
    app.session.stale = true;
    assert!(app.session.can_start_service());
    for action in [Action::ServiceRestart, Action::ServiceStop] {
        app.run(action);
        assert!(render(&app, 80, 24).contains("Zápis zablokován"));
        key(&mut app, K::Esc);
    }
    app.run(Action::ServiceStart);
    assert!(render(&app, 80, 24).contains("Hostitel hlásí zastavenou službu"));
    key(&mut app, K::Enter);
    assert!(
        app.confirm.is_none() && !app.session.host_busy(),
        "default is cancel"
    );
    app.run(Action::ServiceStart);
    key(&mut app, K::Tab);
    app.session.profile.as_mut().unwrap().read_only = true;
    key(&mut app, K::Enter);
    assert!(!app.session.host_busy() && app.status_line().contains("jen pro čtení"));
    app.session.profile.as_mut().unwrap().read_only = false;
    app.run(Action::ServiceStart);
    key(&mut app, K::Tab);
    app.session.host_status = None;
    key(&mut app, K::Enter);
    assert!(!app.session.host_busy() && app.status_line().contains("Spuštění nelze ověřit"));
    settle_host(&mut app);
    app.run(Action::ServiceStart);
    key(&mut app, K::Tab);
    key(&mut app, K::Enter);
    assert!(app.session.host_busy());
    settle_host(&mut app);
    assert!(app.session.host_status.as_ref().unwrap().running());
}
#[test]
fn a_variable_is_saved_into_harbors_option_file() {
    let mut app = demo();
    key(&mut app, K::Char('5'));
    settle(&mut app);
    let start = std::time::Instant::now();
    while app.session.host_config.is_none() && start.elapsed() < std::time::Duration::from_secs(3) {
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.tick();
    }
    app.selected = app
        .variables()
        .iter()
        .position(|v| v.name == "max_connections")
        .unwrap();
    app.run(Action::VariableToConfig);
    let dialog = app.dialog.as_mut().unwrap();
    dialog.fields[0].value = Zeroizing::new("5".into());
    dialog.focus = dialog.fields.len() + 1;
    key(&mut app, K::Enter);
    assert!(app.confirm.is_none(), "below the server's minimum");
    let dialog = app.dialog.as_mut().unwrap();
    dialog.fields[0].value = Zeroizing::new("400".into());
    key(&mut app, K::Enter);
    assert!(render(&app, 120, 35).contains("max_connections = 400"));
    key(&mut app, K::Tab);
    key(&mut app, K::Enter);
    let start = std::time::Instant::now();
    while app.session.host_message.is_none() && start.elapsed() < std::time::Duration::from_secs(3)
    {
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.tick();
    }
    let entries = &app.session.host_config.as_ref().unwrap().entries;
    assert!(entries.contains(&("max_connections".to_string(), "400".to_string())));
    assert!(
        entries.iter().any(|(n, _)| n == "innodb_buffer_pool_size"),
        "other entries kept"
    );
}
#[test]
fn long_profile_form_scrolls_and_saves_ssh_access() {
    let directory = std::env::temp_dir().join(format!("harbor-tui-host-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    let mut app = App::new(&[]);
    app.store = Some(ConfigStore::at(directory.clone()));
    app.settings = Settings::default();
    app.profile_dialog(None);
    let dialog = app.dialog.as_mut().unwrap();
    dialog.fields[0].value = Zeroizing::new("Produkce".into());
    dialog.fields[8].value = Zeroizing::new("SSH".into());
    dialog.fields[9].value = Zeroizing::new("admin@db1.example.cz".into());
    dialog.fields[11].value = Zeroizing::new("SUDO".into());
    dialog.focus = 12;
    let screen = render(&app, 80, 24);
    assert!(
        screen.contains("Služba systemd"),
        "focused field visible at 80×24"
    );
    assert!(screen.contains("↑ další pole"));
    let dialog = app.dialog.as_mut().unwrap();
    dialog.focus = dialog.fields.len() + 1; // "Uložit"
    assert!(render(&app, 80, 24).contains("Uložit"), "buttons visible");
    key(&mut app, K::Enter);
    let saved = &app.settings.profiles[0];
    assert_eq!(
        saved.host.access,
        HostAccess::Ssh {
            target: "admin@db1.example.cz".into(),
            port: 22
        }
    );
    assert_eq!(saved.host.elevation, Elevation::Sudo);
    // Option injection through the SSH target is refused.
    app.profile_dialog(Some(saved.clone()));
    let dialog = app.dialog.as_mut().unwrap();
    dialog.fields[9].value = Zeroizing::new("-oProxyCommand=sh".into());
    dialog.focus = dialog.fields.len() + 1;
    key(&mut app, K::Enter);
    assert!(app.status_line().contains("SSH"), "{}", app.status_line());
    std::fs::remove_dir_all(directory).unwrap();
}
#[test]
fn page_bar_fits_and_brackets_cycle_through_all_screens() {
    let mut app = demo();
    for (page, name) in PAGES.iter().enumerate() {
        let bar = page_bar(page, 80);
        assert!(bar.chars().count() <= 80, "{bar}");
        assert!(bar.contains(&format!("[{name}]")), "{bar}");
    }
    app.run(Action::Page(SETTINGS));
    key(&mut app, K::Char(']'));
    assert_eq!(app.page, PERFORMANCE);
    key(&mut app, K::Char('['));
    assert_eq!(app.page, SETTINGS);
    app.run(Action::Page(SERVER));
    key(&mut app, K::Char('['));
    assert_eq!(app.page, COMPARE, "wraps around to the last screen");
}
#[test]
fn locks_performance_replication_and_console_screens_work_in_demo() {
    let mut app = demo();
    // Locks: the idle blocker is marked and can be ended (connection kill confirmed).
    app.run(Action::Page(PROCESSES));
    app.run(Action::ToggleLocks);
    settle(&mut app);
    let screen = render(&app, 120, 35);
    assert!(
        screen.contains("!#1842") && screen.contains("nečinná"),
        "root blocker marked"
    );
    app.selected = 0;
    app.run(Action::KillConnection);
    assert!(matches!(
        app.confirm.as_ref().map(|c| &c.action),
        Some(Pending::Server(Change::KillConnection { .. }))
    ));
    app.confirm = None;
    // Performance: statements sorted by total time with a sample for EXPLAIN.
    app.run(Action::Page(PERFORMANCE));
    settle(&mut app);
    assert!(render(&app, 120, 35).contains("SELECT * FROM orders WHERE customer_id = ?"));
    app.selected = 0;
    app.run(Action::ExplainSample);
    let dialog = app.dialog.as_ref().expect("console dialog");
    assert!(dialog.fields[1].value.starts_with("EXPLAIN SELECT"));
    app.dialog = None;
    // Replication: channel and binlogs; purging needs the typed log name.
    app.run(Action::Page(REPLICATION));
    settle(&mut app);
    let rows = app.replication_rows();
    assert!(rows[0].1.contains("db-primary.demo"));
    app.selected = rows
        .iter()
        .position(|(k, _)| k.starts_with("binlog:"))
        .unwrap()
        + 1;
    app.run(Action::PurgeBinlogs);
    assert_eq!(
        app.confirm.as_ref().unwrap().required_name(),
        Some("mariadb-bin.000042")
    );
    app.confirm = None;
    // Console: a read runs (demo result), a write is refused in demo after confirmation.
    app.run(Action::Page(CONSOLE));
    app.run(Action::ConsoleRun);
    let dialog = app.dialog.as_mut().unwrap();
    dialog.fields[1].value = Zeroizing::new("SELECT * FROM orders".into());
    dialog.focus = dialog.fields.len() + 1;
    key(&mut app, K::Enter);
    let start = std::time::Instant::now();
    while app.session.console.as_ref().is_none_or(|c| c.running())
        && start.elapsed() < std::time::Duration::from_secs(3)
    {
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.tick();
    }
    let screen = render(&app, 120, 35);
    assert!(
        screen.contains("Zákazník 1 (demo)") && screen.contains("NULL"),
        "result grid"
    );
    type_text(&mut app, "/NULL");
    key(&mut app, K::Enter);
    assert_eq!(app.console_grid().1.len(), 1);
    assert!(app.console_text().contains("customer: Zákazník 3"));
    key(&mut app, K::Char('x'));
    assert_eq!(app.console_grid().1.len(), 5);
    app.run(Action::ConsoleRun);
    let dialog = app.dialog.as_mut().unwrap();
    dialog.fields[1].value = Zeroizing::new("DELETE FROM orders".into());
    dialog.focus = dialog.fields.len() + 1;
    key(&mut app, K::Enter);
    assert!(
        matches!(
            app.confirm.as_ref().map(|c| &c.action),
            Some(Pending::ConsoleWrite(..))
        ),
        "writes need confirmation"
    );
    assert!(render(&app, 120, 35).contains("DELETE FROM orders"));
    key(&mut app, K::Tab);
    key(&mut app, K::Enter);
    settle(&mut app);
    assert!(app.status_line().contains("Demo"), "{}", app.status_line());
}
#[test]
fn comparison_lists_differences_and_exports_csv() {
    let mut app = demo();
    app.settings.profiles.push(Profile {
        id: "druhy".into(),
        name: "Druhý server".into(),
        ..Default::default()
    });
    app.run(Action::Page(COMPARE));
    key(&mut app, K::Enter);
    let dialog = app.dialog.as_mut().expect("compare dialog");
    assert_eq!(dialog.fields[0].value.as_str(), "Druhý server");
    dialog.focus = dialog.fields.len() + 1;
    key(&mut app, K::Enter);
    let start = std::time::Instant::now();
    while app.session.compare.as_ref().is_none_or(|c| c.running())
        && start.elapsed() < std::time::Duration::from_secs(5)
    {
        std::thread::sleep(std::time::Duration::from_millis(10));
        app.tick();
    }
    let differences = app.differences();
    assert!(differences
        .iter()
        .any(|d| d.object == "max_connections" && d.kind == DiffKind::Different));
    assert!(differences
        .iter()
        .any(|d| d.object.starts_with("backup@localhost") && d.kind == DiffKind::OnlyRight));
    assert!(differences
        .iter()
        .any(|d| d.object == "commerce.orders.total"));
    app.selected = differences
        .iter()
        .position(|d| d.object == "commerce.orders.total")
        .unwrap();
    assert!(render(&app, 120, 35).contains("decimal(12,2)"));
    app.run(Action::CompareExport);
    let path = std::env::temp_dir().join(format!("harbor-compare-{}.csv", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let dialog = app.dialog.as_mut().unwrap();
    dialog.fields[0].value = Zeroizing::new(path.display().to_string());
    dialog.focus = dialog.fields.len() + 1;
    key(&mut app, K::Enter);
    assert!(std::fs::read_to_string(&path)
        .unwrap()
        .contains("commerce.orders.total"));
    std::fs::remove_file(path).unwrap();
}
#[test]
fn settings_show_running_version_and_update_needs_confirmation() {
    let mut app = demo();
    app.updates = UpdateSession::with_lookup_kind(
        Product::Tui,
        std::sync::Arc::new(StaticReleaseLookup {
            latest: Some(Release {
                tag: "v9.9.9".into(),
                version: "9.9.9".into(),
                draft: false,
                assets: vec![
                    ReleaseAsset {
                        name: "harbor-tui_9.9.9-1_amd64.deb".into(),
                        url: "https://github.com/tondakrap-cmd/harbor/releases/download/v9.9.9/harbor-tui_9.9.9-1_amd64.deb".into(),
                        size: 4,
                    },
                    ReleaseAsset {
                        name: "harbor-tui-9.9.9-1.el9.x86_64.rpm".into(),
                        url: "https://github.com/tondakrap-cmd/harbor/releases/download/v9.9.9/harbor-tui-9.9.9-1.el9.x86_64.rpm".into(),
                        size: 4,
                    },
                ],
            }),
            ..Default::default()
        }),
        Some(PackageKind::Deb),
    );
    app.run(Action::Page(SETTINGS));
    let screen = render(&app, 120, 35);
    assert!(screen.contains("Běžící verze"), "{screen}");
    assert!(screen.contains(env!("CARGO_PKG_VERSION")), "{screen}");
    app.run(Action::CheckUpdate);
    let start = std::time::Instant::now();
    while app.updates.busy && start.elapsed() < std::time::Duration::from_secs(2) {
        app.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    app.tick();
    assert!(app.updates.offer().is_some(), "{}", app.updates.message);
    app.run(Action::InstallUpdate);
    assert!(app.confirm.is_some());
    key(&mut app, K::Enter);
    assert!(app.confirm.is_none());
    assert!(!app.updates.busy, "default confirmation is cancel");
}

fn wait_updates(app: &mut App) {
    let start = std::time::Instant::now();
    while app.updates.busy && start.elapsed() < std::time::Duration::from_secs(2) {
        app.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    app.tick();
}

fn tui_release(version: &str) -> Release {
    Release {
        tag: format!("v{version}"),
        version: version.into(),
        draft: false,
        assets: vec![
            ReleaseAsset {
                name: format!("harbor-tui_{version}-1_amd64.deb"),
                url: format!(
                    "https://github.com/tondakrap-cmd/harbor/releases/download/v{version}/harbor-tui_{version}-1_amd64.deb"
                ),
                size: 4,
            },
            ReleaseAsset {
                name: format!("harbor-tui-{version}-1.el9.x86_64.rpm"),
                url: format!(
                    "https://github.com/tondakrap-cmd/harbor/releases/download/v{version}/harbor-tui-{version}-1.el9.x86_64.rpm"
                ),
                size: 4,
            },
        ],
    }
}

#[test]
fn update_confirmation_works_for_deb_and_rpm_and_stays_closed_without_a_package() {
    for kind in [PackageKind::Deb, PackageKind::Rpm] {
        let mut app = demo();
        app.updates = UpdateSession::with_lookup_kind(
            Product::Tui,
            std::sync::Arc::new(StaticReleaseLookup {
                latest: Some(tui_release("9.9.9")),
                ..Default::default()
            }),
            Some(kind),
        );
        app.run(Action::CheckUpdate);
        wait_updates(&mut app);
        assert!(
            app.updates.offer().is_some_and(UpdateOffer::can_install),
            "{}",
            app.updates.message
        );
        app.run(Action::InstallUpdate);
        assert!(app.confirm.is_some(), "{kind:?}");
        key(&mut app, K::Esc);
    }

    let mut app = demo();
    app.updates = UpdateSession::with_lookup_kind(
        Product::Tui,
        std::sync::Arc::new(StaticReleaseLookup {
            latest: Some(Release {
                tag: "v9.9.9".into(),
                version: "9.9.9".into(),
                draft: false,
                assets: vec![],
            }),
            ..Default::default()
        }),
        Some(PackageKind::Rpm),
    );
    app.run(Action::CheckUpdate);
    wait_updates(&mut app);
    assert!(app.updates.offer().is_some());
    app.run(Action::InstallUpdate);
    assert!(app.confirm.is_none());
    assert!(app.status_line().contains("není k dispozici balíček"));
}

#[test]
fn update_check_from_another_page_reports_the_error() {
    let mut app = demo();
    app.page = SERVER;
    app.updates = UpdateSession::with_lookup_kind(
        Product::Tui,
        std::sync::Arc::new(StaticReleaseLookup {
            error: Some("GitHub neodpovídá".into()),
            ..Default::default()
        }),
        Some(PackageKind::Deb),
    );
    app.run(Action::CheckUpdate);
    wait_updates(&mut app);
    assert!(
        app.status_line().contains("Kontrola vydání selhala"),
        "{}",
        app.status_line()
    );
}

struct DelayedLookup {
    inner: StaticReleaseLookup,
    delay: std::time::Duration,
}
impl ReleaseLookup for DelayedLookup {
    fn latest_non_draft(&self) -> harbor_core::Result<Option<Release>> {
        std::thread::sleep(self.delay);
        self.inner.latest_non_draft()
    }
    fn download(&self, url: &str, limit: usize) -> harbor_core::Result<Vec<u8>> {
        self.inner.download(url, limit)
    }
}

#[test]
fn install_dialog_stays_closed_while_a_new_check_is_running() {
    let mut app = demo();
    app.updates = UpdateSession::with_lookup_kind(
        Product::Tui,
        std::sync::Arc::new(StaticReleaseLookup {
            latest: Some(tui_release("9.9.9")),
            ..Default::default()
        }),
        Some(PackageKind::Deb),
    );
    app.run(Action::CheckUpdate);
    wait_updates(&mut app);
    let first = app.updates.offer().cloned().unwrap();
    app.updates = UpdateSession::with_lookup_kind(
        Product::Tui,
        std::sync::Arc::new(DelayedLookup {
            inner: StaticReleaseLookup {
                latest: Some(tui_release("9.9.10")),
                ..Default::default()
            },
            delay: std::time::Duration::from_millis(200),
        }),
        Some(PackageKind::Deb),
    );
    app.updates.start_check();
    app.run(Action::InstallUpdate);
    assert!(app.confirm.is_none());
    wait_updates(&mut app);
    assert_eq!(
        app.updates.offer().map(|offer| offer.latest.as_str()),
        Some("9.9.10")
    );
    assert!(!app.updates.start_install_confirmed(&first));
}

struct SlowInstaller;
impl PackageInstaller for SlowInstaller {
    fn install(
        &self,
        _product: Product,
        _kind: PackageKind,
        _path: &std::path::Path,
        _expected_version: &str,
    ) -> harbor_core::Result<()> {
        std::thread::sleep(std::time::Duration::from_millis(250));
        Ok(())
    }
}

#[test]
fn quit_waits_for_a_confirmed_update_install() {
    let mut app = demo();
    let bytes = b"pkg!";
    let release = tui_release("9.9.9");
    let deb = release.assets[0].clone();
    app.updates = UpdateSession::with_parts(
        Product::Tui,
        std::sync::Arc::new(StaticReleaseLookup {
            latest: Some(release),
            downloads: vec![(deb.url, bytes.to_vec())],
            ..Default::default()
        }),
        Some(PackageKind::Deb),
        std::sync::Arc::new(SlowInstaller),
    );
    app.run(Action::CheckUpdate);
    wait_updates(&mut app);
    let offer = app.updates.offer().cloned().unwrap();
    assert!(app.updates.start_install_confirmed(&offer));
    app.run(Action::Quit);
    assert!(!app.quit);
    assert!(app.status_line().contains("Instalace aktualizace"));
    app.finish_jobs();
    assert!(!app.updates.installing());
    app.run(Action::Quit);
    assert!(app.quit);
}
