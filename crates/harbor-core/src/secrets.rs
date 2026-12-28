//! Optional password storage via Secret Service or Windows Credential Manager.
//! When the system keyring is unavailable, ask for the password again.
use crate::*;

const SERVICE: &str = "harbor";

fn entry(profile_id: &str) -> Result<keyring::Entry> {
    if profile_id.is_empty() {
        return Err(Error::Validation(
            "Heslo lze zapamatovat jen pro uložený profil.".into(),
        ));
    }
    keyring::Entry::new(SERVICE, &format!("profil {profile_id}")).map_err(unavailable)
}
fn unavailable(error: keyring::Error) -> Error {
    Error::Unsupported(format!(
        "systémové úložiště hesel není dostupné ({}); heslo zadejte ručně",
        safe_text(&error.to_string())
    ))
}
/// Stores (or replaces) the password of a saved profile.
pub fn store_password(profile_id: &str, password: &Secret) -> Result<()> {
    if password.0.is_empty() {
        return Ok(());
    }
    entry(profile_id)?
        .set_password(&password.0)
        .map_err(unavailable)
}
/// The stored password, or None when nothing is stored for the profile.
pub fn load_password(profile_id: &str) -> Result<Option<Secret>> {
    match entry(profile_id)?.get_password() {
        Ok(password) => Ok(Some(Secret::new(password))),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(unavailable(error)),
    }
}
/// Removes a stored password; succeeds when there was none.
pub fn delete_password(profile_id: &str) -> Result<()> {
    match entry(profile_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(unavailable(error)),
    }
}
/// Retries removing passwords of deleted profiles (`Settings::pending_password_removals`).
/// Returns the ids that are now gone and the error that stopped it (a locked or missing
/// secret service would fail, and ask to be unlocked, for every remaining id).
pub fn retry_removals(ids: &[String]) -> (Vec<String>, Option<Error>) {
    let mut done = Vec::new();
    for id in ids {
        if let Err(error) = delete_password(id) {
            return (done, Some(error));
        }
        done.push(id.clone());
    }
    (done, None)
}
fn require_saved_login(profile: &Profile, settings: &Settings) -> Result<()> {
    if !settings
        .profile(&profile.id)
        .is_some_and(|saved| saved.remember_password && profile.same_login(saved))
    {
        return Err(Error::Validation(
            "Připojení se liší od uloženého profilu. Zadejte heslo ručně nebo profil nejprve uložte.".into(),
        ));
    }
    Ok(())
}

pub(crate) fn remember_login(profile: &Profile, password: &Secret) -> Result<()> {
    require_saved_login(profile, &ConfigStore::standard()?.load()?)?;
    store_password(&profile.id, password)
}

/// The password to use for a profile: the typed one, else the stored one when the
/// profile remembers it.
pub fn password_for(profile: &Profile, typed: Secret) -> Result<Secret> {
    if !typed.0.is_empty() || !profile.remember_password || profile.id.is_empty() {
        return Ok(typed);
    }
    require_saved_login(profile, &ConfigStore::standard()?.load()?)?;
    Ok(load_password(&profile.id)?.unwrap_or(typed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_follow_renames_but_never_a_different_login() {
        let mut settings = Settings::default();
        let id = settings
            .upsert_profile(Profile {
                remember_password: true,
                ..Default::default()
            })
            .unwrap();
        let mut profile = settings.profile(&id).unwrap().clone();
        profile.name = "Jiný název".into();
        require_saved_login(&profile, &settings).unwrap();
        assert_eq!(settings.upsert_profile(profile.clone()).unwrap(), id);
        for change in [
            |p: &mut Profile| p.user.push('x'),
            |p: &mut Profile| p.tls = TlsMode::InsecureTestOnly,
            |p: &mut Profile| p.ca = Some("new.pem".into()),
            |p: &mut Profile| {
                p.transport = Transport::Tcp {
                    host: "db2".into(),
                    port: 3306,
                }
            },
        ] {
            let mut copy = settings.clone();
            let mut draft = profile.clone();
            change(&mut draft);
            assert!(require_saved_login(&draft, &copy).is_err());
            let next = copy.upsert_profile(draft).unwrap();
            assert_ne!(next, id);
            assert_eq!(copy.profiles.len(), 1);
            assert_eq!(copy.pending_password_removals, [id.clone()]);
            assert!(require_saved_login(&profile, &copy).is_err());
            assert!(copy.upsert_profile(profile.clone()).is_err());
        }
    }
}
