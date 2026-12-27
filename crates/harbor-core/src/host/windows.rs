use super::*;
use crate::win::powershell;
use serde_json::json;
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    os::windows::fs::MetadataExt,
    path::{Component, Path, Prefix},
};

const SCRIPT: &str = include_str!("service.ps1");
pub(super) fn local_path(value: &str) -> Result<&Path> {
    let p = Path::new(value);
    if !matches!(p.components().next(),Some(Component::Prefix(d)) if matches!(d.kind(),Prefix::Disk(_)))
        || !p.is_absolute()
        || p.components().any(|c| c == Component::ParentDir)
        || value.chars().any(char::is_control)
        || value[2..].contains(':')
    {
        return Err(Error::Validation(
            "Zadejte absolutní místní cestu s písmenem jednotky.".into(),
        ));
    }
    Ok(p)
}
fn disk(datadir: &str) -> Option<Disk> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    local_path(datadir).ok()?;
    let mount = format!("{}\\", &datadir[..2]);
    let wide: Vec<_> = mount.encode_utf16().chain([0]).collect();
    let (mut avail, mut total, mut free) = (0, 0, 0);
    // SAFETY: NUL terminated drive root and three writable u64 outputs.
    if unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut free) } == 0 {
        return None;
    }
    Some(Disk {
        mount,
        total_kib: total / 1024,
        used_kib: total.saturating_sub(free) / 1024,
        available_kib: avail / 1024,
    })
}
pub(super) fn status(name: &str, datadir: &str) -> Result<ServiceStatus> {
    #[derive(Deserialize)]
    struct Info {
        description: String,
        state: String,
        pid: u64,
        enabled: String,
        since: String,
    }
    let info: Info = powershell(SCRIPT, json!({"name":name,"op":"status"}))?;
    let (active, sub) = match info.state.as_str() {
        "Running" => ("active", "running"),
        "Stopped" => ("inactive", "dead"),
        "StopPending" => ("deactivating", "stopping"),
        other => ("transition", other),
    };
    Ok(ServiceStatus {
        unit: name.into(),
        description: info.description,
        load: "loaded".into(),
        active: active.into(),
        sub: sub.into(),
        pid: info.pid,
        enabled: info.enabled,
        since: info.since,
        disk: disk(datadir),
    })
}
pub(super) fn control(name: &str, action: ServiceAction) -> Result<String> {
    powershell::<bool>(SCRIPT, json!({"name":name,"op":action.verb()}))?;
    Ok(format!("Služba {name}: {} provedeno.", action.label()))
}
fn file_error(e: std::io::Error) -> Error {
    Error::File(e.to_string())
}
fn regular(p: &Path) -> Result<bool> {
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    match p.symlink_metadata() {
        Ok(m) if m.is_file() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 => Ok(true),
        Ok(_) => Err(Error::Validation(
            "Vyžadován běžný soubor bez přesměrování.".into(),
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(file_error(e)),
    }
}
pub(super) fn tail(file: &str) -> Result<String> {
    let p = local_path(file)?;
    if !matches!(
        p.extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("log" | "err" | "slow")
    ) || !regular(p)?
    {
        return Err(Error::Validation(
            "Zkontrolujte cestu k souboru protokolu MariaDB (.log, .err, .slow).".into(),
        ));
    }
    let mut f = fs::File::open(p).map_err(file_error)?;
    let len = f.metadata().map_err(file_error)?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(30_000_000)))
        .map_err(file_error)?;
    let mut bytes = Vec::new();
    f.take(30_000_000)
        .read_to_end(&mut bytes)
        .map_err(file_error)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
pub(super) fn logs(name: &str, source: &LogSource, lines: u32) -> Result<Vec<String>> {
    let n = lines.clamp(10, 5000);
    match source {
        LogSource::Journal => powershell(SCRIPT, json!({"op":"events","name":name,"count":n})),
        LogSource::File(file) => {
            let mut rows: Vec<_> = tail(file)?
                .lines()
                .rev()
                .take(n as usize)
                .map(str::to_owned)
                .collect();
            rows.reverse();
            Ok(rows)
        }
    }
}
pub(super) fn config(dir: &str) -> Result<HarborConfig> {
    if dir.is_empty() {
        return Ok(HarborConfig {
            path: "Nastavte adresář !includedir z my.ini v profilu.".into(),
            ..Default::default()
        });
    }
    let file = local_path(dir)?.join(HARBOR_CONFIG_FILE);
    let exists = regular(&file)?;
    let raw = if exists {
        fs::read_to_string(&file).map_err(file_error)?
    } else {
        String::new()
    };
    Ok(HarborConfig {
        entries: parse_config(&raw),
        raw,
        exists,
        path: file.display().to_string(),
    })
}
pub(super) fn write(
    dir: &str,
    entries: &[(String, String)],
    profile: &str,
) -> Result<HarborConfig> {
    let folder = local_path(dir)?;
    let current = config(dir)?;
    let text = render_config(entries, profile)?;
    let id = crate::new_profile_id();
    let tmp = folder.join(format!(".harbor-{id}.tmp"));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(file_error)?;
    let save = || -> std::io::Result<()> {
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        if current.exists {
            let backup = folder.join(format!(
                "{HARBOR_CONFIG_FILE}.harbor-{}-{id}.bak",
                compact_stamp()
            ));
            let mut copy = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(backup)?;
            copy.write_all(current.raw.as_bytes())?;
            copy.sync_all()?;
        }
        fs::rename(&tmp, &current.path)
    };
    if let Err(e) = save() {
        let _ = fs::remove_file(tmp);
        return Err(file_error(e));
    }
    config(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Simulate each minute instantly. Never touch the Windows service manager.
    const SIMULATED: &str = concat!(
        r#"
Add-Type -AssemblyName System.ServiceProcess
function Get-Service {
    $mock = [pscustomobject]@{Status=$r.state; waits=0}
    $mock | Add-Member ScriptMethod Stop {
        if ($r.denied) { throw [UnauthorizedAccessException]::new() }
        if ($this.Status -ne 'Running') { throw 'duplicate stop' }
        $this.Status = 'StopPending'
    }
    $mock | Add-Member ScriptMethod Start {
        if ($this.Status -ne 'Stopped') { throw 'premature start' }
        $this.Status = 'StartPending'
    }
    $mock | Add-Member ScriptMethod Refresh {}
    $mock | Add-Member ScriptMethod WaitForStatus {
        param($target, $timeout)
        if ($target -eq 'Stopped' -and ++$this.waits -le $r.slow) {
            throw [System.ServiceProcess.TimeoutException]::new()
        }
        if ($target -eq 'Running' -and $this.Status -ne 'StartPending') { throw 'missing start' }
        $this.Status = $target
    }
    $script:observed = $mock
    return $mock
}
$result = & {
"#,
        include_str!("service.ps1"),
        r#"
}
return ($result -and $script:observed.Status -eq 'Running' -and $script:observed.waits -gt $r.slow)
"#
    );

    #[test]
    fn windows_service_restart_waits_for_stop_and_reports_real_cause() {
        let run = |state: &str, slow: u32, denied: bool| {
            powershell::<bool>(
                SIMULATED,
                json!({"op":"restart","name":"Mock","state":state,"slow":slow,"denied":denied}),
            )
        };
        assert!(run("Running", 2, false).unwrap());
        assert!(run("StopPending", 1, false).unwrap());
        let error = run("Running", 15, false).unwrap_err().to_string();
        assert!(
            error.contains("StopPending")
                && error.contains("ručně")
                && !error.contains("oprávnění"),
            "{error}"
        );
        let denied = run("Running", 0, true).unwrap_err().to_string();
        assert!(denied.contains("oprávnění"), "{denied}");
    }
}
