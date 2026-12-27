use harbor_core::*;
use sha2::{Digest, Sha256};
use std::{fs, os::unix::fs::PermissionsExt, sync::Arc};

fn asset(name: &str) -> ReleaseAsset {
    ReleaseAsset {
        name: name.into(),
        url: format!("https://github.com/tondakrap-cmd/harbor/releases/download/v0.7.0/{name}"),
        size: 12,
    }
}

fn release(tag: &str, draft: bool, assets: Vec<ReleaseAsset>) -> Release {
    Release {
        tag: tag.into(),
        version: tag.trim_start_matches('v').into(),
        draft,
        assets,
    }
}

#[test]
fn version_comparison_does_not_need_the_network() {
    assert_eq!(
        compare_versions("0.6.1", "0.6.1").unwrap(),
        std::cmp::Ordering::Equal
    );
    assert_eq!(
        compare_versions("v0.7.0", "0.6.1").unwrap(),
        std::cmp::Ordering::Greater
    );
    assert_eq!(
        compare_versions("0.6.1", "0.6.10").unwrap(),
        std::cmp::Ordering::Less
    );
    assert_eq!(
        compare_versions("0.6", "0.6.0").unwrap(),
        std::cmp::Ordering::Equal
    );
    assert!(compare_versions("0.6.1-beta", "0.6.1").is_err());
}

#[test]
fn latest_non_draft_release_is_selected_from_github_json() {
    let json = br#"
    [
      {"tag_name":"v0.8.0","draft":true,"assets":[]},
      {"tag_name":"v0.7.0","draft":false,"assets":[
        {"name":"harbor_0.7.0-1_amd64.deb","browser_download_url":"https://github.com/tondakrap-cmd/harbor/releases/download/v0.7.0/harbor_0.7.0-1_amd64.deb","size":10},
        {"name":"SHA256SUMS","browser_download_url":"https://github.com/tondakrap-cmd/harbor/releases/download/v0.7.0/SHA256SUMS","size":4}
      ]},
      {"tag_name":"v0.6.1","draft":false,"assets":[]}
    ]
    "#;
    let releases = parse_releases_json(json).unwrap();
    let latest = releases.into_iter().find(|item| !item.draft).unwrap();
    assert_eq!(latest.version, "0.7.0");
    assert_eq!(latest.assets.len(), 2);
}

#[test]
fn static_lookup_double_drives_the_update_decision() {
    let lookup = StaticReleaseLookup {
        latest: Some(release(
            "v0.7.0",
            false,
            vec![
                asset("harbor_0.7.0-1_amd64.deb"),
                asset("harbor-tui_0.7.0-1_amd64.deb"),
                asset("harbor-0.7.0-1.el9.x86_64.rpm"),
                asset("harbor-tui-0.7.0-1.el9.x86_64.rpm"),
            ],
        )),
        ..Default::default()
    };
    match check_for_update(&lookup, "0.6.1", Product::Desktop, Some(PackageKind::Deb)).unwrap() {
        UpdateDecision::Newer(offer) => {
            assert_eq!(offer.latest, "0.7.0");
            assert_eq!(
                offer.package.as_ref().map(|p| p.name.as_str()),
                Some("harbor_0.7.0-1_amd64.deb")
            );
            assert!(offer.can_install());
        }
        other => panic!("{other:?}"),
    }
    match check_for_update(&lookup, "0.6.1", Product::Tui, Some(PackageKind::Rpm)).unwrap() {
        UpdateDecision::Newer(offer) => {
            assert_eq!(
                offer.package.as_ref().map(|p| p.name.as_str()),
                Some("harbor-tui-0.7.0-1.el9.x86_64.rpm")
            );
        }
        other => panic!("{other:?}"),
    }
    match check_for_update(&lookup, "0.7.0", Product::Desktop, Some(PackageKind::Deb)).unwrap() {
        UpdateDecision::UpToDate { latest, .. } => assert_eq!(latest, "0.7.0"),
        other => panic!("{other:?}"),
    }
    match check_for_update(&lookup, "0.8.0", Product::Desktop, Some(PackageKind::Deb)).unwrap() {
        UpdateDecision::UpToDate { running, latest } => {
            assert_eq!(running, "0.8.0");
            assert_eq!(latest, "0.7.0");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn missing_package_is_reported_instead_of_installing() {
    let lookup = StaticReleaseLookup {
        latest: Some(release("v0.7.0", false, vec![asset("notes.txt")])),
        ..Default::default()
    };
    match check_for_update(&lookup, "0.6.1", Product::Desktop, Some(PackageKind::Deb)).unwrap() {
        UpdateDecision::Newer(offer) => {
            assert!(offer.package.is_none());
            assert!(!offer.can_install());
            assert!(offer.summary().contains("není k dispozici balíček"));
            let error = install_update(&lookup, &offer).unwrap_err().to_string();
            assert!(error.contains("není k dispozici balíček"));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn draft_only_lookup_finds_no_published_release() {
    let lookup = StaticReleaseLookup {
        latest: Some(release("v0.9.0", true, vec![])),
        ..Default::default()
    };
    match check_for_update(&lookup, "0.6.1", Product::Tui, Some(PackageKind::Deb)).unwrap() {
        UpdateDecision::NoRelease { running } => assert_eq!(running, "0.6.1"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn os_release_selects_deb_or_rpm() {
    assert_eq!(
        detect_package_kind_from(Some("ID=ubuntu\nID_LIKE=debian\n"), false, false),
        Some(PackageKind::Deb)
    );
    assert_eq!(
        detect_package_kind_from(
            Some("ID=\"almalinux\"\nID_LIKE=\"rhel centos fedora\"\n"),
            false,
            false
        ),
        Some(PackageKind::Rpm)
    );
    assert_eq!(
        detect_package_kind_from(Some("ID=unknown\n"), true, false),
        Some(PackageKind::Deb)
    );
    assert_eq!(detect_package_kind_from(None, false, false), None);
}

#[test]
fn checksum_mismatch_is_rejected() {
    let bytes = b"package";
    let hash = hex_sha256(bytes);
    let sums = format!("{hash}  harbor_0.7.0-1_amd64.deb\n");
    verify_checksum("harbor_0.7.0-1_amd64.deb", bytes, sums.as_bytes()).unwrap();
    assert!(verify_checksum("harbor_0.7.0-1_amd64.deb", b"other", sums.as_bytes()).is_err());
}

fn hex_sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn update_session_uses_the_lookup_double_without_network() {
    let lookup = StaticReleaseLookup {
        latest: Some(release(
            "v0.7.0",
            false,
            vec![asset("harbor-tui_0.7.0-1_amd64.deb")],
        )),
        ..Default::default()
    };
    let mut session = UpdateSession::with_lookup(Product::Tui, Arc::new(lookup));
    assert!(session.running().starts_with(env!("CARGO_PKG_VERSION")));
    assert!(session.start_check());
    for _ in 0..50 {
        session.poll();
        if !session.busy {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!session.busy);
    assert!(session.message.contains("0.7.0") || session.message.contains("aktuální"));
}

#[test]
fn staging_rejects_an_existing_directory_and_keeps_owner_only_permissions() {
    let parent =
        std::env::temp_dir().join(format!("harbor-update-stage-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&parent);
    fs::create_dir(&parent).unwrap();

    let taken = parent.join("harbor-update-taken");
    fs::create_dir(&taken).unwrap();
    let error = create_private_dir(&taken).unwrap_err().to_string();
    assert!(error.contains("už existuje"), "{error}");
    assert!(taken.is_dir(), "existing directory must stay untouched");

    let staged = stage_package_in(&parent, "harbor_9.9.9-1_amd64.deb", b"pkg").unwrap();
    let dir_mode = fs::metadata(staged.dir()).unwrap().permissions().mode() & 0o777;
    let file_mode = fs::metadata(staged.package()).unwrap().permissions().mode() & 0o777;
    assert_eq!(dir_mode, 0o700);
    assert_eq!(file_mode, 0o600);
    assert_eq!(fs::read(staged.package()).unwrap(), b"pkg");
    assert_ne!(
        staged.dir().file_name().unwrap().to_string_lossy(),
        format!("harbor-update-{}", std::process::id()),
        "staging directory must not use the predictable pid-only name"
    );

    let traversal = stage_package_in(&parent, "../escape.deb", b"pkg")
        .unwrap_err()
        .to_string();
    assert!(traversal.contains("Neplatný název balíčku"), "{traversal}");

    drop(staged);
    let _ = fs::remove_dir_all(&parent);
}
