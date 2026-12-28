use super::*;
use std::time::Duration;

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

#[test]
fn original_sidebar_buttons_are_readable() {
    let p = Palette::new(ThemeId::Original);
    let mut v = egui::Visuals::light();
    dark_sidebar(&mut v, p);
    let text = v.override_text_color.unwrap();
    for fill in [
        v.widgets.inactive.weak_bg_fill,
        v.widgets.hovered.weak_bg_fill,
        v.widgets.active.weak_bg_fill,
        v.selection.bg_fill,
        p.side,
    ] {
        assert!(
            contrast(text, fill) >= 4.5,
            "{fill:?}: {}",
            contrast(text, fill)
        );
    }
}
#[test]
fn themes_preserve_drafts_selection_and_render_at_both_sizes() {
    let ctx = egui::Context::default();
    let mut app = Harbor::new(&ctx, false);
    app.store = None;
    app.change_db_name = "rozpracovaná_db".into();
    app.selected_db = Some("commerce".into());
    for theme in ThemeId::DESKTOP {
        app.theme = theme;
        for size in [[1024.0, 720.0], [1440.0, 960.0]] {
            for page in 0..PAGES.len() {
                app.page = page;
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            Vec2::from(size),
                        )),
                        ..Default::default()
                    },
                    |ctx| app.render(ctx),
                );
                assert!(!output.shapes.is_empty());
            }
        }
    }
    assert_eq!(app.change_db_name, "rozpracovaná_db");
    assert_eq!(app.selected_db.as_deref(), Some("commerce"));
}
fn frame(ctx: &egui::Context, app: &mut Harbor) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(1440., 960.),
            )),
            ..Default::default()
        },
        |ctx| app.render(ctx),
    )
}
fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(text) => out.push(text.galley.text().to_string()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
            _ => (),
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}
fn fully_visible(shapes: &[egui::epaint::ClippedShape], needle: &str) -> bool {
    fn walk(shape: &egui::Shape, clip: egui::Rect, needle: &str) -> bool {
        match shape {
            egui::Shape::Text(text) if text.galley.text() == needle => {
                let rect = egui::Rect::from_min_size(text.pos, text.galley.size());
                clip.intersect(rect).width() + 0.5 >= rect.width()
                    && clip.intersect(rect).height() + 0.5 >= rect.height()
            }
            egui::Shape::Vec(shapes) => shapes.iter().any(|shape| walk(shape, clip, needle)),
            _ => false,
        }
    }
    shapes
        .iter()
        .any(|shape| walk(&shape.shape, shape.clip_rect, needle))
}
#[test]
fn server_text_with_control_or_bidi_characters_is_neutralized() {
    let ctx = egui::Context::default();
    let mut app = Harbor::new(&ctx, true);
    app.store = None;
    wait_for_snapshot(&ctx, &mut app);
    let mut snapshot = (**app.session.snapshot.as_ref().unwrap()).clone();
    snapshot.databases[0].name = "faktury\u{202e}gpj.exe\nDROP".into();
    snapshot.accounts[0].host = "evil\u{2066}host".into();
    app.session.snapshot = Some(std::sync::Arc::new(snapshot));
    app.selected_account = None;
    for page in [DATABASES, ACCOUNTS] {
        app.page = page;
        let all = texts(&frame(&ctx, &mut app).shapes).join("");
        assert!(
            !all.contains('\u{202e}') && !all.contains('\u{2066}'),
            "page {page}"
        );
        assert!(all.contains("faktury") || page == ACCOUNTS);
    }
}
#[test]
fn dragging_the_refresh_slider_writes_the_config_once() {
    let directory =
        std::env::temp_dir().join(format!("harbor-desktop-slider-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    let ctx = egui::Context::default();
    let mut app = Harbor::new(&ctx, false);
    app.store = Some(ConfigStore::at(directory.clone()));
    app.settings = Settings::default();
    for value in 6..40 {
        app.refresh_slider(value, true, false, true);
    }
    assert!(
        !directory.join("settings.json").exists(),
        "no write while dragging"
    );
    assert_eq!(app.refresh_draft, Some(39));
    app.refresh_slider(39, false, true, false);
    assert_eq!(app.settings.refresh_seconds, 39);
    assert_eq!(app.refresh_draft, None);
    assert_eq!(
        ConfigStore::at(directory.clone())
            .load()
            .unwrap()
            .refresh_seconds,
        39
    );
    // Keyboard change (no drag) is saved right away.
    app.refresh_slider(40, false, false, true);
    assert_eq!(app.settings.refresh_seconds, 40);
    std::fs::remove_dir_all(directory).unwrap();
}
#[test]
fn filters_are_per_page_case_insensitive_and_forms_do_not_share_drafts() {
    let ctx = egui::Context::default();
    let mut app = Harbor::new(&ctx, true);
    app.store = None;
    wait_for_snapshot(&ctx, &mut app);
    let snapshot = app.session.snapshot.clone().unwrap();
    app.filters[ACCOUNTS] = "ANALYTICS".into();
    assert_eq!(
        snapshot
            .accounts
            .iter()
            .filter(|a| app.account_visible(a))
            .count(),
        1
    );
    assert!(snapshot.databases.iter().any(|d| app.database_visible(d)));
    app.filters[PROCESSES] = "select date".into();
    assert_eq!(
        snapshot
            .processes
            .iter()
            .filter(|p| app.process_visible(p))
            .count(),
        1
    );
    app.change_db_name = "nova_db".into();
    assert!(app.change_user.is_empty());
}
#[test]
fn idle_window_does_not_repaint_ten_times_a_second() {
    let ctx = egui::Context::default();
    let mut app = Harbor::new(&ctx, false);
    app.store = None;
    // The first frames repaint at once (fonts, style install); then it settles.
    for _ in 0..3 {
        frame(&ctx, &mut app);
    }
    let output = frame(&ctx, &mut app);
    let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert!(delay >= Duration::from_millis(900), "{delay:?}");
}
fn wait_for_snapshot(ctx: &egui::Context, app: &mut Harbor) {
    let start = std::time::Instant::now();
    frame(ctx, app);
    while app.session.worker.busy && start.elapsed() < std::time::Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(5));
        frame(ctx, app);
    }
    assert!(app.session.snapshot.is_some());
}
#[test]
fn switching_server_drops_selection_and_account_bound_drafts() {
    let ctx = egui::Context::default();
    let mut app = Harbor::new(&ctx, true);
    app.store = None;
    wait_for_snapshot(&ctx, &mut app);
    let account = app.session.snapshot.as_ref().unwrap().accounts[0].clone();
    app.selected_account = Some(account.clone());
    app.selected_db = Some("commerce".into());
    app.draft = Some(Draft::ChangePassword);
    app.change_password = Zeroizing::new("tajne".into());
    app.confirmation = Some(Change::ChangePassword {
        account,
        password: Secret::new("tajne".into()),
    });
    frame(&ctx, &mut app);
    assert!(
        app.selected_account.is_some(),
        "same server keeps the selection"
    );
    // Another server (here a fresh demo session) must not inherit the target account.
    app.session
        .connect(Profile::default(), Secret::default(), true);
    frame(&ctx, &mut app);
    assert!(app.selected_account.is_none());
    assert!(app.selected_db.is_none());
    assert!(app.confirmation.is_none());
    assert!(app.draft.is_none());
    assert!(app.change_password.is_empty());
}
#[test]
fn selection_missing_from_new_snapshot_is_dropped() {
    let ctx = egui::Context::default();
    let mut app = Harbor::new(&ctx, true);
    app.store = None;
    wait_for_snapshot(&ctx, &mut app);
    app.selected_account = Some(Account {
        user: "neexistuje".into(),
        host: "%".into(),
        plugin: "mysql_native_password".into(),
    });
    app.draft = Some(Draft::RoleMembership);
    frame(&ctx, &mut app);
    assert!(app.selected_account.is_none());
    assert!(app.draft.is_none());
}
#[test]
fn profiles_are_saved_and_deleted_by_id_with_confirmation() {
    let directory =
        std::env::temp_dir().join(format!("harbor-desktop-profiles-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    let ctx = egui::Context::default();
    let mut app = Harbor::new(&ctx, false);
    app.store = Some(ConfigStore::at(directory.clone()));
    app.settings = Settings::default();
    for name in ["A", "B"] {
        app.load_profile(Profile::default());
        app.profile.name = name.into();
        app.save_profile();
        assert!(!app.profile.id.is_empty());
    }
    // Saving the same form twice updates it instead of duplicating it.
    app.save_profile();
    assert_eq!(app.settings.profiles.len(), 2);
    let a = app.settings.profiles[0].clone();
    app.load_profile(a.clone());
    // Renaming A onto B is refused; B is not silently replaced.
    app.profile.name = "B".into();
    app.save_profile();
    assert!(app.message.contains("už existuje"));
    assert_eq!(app.settings.profiles.len(), 2);
    // Delete targets the loaded profile id even though the form now says "B".
    app.request_delete_profile();
    assert_eq!(
        app.settings.profiles.len(),
        2,
        "nothing deleted before confirmation"
    );
    assert_eq!(app.delete_profile.as_deref(), Some(a.id.as_str()));
    app.confirm_delete_profile();
    assert_eq!(app.settings.profiles.len(), 1);
    assert_eq!(app.settings.profiles[0].name, "B");
    assert!(app.profile.id.is_empty());
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn connection_test_result_belongs_to_the_latest_form_request() {
    let socket = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.test-data/dev-db/mariadb.sock");
    if !socket.exists() {
        return;
    }
    let ctx = egui::Context::default();
    let mut app = Harbor::new(&ctx, false);
    app.store = None;
    let user = std::env::var("USER").unwrap_or_else(|_| "ubuntu".into());
    app.profile = Profile {
        name: "A".into(),
        user: user.clone(),
        transport: Transport::Unix {
            path: socket.display().to_string(),
        },
        ..Default::default()
    };
    app.workspace.show_test = app.session.request(Operation::TestConnection {
        profile: app.profile.clone(),
        password: Secret::default(),
    });
    app.profile.name = "B".into();
    app.profile.user = "harbor_missing_user".into();
    app.session.test_result = None;
    app.workspace.show_test = app.session.request(Operation::TestConnection {
        profile: app.profile.clone(),
        password: Secret::default(),
    });
    let start = std::time::Instant::now();
    while app.session.test_result.is_none() && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
        frame(&ctx, &mut app);
    }
    let result = app.session.test_result.clone().unwrap_or_default();
    assert!(result.contains("selhal"), "{result}");
    assert!(!result.contains("uspěl"), "{result}");
}
fn settle(ctx: &egui::Context, app: &mut Harbor) {
    let start = std::time::Instant::now();
    frame(ctx, app);
    while (app.session.worker.busy || app.session.has_pending())
        && start.elapsed() < Duration::from_secs(3)
    {
        std::thread::sleep(Duration::from_millis(5));
        frame(ctx, app);
    }
}
fn demo() -> (egui::Context, Harbor) {
    let ctx = egui::Context::default();
    let mut app = Harbor::new(&ctx, true);
    app.store = None;
    // Never use the developer's real profiles or settings.
    app.settings = Settings::default();
    wait_for_snapshot(&ctx, &mut app);
    (ctx, app)
}
#[test]
fn database_and_table_details_render_with_maintenance_preview() {
    let (ctx, mut app) = demo();
    app.page = DATABASES;
    assert!(app.session.request(Operation::Tables("commerce".into())));
    app.selected_db = Some("commerce".into());
    settle(&ctx, &mut app);
    let all = texts(&frame(&ctx, &mut app).shapes).join("\n");
    assert!(all.contains("bez primárního klíče"), "warnings shown");
    assert!(all.contains("audit_log (demo)"));
    assert!(app.session.request(Operation::Table {
        database: "commerce".into(),
        table: "orders (demo)".into(),
    }));
    app.selected_table = Some("orders (demo)".into());
    settle(&ctx, &mut app);
    let all = texts(&frame(&ctx, &mut app).shapes).join("\n");
    assert!(all.contains("customer_id") && all.contains("fk_customer"));
    app.confirm(Change::Maintenance {
        database: "commerce".into(),
        table: "orders".into(),
        action: Maintenance::Analyze,
    });
    // A modal is sized on its first frame and painted on the next.
    frame(&ctx, &mut app);
    let all = texts(&frame(&ctx, &mut app).shapes).join("\n");
    assert!(
        all.contains("ANALYZE TABLE `commerce`.`orders`"),
        "SQL preview shown"
    );
}
#[test]
fn destructive_changes_need_the_typed_name() {
    let drop = Change::DropDatabase {
        name: "commerce".into(),
    };
    assert!(!unlocked(&drop, ""));
    assert!(!unlocked(&drop, "Commerce"));
    assert!(unlocked(&drop, "commerce"));
    assert!(unlocked(&Change::CreateRole { name: "r".into() }, ""));
}
#[test]
fn privilege_editor_reviews_only_the_difference() {
    let (ctx, mut app) = demo();
    let account = app.session.snapshot.as_ref().unwrap().accounts[0].clone();
    app.page = ACCOUNTS;
    app.selected_account = Some(account.clone());
    assert!(app.session.request(Operation::Grants(account.clone())));
    settle(&ctx, &mut app);
    let scope = GrantScope::Database("analytics".into());
    app.privilege_editor = Some(PrivilegeEditor {
        account: account.clone(),
        fixed: Some(scope.clone()),
        scope_text: String::new(),
        loaded_for: None,
        wanted: BTreeSet::new(),
    });
    frame(&ctx, &mut app);
    let editor = app.privilege_editor.as_mut().unwrap();
    assert_eq!(
        editor.wanted.iter().cloned().collect::<Vec<_>>(),
        ["SELECT", "SHOW VIEW"],
        "checkboxes start from the current grants"
    );
    editor.wanted.remove("SHOW VIEW");
    editor.wanted.insert("INSERT".into());
    let current = app
        .session
        .account
        .as_ref()
        .unwrap()
        .privileges_at(&scope)
        .unwrap()
        .privileges
        .clone();
    let (grant, revoke) = privilege_diff(&current, &app.privilege_editor.as_ref().unwrap().wanted);
    assert_eq!(
        (grant, revoke),
        (vec!["INSERT".to_string()], vec!["SHOW VIEW".to_string()])
    );
    // A typed scope that does not parse shows an error instead of a change.
    app.privilege_editor.as_mut().unwrap().fixed = None;
    app.privilege_editor.as_mut().unwrap().scope_text = "a.b.c".into();
    let all = texts(&frame(&ctx, &mut app).shapes).join("\n");
    assert!(all.contains("Rozsah zadejte"));
}
#[test]
fn variables_and_health_pages_load_once_and_filter() {
    let (ctx, mut app) = demo();
    app.page = VARIABLES;
    settle(&ctx, &mut app);
    let variables = app.session.variables.clone().expect("autoloaded");
    app.key_only = true;
    app.changed_only = true;
    let visible: Vec<&Variable> = variables
        .iter()
        .filter(|v| app.variable_visible(v))
        .collect();
    assert!(visible
        .iter()
        .all(|v| v.changed() && v.key_description().is_some()));
    assert!(
        !visible.iter().any(|v| v.name == "wait_timeout"),
        "default value hidden"
    );
    app.selected_variable = Some("max_connections".into());
    app.variable_value = "300".into();
    let Some(Change::SetGlobal { value, .. }) = app.draft_change(Draft::SetVariable) else {
        panic!("set global draft")
    };
    assert_eq!(value, "300");
    app.page = HEALTH;
    settle(&ctx, &mut app);
    let all = texts(&frame(&ctx, &mut app).shapes).join("\n");
    assert!(all.contains("Tabulky bez primárního klíče"), "{all}");
    // Leaving and returning does not re-run the check automatically.
    let first = app.session.health.as_ref().unwrap().0;
    app.page = OVERVIEW;
    frame(&ctx, &mut app);
    app.page = HEALTH;
    settle(&ctx, &mut app);
    assert_eq!(app.session.health.as_ref().unwrap().0, first);
}
/// JobSpec carries secrets and has no Debug, so no unwrap_err.
fn refused(result: std::result::Result<JobSpec, String>) -> String {
    match result {
        Err(message) => message,
        Ok(_) => panic!("request was accepted"),
    }
}
#[test]
fn backups_page_validates_forms_and_lists_archives() {
    let (ctx, mut app) = demo();
    let dir = std::env::temp_dir().join(format!("harbor-desktop-backups-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("cizi.zip"), b"not a zip").unwrap();
    app.settings.backup_dir = dir.display().to_string();
    app.backup_dir_text = dir.display().to_string();
    app.page = BACKUPS;
    let all = texts(&frame(&ctx, &mut app).shapes).join("\n");
    assert!(
        all.contains("Nová záloha"),
        "toolbar action shown (disabled in demo)"
    );
    assert!(
        all.contains("cizi.zip"),
        "foreign archive listed with an error"
    );
    assert!(app.backups[0].manifest.is_err());
    // Demo is refused before anything starts.
    app.backup_selection.insert("commerce".into());
    assert!(refused(app.backup_request()).contains("demo"));
    // Encryption password rules are checked in the form.
    let mut snapshot = (**app.session.snapshot.as_ref().unwrap()).clone();
    snapshot.demo = false;
    app.session.snapshot = Some(std::sync::Arc::new(snapshot));
    app.encrypt = true;
    app.encryption = Zeroizing::new("kratke".into());
    assert!(refused(app.backup_request()).contains("8 znaků"));
    app.encryption = Zeroizing::new("dostatečně dlouhé".into());
    app.encryption_again = Zeroizing::new("jiné".into());
    assert!(refused(app.backup_request()).contains("neshodují"));
    app.encryption_again = app.encryption.clone();
    let Ok(JobSpec::Backup(request)) = app.backup_request() else {
        panic!("valid request")
    };
    assert!(request.path.starts_with(&dir) && request.encryption.is_some());
    assert_eq!(request.databases, ["commerce"]);
    // A schedule needs a saved profile.
    assert!(app.schedule_form().unwrap_err().contains("uložený profil"));
    std::fs::remove_dir_all(dir).unwrap();
}
/// Screen position of the first painted text equal to `needle`.
fn text_position(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<egui::Pos2> {
    fn walk(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(text) if text.galley.text() == needle => {
                Some(text.pos + text.galley.rect.center().to_vec2())
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| walk(s, needle)),
            _ => None,
        }
    }
    shapes.iter().find_map(|s| walk(&s.shape, needle))
}
fn click_at(ctx: &egui::Context, app: &mut Harbor, pos: egui::Pos2) {
    let screen = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        Vec2::new(1440.0, 960.0),
    ));
    let input = |events: Vec<egui::Event>| egui::RawInput {
        screen_rect: screen,
        events,
        ..Default::default()
    };
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    let _ = ctx.run(input(vec![egui::Event::PointerMoved(pos)]), |ctx| {
        app.render(ctx)
    });
    let _ = ctx.run(input(vec![button(true)]), |ctx| app.render(ctx));
    let _ = ctx.run(input(vec![button(false)]), |ctx| app.render(ctx));
}
#[test]
fn clicking_on_the_text_of_a_row_selects_the_row() {
    let (ctx, mut app) = demo();
    app.page = DATABASES;
    let screen = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            Vec2::new(1440.0, 960.0),
        )),
        ..Default::default()
    };
    let _ = ctx.run(screen.clone(), |ctx| app.render(ctx));
    let output = ctx.run(screen, |ctx| app.render(ctx));
    // Both the name and a value in another column of the row must select it.
    let pos = text_position(&output.shapes, "analytics").expect("row text painted");
    click_at(&ctx, &mut app, pos);
    assert_eq!(app.selected_db.as_deref(), Some("analytics"));
    let screen = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            Vec2::new(1440.0, 960.0),
        )),
        ..Default::default()
    };
    let output = ctx.run(screen, |ctx| app.render(ctx));
    let pos = text_position(&output.shapes, "identity").expect("row text painted");
    click_at(&ctx, &mut app, pos);
    assert_eq!(app.selected_db.as_deref(), Some("identity"));
}
#[test]
fn service_page_loads_from_the_host_and_guards_actions() {
    let (ctx, mut app) = demo();
    app.page = SERVICE;
    let start = std::time::Instant::now();
    while (app.session.host_logs.is_none() || app.session.host_busy())
        && start.elapsed() < Duration::from_secs(3)
    {
        frame(&ctx, &mut app);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app
        .session
        .host_status
        .as_ref()
        .is_some_and(|s| s.running()));
    assert!(app.session.host_config.is_some());
    let all = texts(&frame(&ctx, &mut app).shapes).join("\n");
    assert!(all.contains("běží") && all.contains("Konfigurace Harboru"));
    // Stopping needs the typed unit name; config values are validated first.
    app.ask = Some(Ask::Service(ServiceAction::Stop));
    frame(&ctx, &mut app);
    let all = texts(&frame(&ctx, &mut app).shapes).join("\n");
    assert!(
        all.contains("Pro potvrzení napište název: mariadb"),
        "{all}"
    );
    app.ask = None;
    app.session.request(Operation::Variables);
    let start = std::time::Instant::now();
    while app.session.variables.is_none() && start.elapsed() < Duration::from_secs(3) {
        frame(&ctx, &mut app);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        app.config_change("max_connections", "5").is_err(),
        "below minimum"
    );
    assert!(
        app.config_change("max_connections", "300 # x").is_err(),
        "comment injection"
    );
    let entries = app.config_change("max_connections", "300").unwrap();
    assert!(entries.contains(&("max_connections".into(), "300".into())));
    assert!(entries.iter().any(|(n, _)| n == "innodb_buffer_pool_size"));
}
#[test]
fn only_verified_service_start_survives_a_stale_sql_snapshot() {
    let (ctx, mut app) = demo();
    assert!(app.session.snapshot.as_ref().unwrap().demo);
    app.page = SERVICE;
    assert!(app
        .session
        .host_request(HostRequest::Control(ServiceAction::Stop)));
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    while app.session.host_busy() || app.session.host_logs.is_none() || app.session.worker.busy {
        assert!(std::time::Instant::now() < deadline);
        frame(&ctx, &mut app);
        std::thread::sleep(Duration::from_millis(5));
    }
    // The host is a fixture in memory. Simulate losing SQL after the stop.
    app.session.stale = true;
    assert!(!app.can_write());
    assert!(app.can_start_service());
    let output = frame(&ctx, &mut app);
    click_at(
        &ctx,
        &mut app,
        text_position(&output.shapes, "Spustit").unwrap(),
    );
    assert!(matches!(app.ask, Some(Ask::Service(ServiceAction::Start))));
    frame(&ctx, &mut app);
    let modal = texts(&frame(&ctx, &mut app).shapes).join("\n");
    assert!(modal.contains("Spustit MariaDB?") && !modal.contains("Akce není dostupná"));
    app.session.profile.as_mut().unwrap().read_only = true;
    assert!(!app.can_start_service());
    assert!(texts(&frame(&ctx, &mut app).shapes)
        .join("\n")
        .contains("Akce není dostupná"));
}

#[test]
fn diagnostics_pages_and_console_render_in_demo() {
    let (ctx, mut app) = demo();
    for page in [PERFORMANCE, REPLICATION] {
        app.page = page;
        settle(&ctx, &mut app);
    }
    app.page = PROCESSES;
    app.locks_view = true;
    settle(&ctx, &mut app);
    let all = texts(&frame(&ctx, &mut app).shapes).join("\n");
    assert!(all.contains("Kořenové blokující spojení: #1842"), "{all}");
    app.page = REPLICATION;
    let all = texts(&frame(&ctx, &mut app).shapes).join("\n");
    assert!(all.contains("db-primary.demo") && all.contains("mariadb-bin.000042"));
    // A console write is only proposed; it runs after the modal confirmation.
    app.page = CONSOLE;
    app.console_sql = "DELETE FROM orders".into();
    assert_eq!(
        app.session
            .console("", &app.console_sql.clone(), false)
            .unwrap(),
        ConsoleKind::Write
    );
    assert!(app.session.console.is_none(), "nothing ran yet");
    app.console_sql = "SELECT 1".into();
    app.session.console("", "SELECT 1", false).unwrap();
    settle(&ctx, &mut app);
    let start = std::time::Instant::now();
    while app.session.console.as_ref().is_none_or(|c| c.running())
        && start.elapsed() < Duration::from_secs(3)
    {
        frame(&ctx, &mut app);
        std::thread::sleep(Duration::from_millis(5));
    }
    let all = texts(&frame(&ctx, &mut app).shapes).join("\n");
    assert!(all.contains("Zákazník 1 (demo)"), "{all}");
    app.filters[CONSOLE] = "Zákazník 1".into();
    let filtered = texts(&frame(&ctx, &mut app).shapes).join("\n");
    assert!(filtered.contains("Řádky: 1 z 5") && !filtered.contains("Zákazník 2 (demo)"));
    // CSV export goes to a private file.
    let path = std::env::temp_dir().join(format!("harbor-console-{}.csv", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let csv = app
        .session
        .console
        .as_ref()
        .unwrap()
        .result()
        .unwrap()
        .unwrap()
        .csv();
    write_private(path.to_str().unwrap(), &csv).unwrap();
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    #[cfg(unix)]
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(
        write_private(path.to_str().unwrap(), &csv).is_err(),
        "never overwrites"
    );
    std::fs::remove_file(path).unwrap();
}
#[test]
fn comparison_page_shows_differences_side_by_side() {
    let (ctx, mut app) = demo();
    app.settings.profiles.push(Profile {
        id: "druhy".into(),
        name: "Druhý server".into(),
        ..Default::default()
    });
    app.page = COMPARE;
    app.compare_target = "druhy".into();
    app.session
        .compare_with(
            app.settings.profiles[0].clone(),
            Secret::default(),
            Areas::default(),
        )
        .unwrap();
    let start = std::time::Instant::now();
    while app.session.compare.as_ref().is_none_or(|c| c.running())
        && start.elapsed() < Duration::from_secs(5)
    {
        frame(&ctx, &mut app);
        std::thread::sleep(Duration::from_millis(10));
    }
    app.selected_diff = Some("max_connections".into());
    frame(&ctx, &mut app);
    let all = texts(&frame(&ctx, &mut app).shapes).join("\n");
    assert!(
        all.contains("max_connections") && all.contains("liší se"),
        "{all}"
    );
    assert!(all.contains("300"), "right value shown");
    // Without another saved profile the page explains what to do.
    app.settings.profiles.clear();
    let all = texts(&frame(&ctx, &mut app).shapes).join("\n");
    assert!(all.contains("uložte"));
}

fn keyboard(ctx: &egui::Context, app: &mut Harbor, key: egui::Key, modifiers: egui::Modifiers) {
    for pressed in [true, false] {
        let _ = ctx.run(
            egui::RawInput {
                modifiers,
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    modifiers,
                    pressed,
                    repeat: false,
                }],
                ..Default::default()
            },
            |ctx| app.render(ctx),
        );
    }
}

#[test]
fn palette_navigates_loaded_objects_and_respects_confirmation() {
    let (ctx, mut app) = demo();
    app.filters[DATABASES] = "no matches".into();
    keyboard(&ctx, &mut app, egui::Key::K, egui::Modifiers::COMMAND);
    let _ = ctx.run(
        egui::RawInput {
            events: vec![egui::Event::Text("commerce".into())],
            ..Default::default()
        },
        |ctx| app.render(ctx),
    );
    keyboard(&ctx, &mut app, egui::Key::Enter, egui::Modifiers::NONE);
    settle(&ctx, &mut app);
    assert_eq!(app.page, DATABASES);
    assert_eq!(app.session.database.as_ref().unwrap().name, "commerce");
    assert!(app.filters[DATABASES].is_empty());
    app.confirm(Change::DropDatabase {
        name: "commerce".into(),
    });
    keyboard(&ctx, &mut app, egui::Key::F3, egui::Modifiers::NONE);
    assert_eq!(app.page, DATABASES);
    keyboard(&ctx, &mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(app.confirmation.is_none());
    keyboard(&ctx, &mut app, egui::Key::F3, egui::Modifiers::NONE);
    assert_eq!(app.page, CONNECTION);
}

#[test]
fn filter_and_arrow_selection_do_not_follow_a_hidden_row() {
    let (ctx, mut app) = demo();
    app.page = PROCESSES;
    keyboard(&ctx, &mut app, egui::Key::F, egui::Modifiers::COMMAND);
    let _ = ctx.run(
        egui::RawInput {
            events: vec![egui::Event::Text("#1842".into())],
            ..Default::default()
        },
        |ctx| app.render(ctx),
    );
    assert_eq!(app.filters[PROCESSES], "#1842");
    keyboard(&ctx, &mut app, egui::Key::ArrowDown, egui::Modifiers::NONE);
    assert_eq!(app.selected_process.as_ref().map(|x| x.id), Some(1842));
    app.filters[PROCESSES] = "#1900".into();
    assert!(!texts(&frame(&ctx, &mut app).shapes)
        .join("")
        .contains("Ukončit spojení"));
    keyboard(&ctx, &mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(app.filters[PROCESSES].is_empty());
}

#[test]
fn incident_opens_thread_but_never_retargets_pending_kill() {
    let (_ctx, mut app) = demo();
    let report = app.session.triage();
    let lock = report
        .findings
        .iter()
        .find(|i| i.target == IncidentTarget::Locks && i.thread.is_some())
        .unwrap();
    app.long_only = true;
    app.filters[PROCESSES] = "xxx".into();
    app.drill_down(lock);
    assert_eq!(app.page, PROCESSES);
    assert!(app.locks_view && !app.long_only && app.filters[PROCESSES].is_empty());
    assert_eq!(app.selected_trx, lock.thread);
    let mut snapshot = (**app.session.snapshot.as_ref().unwrap()).clone();
    let target = snapshot
        .processes
        .iter_mut()
        .find(|x| x.running_query())
        .unwrap();
    app.open_thread(Some(target.id), false);
    let change = Change::KillQuery {
        target: target.clone(),
    };
    assert!(app.current_target(&change));
    target.query_id += 1;
    let next = target.clone();
    snapshot.processes.reverse();
    app.session.snapshot = Some(snapshot.clone().into());
    app.sync_server_scope();
    assert_eq!(app.selected_process, Some(next.clone()));
    assert!(!app.current_target(&change));
    snapshot.processes.retain(|p| p.id != next.id);
    app.session.snapshot = Some(snapshot.into());
    app.sync_server_scope();
    assert!(app.selected_process.is_none());
}

#[test]
fn stale_or_read_only_server_cannot_confirm_changes() {
    let (ctx, mut app) = demo();
    app.session.stale = true;
    assert!(!app.can_write());
    assert!(texts(&frame(&ctx, &mut app).shapes)
        .join("")
        .contains("Data nejsou aktuální"));
    app.session.stale = false;
    app.session.profile.as_mut().unwrap().read_only = true;
    assert!(!app.can_write());
    app.open_sql("commerce".into(), "DELETE FROM orders".into());
    keyboard(&ctx, &mut app, egui::Key::Enter, egui::Modifiers::COMMAND);
    assert!(app.ask.is_none() && app.session.console.is_none());
    app.session.profile.as_mut().unwrap().read_only = false;
    keyboard(&ctx, &mut app, egui::Key::Enter, egui::Modifiers::COMMAND);
    assert!(matches!(app.ask, Some(Ask::ConsoleWrite(..))));
    app.session.disconnect();
    frame(&ctx, &mut app);
    assert!(app.ask.is_none() && app.console_db.is_empty() && app.console_sql == "SELECT ");
}

#[test]
fn demo_only_blocker_release_requires_confirmation() {
    let (ctx, mut app) = demo();
    let incident = app
        .session
        .triage()
        .findings
        .into_iter()
        .find(|i| i.thread == Some(1842) && i.target == IncidentTarget::Locks)
        .unwrap();
    app.drill_down(&incident);
    settle(&ctx, &mut app);
    assert!(app.session.snapshot.as_ref().unwrap().demo);
    assert_eq!(
        app.session.locks.as_ref().unwrap().root_blockers,
        vec![1842]
    );
    let output = frame(&ctx, &mut app);
    let kill = text_position(&output.shapes, "Ukončit spojení…").expect("blocker action");
    click_at(&ctx, &mut app, kill);
    assert!(matches!(&app.confirmation,Some(Change::KillConnection{target}) if target.id==1842));
    assert_eq!(app.session.triage().blocked, 1);
    keyboard(&ctx, &mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(app.session.triage().blocked, 1);
    assert!(app.confirmation.is_none());
    frame(&ctx, &mut app);
    let output = frame(&ctx, &mut app);
    click_at(
        &ctx,
        &mut app,
        text_position(&output.shapes, "Ukončit spojení…").unwrap(),
    );
    frame(&ctx, &mut app);
    let output = frame(&ctx, &mut app);
    let confirm = text_position(&output.shapes, "Provést změnu").unwrap();
    click_at(&ctx, &mut app, confirm);
    settle(&ctx, &mut app);
    assert!(app.confirmation.is_none());
    assert_eq!(app.session.triage().blocked, 0);
    assert!(app.session.locks.as_ref().unwrap().root_blockers.is_empty());
    assert!(app.message.contains("Spojení #1842 bylo ukončeno"));
    assert!(app.selected_trx.is_none());
}

#[test]
fn incident_pager_opens_each_finding_in_a_compact_window() {
    let (ctx, mut app) = demo();
    let findings = app.session.triage().findings;
    assert!(findings.len() > 1);
    for (index, incident) in findings.iter().enumerate() {
        app.workspace.incident_index = index;
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(1024., 720.),
                )),
                ..Default::default()
            },
            |ctx| app.render(ctx),
        );
        let pos = text_position(&output.shapes, &incident.title).expect("incident title");
        assert!(pos.x < 1024. && pos.y < 680.);
        assert!(texts(&output.shapes).contains(&safe_text(&incident.next_step)));
    }
}

#[test]
fn incident_reloads_details_and_routes_default_replica_by_raw_key() {
    let (ctx, mut app) = demo();
    let mut incident = app.session.triage().findings.remove(0);
    incident.thread = None;
    incident.channel = Some(String::new());
    for (target, page) in [
        (IncidentTarget::Health, HEALTH),
        (IncidentTarget::Performance, PERFORMANCE),
        (IncidentTarget::Replication, REPLICATION),
    ] {
        app.filters[page] = "hidden".into();
        incident.target = target;
        app.page = page;
        settle(&ctx, &mut app);
        app.drill_down(&incident);
        assert!(app.filters[page].is_empty());
        assert!(app.session.worker.busy);
        assert_eq!(app.workspace.drilling, Some(page));
        match target {
            IncidentTarget::Health => assert!(app.session.health.is_none()),
            IncidentTarget::Performance => assert!(app.session.performance.is_none()),
            IncidentTarget::Replication => assert!(app.session.replication.is_none()),
            _ => unreachable!(),
        }
        settle(&ctx, &mut app);
        assert_eq!(app.workspace.drilling, None);
    }
    assert_eq!(app.incident_channel.as_deref(), Some(""));
    let replica = app.session.replication.as_mut().unwrap();
    replica.channels.clear();
    replica.notes = vec!["Stav replik nelze číst (REPLICA / SLAVE MONITOR): denied".into()];
    let text = texts(&frame(&ctx, &mut app).shapes).join("\n");
    assert!(text.contains("Kanál: výchozí") && text.contains("Stav kanálů nelze potvrdit"));
    assert!(!text.contains("Server není replikou"));
    incident.channel = None;
    app.drill_down(&incident);
    assert_eq!(app.incident_channel, None);
}

#[test]
fn explain_uses_the_selected_schema_even_for_identical_digests() {
    let (ctx, mut app) = demo();
    app.page = PERFORMANCE;
    let stat = |schema: &str, value: u8| StatementStat {
        schema: schema.into(),
        query: "SELECT ?".into(),
        sample: Some(format!("SELECT {value}")),
        ..Default::default()
    };
    app.session.performance = Some(Performance {
        source: Some(StatsSource::SlowLogTable),
        statements: vec![stat("first_db", 1), stat("second_db", 2)],
        ..Default::default()
    });
    frame(&ctx, &mut app);
    let output = frame(&ctx, &mut app);
    click_at(
        &ctx,
        &mut app,
        text_position(&output.shapes, "second_db").unwrap(),
    );
    frame(&ctx, &mut app);
    let output = frame(&ctx, &mut app);
    click_at(
        &ctx,
        &mut app,
        text_position(&output.shapes, "EXPLAIN vzorku v konzoli").unwrap(),
    );
    assert_eq!(app.page, CONSOLE);
    assert_eq!(app.console_db, "second_db");
    assert_eq!(app.console_sql, "EXPLAIN SELECT 2");
}

#[test]
fn timer_rechecks_saved_connection_on_disk() {
    let (_, mut app) = demo();
    let directory = std::env::temp_dir().join(format!("harbor-timer-{}", new_profile_id()));
    let store = ConfigStore::at(directory.clone());
    app.store = Some(store.clone());
    let profile = app.session.profile.as_mut().unwrap();
    profile.id = new_profile_id();
    profile.user = "source".into();
    app.settings = store.update(|s| s.profiles.push(profile.clone())).unwrap();
    std::sync::Arc::make_mut(app.session.snapshot.as_mut().unwrap()).demo = false;
    assert!(app.schedule_form().is_ok());
    store
        .update(|s| s.profiles[0].user = "other".into())
        .unwrap();
    let error = app.schedule_form().unwrap_err();
    assert!(error.contains("source") && error.contains("other"));
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn restore_invalidation_locks_writes_until_new_snapshot() {
    let (ctx, mut app) = demo();
    app.open_database("commerce".into());
    settle(&ctx, &mut app);
    assert!(app.session.database.is_some());
    app.session.stale = true;
    app.session.request(Operation::Refresh);
    app.invalidate_after_restore();
    assert!(app.selected_db.is_none() && !app.can_write());
    settle(&ctx, &mut app);
    assert!(app.can_write());
    app.session.stale = true;
    app.open_sql("commerce".into(), "DELETE FROM orders".into());
    keyboard(&ctx, &mut app, egui::Key::Enter, egui::Modifiers::COMMAND);
    assert!(app.ask.is_none() && app.session.console.is_none());
}

fn close_blocked(ctx: &egui::Context, app: &mut Harbor, native: bool) -> bool {
    let mut input = egui::RawInput::default();
    if native {
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
    } else {
        input.modifiers = egui::Modifiers::COMMAND;
        input.events.push(egui::Event::Key {
            key: egui::Key::Q,
            physical_key: None,
            modifiers: input.modifiers,
            pressed: true,
            repeat: false,
        });
    }
    let output = ctx.run(input, |ctx| app.protect_close(ctx));
    output.viewport_output[&egui::ViewportId::ROOT]
        .commands
        .iter()
        .any(|v| matches!(v, egui::ViewportCommand::CancelClose))
}

#[test]
fn accepted_job_blocks_native_close_and_quit_before_worker_reply() {
    let (ctx, mut app) = demo();
    assert!(!close_blocked(&ctx, &mut app, true));
    let spec = JobSpec::Preflight(RestoreRequest {
        path: "unused.zip".into(),
        encryption: None,
        database: "source".into(),
        target: "new_db".into(),
        replace: false,
    });
    assert!(app.start_server_job(spec));
    assert!(app.session.jobs.is_empty());
    assert!(close_blocked(&ctx, &mut app, true));
    assert!(close_blocked(&ctx, &mut app, false));
    assert!(app.message.contains("zůstane otevřený"));
    settle(&ctx, &mut app);
    assert!(!close_blocked(&ctx, &mut app, true));
}

#[test]
fn accepted_restore_blocks_writes_and_close_even_before_a_job_exists() {
    let (ctx, mut app) = demo();
    assert!(app.session.snapshot.as_ref().unwrap().demo);
    // DEMO rejects the request in the worker, but handoff still needs guarding.
    assert!(app.start_server_job(JobSpec::Restore(RestoreRequest {
        path: "unused.zip".into(),
        encryption: None,
        database: "source".into(),
        target: "new_db".into(),
        replace: false,
    })));
    assert!(app.session.jobs.is_empty());
    assert!(app.switch_blocked() && app.restoring() && !app.can_write());
    assert!(close_blocked(&ctx, &mut app, true));
    assert!(close_blocked(&ctx, &mut app, false));
    settle(&ctx, &mut app);
    assert!(!app.restoring());
    assert!(app.session.error.is_some());
}

#[test]
fn first_launch_offers_a_safe_demo_with_no_profiles() {
    let ctx = egui::Context::default();
    let mut app = Harbor::new(&ctx, false);
    app.store = None;
    app.settings = Settings::default();
    app.load_profile(Profile::default());
    frame(&ctx, &mut app);
    let output = frame(&ctx, &mut app);
    assert!(text_position(&output.shapes, "První připojení").is_some());
    click_at(
        &ctx,
        &mut app,
        text_position(&output.shapes, "Otevřít DEMO").unwrap(),
    );
    settle(&ctx, &mut app);
    assert_eq!(app.page, OVERVIEW);
    assert!(app.session.snapshot.as_ref().unwrap().demo);
}

/// Opt in against scripts/dev-db.sh. No simulated fallback and no changes to MariaDB.
#[test]
#[ignore = "HARBOR_DESKTOP_TEST_SOCKET must point to the isolated development socket"]
fn read_only_mariadb_overview_sql_and_preflight() {
    let ctx = egui::Context::default();
    let mut app = Harbor::new(&ctx, false);
    app.store = None;
    app.settings = Settings::default();
    app.load_profile(Profile {
        name: "Harbor Demo".into(),
        user: "harbor_dev".into(),
        transport: Transport::Unix {
            path: std::env::var("HARBOR_DESKTOP_TEST_SOCKET").unwrap(),
        },
        read_only: true,
        ..Default::default()
    });
    keyboard(&ctx, &mut app, egui::Key::Enter, egui::Modifiers::COMMAND);
    settle(&ctx, &mut app);
    assert_eq!(app.page, OVERVIEW);
    let snapshot = app
        .session
        .snapshot
        .clone()
        .expect("development server connected");
    assert!(!snapshot.demo && app.session.read_only());
    assert!(snapshot.databases.iter().any(|d| d.name == "harbor_demo"));
    app.open_database("harbor_demo".into());
    settle(&ctx, &mut app);
    assert!(app
        .session
        .tables()
        .iter()
        .any(|table| table.name == "orders"));
    let listed = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(1425., 950.),
            )),
            ..Default::default()
        },
        |ctx| app.render(ctx),
    );
    let collation = snapshot
        .databases
        .iter()
        .find(|database| database.name == "harbor_demo")
        .map(|database| database.collation.as_str())
        .unwrap();
    assert!(
        fully_visible(&listed.shapes, collation),
        "collation {collation} is clipped"
    );
    app.open_sql("harbor_demo".into(), "SELECT COUNT(*) FROM orders".into());
    keyboard(&ctx, &mut app, egui::Key::Enter, egui::Modifiers::COMMAND);
    settle(&ctx, &mut app);
    let start = std::time::Instant::now();
    while app.session.console.as_ref().is_some_and(|c| c.running())
        && start.elapsed() < Duration::from_secs(5)
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    let result = app
        .session
        .console
        .as_ref()
        .unwrap()
        .result()
        .unwrap()
        .unwrap();
    assert!(result.rows[0][0].as_ref().unwrap().parse::<u64>().unwrap() >= 120);
    let dir = std::env::temp_dir().join(format!("harbor-readonly-{}", new_profile_id()));
    std::fs::create_dir(&dir).unwrap();
    app.backup_selection.insert("harbor_demo".into());
    app.settings.backup_dir = dir.display().to_string();
    app.backup_dir_text = app.settings.backup_dir.clone();
    app.page = BACKUPS;
    assert!(app.session.start_job(app.backup_request().ok().unwrap()));
    let finish = |app: &mut Harbor| {
        settle(&ctx, app);
        let start = std::time::Instant::now();
        while app.session.jobs_running() && start.elapsed() < Duration::from_secs(15) {
            std::thread::sleep(Duration::from_millis(20));
            frame(&ctx, app);
        }
        let job = app.session.jobs.last().unwrap();
        assert!(!job.restore);
        job.progress().result.unwrap().unwrap();
    };
    finish(&mut app);
    app.reload_backups();
    app.selected_backup = Some(app.backups[0].path.clone());
    let backup_name = app.backups[0].name();
    app.page = BACKUPS;
    for size in [[1425., 950.], [1024., 720.]] {
        let backups = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::from(size),
                )),
                ..Default::default()
            },
            |ctx| app.render(ctx),
        );
        assert!(
            fully_visible(&backups.shapes, &backup_name),
            "backup name {backup_name} is clipped at {size:?}"
        );
    }
    app.restore_open = true;
    app.restore_db = "harbor_demo".into();
    app.restore_target = "harbor_preflight_only".into();
    frame(&ctx, &mut app);
    frame(&ctx, &mut app);
    let output = frame(&ctx, &mut app);
    let pos = text_position(&output.shapes, "Zkontrolovat bez zápisu").unwrap();
    click_at(&ctx, &mut app, pos);
    finish(&mut app);
    assert_eq!(app.session.jobs.len(), 2);
    assert!(app.session.jobs[1].title.contains("Kontrola obnovy"));
    assert!(app.ask.is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

fn render_at(ctx: &egui::Context, app: &mut Harbor, size: [f32; 2]) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::from(size),
            )),
            ..Default::default()
        },
        |ctx| app.render(ctx),
    )
}

#[test]
fn overview_incident_card_stays_fully_visible() {
    let (ctx, mut app) = demo();
    let findings = app.session.triage().findings;
    assert!(findings.len() >= 3);
    for banner in [false, true] {
        if banner {
            app.message = "Spojení #1842 bylo ukončeno. V novém snímku už není aktivní.".into();
        }
        for (index, incident) in findings.iter().enumerate() {
            app.workspace.incident_index = index;
            for size in [[1440., 960.], [1024., 720.]] {
                let output = render_at(&ctx, &mut app, size);
                let drill = format!(
                    "{}{} →",
                    incident.target.label(),
                    incident
                        .thread
                        .map(|id| format!(" #{id}"))
                        .unwrap_or_default()
                );
                for needle in [
                    incident.title.as_str(),
                    incident.evidence.as_str(),
                    incident.next_step.as_str(),
                    drill.as_str(),
                ] {
                    assert!(
                        fully_visible(&output.shapes, needle),
                        "{needle} clipped at {size:?} incident {index} banner={banner}"
                    );
                }
            }
        }
    }
}

#[test]
fn compact_column_grid_shows_key_and_extra() {
    let (ctx, mut app) = demo();
    app.page = DATABASES;
    assert!(app.session.request(Operation::Tables("commerce".into())));
    app.selected_db = Some("commerce".into());
    settle(&ctx, &mut app);
    assert!(app.session.request(Operation::Table {
        database: "commerce".into(),
        table: "orders (demo)".into(),
    }));
    app.selected_table = Some("orders (demo)".into());
    settle(&ctx, &mut app);
    for size in [[1440., 960.], [1024., 720.]] {
        let output = render_at(&ctx, &mut app, size);
        for header in ["SLOUPEC", "TYP", "NULL", "VÝCHOZÍ", "KLÍČ", "EXTRA"] {
            assert!(
                fully_visible(&output.shapes, header),
                "{header} clipped at {size:?}"
            );
        }
        assert!(
            fully_visible(&output.shapes, "auto_increment"),
            "EXTRA value clipped at {size:?}"
        );
        assert!(
            fully_visible(&output.shapes, "PRI"),
            "KLÍČ value clipped at {size:?}"
        );
    }
    app.selected_table = None;
    for size in [[1440., 960.], [1024., 720.]] {
        let output = render_at(&ctx, &mut app, size);
        assert!(
            fully_visible(&output.shapes, "utf8mb4_unicode_ci"),
            "collation clipped at {size:?}"
        );
    }
}
#[test]
fn settings_offer_update_only_after_confirmation() {
    let ctx = egui::Context::default();
    let mut app = Harbor::new(&ctx, false);
    app.store = None;
    app.updates = UpdateSession::with_lookup_kind(
        Product::Desktop,
        std::sync::Arc::new(StaticReleaseLookup {
            latest: Some(Release {
                tag: "v9.9.9".into(),
                version: "9.9.9".into(),
                draft: false,
                assets: vec![
                    ReleaseAsset {
                        name: "harbor_9.9.9-1_amd64.deb".into(),
                        url: "https://github.com/tondakrap-cmd/harbor/releases/download/v9.9.9/harbor_9.9.9-1_amd64.deb".into(),
                        size: 4,
                    },
                    ReleaseAsset {
                        name: "harbor-9.9.9-1.el9.x86_64.rpm".into(),
                        url: "https://github.com/tondakrap-cmd/harbor/releases/download/v9.9.9/harbor-9.9.9-1.el9.x86_64.rpm".into(),
                        size: 4,
                    },
                ],
            }),
            ..Default::default()
        }),
        Some(PackageKind::Deb),
    );
    app.page = SETTINGS;
    app.updates.start_check();
    let start = std::time::Instant::now();
    while app.updates.busy && start.elapsed() < Duration::from_secs(2) {
        app.updates.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.updates.offer().is_some(), "{}", app.updates.message);
    app.ask = Some(Ask::Update(app.updates.offer().cloned().unwrap()));
    assert!(app.ask.is_some());
    assert!(!app.updates.busy, "opening the dialog must not install");
}

struct SlowDesktopInstaller;
impl PackageInstaller for SlowDesktopInstaller {
    fn install(
        &self,
        _product: Product,
        _kind: PackageKind,
        _path: &std::path::Path,
        _expected_version: &str,
    ) -> harbor_core::Result<()> {
        std::thread::sleep(Duration::from_millis(250));
        Ok(())
    }
}

#[test]
fn desktop_close_waits_for_a_confirmed_update_install() {
    let ctx = egui::Context::default();
    let mut app = Harbor::new(&ctx, false);
    app.store = None;
    let bytes = b"pkg!";
    app.updates = UpdateSession::with_parts(
        Product::Desktop,
        std::sync::Arc::new(StaticReleaseLookup {
            latest: Some(Release {
                tag: "v9.9.9".into(),
                version: "9.9.9".into(),
                draft: false,
                assets: vec![ReleaseAsset {
                    name: "harbor_9.9.9-1_amd64.deb".into(),
                    url: "https://github.com/tondakrap-cmd/harbor/releases/download/v9.9.9/harbor_9.9.9-1_amd64.deb".into(),
                    size: 4,
                }],
            }),
            downloads: vec![(
                "https://github.com/tondakrap-cmd/harbor/releases/download/v9.9.9/harbor_9.9.9-1_amd64.deb".into(),
                bytes.to_vec(),
            )],
            ..Default::default()
        }),
        Some(PackageKind::Deb),
        std::sync::Arc::new(SlowDesktopInstaller),
    );
    app.updates.start_check();
    let start = std::time::Instant::now();
    while app.updates.busy && start.elapsed() < Duration::from_secs(2) {
        app.updates.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    let offer = app.updates.offer().cloned().unwrap();
    assert!(app.updates.start_install_confirmed(&offer));
    assert!(close_blocked(&ctx, &mut app, true));
    let start = std::time::Instant::now();
    while app.updates.installing() && start.elapsed() < Duration::from_secs(2) {
        app.updates.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!app.updates.installing());
}
