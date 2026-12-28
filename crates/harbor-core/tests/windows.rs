#![cfg(windows)]
use harbor_core::*;

#[test]
fn windows_allows_local_services_and_remote_linux() {
    let mut p = Profile::default();
    assert!(p.validate().is_ok());
    p.host.access = HostAccess::Local;
    assert!(p.validate().is_ok());
    p.host.elevation = Elevation::Pkexec;
    assert!(p.validate().is_err());
    p.host.elevation = Elevation::None;
    p.host.access = HostAccess::Ssh {
        target: "test@db".into(),
        port: 22,
    };
    assert!(p.validate().is_ok());
    p.transport = Transport::Unix {
        path: "/tmp/db.sock".into(),
    };
    assert!(p.validate().is_err());
    assert_eq!(
        update::detect_package_kind(),
        Some(update::PackageKind::Msi)
    );
    assert!(default_backup_dir().is_absolute());
}

#[test]
#[ignore = "Creates and removes a unique test entry in Windows Credential Manager"]
fn windows_credential_round_trip() {
    let id = format!("harbor-test-{}", new_profile_id());
    assert!(secrets::load_password(&id).unwrap().is_none());
    secrets::store_password(&id, &Secret::new("Zkouška č. 1".into())).unwrap();
    let value = secrets::load_password(&id);
    secrets::delete_password(&id).unwrap();
    assert_eq!(value.unwrap().unwrap().0.as_str(), "Zkouška č. 1");
    assert!(secrets::load_password(&id).unwrap().is_none());
}

#[test]
fn password_file_with_public_access_is_rejected() {
    use std::{fs, process::Command};
    let path = std::env::temp_dir().join(format!("harbor-test-{}.txt", new_profile_id()));
    let file = create_private_file(&path).unwrap();
    drop(file);
    fs::write(&path, "test-only").unwrap();
    assert!(cli::read_secret_file(&path).is_ok());
    let acl = Command::new("icacls.exe")
        .arg(&path)
        .args(["/grant", "*S-1-1-0:R"])
        .output()
        .unwrap();
    assert!(acl.status.success());
    let result = cli::read_secret_file(&path);
    fs::remove_file(&path).unwrap();
    assert!(result.is_err());
}

#[test]
fn windows_local_files_and_config_backup() {
    let dir = std::env::temp_dir().join(format!("harbor-{}", new_profile_id()));
    std::fs::create_dir(&dir).unwrap();
    let host = host::Host::new(HostSettings {
        access: HostAccess::Local,
        config_dir: dir.display().to_string(),
        ..Default::default()
    })
    .unwrap();
    let first = host
        .write_config(&[("max_connections".into(), "151".into())], "Test")
        .unwrap();
    let next = host
        .write_config(&[("max_connections".into(), "200".into())], "Test")
        .unwrap();
    assert_eq!(next.entries[0].1, "200");
    let backup = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|x| x.ok())
        .map(|x| x.path())
        .find(|p| p.extension().is_some_and(|ext| ext == "bak"))
        .unwrap();
    assert_eq!(std::fs::read_to_string(backup).unwrap(), first.raw);
    let log = dir.join("mariadb.err");
    std::fs::write(&log, "start\r\npřipojeno\r\n").unwrap();
    assert_eq!(
        host.logs(&LogSource::File(log.display().to_string()), 20)
            .unwrap(),
        ["start", "připojeno"]
    );
    for bad in [
        r"\\example\share\file.log",
        r"C:\data\..\x.log",
        r"C:\file.log:stream",
        "relative.log",
    ] {
        assert!(host.slow_log(bad).is_err());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore = "Read-only Windows service status, disk space and event log"]
fn windows_service_status() {
    let host = host::Host::new(HostSettings {
        access: HostAccess::Local,
        service: "EventLog".into(),
        ..Default::default()
    })
    .unwrap();
    let status = host
        .status(&std::env::temp_dir().display().to_string())
        .unwrap();
    assert!(status.running() && status.disk.is_some_and(|d| d.total_kib > 0));
    let db = host::Host::new(HostSettings {
        access: HostAccess::Local,
        ..Default::default()
    })
    .unwrap();
    assert!(db.logs(&LogSource::Journal, 10).unwrap().len() <= 10);
}

#[tokio::test]
#[ignore = "Run through scripts/test-windows-db.py --monitor only"]
async fn windows_monitor_connections() {
    let port = std::env::var("HARBOR_TEST_PORT").unwrap().parse().unwrap();
    let password = cli::read_secret_file(std::path::Path::new(
        &std::env::var("HARBOR_TEST_LOGIN").unwrap(),
    ))
    .unwrap();
    let profile = Profile {
        user: "harbor_probe".into(),
        tls: TlsMode::InsecureTestOnly,
        transport: Transport::Tcp {
            host: "127.0.0.1".into(),
            port,
        },
        ..Default::default()
    };
    let mut backend = Backend::connect(&profile, password).await.unwrap();
    let s = backend.snapshot().await.unwrap();
    let expected = std::env::var("HARBOR_TEST_COUNT")
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let rows: Vec<_> = s
        .processes
        .iter()
        .filter(|p| p.user == "harbor_probe")
        .collect();
    assert_eq!(s.connections as usize, expected);
    assert_eq!(rows.len(), expected);
    let own = rows.iter().find(|p| p.id == s.source).unwrap();
    assert!(own.command == "Harbor" && own.query.is_empty() && !own.running_query());
    if expected == 2 {
        let other = rows.iter().find(|p| p.id != s.source).unwrap();
        assert_ne!(other.command, "Harbor");
        assert!(own.host.starts_with("127.0.0.1:"), "{own:?}");
        assert!(other.host.contains("::1"), "{other:?}");
        assert_ne!(other.host, own.host);
    }
    assert!(backend
        .apply(Change::KillConnection {
            target: (**own).clone()
        })
        .await
        .is_err());
    assert_eq!(backend.snapshot().await.unwrap().source, s.source);
}
