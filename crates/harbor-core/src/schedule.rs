//! Scheduled backups as systemd user timers. Harbor writes a oneshot service that runs
//! `<binary> backup …` and a timer; nothing runs as root.
use crate::*;
use std::{
    fs,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    pub profile_id: String,
    pub profile_name: String,
    /// systemd OnCalendar expression, e.g. "daily" or "*-*-* 02:30".
    pub calendar: String,
    /// Number of backups of this profile kept in `dir`.
    pub keep: u32,
    /// Empty = all user databases.
    pub databases: Vec<String>,
    pub dir: PathBuf,
    /// File with the server password (mode 0600); None for socket authentication.
    pub password_file: Option<PathBuf>,
    /// File with the archive encryption password (mode 0600).
    pub encryption_file: Option<PathBuf>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledSchedule {
    /// Unit name without suffix ("harbor-backup-prod").
    pub name: String,
    pub description: String,
    pub calendar: String,
    /// `systemctl --user is-active` of the timer; None when it cannot be asked.
    pub active: Option<bool>,
}
pub fn unit_name(profile_name: &str) -> String {
    format!("harbor-backup-{}", backup::slug(profile_name))
}
/// `$XDG_CONFIG_HOME/systemd/user` or `~/.config/systemd/user`.
pub fn unit_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("systemd/user")
}
/// One ExecStart argument, quoted for systemd (specifiers and variables escaped).
fn systemd_arg(value: &str) -> Result<String> {
    if value.chars().any(char::is_control) {
        return Err(Error::Validation(
            "Hodnota pro plán nesmí obsahovat řídicí znaky.".into(),
        ));
    }
    Ok(format!(
        "\"{}\"",
        value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
            .replace('$', "$$")
    ))
}
/// The service and timer unit files (text) for a schedule.
pub fn render_units(schedule: &Schedule, binary: &Path) -> Result<(String, String)> {
    // A preview for a saved profile shows the exact pin that will be
    // installed. Offline previews remain possible; install requires a match.
    let settings = ConfigStore::standard()?.load()?;
    if settings.profile(&schedule.profile_id).is_some() {
        return pinned_units(schedule, binary, &settings);
    }
    render(schedule, binary, None)
}
fn render(schedule: &Schedule, binary: &Path, pin: Option<String>) -> Result<(String, String)> {
    if schedule.profile_id.trim().is_empty() || schedule.profile_id.starts_with("--") {
        return Err(Error::Validation(
            "Plán potřebuje uložený profil (uložte ho v Připojení).".into(),
        ));
    }
    let calendar = schedule.calendar.trim();
    if calendar.is_empty() || calendar.chars().any(|c| c.is_control()) {
        return Err(Error::Validation(
            "Zadejte čas spuštění (např. daily nebo *-*-* 02:30).".into(),
        ));
    }
    if schedule.keep == 0 {
        return Err(Error::Validation(
            "Počet uchovávaných záloh musí být alespoň 1.".into(),
        ));
    }
    for path in [
        Some(binary),
        Some(schedule.dir.as_path()),
        schedule.password_file.as_deref(),
        schedule.encryption_file.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if !path.is_absolute() || path.to_str().is_none() {
            return Err(Error::Validation(
                "Plán vyžaduje absolutní cesty v UTF-8 (program, zálohy i hesla).".into(),
            ));
        }
    }
    let mut args = vec![
        binary.display().to_string(),
        "backup".into(),
        "--profile-id".into(),
        schedule.profile_id.clone(),
        "--dir".into(),
        schedule.dir.display().to_string(),
        "--keep".into(),
        schedule.keep.to_string(),
    ];
    if !schedule.databases.is_empty() {
        let mut names = std::collections::HashSet::new();
        for name in &schedule.databases {
            identifier(name)?;
            if name.contains(',')
                || name.trim() != name
                || name.starts_with("--")
                || !names.insert(name)
            {
                return Err(Error::Validation(format!(
                    "Nejednoznačný nebo opakovaný název databáze v plánu: {}.",
                    safe_text(name)
                )));
            }
        }
        args.push("--databases".into());
        args.push(schedule.databases.join(","));
    }
    if let Some(file) = &schedule.password_file {
        args.push("--password-file".into());
        args.push(file.display().to_string());
    }
    if let Some(file) = &schedule.encryption_file {
        args.push("--encrypt-password-file".into());
        args.push(file.display().to_string());
    }
    if let Some(pin) = pin {
        args.push("--profile-pin".into());
        args.push(pin);
    }
    let exec = args
        .iter()
        .map(|a| systemd_arg(a))
        .collect::<Result<Vec<_>>>()?
        .join(" ");
    let description = safe_text(&schedule.profile_name).replace('%', "%%");
    let service = format!(
        "# Vytvořeno Harborem; ručně neupravujte, změňte plán v Harboru.\n\
         [Unit]\n\
         Description=Harbor: záloha MariaDB ({description})\n\
         \n\
         [Service]\n\
         Type=oneshot\n\
         ExecStart={exec}\n\
         Nice=10\n\
         IOSchedulingClass=idle\n\
         UMask=0077\n"
    );
    let timer = format!(
        "# Vytvořeno Harborem; ručně neupravujte, změňte plán v Harboru.\n\
         [Unit]\n\
         Description=Harbor: plán zálohy ({description})\n\
         \n\
         [Timer]\n\
         OnCalendar={calendar}\n\
         Persistent=true\n\
         RandomizedDelaySec=5min\n\
         \n\
         [Install]\n\
         WantedBy=timers.target\n"
    );
    Ok((service, timer))
}
/// Checks an OnCalendar expression with `systemd-analyze calendar`.
pub fn validate_calendar(calendar: &str) -> Result<()> {
    let output = Command::new("systemd-analyze")
        .args(["calendar", "--iterations=1", "--", calendar.trim()])
        .output()
        .map_err(|_| {
            Error::Unsupported("systemd není k dispozici (chybí systemd-analyze).".into())
        })?;
    if output.status.success() {
        Ok(())
    } else {
        Err(Error::Validation(format!(
            "Neplatný čas spuštění „{}“ (příklady: daily, weekly, *-*-* 02:30, Mon..Fri 22:00).",
            safe_text(calendar)
        )))
    }
}
fn validate_unit_name(name: &str) -> Result<()> {
    if name.strip_prefix("harbor-backup-").is_some_and(|slug| {
        !slug.is_empty()
            && slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    }) {
        Ok(())
    } else {
        Err(Error::Validation("Neplatný název plánu.".into()))
    }
}
/// Writes each unit atomically into `dir` and returns their paths.
pub fn write_units(
    dir: &Path,
    name: &str,
    service: &str,
    timer: &str,
) -> Result<(PathBuf, PathBuf)> {
    validate_unit_name(name)?;
    fs::create_dir_all(dir).map_err(|e| Error::File(format!("adresář systemd: {e}")))?;
    let write = |suffix: &str, text: &str| -> Result<PathBuf> {
        let path = dir.join(format!("{name}.{suffix}"));
        let temporary = dir.join(format!(".{name}.{suffix}.{}.tmp", std::process::id()));
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&temporary)
            .map_err(|e| Error::File(format!("zápis {suffix}: {e}")))?;
        if let Err(error) = file
            .write_all(text.as_bytes())
            .and_then(|_| file.sync_all())
            .and_then(|_| fs::rename(&temporary, &path))
        {
            let _ = fs::remove_file(&temporary);
            return Err(Error::File(format!("zápis {suffix}: {error}")));
        }
        Ok(path)
    };
    Ok((write("service", service)?, write("timer", timer)?))
}
fn systemctl(args: &[&str]) -> Result<String> {
    let output = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .map_err(|_| Error::Unsupported("systemctl není k dispozici.".into()))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err(Error::Unsupported(format!(
            "systemctl --user {} selhal: {}",
            args.join(" "),
            safe_text(String::from_utf8_lossy(&output.stderr).trim())
        )))
    }
}
fn pinned_units(
    schedule: &Schedule,
    binary: &Path,
    settings: &Settings,
) -> Result<(String, String)> {
    let saved = settings
        .profile(&schedule.profile_id)
        .filter(|p| p.name == schedule.profile_name)
        .ok_or_else(|| {
            Error::Validation(
                "Plán neodpovídá uloženému profilu. Znovu načtěte profil a ověřte připojení."
                    .into(),
            )
        })?;
    saved.validate()?;
    render(schedule, binary, Some(backup::profile_pin(saved)?))
}
/// Installs and starts the timer. Returns a note for the user.
pub fn install(schedule: &Schedule, binary: &Path) -> Result<String> {
    let (service, timer) = pinned_units(schedule, binary, &ConfigStore::standard()?.load()?)?;
    validate_calendar(&schedule.calendar)?;
    if let Some(file) = &schedule.password_file {
        cli::read_secret_file(file)?;
    }
    if let Some(file) = &schedule.encryption_file {
        if cli::read_secret_file(file)?.0.chars().count() < 8 {
            return Err(Error::Validation(
                "Heslo pro šifrování zálohy musí mít alespoň 8 znaků.".into(),
            ));
        }
    }
    let name = unit_name(&schedule.profile_name);
    let dir = unit_dir();
    // Distinct profile labels can normalize to the same unit name.
    let path = dir.join(format!("{name}.service"));
    if path
        .try_exists()
        .map_err(|e| Error::File(format!("kontrola plánu: {e}")))?
    {
        let old = fs::read_to_string(path).map_err(|e| Error::File(format!("čtení plánu: {e}")))?;
        let id = format!(" \"--profile-id\" {} ", systemd_arg(&schedule.profile_id)?);
        if !old
            .lines()
            .any(|s| s.starts_with("ExecStart=") && s.contains(&id))
        {
            return Err(Error::Validation(format!(
                "Plán {name} už existuje pro jiný profil. Zvolte odlišný název profilu."
            )));
        }
    }
    write_units(&dir, &name, &service, &timer)?;
    systemctl(&["daemon-reload"])?;
    systemctl(&["enable", "--now", &format!("{name}.timer")])?;
    let mut note = format!("Plán {name} je aktivní ({}).", schedule.calendar.trim());
    if !linger_enabled() {
        note.push_str(" Zálohy poběží jen když jste přihlášeni; pro běh i bez přihlášení spusťte: loginctl enable-linger");
    }
    Ok(note)
}
/// Stops the timer and removes both unit files.
pub fn remove(name: &str) -> Result<()> {
    validate_unit_name(name)?;
    systemctl(&["disable", "--now", &format!("{name}.timer")])?;
    let dir = unit_dir();
    for suffix in ["timer", "service"] {
        let path = dir.join(format!("{name}.{suffix}"));
        if path.exists() {
            fs::remove_file(&path).map_err(|e| Error::File(format!("mazání {suffix}: {e}")))?;
        }
    }
    systemctl(&["daemon-reload"])?;
    Ok(())
}
/// Harbor timers found in the user unit directory.
pub fn list() -> Vec<InstalledSchedule> {
    list_in(&unit_dir(), true)
}
pub(crate) fn list_in(dir: &Path, ask_systemd: bool) -> Vec<InstalledSchedule> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<InstalledSchedule> = entries
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            let name = file.strip_suffix(".timer")?.to_string();
            if !name.starts_with("harbor-backup-") {
                return None;
            }
            let text = fs::read_to_string(e.path()).ok()?;
            let value = |key: &str| {
                text.lines()
                    .find_map(|l| l.strip_prefix(key))
                    .unwrap_or("")
                    .trim()
                    .to_string()
            };
            Some(InstalledSchedule {
                active: ask_systemd.then(|| {
                    systemctl(&["is-active", &format!("{name}.timer")]).is_ok_and(|s| s == "active")
                }),
                description: value("Description="),
                calendar: value("OnCalendar="),
                name,
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}
fn linger_enabled() -> bool {
    let uid = unsafe { libc::getuid() };
    Command::new("loginctl")
        .args(["show-user", &uid.to_string(), "--property=Linger"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "Linger=yes")
}
/// The CLI binary to put into the service: the running executable.
pub fn current_binary() -> Result<PathBuf> {
    std::env::current_exe().map_err(|e| Error::File(format!("cesta k programu: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn schedule() -> Schedule {
        Schedule {
            profile_id: "p1".into(),
            profile_name: "Produkce 100%".into(),
            calendar: "*-*-* 02:30".into(),
            keep: 7,
            databases: vec!["shop".into(), "crm".into()],
            dir: PathBuf::from("/home/a b/zálohy $x"),
            password_file: Some(PathBuf::from("/home/a/.harbor-pass")),
            encryption_file: None,
        }
    }
    #[test]
    fn timer_is_bound_to_the_saved_connection() {
        let plan = schedule();
        let binary = Path::new("/usr/bin/harbor-tui");
        let mut settings = Settings::default();
        assert!(pinned_units(&plan, binary, &settings).is_err());
        settings.profiles.push(Profile {
            id: plan.profile_id.clone(),
            name: plan.profile_name.clone(),
            ..Default::default()
        });
        let (service, _) = pinned_units(&plan, binary, &settings).unwrap();
        assert!(service.contains("\"--profile-pin\""));
        let pin = backup::profile_pin(&settings.profiles[0]).unwrap();
        assert!(service.contains(&pin));
        settings.profiles[0].transport = Transport::Unix {
            path: "/tmp/different.sock".into(),
        };
        assert_ne!(backup::profile_pin(&settings.profiles[0]).unwrap(), pin);
        settings.profiles[0].name = "different".into();
        assert!(pinned_units(&plan, binary, &settings).is_err());
    }
    #[test]
    fn units_quote_arguments_for_systemd() {
        let (service, timer) = render_units(&schedule(), Path::new("/usr/bin/harbor-tui")).unwrap();
        assert!(service.contains(
            "ExecStart=\"/usr/bin/harbor-tui\" \"backup\" \"--profile-id\" \"p1\" \"--dir\" \"/home/a b/zálohy $$x\" \"--keep\" \"7\" \"--databases\" \"shop,crm\" \"--password-file\" \"/home/a/.harbor-pass\""
        ), "{service}");
        assert!(service.contains("Description=Harbor: záloha MariaDB (Produkce 100%%)"));
        assert!(timer.contains("OnCalendar=*-*-* 02:30") && timer.contains("Persistent=true"));
        assert_eq!(unit_name("Produkce 100%"), "harbor-backup-produkce-100");
        let mut bad = schedule();
        bad.profile_id.clear();
        assert!(render_units(&bad, Path::new("/x")).is_err());
        let mut bad = schedule();
        bad.databases = vec!["a/b".into()];
        assert!(render_units(&bad, Path::new("/x")).is_err());
        let mut bad = schedule();
        bad.dir = PathBuf::from("/tmp/a\nExecStart=/bin/rm");
        assert!(render_units(&bad, Path::new("/x")).is_err());
        bad.dir = PathBuf::from("relative");
        assert!(render_units(&bad, Path::new("/x")).is_err());
        for names in [vec!["a,b"], vec!["a", "a"], vec![" a"]] {
            let mut bad = schedule();
            bad.databases = names.into_iter().map(String::from).collect();
            assert!(render_units(&bad, Path::new("/x")).is_err());
        }
    }
    #[test]
    fn written_units_are_listed() {
        let dir = std::env::temp_dir().join(format!("harbor-units-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (service, timer) = render_units(&schedule(), Path::new("/usr/bin/harbor-tui")).unwrap();
        assert!(write_units(&dir, "../other", &service, &timer).is_err());
        let (service_path, _) =
            write_units(&dir, "harbor-backup-produkce-100", &service, &timer).unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(service_path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::write(dir.join("other.timer"), "[Timer]\nOnCalendar=daily\n").unwrap();
        let listed = list_in(&dir, false);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].calendar, "*-*-* 02:30");
        assert!(listed[0].description.contains("Produkce"));
        fs::remove_dir_all(dir).unwrap();
    }
}
#[cfg(test)]
mod systemd_check {
    use super::*;
    /// Writes units for `systemd-analyze verify` when HARBOR_UNIT_CHECK_DIR is set.
    #[test]
    fn write_units_for_external_verification() {
        let Some(dir) = std::env::var_os("HARBOR_UNIT_CHECK_DIR") else {
            return;
        };
        let binary = std::fs::canonicalize("../../target/debug/harbor-tui").unwrap();
        let plan = Schedule {
            profile_id: "p1".into(),
            profile_name: "Test 100% \"prod\"".into(),
            calendar: "Mon..Fri *-*-* 02:30".into(),
            keep: 3,
            databases: vec!["shop".into()],
            dir: PathBuf::from("/tmp/zálohy a $x"),
            password_file: None,
            encryption_file: None,
        };
        let settings = Settings {
            profiles: vec![Profile {
                id: plan.profile_id.clone(),
                name: plan.profile_name.clone(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let (service, timer) = pinned_units(&plan, &binary, &settings).unwrap();
        write_units(
            Path::new(&dir),
            &unit_name(&plan.profile_name),
            &service,
            &timer,
        )
        .unwrap();
    }
}
