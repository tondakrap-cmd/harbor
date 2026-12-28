use crate::{new_profile_id, Error, Profile, Result};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
};

impl Profile {
    /// A keyring entry belongs to a particular login and transport policy.
    pub(crate) fn same_login(&self, saved: &Profile) -> bool {
        self.transport == saved.transport
            && self.user == saved.user
            && self.tls == saved.tls
            && self.ca == saved.ca
    }
    /// A draft with the same id can still point at a different server. Unknown
    /// fields from other clients are preserved on save, not connection inputs.
    pub fn matches_saved_connection(&self, saved: &Profile) -> bool {
        !self.id.is_empty()
            && self.id == saved.id
            && self.name == saved.name
            && self.same_login(saved)
            && self.read_only == saved.read_only
            && self.remember_password == saved.remember_password
            && self.host == saved.host
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub profiles: Vec<Profile>,
    pub desktop_theme: String,
    pub tui_theme: String,
    pub refresh_seconds: u64,
    pub terminal_colors: String,
    pub ascii: bool,
    /// Directory for backups; empty = the default (~/.local/share/harbor/backups).
    pub backup_dir: String,
    /// Ids of deleted profiles whose stored password could not be removed from the
    /// secret service (locked or unavailable, e.g. over SSH); removal is retried on request.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pending_password_removals: Vec<String>,
    /// Keys written by a newer Harbor version (desktop and TUI packages can differ);
    /// kept on read-modify-write instead of being dropped.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
            desktop_theme: "original".into(),
            tui_theme: "turbo_classic".into(),
            refresh_seconds: 5,
            terminal_colors: "auto".into(),
            ascii: false,
            backup_dir: String::new(),
            pending_password_removals: Vec::new(),
            extra: serde_json::Map::new(),
        }
    }
}
impl Settings {
    /// Profiles saved before ids existed get a deterministic id, so repeated loads agree
    /// until the next write persists it.
    fn normalize(&mut self) {
        let mut seen = std::collections::HashSet::new();
        for profile in &mut self.profiles {
            if profile.id.is_empty() || seen.contains(&profile.id) {
                let base = format!("legacy:{}", profile.name);
                let mut candidate = base.clone();
                let mut n = 2;
                while seen.contains(&candidate) {
                    candidate = format!("{base}#{n}");
                    n += 1;
                }
                profile.id = candidate;
            }
            seen.insert(profile.id.clone());
        }
    }
    /// The configured backup directory or the default one.
    pub fn backup_dir(&self) -> std::path::PathBuf {
        if self.backup_dir.trim().is_empty() {
            crate::default_backup_dir()
        } else {
            std::path::PathBuf::from(self.backup_dir.trim())
        }
    }
    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }
    /// Inserts a new profile (empty id) or replaces the one with the same id.
    /// A name used by a different profile is rejected instead of silently replacing it.
    pub fn upsert_profile(&mut self, mut profile: Profile) -> Result<String> {
        profile.validate()?;
        let name = profile.name.trim().to_lowercase();
        if self
            .profiles
            .iter()
            .any(|p| p.id != profile.id && p.name.trim().to_lowercase() == name)
        {
            return Err(Error::Validation(
                "Profil s tímto názvem už existuje; zvolte jiný název.".into(),
            ));
        }
        let previous = profile.id.clone();
        let changed_login = self
            .profile(&previous)
            .is_some_and(|old| old.remember_password && !old.same_login(&profile));
        if !previous.is_empty() && self.profile(&previous).is_none() {
            return Err(Error::Validation(
                "Profil byl mezitím odstraněn. Načtěte profily znovu.".into(),
            ));
        }
        if changed_login && profile.remember_password {
            // Keep the old credential isolated even if the keyring is locked.
            self.pending_password_removals.push(previous.clone());
        }
        if previous.is_empty() || changed_login {
            profile.id = new_profile_id();
            // Never reuse the id of a password still waiting for removal.
            while self.profile(&profile.id).is_some()
                || self.pending_password_removals.contains(&profile.id)
            {
                profile.id = new_profile_id();
            }
        }
        let id = profile.id.clone();
        match self.profiles.iter_mut().find(|p| p.id == previous) {
            Some(existing) => {
                // Forms only know the fields of this version; keep newer unknown ones.
                for (key, value) in &existing.extra {
                    profile
                        .extra
                        .entry(key.clone())
                        .or_insert_with(|| value.clone());
                }
                *existing = profile;
            }
            None => self.profiles.push(profile),
        }
        Ok(id)
    }
    pub fn remove_profile(&mut self, id: &str) -> Result<Profile> {
        let index = self
            .profiles
            .iter()
            .position(|p| p.id == id)
            .ok_or_else(|| Error::Validation("Profil už v konfiguraci neexistuje.".into()))?;
        Ok(self.profiles.remove(index))
    }
    /// Removes a profile and records its stored password for a later removal when
    /// `password_left` (deleting it from the secret service failed).
    pub fn remove_profile_keeping(&mut self, id: &str, password_left: bool) -> Result<Profile> {
        let profile = self.remove_profile(id)?;
        if password_left && !self.pending_password_removals.iter().any(|p| p == id) {
            self.pending_password_removals.push(id.to_string());
        }
        Ok(profile)
    }
}
#[derive(Clone)]
pub struct ConfigStore {
    directory: PathBuf,
}
impl ConfigStore {
    pub fn standard() -> Result<Self> {
        #[cfg(windows)]
        let root = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or_else(|| Error::Config("APPDATA musí obsahovat absolutní cestu.".into()))?;
        #[cfg(unix)]
        let root = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .ok_or_else(|| Error::Config("HOME ani XDG_CONFIG_HOME nejsou nastavené.".into()))?;
        Ok(Self {
            directory: root.join("harbor"),
        })
    }
    pub fn at(directory: PathBuf) -> Self {
        Self { directory }
    }
    pub fn load(&self) -> Result<Settings> {
        match fs::read(self.directory.join("settings.json")) {
            Ok(data) => serde_json::from_slice::<Settings>(&data)
                .map(|mut settings| {
                    settings.normalize();
                    settings
                })
                .map_err(|_| {
                    Error::Config("settings.json má neplatný formát; nebyl přepsán.".into())
                }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(_) => Err(Error::Config("Nelze číst nastavení.".into())),
        }
    }
    // Lock + read/modify/write avoids one client overwriting another client's theme/profile changes.
    pub fn update(&self, change: impl FnOnce(&mut Settings)) -> Result<Settings> {
        self.try_update(|settings| {
            change(settings);
            Ok(())
        })
        .map(|(settings, ())| settings)
    }
    /// Like `update`, but a failed change leaves the file untouched.
    pub fn try_update<T>(
        &self,
        change: impl FnOnce(&mut Settings) -> Result<T>,
    ) -> Result<(Settings, T)> {
        fs::create_dir_all(&self.directory).map_err(config_io)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.directory.join("settings.lock"))
            .map_err(config_io)?;
        lock.lock_exclusive().map_err(config_io)?;
        let mut settings = self.load()?;
        let value = change(&mut settings)?;
        let path = self
            .directory
            .join(format!("settings-{}.tmp", new_profile_id()));
        let bytes = serde_json::to_vec_pretty(&settings)
            .map_err(|_| Error::Config("Serializace nastavení selhala.".into()))?;
        let mut file = crate::create_private_file(&path).map_err(config_io)?;
        let result = file.write_all(&bytes).and_then(|_| file.sync_all());
        drop(file);
        if let Err(error) =
            result.and_then(|_| fs::rename(&path, self.directory.join("settings.json")))
        {
            let _ = fs::remove_file(&path);
            return Err(config_io(error));
        }
        #[cfg(unix)]
        fs::File::open(&self.directory)
            .and_then(|f| f.sync_all())
            .map_err(config_io)?;
        Ok((settings, value))
    }
}
fn config_io(_: std::io::Error) -> Error {
    Error::Config("Nelze bezpečně uložit konfiguraci.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TlsMode, Transport};

    #[test]
    fn saved_connection_requires_identity_endpoint_and_safety_settings() {
        let mut saved = Profile::default();
        assert!(!saved.matches_saved_connection(&saved));
        saved.id = "saved".into();
        let mut form = saved.clone();
        saved.extra.insert("future".into(), true.into());
        assert!(form.matches_saved_connection(&saved));
        let changes: [fn(&mut Profile); 9] = [
            |p| p.id.push('2'),
            |p| p.name.push('2'),
            |p| {
                p.transport = Transport::Unix {
                    path: "/changed".into(),
                }
            },
            |p| p.user.push('2'),
            |p| p.tls = TlsMode::InsecureTestOnly,
            |p| p.ca = Some("changed.pem".into()),
            |p| p.read_only = true,
            |p| p.remember_password = true,
            |p| p.host.service.push('2'),
        ];
        for change in changes {
            form.clone_from(&saved);
            change(&mut form);
            assert!(!form.matches_saved_connection(&saved));
        }
    }
}
