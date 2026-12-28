use super::*;
use crate::{win::powershell, ConfigStore};
use serde_json::json;
use sha2::{Digest, Sha256};
const TASKS: &str = include_str!("tasks.ps1");

fn task_name(id: &str) -> String {
    let digest = format!("{:x}", Sha256::digest(id.as_bytes()));
    format!("harbor-backup-{digest:.32}")
}
fn time(value: &str) -> Result<&str> {
    let s = value.trim();
    if let Some((h, m)) = s.split_once(':') {
        if h.len() == 2
            && m.len() == 2
            && h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit())
            && h < "24"
            && m < "60"
        {
            return Ok(s);
        }
    }
    Err(Error::Validation(
        "Zadejte denní čas jako HH:MM (např. 02:30).".into(),
    ))
}
// Task Scheduler expands environment variables. Reject expansion as well as
// embedded quotes and preserve a trailing backslash inside double quotes.
fn quote(s: &str) -> Result<String> {
    if s.contains(['"', '%']) || s.chars().any(char::is_control) {
        return Err(Error::Validation(
            "Plán nesmí obsahovat uvozovky, % ani řídicí znaky.".into(),
        ));
    }
    Ok(format!("\"{s}{}\"", &s[s.trim_end_matches('\\').len()..]))
}
fn render(s: &Schedule, binary: &Path, pin: Option<String>) -> Result<(String, String)> {
    let args = arguments(s, binary, pin)?;
    quote(&args[0])?;
    let command = args[1..]
        .iter()
        .map(|a| quote(a))
        .collect::<Result<Vec<_>>>()?
        .join(" ");
    if command.encode_utf16().count() > 30000 {
        return Err(Error::Validation("Příkaz je příliš dlouhý.".into()));
    }
    Ok((command, time(&s.calendar)?.into()))
}
pub fn render_units(s: &Schedule, binary: &Path) -> Result<(String, String)> {
    let settings = ConfigStore::standard()?.load()?;
    let pin = settings
        .profile(&s.profile_id)
        .map(|_| profile_pin(s, &settings))
        .transpose()?;
    let (args, at) = render(s, binary, pin)?;
    Ok((
        format!("Program: \"{}\" {args}", binary.display()),
        format!("Denně v {at} po přihlášení uživatele. Při zmeškání se spustí dodatečně."),
    ))
}
pub fn install(s: &Schedule, binary: &Path) -> Result<String> {
    let pin = profile_pin(s, &ConfigStore::standard()?.load()?)?;
    let (args, at) = render(s, binary, Some(pin))?;
    validate_secrets(s)?;
    if !binary.is_file() {
        return Err(Error::File("Program pro zálohování chybí.".into()));
    }
    let name = task_name(&s.profile_id);
    powershell::<bool>(
        TASKS,
        json!({"op":"install","name":name,"time":at,"binary":binary,
        "arguments":args,"description":format!("Harbor – {}",safe_text(&s.profile_name))}),
    )?;
    Ok(format!(
        "Plán {name} uložen. Záloha poběží denně v {at} pod přihlášeným uživatelem."
    ))
}
pub fn try_list() -> Result<Vec<InstalledSchedule>> {
    powershell(TASKS, json!({"op":"list"}))
}
/// Only offer a task owned by this user and tied to the exact old profile.
pub fn previous_task(id: &str) -> Result<Option<String>> {
    let name = task_name(id);
    Ok(try_list()?
        .into_iter()
        .find(|t| t.name == name)
        .map(|t| t.name))
}

fn missing_profile(name: &str, settings: &Settings) -> bool {
    !settings.profiles.iter().any(|p| task_name(&p.id) == name)
}

impl InstalledSchedule {
    pub fn label(&self, settings: &Settings) -> String {
        let state = match self.last_result {
            0 => "poslední běh úspěšný (0)".to_owned(),
            0x41303 => "zatím nespuštěno (0x41303)".to_owned(),
            result => format!("poslední výsledek 0x{result:08X}"),
        };
        let orphan = if missing_profile(&self.name, settings) {
            " • profil chybí"
        } else {
            ""
        };
        format!("{}{orphan} • {state}", safe_text(&self.description))
    }
}

pub fn removal_prompt(name: &str, settings: &Settings) -> String {
    let warning = if missing_profile(name, settings) {
        "Původní profil už neexistuje. Tento plán by při dalším spuštění selhal. Pro nové přihlášení vytvořte nový plán. "
    } else {
        ""
    };
    format!(
        "{warning}Odebrat úlohu {} z Plánovače? Zálohy zůstanou.",
        safe_text(name)
    )
}

pub fn remove(name: &str) -> Result<()> {
    if !name
        .strip_prefix("harbor-backup-")
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(Error::Validation("Neplatný název plánu.".into()));
    }
    powershell::<bool>(TASKS, json!({"op":"remove","name":name})).map(|_| ())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_calendar_and_quoting() {
        assert_eq!(time("23:59").unwrap(), "23:59");
        for bad in ["24:00", "00:60", "+1:20", "daily", "2:00"] {
            assert!(time(bad).is_err());
        }
        assert_eq!(quote(r"C:\My DB\").unwrap(), r#""C:\My DB\\""#);
        assert!(quote("%TEMP%").is_err());
        assert!(quote("a\"b").is_err());
        assert!(remove(r"\Other").is_err());
        assert_eq!(task_name("id").len(), 46);
    }
    #[test]
    fn task_results_and_login_changes_are_visible() {
        let mut settings = Settings::default();
        let mut profile = crate::Profile {
            id: "original".into(),
            name: "Prod".into(),
            remember_password: true,
            ..Default::default()
        };
        settings.profiles.push(profile.clone());
        let mut task = InstalledSchedule {
            name: task_name("original"),
            description: "Prod".into(),
            calendar: "02:17".into(),
            active: Some(true),
            last_result: 0x41303,
        };
        assert!(task.label(&settings).contains("zatím nespuštěno"));
        assert!(!task.label(&settings).contains("profil chybí"));
        profile.user = "changed".into();
        let new_id = settings.upsert_profile(profile).unwrap();
        assert_ne!(task.name, task_name(&new_id));
        task.last_result = -1;
        assert!(task.label(&settings).contains("profil chybí"));
        assert!(task.label(&settings).contains("0xFFFFFFFF"));
        assert!(removal_prompt(&task.name, &settings).contains("dalším spuštění selhal"));
    }
    #[test]
    #[ignore = "Registers and removes one disposable non-elevated task for the current user"]
    fn windows_task_roundtrip() {
        let id = crate::new_profile_id();
        let name = task_name(&id);
        let data = json!({"op":"install","name":name,"time":"02:17","binary":current_binary().unwrap(),"arguments":"--version","description":"Harbor – zkouška"});
        powershell::<bool>(TASKS, data.clone()).unwrap();
        let updated = powershell::<bool>(TASKS, data);
        let all = try_list();
        let previous = previous_task(&id);
        remove(&name).unwrap();
        assert_eq!(previous.unwrap(), Some(name.clone()));
        assert!(previous_task(&id).unwrap().is_none());
        updated.unwrap();
        assert!(all.unwrap().iter().any(|s| s.name == name
            && s.last_result == 0x41303
            && s.calendar == "02:17"
            && s.description == "Harbor – zkouška"));
        assert!(!try_list().unwrap().iter().any(|s| s.name == name));
    }
}
