//! Scheduled backups for the current desktop user.
use crate::{backup, cli, identifier, safe_text, Error, Result, Settings};
use std::path::Path;
use std::path::PathBuf;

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
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct InstalledSchedule {
    /// Unit name without suffix ("harbor-backup-prod").
    pub name: String,
    pub description: String,
    pub calendar: String,
    /// `systemctl --user is-active` of the timer; None when it cannot be asked.
    pub active: Option<bool>,
    #[cfg(windows)]
    pub last_result: i32,
}
#[cfg(unix)]
impl InstalledSchedule {
    pub fn label(&self, _: &Settings) -> String {
        safe_text(&self.description)
    }
}
#[cfg(unix)]
pub fn removal_prompt(name: &str, _: &Settings) -> String {
    format!(
        "Odebrat plán {}? Časovač se zastaví a zálohy zůstanou.",
        safe_text(name)
    )
}
pub fn current_binary() -> Result<PathBuf> {
    std::env::current_exe().map_err(|e| Error::File(format!("cesta k programu: {e}")))
}

#[cfg(unix)]
mod systemd;
#[cfg(unix)]
pub use systemd::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

pub const DEFAULT_TIME: &str = if cfg!(windows) {
    "02:30"
} else {
    "*-*-* 02:30"
};
pub const TIME_LABEL: &str = if cfg!(windows) {
    "Denně v místním čase (HH:MM)"
} else {
    "Kdy (daily, *-*-* 02:30, Mon..Fri 22:00)"
};
pub const PASSWORD_LABEL: &str = if cfg!(windows) {
    "Soubor s heslem serveru (prázdné = uložený účet)"
} else {
    "Soubor s heslem serveru (chmod 600, prázdné = bez hesla)"
};

fn arguments(schedule: &Schedule, binary: &Path, pin: Option<String>) -> Result<Vec<String>> {
    if schedule.profile_id.trim().is_empty() || schedule.profile_id.starts_with("--") {
        return Err(Error::Validation(
            "Plán potřebuje uložený profil (uložte ho v Připojení).".into(),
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
    Ok(args)
}
fn profile_pin(schedule: &Schedule, settings: &Settings) -> Result<String> {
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
    backup::profile_pin(saved)
}
fn validate_secrets(schedule: &Schedule) -> Result<()> {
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
    Ok(())
}
