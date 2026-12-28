//! Command line for unattended work (cron, systemd timers, scripts). Shared by both
//! binaries: `harbor backup …` works like `harbor-tui backup …`.
use crate::*;
use std::{
    io::{IsTerminal, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

pub const USAGE: &str = "Příkazy bez uživatelského rozhraní:
  backup  --profile NÁZEV | --profile-id ID [--databases a,b] [--dir ADRESÁŘ] [--keep N]
          [--password-file SOUBOR] [--encrypt-password-file SOUBOR]
  restore SOUBOR.zip --profile NÁZEV | --profile-id ID --database DB [--target NÁZEV]
          [--dry-run] [--replace] [--password-file SOUBOR] [--encrypt-password-file SOUBOR]
  verify  SOUBOR.zip [--encrypt-password-file SOUBOR]
  inspect SOUBOR.zip [--json]
  backups [--dir ADRESÁŘ]

backup před uložením kontroluje SQL a součty; --keep ponechá nejméně N záloh stejného zdroje a výběru.
Při změně rozsahu objektů se mazání pozastaví. Staré archivy bez identity zdroje zůstanou zachovány.
inspect čte pouze manifest. verify ověřuje obsah bez serveru. restore --dry-run kontroluje
vybranou databázi i cílový server bez zápisu, i s --replace. Neověřuje práva ani spuštění SQL.
Obnovujte jen důvěryhodné zálohy. Skutečná obnova s --replace smaže cíl bez možnosti vrácení!

Heslo se nikdy nepředává argumentem. Přednost má --password-file, poté HARBOR_PASSWORD_FILE.
Bez souboru se u profilů s uloženým heslem použije systémové úložiště. Chybí-li záznam
nebo není ukládání zapnuté, připojení proběhne bez hesla. Chyba úložiště připojení zastaví.
Návratový kód: 0 úspěch, 1 chyba, 2 špatné použití.";

#[cfg(windows)]
pub const PLATFORM_HELP: &str = r"Windows používá Správce pověření. Soubor s heslem musí vlastnit aktuální uživatel,
přístup smí mít jen on, SYSTEM a správci. Výchozí adresář je %LOCALAPPDATA%\harbor\backups.";
#[cfg(unix)]
pub const PLATFORM_HELP: &str = "Secret Service nebo soubor čitelný jen vlastníkem (chmod 600).
Pro časovače použijte soubor nebo socket. Výchozí adresář je ~/.local/share/harbor/backups.";

/// Runs a command-line subcommand. None when `args` is not one (start the UI instead).
pub fn run(args: &[String]) -> Option<i32> {
    let command = args.first()?.as_str();
    #[cfg(target_os = "linux")]
    if command == "--harbor-local-admin" {
        return Some(crate::host::admin::serve(&args[1..]));
    }
    if !["backup", "restore", "verify", "inspect", "backups"].contains(&command) {
        return None;
    }
    let options = match Options::parse(command, &args[1..]) {
        Ok(options) => options,
        Err(Error::Validation(message)) => {
            eprintln!("{message}\n\n{USAGE}\n{PLATFORM_HELP}");
            return Some(2);
        }
        Err(error) => {
            eprintln!("{error}\n\n{USAGE}\n{PLATFORM_HELP}");
            return Some(2);
        }
    };
    let result = match command {
        "backup" => backup(&options),
        "restore" => restore(&options),
        "verify" => verify(&options),
        "inspect" => inspect(&options),
        _ => list(&options),
    };
    Some(match result {
        Ok(message) => {
            println!("{message}");
            0
        }
        Err(Error::Validation(message)) if message.starts_with("Použití:") => {
            eprintln!("{message}\n\n{USAGE}\n{PLATFORM_HELP}");
            2
        }
        Err(error) => {
            eprintln!("Chyba: {error}");
            1
        }
    })
}
#[derive(Default, Debug)]
struct Options {
    positional: Vec<String>,
    profile: Option<String>,
    profile_id: Option<String>,
    profile_pin: Option<String>,
    databases: Vec<String>,
    dir: Option<PathBuf>,
    keep: Option<usize>,
    password_file: Option<PathBuf>,
    encryption_file: Option<PathBuf>,
    database: Option<String>,
    target: Option<String>,
    replace: bool,
    dry_run: bool,
    json: bool,
}
fn usage(message: &str) -> Error {
    Error::Validation(format!("Použití: {message}"))
}
impl Options {
    fn parse(command: &str, args: &[String]) -> Result<Self> {
        let mut options = Self::default();
        let mut iter = args.iter();
        let mut seen = std::collections::HashSet::new();
        while let Some(arg) = iter.next() {
            if arg.starts_with("--") {
                if !seen.insert(arg) {
                    return Err(usage(&format!("opakovaná volba {}.", safe_text(arg))));
                }
                let valid = match arg.as_str() {
                    "--profile" | "--profile-id" | "--password-file" => {
                        matches!(command, "backup" | "restore")
                    }
                    "--encrypt-password-file" => matches!(command, "backup" | "restore" | "verify"),
                    "--dir" => matches!(command, "backup" | "backups"),
                    "--keep" | "--databases" | "--profile-pin" => command == "backup",
                    "--database" | "--target" | "--replace" | "--dry-run" => command == "restore",
                    "--json" => command == "inspect",
                    _ => true,
                };
                if !valid {
                    return Err(usage(&format!("volba {arg} nepatří k příkazu {command}.")));
                }
            }
            let mut value = |name: &str| {
                iter.next()
                    .filter(|v| !v.starts_with("--") && !v.trim().is_empty())
                    .cloned()
                    .ok_or_else(|| usage(&format!("{name} vyžaduje hodnotu.")))
            };
            match arg.as_str() {
                "--profile" => options.profile = Some(value(arg)?),
                "--profile-id" => options.profile_id = Some(value(arg)?),
                "--profile-pin" => options.profile_pin = Some(value(arg)?),
                "--databases" => {
                    options.databases = value(arg)?
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    if options.databases.is_empty() {
                        return Err(usage("--databases vyžaduje alespoň jednu databázi."));
                    }
                }
                "--dir" => options.dir = Some(PathBuf::from(value(arg)?)),
                "--keep" => {
                    options.keep = Some(
                        value(arg)?
                            .parse()
                            .ok()
                            .filter(|n| *n > 0)
                            .ok_or_else(|| usage("--keep musí být kladné číslo."))?,
                    )
                }
                "--password-file" => options.password_file = Some(PathBuf::from(value(arg)?)),
                "--encrypt-password-file" => {
                    options.encryption_file = Some(PathBuf::from(value(arg)?))
                }
                "--database" => options.database = Some(value(arg)?),
                "--target" => options.target = Some(value(arg)?),
                "--replace" => options.replace = true,
                "--dry-run" => options.dry_run = true,
                "--json" => options.json = true,
                other if other == "--password" || other.starts_with("--password=") => {
                    return Err(usage(
                        "heslo nezadávejte na příkazové řádce (je vidět v seznamu procesů); použijte --password-file.",
                    ))
                }
                other if other.starts_with("--") => {
                    return Err(usage(&format!("neznámá volba {}.", safe_text(other.split('=').next().unwrap_or_default()))))
                }
                other => options.positional.push(other.to_string()),
            }
        }
        if options.profile.is_some() && options.profile_id.is_some() {
            return Err(usage(
                "zadejte pouze jednu z voleb --profile a --profile-id.",
            ));
        }
        if matches!(command, "backup" | "backups") && !options.positional.is_empty() {
            return Err(usage("adresář záloh zadejte pomocí --dir."));
        }
        if options.password_file.is_none() {
            options.password_file = std::env::var_os("HARBOR_PASSWORD_FILE").map(PathBuf::from);
        }
        Ok(options)
    }
    fn dir(&self) -> PathBuf {
        self.dir.clone().unwrap_or_else(default_backup_dir)
    }
    fn profile(&self) -> Result<Profile> {
        let settings = ConfigStore::standard()?.load()?;
        let found = match (&self.profile_id, &self.profile) {
            (Some(id), _) => settings.profile(id).cloned(),
            (None, Some(name)) => {
                let mut matches = settings
                    .profiles
                    .iter()
                    .filter(|p| p.name.trim().eq_ignore_ascii_case(name.trim()));
                let found = matches.next().cloned();
                if matches.next().is_some() {
                    return Err(Error::Validation(
                        "Nejednoznačný název profilu; použijte --profile-id.".into(),
                    ));
                }
                found
            }
            (None, None) => return Err(usage("zadejte --profile nebo --profile-id.")),
        };
        found.ok_or_else(|| {
            Error::Validation(
                "Profil neexistuje. Uložte ho v Harboru (Připojení / Profily).".into(),
            )
        })
    }
    /// Password file first; else the secret service for profiles that remember it
    /// (works in a desktop session with an unlocked keyring, not in plain cron).
    fn password_for(&self, profile: &Profile) -> Result<Secret> {
        match &self.password_file {
            Some(path) => read_secret_file(path),
            None => secrets::password_for(profile, Secret::default()),
        }
    }
    fn encryption(&self) -> Result<Option<Secret>> {
        self.encryption_file
            .as_deref()
            .map(read_secret_file)
            .transpose()
    }
}
/// Reads a password file; refuses files readable by others or owned by someone else.
pub fn read_secret_file(path: &Path) -> Result<Secret> {
    #[cfg(unix)]
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|e| Error::File(format!("soubor s heslem {}: {e}", path.display())))?
    };
    #[cfg(unix)]
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .map_err(|e| Error::File(format!("soubor s heslem {}: {e}", path.display())))?;
    let metadata = file
        .metadata()
        .map_err(|e| Error::File(format!("soubor s heslem {}: {e}", path.display())))?;
    if !metadata.is_file() {
        return Err(Error::Validation("Heslo musí být v běžném souboru.".into()));
    }
    #[cfg(windows)]
    crate::files::check_private(&file)
        .map_err(|e| Error::File(format!("soubor s heslem {}: {e}", path.display())))?;
    #[cfg(unix)]
    if metadata.mode() & 0o077 != 0 {
        return Err(Error::Validation(format!(
            "Soubor s heslem {} smí číst jen vlastník (chmod 600).",
            path.display()
        )));
    }
    #[cfg(unix)]
    if metadata.uid() != unsafe { libc::getuid() } {
        return Err(Error::Validation(format!(
            "Soubor s heslem {} patří jinému uživateli.",
            path.display()
        )));
    }
    let mut secret = Secret::default();
    file.take(65537)
        .read_to_string(&mut secret.0)
        .map_err(|e| Error::File(format!("soubor s heslem {}: {e}", path.display())))?;
    if secret.0.len() > 65536 {
        return Err(Error::Validation(
            "Soubor s heslem přesahuje 64 KiB.".into(),
        ));
    }
    let end = secret.0.trim_end_matches(['\n', '\r']).len();
    secret.0.truncate(end);
    if secret.0.is_empty() {
        return Err(Error::Validation(format!(
            "Soubor s heslem {} je prázdný.",
            path.display()
        )));
    }
    Ok(secret)
}
/// Waits for a job; on a terminal shows a progress line, in logs only phase changes.
fn wait(job: &Job) -> Result<String> {
    let tty = std::io::stderr().is_terminal();
    let mut last_phase = String::new();
    let mut last_print = Instant::now() - Duration::from_secs(10);
    let result = job.wait(|progress| {
        if progress.phase != last_phase && !tty {
            eprintln!("{}", progress.phase);
        }
        if tty && last_print.elapsed() >= Duration::from_millis(500) {
            eprint!(
                "\r{:<60} {:>3} %",
                progress.phase.chars().take(60).collect::<String>(),
                (progress.fraction() * 100.0) as u32
            );
            let _ = std::io::stderr().flush();
            last_print = Instant::now();
        }
        last_phase.clone_from(&progress.phase);
    });
    if tty {
        eprintln!();
    }
    result
}
fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Error::Worker)
}
fn backup(options: &Options) -> Result<String> {
    let profile = options.profile()?;
    if let Some(expected) = &options.profile_pin {
        if options.profile_id.is_none() || *expected != backup::profile_pin(&profile)? {
            return Err(Error::Validation(
                "Uložené připojení se od naplánování změnilo. Ověřte profil a vytvořte plán znovu."
                    .into(),
            ));
        }
    }
    let password = options.password_for(&profile)?;
    let databases = if options.databases.is_empty() {
        // All user databases the account can see.
        let snapshot = runtime()?.block_on(async {
            let mut backend = Backend::connect(&profile, password.clone()).await?;
            backend.snapshot().await
        })?;
        snapshot
            .databases
            .into_iter()
            .filter(|d| !d.system())
            .map(|d| d.name)
            .collect()
    } else {
        options.databases.clone()
    };
    if databases.is_empty() {
        return Err(Error::Validation(
            "Účet nevidí žádnou uživatelskou databázi; zadejte --databases.".into(),
        ));
    }
    let dir = options.dir();
    let path = dir.join(backup_file_name(&profile.name, SystemTime::now()));
    let job = backup::start_scoped_job(
        JobSpec::Backup(BackupRequest {
            profile: profile.name.clone(),
            databases,
            path: path.clone(),
            encryption: options.encryption()?,
        }),
        Some((&profile, password)),
        options.databases.is_empty(),
    )?;
    let mut message = wait(&job)?;
    if let Some(keep) = options.keep {
        let (removed, skipped) =
            backup::prune_after_backup(&dir, &profile, keep, &path, options.encryption()?)?;
        if let Some(reason) = skipped {
            message.push_str(&format!(" Staré zálohy nesmazány: {reason}"));
        }
        if !removed.is_empty() {
            message.push_str(&format!(" Smazáno starých záloh: {}.", removed.len()));
        }
    }
    Ok(message)
}
fn archive(options: &Options) -> Result<PathBuf> {
    match options.positional.as_slice() {
        [path] => Ok(PathBuf::from(path)),
        _ => Err(usage("zadejte právě jeden soubor zálohy.")),
    }
}
fn restore(options: &Options) -> Result<String> {
    let path = archive(options)?;
    let database = options
        .database
        .clone()
        .ok_or_else(|| usage("zadejte --database (databázi ze zálohy)."))?;
    let profile = options.profile()?;
    let request = RestoreRequest {
        path,
        encryption: options.encryption()?,
        target: options.target.clone().unwrap_or_else(|| database.clone()),
        database,
        replace: options.replace,
    };
    let spec = if options.dry_run {
        JobSpec::Preflight(request)
    } else {
        JobSpec::Restore(request)
    };
    let job = start_job(spec, Some((&profile, options.password_for(&profile)?)))?;
    wait(&job)
}
fn inspect(options: &Options) -> Result<String> {
    let manifest = read_manifest(&archive(options)?)?;
    if options.json {
        return serde_json::to_string_pretty(&manifest)
            .map_err(|e| Error::File(format!("manifest: {e}")));
    }
    let mut lines = vec![format!(
        "Manifest • {} • {} • server {} • {} • {}\nObsah SQL neověřen; použijte verify.",
        safe_text(&manifest.profile),
        safe_text(&manifest.created_utc),
        safe_text(&manifest.server_version),
        if manifest.encrypted {
            "šifrováno"
        } else {
            "bez šifrování"
        },
        if manifest.consistent {
            "konzistentní snímek"
        } else {
            "nekonzistentní snímek"
        }
    )];
    for db in &manifest.databases {
        lines.push(format!(
            "{}: {} tabulek, {} řádků, {} SQL, {} / {}\n  {}  SHA-256 {}",
            safe_text(&db.name),
            db.tables,
            db.rows,
            human_bytes(db.bytes),
            db.charset,
            db.collation,
            safe_text(&db.file),
            db.sha256
        ));
    }
    lines.extend(manifest.restore_warnings());
    Ok(lines.join("\n"))
}
fn verify(options: &Options) -> Result<String> {
    let job = start_job(
        JobSpec::Verify {
            path: archive(options)?,
            encryption: options.encryption()?,
        },
        None,
    )?;
    wait(&job)
}
fn list(options: &Options) -> Result<String> {
    let dir = options.dir();
    let files = try_list_backups(&dir)?;
    if files.is_empty() {
        return Ok(format!("V {} nejsou žádné zálohy.", dir.display()));
    }
    let mut lines = Vec::new();
    for file in files {
        lines.push(match &file.manifest {
            Ok(m) => format!(
                "{}  {}  {}  {}{}",
                safe_text(&file.name()),
                human_bytes(file.bytes),
                safe_text(&m.created_utc),
                m.databases
                    .iter()
                    .map(|d| safe_text(&d.name))
                    .collect::<Vec<_>>()
                    .join(","),
                if m.encrypted { "  [šifrováno]" } else { "" }
            ),
            Err(error) => format!(
                "{}  {}  nečitelná: {error}",
                safe_text(&file.name()),
                human_bytes(file.bytes)
            ),
        });
    }
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }
    #[test]
    fn subcommands_are_recognized_and_passwords_never_come_from_arguments() {
        assert_eq!(run(&args(&["--demo"])), None);
        assert_eq!(run(&[]), None);
        assert_eq!(run(&args(&["backup", "--password", "x"])), Some(2));
        assert_eq!(run(&args(&["backup", "--keep", "0"])), Some(2));
        assert_eq!(run(&args(&["verify"])), Some(2));
        let parsed =
            Options::parse("backup", &args(&["--databases", "a, b,", "--keep", "3"])).unwrap();
        assert_eq!(parsed.databases, ["a", "b"]);
        assert_eq!(parsed.keep, Some(3));
        assert!(parsed.positional.is_empty());
    }
    #[test]
    #[cfg(unix)]
    fn password_files_must_be_private() {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!("harbor-secret-{}", std::process::id()));
        std::fs::write(&path, "tajné\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(read_secret_file(&path).is_err());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(read_secret_file(&path).unwrap().0.as_str(), "tajné");
        std::fs::write(&path, "\n").unwrap();
        assert!(read_secret_file(&path).is_err());
        std::fs::remove_file(path).unwrap();
    }
}
