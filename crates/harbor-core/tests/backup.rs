//! Backup invariants plus an opt-in recovery drill on a guarded, private socket.
use harbor_core::*;
use sha2::{Digest, Sha256};
#[cfg(unix)]
use sqlx::{
    mysql::{MySqlConnectOptions, MySqlSslMode},
    Connection, MySqlConnection,
};
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use zip::{write::SimpleFileOptions, ZipWriter};

struct TempDir(PathBuf);
impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("harbor-{name}-{}", std::process::id()));
        create_private_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn fixture(path: &Path, name: &str, change: impl FnOnce(&mut Manifest)) {
    let sql = format!(
        "CREATE DATABASE IF NOT EXISTS `{name}` CHARACTER SET `utf8mb4` COLLATE `utf8mb4_bin`;\n\
         USE `{name}`;\n/*!40014 SET UNIQUE_CHECKS=1 */;\n"
    );
    let mut manifest = Manifest {
        format: "harbor-backup".into(),
        format_version: 1,
        harbor_version: "0.6.1".into(),
        server_version: "MariaDB".into(),
        created_utc: "2026-01-01T00:00:00Z".into(),
        profile: "Prod".into(),
        encrypted: false,
        consistent: true,
        warnings: vec![],
        databases: vec![ManifestDatabase {
            name: name.into(),
            file: "dump.sql".into(),
            charset: "utf8mb4".into(),
            collation: "utf8mb4_bin".into(),
            sha256: format!("{:x}", Sha256::digest(sql.as_bytes())),
            bytes: sql.len() as u64,
            tables: 0,
            rows: 0,
            non_transactional: vec![],
        }],
    };
    change(&mut manifest);
    let mut zip = ZipWriter::new(fs::File::create(path).unwrap());
    zip.start_file("dump.sql", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(sql.as_bytes()).unwrap();
    zip.start_file("manifest.json", SimpleFileOptions::default())
        .unwrap();
    serde_json::to_writer(&mut zip, &manifest).unwrap();
    zip.finish().unwrap();
}

#[test]
fn manifest_and_sql_must_describe_the_same_backup() {
    let dir = TempDir::new("manifest");
    let path = dir.0.join("fixture.zip");
    let verify = || {
        start_job(
            JobSpec::Verify {
                path: path.clone(),
                encryption: None,
            },
            None,
        )
        .unwrap()
        .wait(|_| ())
    };
    fixture(&path, "shop", |m| m.databases.clear());
    assert!(read_manifest(&path).is_err());
    fixture(&path, "shop", |m| m.databases.push(m.databases[0].clone()));
    assert!(read_manifest(&path).is_err());
    fixture(&path, "shop", |m| m.encrypted = true);
    assert!(read_manifest(&path).is_err());
    fixture(&path, "shop", |m| m.databases[0].bytes += 1);
    assert!(read_manifest(&path).is_err());
    fixture(&path, "shop", |m| m.databases[0].name = "wrong".into());
    assert!(verify().is_err());
    fixture(&path, "shop", |m| m.databases[0].tables = 3);
    assert!(verify().is_err());
    fixture(&path, "shop", |m| m.databases[0].rows = 1);
    assert!(verify().is_err());
    fixture(&path, "shop", |m| m.databases[0].sha256 = "0".repeat(64));
    assert!(verify().is_err());
    fixture(&path, "shop", |m| {
        m.warnings.push("vynecháno\nobjekt".into());
        m.consistent = false;
        m.databases[0].non_transactional.push("legacy".into());
    });
    let summary = verify().unwrap();
    assert!(summary.contains("legacy") && summary.contains("vynecháno") && !summary.contains('\n'));
    assert_eq!(
        cli::run(&[
            "inspect".into(),
            path.display().to_string(),
            "--json".into()
        ]),
        Some(0)
    );
}

#[test]
fn retention_preserves_foreign_files_and_different_database_selections() {
    let dir = TempDir::new("retention");
    let file = |n| dir.0.join(format!("prod-2026010{n}-000000.zip"));
    fixture(&file(1), "shop", |_| ());
    fixture(&file(2), "shop", |m| m.profile = "Prod!".into());
    fixture(&file(3), "crm", |_| ());
    #[cfg(unix)]
    symlink(file(1), file(4)).unwrap();
    fixture(&file(5), "shop", |_| ());
    fixture(&file(6), "shop", |_| ());
    fs::write(file(7), b"unrelated").unwrap();
    // Historical v1 archives lack a source/coverage pin; readable, never pruned.
    assert!(prune_backups(&dir.0, "Prod", 2).unwrap().is_empty());
    #[cfg(unix)]
    assert!(file(4).is_symlink());
    assert!([1, 2, 3, 5, 6, 7].into_iter().all(|n| file(n).exists()));
}

fn pinned_fixture(path: &Path, name: &str) {
    let sql = format!(
        "CREATE DATABASE IF NOT EXISTS `{name}` CHARACTER SET `utf8mb4` COLLATE `utf8mb4_bin`;\n\
         USE `{name}`;\n/*!40014 SET UNIQUE_CHECKS=1 */;\n"
    );
    let pin = "a".repeat(64);
    let manifest = Manifest {
        format: "harbor-backup".into(),
        format_version: 1,
        harbor_version: "0.6.1".into(),
        server_version: "MariaDB".into(),
        created_utc: "2026-01-01T00:00:00Z".into(),
        profile: "Prod".into(),
        encrypted: false,
        consistent: true,
        warnings: vec![],
        databases: vec![ManifestDatabase {
            name: name.into(),
            file: "dump.sql".into(),
            charset: "utf8mb4".into(),
            collation: "utf8mb4_bin".into(),
            sha256: format!("{:x}", Sha256::digest(sql.as_bytes())),
            bytes: sql.len() as u64,
            tables: 0,
            rows: 0,
            non_transactional: vec![],
        }],
    };
    let mut record = serde_json::to_value(&manifest).unwrap();
    record["retention"] = serde_json::json!({
        "profile": pin,
        "source": pin,
        "selection": pin,
        "coverage": pin,
    });
    let mut zip = ZipWriter::new(fs::File::create(path).unwrap());
    zip.start_file("dump.sql", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(sql.as_bytes()).unwrap();
    zip.start_file("manifest.json", SimpleFileOptions::default())
        .unwrap();
    serde_json::to_writer(&mut zip, &record).unwrap();
    zip.finish().unwrap();
}

#[test]
fn prune_keeps_oldest_when_middle_archive_checksum_fails() {
    let dir = TempDir::new("corrupt-keep");
    let file = |n| dir.0.join(format!("prod-2026010{n}-000000.zip"));
    pinned_fixture(&file(1), "shop");
    pinned_fixture(&file(2), "shop");
    pinned_fixture(&file(3), "shop");
    let sql = {
        let mut archive = zip::ZipArchive::new(fs::File::open(file(2)).unwrap()).unwrap();
        let mut sql = Vec::new();
        std::io::Read::read_to_end(&mut archive.by_name("dump.sql").unwrap(), &mut sql).unwrap();
        sql
    };
    let mut damaged = sql.clone();
    damaged[0] ^= 1;
    // Recreate B with the original manifest so size and directory stay readable.
    let manifest = {
        let mut archive = zip::ZipArchive::new(fs::File::open(file(2)).unwrap()).unwrap();
        let mut manifest = Vec::new();
        std::io::Read::read_to_end(
            &mut archive.by_name("manifest.json").unwrap(),
            &mut manifest,
        )
        .unwrap();
        manifest
    };
    let mut zip = ZipWriter::new(fs::File::create(file(2)).unwrap());
    zip.start_file("dump.sql", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&damaged).unwrap();
    zip.start_file("manifest.json", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&manifest).unwrap();
    zip.finish().unwrap();
    assert!(prune_backups(&dir.0, "Prod", 2).unwrap().is_empty());
    assert!(file(1).exists() && file(2).exists() && file(3).exists());
}

#[test]
fn reject_ambiguous_invocations_and_protected_targets() {
    for args in [
        "restore a.zip --target --dry-run --replace",
        "restore a.zip --profile one --profile-id two --replace",
        "restore a.zip --database a --database b",
        "backup --databases ,",
        "backup --dry-run",
        "verify a.zip --replace",
        "inspect a.zip --target db",
    ] {
        let args: Vec<_> = args.split_whitespace().map(String::from).collect();
        assert_eq!(cli::run(&args), Some(2));
    }
    let mut request = RestoreRequest {
        path: "unused.zip".into(),
        encryption: None,
        database: "src".into(),
        target: "dst".into(),
        replace: true,
    };
    let profile = Profile {
        read_only: true,
        ..Default::default()
    };
    assert!(matches!(
        start_job(
            JobSpec::Restore(request.clone()),
            Some((&profile, Secret::default()))
        ),
        Err(Error::Validation(_))
    ));
    for name in [
        "Mysql",
        "SYS",
        "Information_Schema",
        "PERFORMANCE_SCHEMA",
        "#mysql50#mysql",
        "bad/name",
    ] {
        request.target = name.into();
        assert!(request.validate_target().is_err());
    }
}

#[cfg(unix)]
async fn isolated() -> (MySqlConnection, MySqlConnectOptions, Profile) {
    let socket = fs::canonicalize(std::env::var("HARBOR_TEST_SOCKET").unwrap()).unwrap();
    assert!(socket.to_str().unwrap().contains("/.test-data/"));
    let opts = MySqlConnectOptions::new()
        .socket(&socket)
        .username("root")
        .ssl_mode(MySqlSslMode::Disabled);
    let mut conn = MySqlConnection::connect_with(&opts).await.unwrap();
    let guard: String = sqlx::query_scalar("SELECT marker FROM harbor_test_guard.instance LIMIT 1")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(guard, "isolated-harbor-integration");
    let profile = Profile {
        id: "recovery-drill".into(),
        user: "root".into(),
        transport: Transport::Unix {
            path: socket.display().to_string(),
        },
        ..Default::default()
    };
    (conn, opts, profile)
}

/// Run on a private server started with --autocommit=0. No following DDL
/// should commit the last INSERT implicitly; check from a fresh connection.
#[cfg(unix)]
#[tokio::test]
#[ignore = "requires a guarded isolated MariaDB instance and HARBOR_TEST_SOCKET"]
async fn simple_restore_survives_connection_close() {
    let (mut admin, opts, profile) = isolated().await;
    sqlx::raw_sql(
        "DROP DATABASE IF EXISTS harbor_final; DROP DATABASE IF EXISTS harbor_final_dst;
        CREATE DATABASE harbor_final;
        CREATE TABLE harbor_final.t(id INT PRIMARY KEY) ENGINE=InnoDB;
        INSERT INTO harbor_final.t VALUES (11),(22); COMMIT;",
    )
    .execute(&mut admin)
    .await
    .unwrap();
    let dir = TempDir::new("last-insert");
    let path = dir.0.join("plain.zip");
    let run = |spec| {
        let job = start_job(spec, Some((&profile, Secret::default()))).unwrap();
        let summary = job.wait(|_| ()).unwrap();
        for text in [&job.title, &summary] {
            assert!(
                text.contains(opts.get_socket().unwrap().to_str().unwrap()),
                "{text}"
            );
            assert!(text.contains("plain.zip"));
        }
        summary
    };
    run(JobSpec::Backup(BackupRequest {
        profile: profile.name.clone(),
        databases: vec!["harbor_final".into()],
        path: path.clone(),
        encryption: None,
    }));
    let summary = run(JobSpec::Restore(RestoreRequest {
        path,
        encryption: None,
        database: "harbor_final".into(),
        target: "harbor_final_dst".into(),
        replace: false,
    }));
    let mut observer = MySqlConnection::connect_with(&opts).await.unwrap();
    let autocommit: u64 = sqlx::query_scalar("SELECT CAST(@@autocommit AS UNSIGNED)")
        .fetch_one(&mut observer)
        .await
        .unwrap();
    let ids: Vec<i32> = sqlx::query_scalar("SELECT id FROM harbor_final_dst.t ORDER BY id")
        .fetch_all(&mut observer)
        .await
        .unwrap();
    observer.close().await.unwrap();
    sqlx::raw_sql("DROP DATABASE harbor_final_dst; DROP DATABASE harbor_final")
        .execute(&mut admin)
        .await
        .unwrap();
    assert_eq!(ids, [11, 22], "autocommit={autocommit}, {summary}");
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "requires a guarded isolated MariaDB instance and HARBOR_TEST_SOCKET"]
async fn retention_stops_when_a_table_becomes_invisible() {
    let (mut admin, opts, mut profile) = isolated().await;
    sqlx::raw_sql(
        "DROP DATABASE IF EXISTS harbor_scope;
        DROP USER IF EXISTS 'harbor_scope_reader'@'localhost';
        CREATE DATABASE harbor_scope;
        CREATE TABLE harbor_scope.a(id INT PRIMARY KEY);
        CREATE TABLE harbor_scope.b(id INT PRIMARY KEY);
        CREATE USER 'harbor_scope_reader'@'localhost' IDENTIFIED BY 'drill-only';
        GRANT SELECT ON harbor_scope.a TO 'harbor_scope_reader'@'localhost';
        GRANT SELECT ON harbor_scope.b TO 'harbor_scope_reader'@'localhost';",
    )
    .execute(&mut admin)
    .await
    .unwrap();
    profile.user = "harbor_scope_reader".into();
    profile.name = "Prod".into();
    let dir = TempDir::new("visibility");
    let file = |n| dir.0.join(format!("prod-2000010{n}-000000.zip"));
    let backup = |n, source: &Profile| {
        let job = start_job(
            JobSpec::Backup(BackupRequest {
                profile: source.name.clone(),
                databases: vec!["harbor_scope".into()],
                path: file(n),
                encryption: None,
            }),
            Some((source, Secret::new("drill-only".into()))),
        )
        .unwrap();
        let result = job.wait(|_| ()).unwrap();
        assert!(!result.contains("drill-only") && !job.title.contains("drill-only"));
        read_manifest(&file(n)).unwrap().databases[0].tables
    };
    assert_eq!(backup(1, &profile), 2);
    let mut other = profile.clone();
    other.id = "other".into();
    backup(2, &other);
    assert!(prune_backups(&dir.0, "Prod", 1).unwrap().is_empty());
    let alias = dir.0.join("alias.sock");
    symlink(opts.get_socket().unwrap(), &alias).unwrap();
    other = profile.clone();
    other.transport = Transport::Unix {
        path: alias.display().to_string(),
    };
    backup(3, &other);
    assert!(prune_backups(&dir.0, "Prod", 1).unwrap().is_empty());
    backup(4, &profile);
    assert_eq!(prune_backups(&dir.0, "Prod", 1).unwrap(), [file(1)]);
    sqlx::raw_sql("REVOKE SELECT ON harbor_scope.b FROM 'harbor_scope_reader'@'localhost'")
        .execute(&mut admin)
        .await
        .unwrap();
    assert_eq!(backup(5, &profile), 1);
    assert_eq!(backup(6, &profile), 1);
    if let Some(binary) = std::env::var_os("HARBOR_TEST_CLI") {
        use std::os::unix::fs::OpenOptionsExt;
        ConfigStore::at(dir.0.join("harbor"))
            .update(|s| s.profiles.push(profile.clone()))
            .unwrap();
        let password = dir.0.join("reader-password");
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&password)
            .unwrap()
            .write_all(b"drill-only")
            .unwrap();
        let mut cmd = std::process::Command::new(binary);
        cmd.env("XDG_CONFIG_HOME", &dir.0)
            .env("HARBOR_PASSWORD_FILE", password)
            .args([
                "backup",
                "--profile-id",
                &profile.id,
                "--databases",
                "harbor_scope",
                "--keep",
                "1",
                "--dir",
            ])
            .arg(&dir.0);
        let output = cmd.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let summary = String::from_utf8(output.stdout).unwrap();
        assert!(summary.contains("Změnil se rozsah"), "{summary}");
        assert!(
            file(4).exists(),
            "last complete backup must survive --keep 1"
        );
        assert_eq!(list_backups(&dir.0).len(), 6);
        let stale = cmd
            .args(["--profile-pin", &"0".repeat(64)])
            .output()
            .unwrap();
        assert_eq!(stale.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&stale.stderr).contains("od naplánování změnilo"));
    }
    sqlx::raw_sql("DROP USER 'harbor_scope_reader'@'localhost'; DROP DATABASE harbor_scope")
        .execute(&mut admin)
        .await
        .unwrap();
    assert!(prune_backups(&dir.0, "Prod", 1).unwrap().is_empty());
    assert!((2..=6).all(|n| file(n).exists()));
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "requires a guarded isolated MariaDB instance and HARBOR_TEST_SOCKET"]
async fn encrypted_restore_preflight_never_changes_the_target() {
    let (mut conn, _, profile) = isolated().await;
    let run = |spec, profile: &Profile| {
        start_job(spec, Some((profile, Secret::default())))
            .unwrap()
            .wait(|_| ())
    };
    sqlx::raw_sql(
        "DROP DATABASE IF EXISTS harbor_drill; DROP DATABASE IF EXISTS harbor_drill_dst;
         CREATE DATABASE harbor_drill CHARACTER SET utf8mb4 COLLATE utf8mb4_bin;
         USE harbor_drill;
         CREATE TABLE source_data(id INT PRIMARY KEY, v TEXT);
         INSERT INTO source_data VALUES (1, 'Čeština; příliš'), (2, NULL);
         CREATE VIEW z_source AS SELECT * FROM source_data;
         CREATE VIEW a_source AS SELECT * FROM z_source;
         CREATE FUNCTION bump(x INT) RETURNS INT DETERMINISTIC RETURN x + 1;
         CREATE TRIGGER source_bi BEFORE INSERT ON source_data FOR EACH ROW SET NEW.id = NEW.id + 10;
         CREATE EVENT disabled_event ON SCHEDULE EVERY 1 DAY DISABLE DO SELECT 1;
         CREATE DATABASE harbor_drill_dst;
         CREATE TABLE harbor_drill_dst.sentinel(v INT);
         INSERT INTO harbor_drill_dst.sentinel VALUES (42);"
    ).execute(&mut conn).await.unwrap();
    let dir = TempDir::new("recovery");
    let path = dir.0.join("drill.zip");
    let encryption = Some(Secret::new("only-for-this-test".into()));
    let backup = JobSpec::Backup(BackupRequest {
        profile: profile.name.clone(),
        databases: vec!["harbor_drill".into()],
        path: path.clone(),
        encryption: encryption.clone(),
    });
    let part = dir.0.join("drill.zip.part");
    fs::write(&part, "other job").unwrap();
    assert!(run(backup.clone(), &profile).is_err());
    assert_eq!(fs::read_to_string(&part).unwrap(), "other job");
    fs::remove_file(part).unwrap();
    assert!(run(backup, &profile).unwrap().contains("ověřena"));
    start_job(
        JobSpec::Verify {
            path: path.clone(),
            encryption: encryption.clone(),
        },
        None,
    )
    .unwrap()
    .wait(|_| ())
    .unwrap();
    let mut request = RestoreRequest {
        path,
        encryption,
        database: "harbor_drill".into(),
        target: "harbor_drill_dst".into(),
        replace: false,
    };
    assert!(run(JobSpec::Preflight(request.clone()), &profile).is_err());
    request.replace = true;
    let read_only = Profile {
        read_only: true,
        ..profile.clone()
    };
    let summary = run(JobSpec::Preflight(request.clone()), &read_only).unwrap();
    assert!(summary.contains("bez změn") && summary.contains("smazána"));
    assert!(summary.contains("DEFINER") && summary.contains("event_scheduler"));
    // A dry run must not create even an empty schema.
    let mut fresh = request.clone();
    fresh.target = "harbor_drill_new".into();
    run(JobSpec::Preflight(fresh), &profile).unwrap();
    let created: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.SCHEMATA WHERE SCHEMA_NAME='harbor_drill_new'",
    )
    .fetch_one(&mut conn)
    .await
    .unwrap();
    assert_eq!(created, 0);
    // Optionally exercise a built CLI in a child process with its own settings.
    if let Some(binary) = std::env::var_os("HARBOR_TEST_CLI") {
        ConfigStore::at(dir.0.join("harbor"))
            .update(|s| {
                s.profiles.push(Profile {
                    id: "drill".into(),
                    ..profile.clone()
                });
            })
            .unwrap();
        let cli = |args: &[&str]| {
            let output = std::process::Command::new(&binary)
                .env("XDG_CONFIG_HOME", &dir.0)
                .env("XDG_DATA_HOME", &dir.0)
                .env_remove("HARBOR_PASSWORD_FILE")
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            String::from_utf8(output.stdout).unwrap()
        };
        cli(&[
            "backup",
            "--profile-id",
            "drill",
            "--databases",
            "harbor_drill",
            "--keep",
            "1",
        ]);
        let files = list_backups(&dir.0.join("harbor/backups"));
        assert_eq!(files.len(), 1);
        let archive = files[0].path.to_str().unwrap();
        let json = cli(&["inspect", archive, "--json"]);
        assert_eq!(
            serde_json::from_str::<Manifest>(&json).unwrap().databases[0].rows,
            2
        );
        cli(&["verify", archive]);
        let plan = cli(&[
            "restore",
            archive,
            "--profile-id",
            "drill",
            "--database",
            "harbor_drill",
            "--target",
            "harbor_drill_dst",
            "--replace",
            "--dry-run",
        ]);
        assert!(plan.contains("bez změn"));
    }
    let mut invalid = request.clone();
    invalid.encryption = Some(Secret::new("incorrect".into()));
    assert!(run(JobSpec::Restore(invalid), &profile).is_err());
    let marker: i32 = sqlx::query_scalar("SELECT v FROM harbor_drill_dst.sentinel")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(marker, 42);
    let summary = run(JobSpec::Restore(request), &profile).unwrap();
    assert!(summary.contains("2 vložených řádků"));
    sqlx::raw_sql("USE harbor_drill_dst; INSERT INTO source_data VALUES (3, 'after');")
        .execute(&mut conn)
        .await
        .unwrap();
    // utf8mb4_bin TEXT has BLOB wire metadata; compare the original bytes.
    let rows: Vec<(i32, Option<Vec<u8>>)> =
        sqlx::query_as("SELECT bump(id), v FROM a_source ORDER BY id")
            .fetch_all(&mut conn)
            .await
            .unwrap();
    assert_eq!(
        rows,
        [
            (2, Some("Čeština; příliš".as_bytes().to_vec())),
            (3, None),
            (14, Some(b"after".to_vec()))
        ]
    );
    let original: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM harbor_drill.source_data")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(original, 2);
    sqlx::raw_sql("DROP DATABASE harbor_drill_dst; DROP DATABASE harbor_drill")
        .execute(&mut conn)
        .await
        .unwrap();
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "requires a guarded isolated MariaDB instance and HARBOR_TEST_SOCKET"]
async fn replace_keeps_target_when_manifest_rows_disagree_with_sql() {
    let (mut conn, _, profile) = isolated().await;
    sqlx::raw_sql(
        "DROP DATABASE IF EXISTS harbor_rows_dst;
         CREATE DATABASE harbor_rows_dst;
         CREATE TABLE harbor_rows_dst.sentinel(v INT);
         INSERT INTO harbor_rows_dst.sentinel VALUES (42);",
    )
    .execute(&mut conn)
    .await
    .unwrap();
    let dir = TempDir::new("row-mismatch");
    let path = dir.0.join("mismatch.zip");
    fixture(&path, "shop", |m| m.databases[0].rows = 1);
    let request = RestoreRequest {
        path: path.clone(),
        encryption: None,
        database: "shop".into(),
        target: "harbor_rows_dst".into(),
        replace: true,
    };
    assert!(start_job(
        JobSpec::Verify {
            path: path.clone(),
            encryption: None
        },
        None
    )
    .unwrap()
    .wait(|_| ())
    .is_err());
    assert!(start_job(
        JobSpec::Restore(request),
        Some((&profile, Secret::default()))
    )
    .unwrap()
    .wait(|_| ())
    .is_err());
    let kept: i32 = sqlx::query_scalar("SELECT v FROM harbor_rows_dst.sentinel")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    sqlx::raw_sql("DROP DATABASE harbor_rows_dst")
        .execute(&mut conn)
        .await
        .unwrap();
    assert_eq!(kept, 42);
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "requires a guarded isolated MariaDB instance and HARBOR_TEST_SOCKET"]
async fn retention_stops_after_dropping_a_generated_column() {
    let (mut admin, _, mut profile) = isolated().await;
    sqlx::raw_sql(
        "DROP DATABASE IF EXISTS harbor_generated;
         CREATE DATABASE harbor_generated;
         CREATE TABLE harbor_generated.t(
            id INT PRIMARY KEY,
            n INT,
            doubled INT AS (n * 2) VIRTUAL
         );",
    )
    .execute(&mut admin)
    .await
    .unwrap();
    profile.name = "Prod".into();
    let dir = TempDir::new("generated");
    let file = |n| dir.0.join(format!("prod-2000020{n}-000000.zip"));
    let backup = |n| {
        start_job(
            JobSpec::Backup(BackupRequest {
                profile: profile.name.clone(),
                databases: vec!["harbor_generated".into()],
                path: file(n),
                encryption: None,
            }),
            Some((&profile, Secret::default())),
        )
        .unwrap()
        .wait(|_| ())
        .unwrap();
    };
    backup(1);
    sqlx::raw_sql("ALTER TABLE harbor_generated.t DROP COLUMN doubled")
        .execute(&mut admin)
        .await
        .unwrap();
    backup(2);
    assert!(prune_backups(&dir.0, "Prod", 1).unwrap().is_empty());
    assert!(file(1).exists() && file(2).exists());
    sqlx::raw_sql("DROP DATABASE harbor_generated")
        .execute(&mut admin)
        .await
        .unwrap();
}

#[test]
fn archive_list_distinguishes_empty_from_directory_errors() {
    let dir = TempDir::new("listing");
    let file = dir.0.join("archiv.ZIP");
    assert!(try_list_backups(&dir.0).unwrap().is_empty());
    assert!(try_list_backups(&dir.0.join("new")).unwrap().is_empty());
    fixture(&file, "shop", |_| ());
    assert!(try_list_backups(&file).is_err());
    fs::create_dir(dir.0.join("directory.zip")).unwrap();
    let files = try_list_backups(&dir.0).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, file);
}
