//! Fixed system tools only. User input is JSON on stdin, never PowerShell source.
use crate::{Error, Result};
use std::{
    io::Write,
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::PathBuf,
    process::{Command, Stdio},
};
use windows_sys::Win32::System::{
    SystemInformation::GetSystemDirectoryW, Threading::CREATE_NO_WINDOW,
};

pub(crate) fn system_dir() -> Result<PathBuf> {
    let mut buffer = [0; 32768];
    // SAFETY: buffer is writable and its capacity is provided in wide characters.
    let n = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if n == 0 || n >= buffer.len() {
        return Err(Error::File(
            "Nelze zjistit systémový adresář Windows.".into(),
        ));
    }
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..n])))
}

pub(crate) fn powershell<T: serde::de::DeserializeOwned>(
    script: &'static str,
    data: serde_json::Value,
) -> Result<T> {
    let script = format!(
        r#"
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
[Console]::InputEncoding=[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
try {{
  $r=ConvertFrom-Json -InputObject ([Console]::In.ReadToEnd())
  $result = & {{
    {script}
  }}
  [Console]::Out.Write((ConvertTo-Json -InputObject $result -Depth 6 -Compress))
}} catch {{
  [Console]::Error.WriteLine($_.Exception.Message)
  exit 1
}}"#
    );
    let fail = |e: std::io::Error| Error::Unsupported(format!("Windows PowerShell: {e}"));
    let mut child = Command::new(system_dir()?.join(r"WindowsPowerShell\v1.0\powershell.exe"))
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(fail)?;
    let sent = child
        .stdin
        .take()
        .expect("piped")
        .write_all(data.to_string().as_bytes());
    let out = child.wait_with_output().map_err(fail)?;
    if !out.status.success() {
        return Err(Error::Unsupported(format!(
            "Windows: {}",
            crate::safe_text(String::from_utf8_lossy(&out.stderr).trim())
        )));
    }
    sent.map_err(fail)?;
    serde_json::from_slice(&out.stdout)
        .map_err(|e| Error::Unsupported(format!("Neplatná odpověď Windows: {e}")))
}
