//! Compare the running Harbor with the latest GitHub Release and install a matching
//! package only after the user confirms. Version comparison and release selection do
//! not need the network; the lookup is a trait so tests can supply a double.
use crate::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    net::{TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    sync::{
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    thread,
    time::Duration,
};
#[cfg(unix)]
use std::{
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    process::Command,
};

const REPO_RELEASES: &str = "https://api.github.com/repos/tondakrap-cmd/harbor/releases";
const USER_AGENT: &str = concat!("harbor/", env!("CARGO_PKG_VERSION"));
const MAX_JSON: usize = 2 << 20;
const MAX_PACKAGE: usize = 64 << 20;
const HTTP_TIMEOUT: Duration = Duration::from_secs(20);

/// Which Harbor binary is asking for an update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    Desktop,
    Tui,
}
impl Product {
    pub fn package_prefix(self) -> &'static str {
        match self {
            Self::Desktop => "harbor",
            Self::Tui => "harbor-tui",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Tui => "TUI",
        }
    }
}

/// Package format of the current operating system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageKind {
    Deb,
    Rpm,
    Msi,
}
impl PackageKind {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Deb => ".deb",
            Self::Rpm => ".rpm",
            Self::Msi => ".msi",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Deb => "DEB",
            Self::Rpm => "RPM",
            Self::Msi => "MSI",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub version: String,
    pub draft: bool,
    pub assets: Vec<ReleaseAsset>,
}

/// Looks up published releases. Production uses GitHub; tests use a double.
pub trait ReleaseLookup: Send + Sync {
    fn latest_non_draft(&self) -> Result<Option<Release>>;
    fn download(&self, url: &str, limit: usize) -> Result<Vec<u8>>;
}

/// GitHub Releases of tondakrap-cmd/harbor. Drafts are skipped.
#[derive(Clone, Debug, Default)]
pub struct GithubReleaseLookup;

impl ReleaseLookup for GithubReleaseLookup {
    fn latest_non_draft(&self) -> Result<Option<Release>> {
        let body = https_get(REPO_RELEASES, MAX_JSON)?;
        let releases = parse_releases_json(&body)?;
        Ok(releases.into_iter().find(|release| !release.draft))
    }
    fn download(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        https_get(url, limit)
    }
}

/// Test double: returns a prepared release and optional download payloads.
#[derive(Clone, Debug, Default)]
pub struct StaticReleaseLookup {
    pub latest: Option<Release>,
    pub error: Option<String>,
    pub downloads: Vec<(String, Vec<u8>)>,
}
impl ReleaseLookup for StaticReleaseLookup {
    fn latest_non_draft(&self) -> Result<Option<Release>> {
        if let Some(error) = &self.error {
            return Err(Error::Job(error.clone()));
        }
        Ok(self.latest.clone().filter(|release| !release.draft))
    }
    fn download(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        let bytes = self
            .downloads
            .iter()
            .find(|(candidate, _)| candidate == url)
            .map(|(_, bytes)| bytes.clone())
            .ok_or_else(|| Error::Job(format!("Testovací stažení nemá obsah pro {url}.")))?;
        if bytes.len() > limit {
            return Err(Error::Job("Stažený soubor je příliš velký.".into()));
        }
        Ok(bytes)
    }
}

/// Outcome of comparing the running version with the latest non-draft release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateDecision {
    UpToDate { running: String, latest: String },
    Newer(UpdateOffer),
    NoRelease { running: String },
}

/// A newer release the user may install. `package` is absent when this OS has no asset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateOffer {
    pub running: String,
    pub latest: String,
    pub tag: String,
    pub product: Product,
    pub kind: Option<PackageKind>,
    pub package: Option<ReleaseAsset>,
    pub checksums: Option<ReleaseAsset>,
}
impl UpdateOffer {
    pub fn summary(&self) -> String {
        match (&self.package, self.kind) {
            (_, Some(PackageKind::Msi)) if !self.can_install() => format!(
                "Je dostupná verze {}. Chybí instalační balíček Windows x64 nebo jeho SHA256SUMS.",
                self.latest
            ),
            (Some(package), Some(kind)) => format!(
                "Je dostupná verze {}. Běží {}. Lze nainstalovat balíček {} ({}).",
                self.latest,
                self.running,
                package.name,
                kind.label()
            ),
            _ if cfg!(windows) && self.kind.is_none() => format!(
                "Je dostupná verze {}. Běží {}. Stáhněte ZIP pro Windows z https://github.com/tondakrap-cmd/harbor/releases",
                self.latest, self.running
            ),
            _ => format!(
                "Je dostupná verze {}. Běží {}. Pro tento systém není k dispozici balíček DEB ani RPM.",
                self.latest, self.running
            ),
        }
    }
    pub fn can_install(&self) -> bool {
        self.package.is_some() && (self.kind != Some(PackageKind::Msi) || self.checksums.is_some())
    }
}

/// Compare dotted versions such as `0.6.1` and `v0.7.0`. A leading `v` is ignored.
pub fn compare_versions(left: &str, right: &str) -> Result<std::cmp::Ordering> {
    Ok(parse_version(left)?.cmp(&parse_version(right)?))
}

fn parse_version(value: &str) -> Result<Vec<u64>> {
    let trimmed = value.trim().trim_start_matches(['v', 'V']);
    if trimmed.is_empty() {
        return Err(Error::Validation("Verze je prázdná.".into()));
    }
    let mut parts = Vec::new();
    for part in trimmed.split('.') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::Validation(format!(
                "Neplatná verze {}.",
                safe_text(value)
            )));
        }
        parts.push(
            part.parse::<u64>()
                .map_err(|_| Error::Validation(format!("Neplatná verze {}.", safe_text(value))))?,
        );
    }
    while parts.last() == Some(&0) && parts.len() > 1 {
        parts.pop();
    }
    Ok(parts)
}

pub fn parse_releases_json(bytes: &[u8]) -> Result<Vec<Release>> {
    let raw: Vec<GithubRelease> = serde_json::from_slice(bytes)
        .map_err(|_| Error::Job("GitHub nevrátil platný seznam vydání.".into()))?;
    let mut releases = Vec::new();
    for item in raw {
        let version = item
            .tag_name
            .trim()
            .trim_start_matches(['v', 'V'])
            .to_string();
        if parse_version(&version).is_err() {
            continue;
        }
        releases.push(Release {
            tag: item.tag_name,
            version,
            draft: item.draft,
            assets: item
                .assets
                .into_iter()
                .map(|asset| ReleaseAsset {
                    name: asset.name,
                    url: asset.browser_download_url,
                    size: asset.size,
                })
                .collect(),
        });
    }
    Ok(releases)
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    draft: bool,
    assets: Vec<GithubAsset>,
}
#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Detect DEB or RPM from os-release, then from `dpkg` / `rpm` on PATH.
pub fn detect_package_kind() -> Option<PackageKind> {
    #[cfg(windows)]
    {
        Some(PackageKind::Msi)
    }
    #[cfg(unix)]
    detect_package_kind_from(
        fs::read_to_string("/etc/os-release").ok().as_deref(),
        command_exists("dpkg"),
        command_exists("rpm"),
    )
}

pub fn detect_package_kind_from(
    os_release: Option<&str>,
    has_dpkg: bool,
    has_rpm: bool,
) -> Option<PackageKind> {
    if let Some(text) = os_release {
        let mut id = String::new();
        let mut like = String::new();
        for line in text.lines() {
            if let Some(value) = line.strip_prefix("ID=") {
                id = unquote(value).to_ascii_lowercase();
            } else if let Some(value) = line.strip_prefix("ID_LIKE=") {
                like = unquote(value).to_ascii_lowercase();
            }
        }
        let tokens: Vec<&str> = std::iter::once(id.as_str())
            .chain(like.split_whitespace())
            .collect();
        if tokens.iter().any(|token| {
            matches!(
                *token,
                "debian" | "ubuntu" | "linuxmint" | "pop" | "raspbian"
            )
        }) {
            return Some(PackageKind::Deb);
        }
        if tokens.iter().any(|token| {
            matches!(
                *token,
                "rhel" | "fedora" | "centos" | "almalinux" | "rocky" | "ol"
            )
        }) {
            return Some(PackageKind::Rpm);
        }
    }
    match (has_dpkg, has_rpm) {
        (true, false) => Some(PackageKind::Deb),
        (false, true) => Some(PackageKind::Rpm),
        (true, true) => Some(PackageKind::Deb),
        (false, false) => None,
    }
}

fn unquote(value: &str) -> String {
    value.trim().trim_matches('"').to_string()
}

fn command_exists(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(name).is_file()))
}

pub fn matching_package(
    release: &Release,
    product: Product,
    kind: PackageKind,
) -> Option<&ReleaseAsset> {
    select_package(release, product, kind).ok().flatten()
}

/// Pick exactly one package for this product, release version and architecture.
pub fn select_package(
    release: &Release,
    product: Product,
    kind: PackageKind,
) -> Result<Option<&ReleaseAsset>> {
    if !cfg!(target_arch = "x86_64") {
        return Ok(None);
    }
    let matches: Vec<&ReleaseAsset> = release
        .assets
        .iter()
        .filter(|asset| package_matches_release(&asset.name, product, kind, &release.version))
        .collect();
    match matches.as_slice() {
        [] => Ok(None),
        [one] => Ok(Some(*one)),
        _ => Err(Error::Job("Výběr balíčku vydání není jednoznačný.".into())),
    }
}

fn package_matches_release(name: &str, product: Product, kind: PackageKind, version: &str) -> bool {
    if name.ends_with(".src.rpm") || name.contains('/') || name.contains('\\') {
        return false;
    }
    let package = product.package_prefix();
    match kind {
        PackageKind::Msi => name == format!("harbor-{version}-windows-x64.msi"),
        PackageKind::Deb => {
            let prefix = format!("{package}_{version}-");
            let Some(rest) = name.strip_prefix(&prefix) else {
                return false;
            };
            let Some(revision) = rest.strip_suffix("_amd64.deb") else {
                return false;
            };
            !revision.is_empty() && revision.bytes().all(|b| b.is_ascii_digit())
        }
        PackageKind::Rpm => {
            let prefix = format!("{package}-{version}-");
            let Some(rest) = name.strip_prefix(&prefix) else {
                return false;
            };
            let Some(revision) = rest.strip_suffix(".el9.x86_64.rpm") else {
                return false;
            };
            !revision.is_empty() && revision.bytes().all(|b| b.is_ascii_digit())
        }
    }
}

fn checksums_asset(release: &Release) -> Option<ReleaseAsset> {
    release
        .assets
        .iter()
        .find(|asset| asset.name == "SHA256SUMS")
        .cloned()
}

/// Fetch the latest non-draft release and compare it with `running`.
pub fn check_for_update(
    lookup: &dyn ReleaseLookup,
    running: &str,
    product: Product,
    kind: Option<PackageKind>,
) -> Result<UpdateDecision> {
    parse_version(running)?;
    let Some(release) = lookup.latest_non_draft()? else {
        return Ok(UpdateDecision::NoRelease {
            running: running.into(),
        });
    };
    match compare_versions(&release.version, running)? {
        std::cmp::Ordering::Greater => {
            let package = match kind {
                Some(kind) => select_package(&release, product, kind)?.cloned(),
                None => None,
            };
            let checksums = checksums_asset(&release);
            Ok(UpdateDecision::Newer(UpdateOffer {
                running: running.into(),
                latest: release.version.clone(),
                tag: release.tag,
                product,
                kind,
                package,
                checksums,
            }))
        }
        _ => Ok(UpdateDecision::UpToDate {
            running: running.into(),
            latest: release.version,
        }),
    }
}

/// Installs a staged package. Production uses the system package manager.
pub trait PackageInstaller: Send + Sync {
    fn install(
        &self,
        product: Product,
        kind: PackageKind,
        path: &Path,
        expected_version: &str,
    ) -> Result<()>;
}

/// Inspect package metadata, then hand off to the platform installer.
#[derive(Clone, Debug, Default)]
pub struct SystemInstaller;
impl PackageInstaller for SystemInstaller {
    #[cfg(windows)]
    fn install(&self, _: Product, kind: PackageKind, path: &Path, version: &str) -> Result<()> {
        if kind != PackageKind::Msi {
            return Err(Error::Unsupported(
                "Ve Windows je podporována instalace MSI.".into(),
            ));
        }
        validate_msi(path, version)?;
        // The Windows Installer wizard may need the running client to close. Give
        // it its own private file and never wait for the UI from the update worker.
        let copy = stage_package(
            &format!("harbor-{version}-windows-x64.msi"),
            &fs::read(path).map_err(|e| Error::File(e.to_string()))?,
        )?;
        launch_msi(copy, include_str!("install-msi.ps1"))
    }
    #[cfg(unix)]
    fn install(
        &self,
        product: Product,
        kind: PackageKind,
        path: &Path,
        expected_version: &str,
    ) -> Result<()> {
        inspect_package(kind, product, expected_version, path)?;
        install_package(kind, path)?;
        verify_installed_version(product, expected_version)
    }
}

/// The UI may exit as soon as the wizard opens. A separate process keeps
/// ownership of this exact private copy until Windows Installer exits.
#[cfg(windows)]
fn launch_msi(mut copy: StagedPackage, script: &str) -> Result<()> {
    use std::{
        io::BufRead,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    let fail = |e| Error::Job(format!("Windows Installer: {e}"));
    let mut helper =
        Command::new(crate::win::system_dir()?.join(r"WindowsPowerShell\v1.0\powershell.exe"))
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                script,
            ])
            .env("HARBOR_STAGED_MSI", copy.package())
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(fail)?;
    let mut ack = String::new();
    std::io::BufReader::new(helper.stdout.take().expect("piped"))
        .read_line(&mut ack)
        .map_err(fail)?;
    if ack.trim() != "started" {
        return Err(Error::Job(format!(
            "Windows Installer se nespustil. {}",
            safe_text(ack.trim())
        )));
    }
    copy.handed_off = true;
    Ok(())
}

#[cfg(all(test, windows))]
#[test]
fn windows_msi_handoff_cleans_after_exit_and_on_launch_failure() {
    // Replace only the installer launch. Run the same independent cleanup
    // process and let the Rust owner go away before the simulated wizard exits.
    const SCRIPT: &str = include_str!("install-msi.ps1");
    let start = "$wizard = [Diagnostics.Process]::Start($info)";
    assert!(SCRIPT.contains(start));
    let stage = || stage_package("harbor-0.8.0-windows-x64.msi", b"fixture").unwrap();
    let failed = stage();
    let dir = failed.dir().to_owned();
    assert!(launch_msi(failed, &SCRIPT.replace(start, "throw 'test failure'")).is_err());
    assert!(!dir.exists());

    let copy = stage();
    let path = copy.package().to_owned();
    let mock = SCRIPT.replace(
        start,
        r#"
        $wizard = [pscustomobject]@{}
        $wizard | Add-Member ScriptMethod WaitForExit { Start-Sleep -Milliseconds 750 }
    "#,
    );
    launch_msi(copy, &mock).unwrap();
    assert!(path.exists());
    for _ in 0..100 {
        if !path.parent().unwrap().exists() {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    panic!("MSI directory was not removed");
}

/// Check the Windows Installer database without running installer actions.
#[cfg(windows)]
fn validate_msi(path: &Path, version: &str) -> Result<()> {
    let valid: bool = crate::win::powershell(
        r#"
$msi = New-Object -ComObject WindowsInstaller.Installer
$db = $msi.OpenDatabase($r.path,0)
$view = $db.OpenView('SELECT * FROM Property')
$null = $view.Execute()
$fields = @{}
while ($row = $view.Fetch()) { $fields[$row.StringData(1)] = $row.StringData(2) }
return ($fields.UpgradeCode -eq '{7650EA98-8049-4739-9072-6AB668ECAEA8}' -and $fields.ProductName -eq 'Harbor' -and $fields.ProductVersion -ceq $r.version)
"#,
        serde_json::json!({"path":path,"version":version}),
    )?;
    if valid {
        Ok(())
    } else {
        Err(Error::Job(
            "Metadata MSI neodpovídají vydání Harboru.".into(),
        ))
    }
}
#[cfg(all(test, windows))]
#[test]
#[ignore = "Checks the MSI generated by scripts/package-windows.py without installing it"]
fn windows_msi_metadata() {
    let path = PathBuf::from(std::env::var_os("HARBOR_TEST_MSI").unwrap());
    validate_msi(&path, env!("CARGO_PKG_VERSION")).unwrap();
    assert!(validate_msi(&path, "1.2.3.4").is_err());
}

/// Download the matching package and install it. Call only after the user confirms.
pub fn install_update(lookup: &dyn ReleaseLookup, offer: &UpdateOffer) -> Result<String> {
    install_update_with(lookup, offer, &SystemInstaller)
}

pub fn install_update_with(
    lookup: &dyn ReleaseLookup,
    offer: &UpdateOffer,
    installer: &dyn PackageInstaller,
) -> Result<String> {
    let Some(package) = &offer.package else {
        return Err(Error::Job(
            "Pro tento systém není k dispozici balíček DEB ani RPM.".into(),
        ));
    };
    let Some(kind) = offer.kind else {
        return Err(Error::Job(
            "Pro tento systém není k dispozici balíček DEB ani RPM.".into(),
        ));
    };
    if !package_matches_release(&package.name, offer.product, kind, &offer.latest) {
        return Err(Error::Job(
            "Vybraný balíček neodpovídá vydání ani cílové platformě.".into(),
        ));
    }
    if kind == PackageKind::Msi {
        let base = format!(
            "https://github.com/tondakrap-cmd/harbor/releases/download/{}/",
            offer.tag
        );
        if ![
            offer.latest.clone(),
            format!("v{}", offer.latest),
            format!("V{}", offer.latest),
        ]
        .contains(&offer.tag)
            || package.url != format!("{base}{}", package.name)
            || !offer
                .checksums
                .as_ref()
                .is_some_and(|s| s.name == "SHA256SUMS" && s.url == format!("{base}SHA256SUMS"))
        {
            return Err(Error::Job(
                "MSI vyžaduje balíček a SHA256SUMS ze stejného vydání Harboru.".into(),
            ));
        }
    }
    if package.size > MAX_PACKAGE as u64 {
        return Err(Error::Job("Balíček vydání je příliš velký.".into()));
    }
    let bytes = lookup.download(&package.url, MAX_PACKAGE)?;
    if package.size > 0 && bytes.len() as u64 != package.size {
        return Err(Error::Job(format!(
            "Stažený balíček {} má {} B, vydání uvádí {} B.",
            safe_text(&package.name),
            bytes.len(),
            package.size
        )));
    }
    if let Some(checksums) = &offer.checksums {
        let sums = lookup.download(&checksums.url, MAX_JSON)?;
        verify_checksum(&package.name, &bytes, &sums)?;
    }
    let staged = stage_package(&package.name, &bytes)?;
    let installed = installer.install(offer.product, kind, staged.package(), &offer.latest);
    staged.cleanup();
    installed.map_err(|error| {
        Error::Job(format!(
            "{error} Zkuste aktualizaci znovu, nebo stáhněte balíček z https://github.com/tondakrap-cmd/harbor/releases/tag/{}.",
            safe_text(&offer.tag)
        ))
    })?;
    if kind == PackageKind::Msi {
        return Ok(format!("Spuštěn instalátor Harbor {} pro oba klienty. Zavřete Harbor a dokončete průvodce. Původní přenosný ZIP zůstane beze změny.",offer.latest));
    }
    Ok(format!(
        "Harbor {} je nainstalován. Ukončete aplikaci a spusťte ji znovu.",
        offer.latest
    ))
}

#[cfg(unix)]
fn inspect_package(
    kind: PackageKind,
    product: Product,
    expected_version: &str,
    path: &Path,
) -> Result<()> {
    let expected_name = product.package_prefix();
    match kind {
        PackageKind::Msi => return Err(Error::Unsupported("MSI je určen pro Windows.".into())),
        PackageKind::Deb => {
            let output = Command::new("dpkg-deb")
                .args(["--field"])
                .arg(path)
                .args(["Package", "Version", "Architecture"])
                .env("LC_ALL", "C.UTF-8")
                .output()
                .map_err(|e| Error::Unsupported(format!("nelze spustit dpkg-deb: {e}")))?;
            if !output.status.success() {
                return Err(Error::Job("Stažený soubor není platný balíček DEB.".into()));
            }
            let text = String::from_utf8_lossy(&output.stdout);
            let field = |key: &str| {
                text.lines().find_map(|line| {
                    line.strip_prefix(key)
                        .map(|value| value.trim_start_matches(':').trim().to_string())
                })
            };
            let name = field("Package").unwrap_or_default();
            let version = field("Version").unwrap_or_default();
            let arch = field("Architecture").unwrap_or_default();
            if name != expected_name
                || arch != "amd64"
                || !(version == expected_version
                    || version.starts_with(&format!("{expected_version}-")))
            {
                return Err(Error::Job(
                    "Metadata balíčku DEB neodpovídají vydání ani cílové platformě.".into(),
                ));
            }
        }
        PackageKind::Rpm => {
            let output = Command::new("rpm")
                .args(["-qp", "--qf", "%{NAME} %{VERSION} %{ARCH}"])
                .arg(path)
                .env("LC_ALL", "C.UTF-8")
                .output()
                .map_err(|e| Error::Unsupported(format!("nelze spustit rpm: {e}")))?;
            if !output.status.success() {
                return Err(Error::Job(
                    "Stažený soubor není platný binární balíček RPM.".into(),
                ));
            }
            let text = String::from_utf8_lossy(&output.stdout);
            let mut parts = text.split_whitespace();
            let name = parts.next().unwrap_or("");
            let version = parts.next().unwrap_or("");
            let arch = parts.next().unwrap_or("");
            if name != expected_name || version != expected_version || arch != "x86_64" {
                return Err(Error::Job(
                    "Metadata balíčku RPM neodpovídají vydání ani cílové platformě.".into(),
                ));
            }
        }
    }
    Ok(())
}

#[cfg(unix)]
fn verify_installed_version(product: Product, expected_version: &str) -> Result<()> {
    let package = product.package_prefix();
    let deb = Command::new("dpkg-query")
        .args(["-W", "-f=${Version}", package])
        .env("LC_ALL", "C.UTF-8")
        .output();
    if let Ok(output) = deb {
        if output.status.success() {
            let version = String::from_utf8_lossy(&output.stdout);
            if version == expected_version || version.starts_with(&format!("{expected_version}-")) {
                return Ok(());
            }
            return Err(Error::Job(format!(
                "Po instalaci hlásí systém verzi {} místo {expected_version}.",
                safe_text(version.trim())
            )));
        }
    }
    let rpm = Command::new("rpm")
        .args(["-q", "--qf", "%{VERSION}", package])
        .env("LC_ALL", "C.UTF-8")
        .output();
    if let Ok(output) = rpm {
        if output.status.success() {
            let version = String::from_utf8_lossy(&output.stdout);
            if version.trim() == expected_version {
                return Ok(());
            }
            return Err(Error::Job(format!(
                "Po instalaci hlásí systém verzi {} místo {expected_version}.",
                safe_text(version.trim())
            )));
        }
    }
    Err(Error::Job(
        "Po instalaci nelze ověřit nainstalovanou verzi Harboru.".into(),
    ))
}

/// Exclusive owner-only directory for one update package.
#[derive(Debug)]
pub struct StagedPackage {
    dir: PathBuf,
    path: PathBuf,
    #[cfg(windows)]
    handed_off: bool,
}
impl StagedPackage {
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    pub fn package(&self) -> &Path {
        &self.path
    }
    fn cleanup(&self) {
        #[cfg(windows)]
        if self.handed_off {
            return;
        }
        let _ = fs::remove_file(&self.path);
        let _ = fs::remove_dir(&self.dir);
    }
}
impl Drop for StagedPackage {
    fn drop(&mut self) {
        self.cleanup();
    }
}

/// Create a fresh private directory and write `bytes` as `name`. An existing path is rejected.
pub fn stage_package(name: &str, bytes: &[u8]) -> Result<StagedPackage> {
    stage_package_in(&std::env::temp_dir(), name, bytes)
}

pub fn stage_package_in(parent: &Path, name: &str, bytes: &[u8]) -> Result<StagedPackage> {
    let name = package_file_name(name)?;
    let dir = fresh_private_dir(parent)?;
    let path = dir.join(name);
    let write = crate::create_private_file(&path)
        .and_then(|mut file| file.write_all(bytes).and_then(|_| file.sync_all()));
    if let Err(error) = write {
        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir(&dir);
        return Err(Error::File(format!(
            "nelze uložit {}: {error}",
            path.display()
        )));
    }
    #[cfg(unix)]
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).map_err(|e| {
        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir(&dir);
        Error::File(format!("nelze nastavit práva {}: {e}", path.display()))
    })?;
    Ok(StagedPackage {
        dir,
        path,
        #[cfg(windows)]
        handed_off: false,
    })
}

/// Create `path` exclusively with mode 0700. An existing file or directory is rejected.
pub fn create_private_dir(path: &Path) -> Result<()> {
    #[cfg(unix)]
    let created = fs::DirBuilder::new().mode(0o700).create(path);
    #[cfg(windows)]
    let created = crate::files::create_directory(path);
    match created {
        Ok(()) => {
            #[cfg(unix)]
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(|e| {
                let _ = fs::remove_dir(path);
                Error::File(format!("nelze nastavit práva {}: {e}", path.display()))
            })?;
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Err(Error::File(
            format!("cesta {} už existuje.", path.display()),
        )),
        Err(error) => Err(Error::File(format!(
            "nelze vytvořit {}: {error}",
            path.display()
        ))),
    }
}

fn fresh_private_dir(parent: &Path) -> Result<PathBuf> {
    for _ in 0..8 {
        let dir = parent.join(format!(
            "harbor-update-{}-{}",
            std::process::id(),
            random_suffix()?
        ));
        match create_private_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(Error::File(message)) if message.contains("už existuje") => continue,
            Err(error) => return Err(error),
        }
    }
    Err(Error::File(
        "nelze vytvořit soukromý adresář pro balíček aktualizace.".into(),
    ))
}

fn random_suffix() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes)
        .map_err(|e| Error::File(format!("nelze získat náhodné jméno adresáře: {e}")))?;
    Ok(hex(&bytes))
}

fn package_file_name(name: &str) -> Result<&str> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.contains('\0')
    {
        return Err(Error::Validation(format!(
            "Neplatný název balíčku {}.",
            safe_text(name)
        )));
    }
    Ok(name)
}

pub fn verify_checksum(name: &str, bytes: &[u8], sums: &[u8]) -> Result<()> {
    let text =
        std::str::from_utf8(sums).map_err(|_| Error::Job("SHA256SUMS není platný text.".into()))?;
    let expected = text.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        (file == name).then_some(hash)
    });
    let Some(expected) = expected else {
        return Err(Error::Job(format!(
            "SHA256SUMS neobsahuje součet pro {}.",
            safe_text(name)
        )));
    };
    let actual = hex(&Sha256::digest(bytes));
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(Error::Job(format!(
            "Kontrolní součet balíčku {} nesouhlasí.",
            safe_text(name)
        )));
    }
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn install_argv(kind: PackageKind, path: &Path, elevate: bool) -> Vec<String> {
    let installer = match kind {
        PackageKind::Msi => {
            return vec![
                "msiexec.exe".into(),
                "/i".into(),
                path.display().to_string(),
                "/norestart".into(),
            ]
        }
        PackageKind::Deb => vec![
            "apt-get".into(),
            "install".into(),
            "-y".into(),
            path.display().to_string(),
        ],
        PackageKind::Rpm => vec![
            "dnf".into(),
            "install".into(),
            "-y".into(),
            path.display().to_string(),
        ],
    };
    if !elevate {
        return installer;
    }
    let mut argv = if command_exists("pkexec") {
        vec!["pkexec".into()]
    } else {
        vec!["sudo".into(), "-n".into()]
    };
    argv.extend(installer);
    argv
}

#[cfg(unix)]
fn install_package(kind: PackageKind, path: &Path) -> Result<()> {
    let elevate = unsafe { libc::geteuid() } != 0;
    let argv = install_argv(kind, path, elevate);
    let output = Command::new(&argv[0])
        .args(&argv[1..])
        .env("LC_ALL", "C.UTF-8")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .output()
        .map_err(|e| Error::Unsupported(format!("nelze spustit {}: {e}", argv[0])))?;
    if output.status.success() {
        return Ok(());
    }
    let detail = String::from_utf8_lossy(&output.stderr);
    Err(Error::Job(format!(
        "Instalace se nezdařila. {}",
        safe_text(detail.trim())
    )))
}

/// Background check and install so the UI stays responsive. Never installs by itself.
pub struct UpdateSession {
    lookup: Arc<dyn ReleaseLookup>,
    installer: Arc<dyn PackageInstaller>,
    product: Product,
    running: String,
    kind: Option<PackageKind>,
    rx: Option<Receiver<UpdateEvent>>,
    pub busy: bool,
    installing: bool,
    pub decision: Option<UpdateDecision>,
    pub message: String,
}
enum UpdateEvent {
    Checked(Result<UpdateDecision>),
    Installed(Result<String>),
}
impl UpdateSession {
    pub fn new(product: Product) -> Self {
        Self::with_lookup(product, Arc::new(GithubReleaseLookup))
    }
    pub fn with_lookup(product: Product, lookup: Arc<dyn ReleaseLookup>) -> Self {
        Self::with_lookup_kind(product, lookup, detect_package_kind())
    }
    pub fn with_lookup_kind(
        product: Product,
        lookup: Arc<dyn ReleaseLookup>,
        kind: Option<PackageKind>,
    ) -> Self {
        Self::with_parts(product, lookup, kind, Arc::new(SystemInstaller))
    }
    pub fn with_parts(
        product: Product,
        lookup: Arc<dyn ReleaseLookup>,
        kind: Option<PackageKind>,
        installer: Arc<dyn PackageInstaller>,
    ) -> Self {
        Self {
            lookup,
            installer,
            product,
            running: env!("CARGO_PKG_VERSION").into(),
            kind,
            rx: None,
            busy: false,
            installing: false,
            decision: None,
            message: format!("Běžící verze: {}", env!("CARGO_PKG_VERSION")),
        }
    }
    pub fn installing(&self) -> bool {
        self.installing
    }
    pub fn running(&self) -> &str {
        &self.running
    }
    pub fn offer(&self) -> Option<&UpdateOffer> {
        match &self.decision {
            Some(UpdateDecision::Newer(offer)) => Some(offer),
            _ => None,
        }
    }
    pub fn start_check(&mut self) -> bool {
        if self.busy {
            return false;
        }
        let lookup = Arc::clone(&self.lookup);
        let running = self.running.clone();
        let product = self.product;
        let kind = self.kind;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.busy = true;
        self.installing = false;
        self.decision = None;
        self.message = "Kontroluji nejnovější vydání na GitHubu…".into();
        thread::spawn(move || {
            let _ = tx.send(UpdateEvent::Checked(check_for_update(
                lookup.as_ref(),
                &running,
                product,
                kind,
            )));
        });
        true
    }
    pub fn start_install(&mut self) -> bool {
        let Some(offer) = self.offer().cloned() else {
            self.message = "Nejdřív zkontrolujte aktualizace.".into();
            return false;
        };
        self.start_install_confirmed(&offer)
    }
    /// Install only the offer the user confirmed. A newer check invalidates it.
    pub fn start_install_confirmed(&mut self, confirmed: &UpdateOffer) -> bool {
        if self.busy {
            return false;
        }
        let Some(current) = self.offer() else {
            self.message = "Nejdřív zkontrolujte aktualizace.".into();
            return false;
        };
        if current != confirmed {
            self.message =
                "Nabídka aktualizace se změnila. Zkontrolujte vydání znovu a potvrďte novou verzi."
                    .into();
            return false;
        }
        if !confirmed.can_install() {
            self.message = confirmed.summary();
            return false;
        }
        let lookup = Arc::clone(&self.lookup);
        let installer = Arc::clone(&self.installer);
        let offer = confirmed.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.busy = true;
        self.installing = true;
        self.message = format!("Stahuji a instaluji Harbor {}…", offer.latest);
        thread::spawn(move || {
            let _ = tx.send(UpdateEvent::Installed(install_update_with(
                lookup.as_ref(),
                &offer,
                installer.as_ref(),
            )));
        });
        true
    }
    pub fn poll(&mut self) {
        let Some(rx) = &self.rx else {
            return;
        };
        match rx.try_recv() {
            Ok(UpdateEvent::Checked(result)) => {
                self.busy = false;
                self.rx = None;
                match result {
                    Ok(decision) => {
                        self.message = match &decision {
                            UpdateDecision::UpToDate { running, latest } => format!(
                                "Běžící verze {running} je aktuální (nejnovější vydání {latest})."
                            ),
                            UpdateDecision::Newer(offer) => offer.summary(),
                            UpdateDecision::NoRelease { running } => format!(
                                "Běžící verze {running}. Na GitHubu není žádné zveřejněné vydání."
                            ),
                        };
                        self.decision = Some(decision);
                    }
                    Err(error) => {
                        self.message = format!("Kontrola vydání selhala: {error}");
                    }
                }
            }
            Ok(UpdateEvent::Installed(result)) => {
                self.busy = false;
                self.installing = false;
                self.rx = None;
                self.message = match result {
                    Ok(text) => text,
                    Err(error) => format!("Aktualizace se nezdařila: {error}"),
                };
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.busy = false;
                self.installing = false;
                self.rx = None;
                self.message = "Kontrola aktualizace byla přerušena.".into();
            }
        }
    }
}

fn https_get(url: &str, limit: usize) -> Result<Vec<u8>> {
    let mut current = url.to_string();
    for _ in 0..6 {
        let (status, headers, body) = https_get_once(&current, limit)?;
        if (300..400).contains(&status) {
            let location = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("location"))
                .map(|(_, value)| value.clone())
                .ok_or_else(|| Error::Job("GitHub přesměroval bez cílové adresy.".into()))?;
            current = resolve_redirect(&current, &location)?;
            continue;
        }
        if status == 404 {
            return Err(Error::Job("GitHub vydání nenašel.".into()));
        }
        if status == 403 {
            return Err(Error::Job(
                "GitHub odmítl požadavek (limit nebo oprávnění). Zkuste to později.".into(),
            ));
        }
        if !(200..300).contains(&status) {
            return Err(Error::Job(format!("GitHub vrátil stav {status}.")));
        }
        return Ok(body);
    }
    Err(Error::Job(
        "Příliš mnoho přesměrování při stahování vydání.".into(),
    ))
}

fn resolve_redirect(current: &str, location: &str) -> Result<String> {
    if location.starts_with("https://") {
        return Ok(location.to_string());
    }
    if location.starts_with('/') {
        let host = current
            .strip_prefix("https://")
            .and_then(|rest| rest.split('/').next())
            .ok_or_else(|| Error::Job("Neplatná adresa vydání.".into()))?;
        return Ok(format!("https://{host}{location}"));
    }
    Err(Error::Job(
        "GitHub vrátil nepodporované přesměrování.".into(),
    ))
}

fn allowed_host(host: &str) -> bool {
    host == "api.github.com"
        || host == "github.com"
        || host.ends_with(".github.com")
        || host.ends_with(".githubusercontent.com")
}

pub type HttpResponse = (u16, Vec<(String, String)>, Vec<u8>);

fn https_get_once(url: &str, limit: usize) -> Result<HttpResponse> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| Error::Job("Stahovat lze jen přes HTTPS.".into()))?;
    let (hostport, path) = rest.split_once('/').unwrap_or((rest, ""));
    let path = format!("/{path}");
    let (host, port) = match hostport.split_once(':') {
        Some((host, port)) => (
            host,
            port.parse::<u16>()
                .map_err(|_| Error::Job("Neplatný port vydání.".into()))?,
        ),
        None => (hostport, 443),
    };
    if !allowed_host(host) {
        return Err(Error::Job(format!(
            "Adresa {} není GitHub.",
            safe_text(host)
        )));
    }
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut roots = rustls::RootCertStore::empty();
    let loaded = rustls_native_certs::load_native_certs();
    for cert in loaded.certs {
        let _ = roots.add(cert);
    }
    if roots.is_empty() {
        return Err(Error::Tls);
    }
    let config = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let server_name =
        rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|_| Error::Tls)?;
    let conn =
        rustls::ClientConnection::new(Arc::new(config), server_name).map_err(|_| Error::Tls)?;
    let addr = (host, port)
        .to_socket_addrs()
        .map_err(|_| Error::Network)?
        .next()
        .ok_or(Error::Network)?;
    let stream = TcpStream::connect_timeout(&addr, HTTP_TIMEOUT).map_err(|_| Error::Network)?;
    stream
        .set_read_timeout(Some(HTTP_TIMEOUT))
        .and_then(|_| stream.set_write_timeout(Some(HTTP_TIMEOUT)))
        .map_err(|_| Error::Network)?;
    let mut tls = rustls::StreamOwned::new(conn, stream);
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: {USER_AGENT}\r\nAccept: application/vnd.github+json, application/octet-stream\r\nConnection: close\r\n\r\n"
    );
    tls.write_all(request.as_bytes())
        .map_err(|_| Error::Network)?;
    let mut raw = Vec::new();
    tls.take((limit + 16 * 1024) as u64)
        .read_to_end(&mut raw)
        .map_err(|_| Error::Network)?;
    parse_http_response(&raw, limit)
}

pub fn parse_http_response(raw: &[u8], limit: usize) -> Result<HttpResponse> {
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| Error::Job("Neplatná odpověď GitHubu.".into()))?;
    let header_text = std::str::from_utf8(&raw[..split])
        .map_err(|_| Error::Job("Neplatná odpověď GitHubu.".into()))?;
    let mut lines = header_text.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| Error::Job("Neplatný stav odpovědi GitHubu.".into()))?;
    let mut headers = Vec::new();
    let mut chunked = false;
    let mut length = None;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_string();
            let value = value.trim().to_string();
            if name.eq_ignore_ascii_case("transfer-encoding")
                && value.to_ascii_lowercase().contains("chunked")
            {
                chunked = true;
            }
            if name.eq_ignore_ascii_case("content-length") {
                length = value.parse::<usize>().ok();
            }
            headers.push((name, value));
        }
    }
    let body = &raw[split + 4..];
    let decoded = if chunked {
        decode_chunked(body, limit)?
    } else if let Some(length) = length {
        if length > limit {
            return Err(Error::Job("Odpověď GitHubu je příliš velká.".into()));
        }
        if body.len() < length {
            return Err(Error::Job(
                "Odpověď GitHubu je kratší, než uvádí Content-Length.".into(),
            ));
        }
        body[..length].to_vec()
    } else {
        if body.len() > limit {
            return Err(Error::Job("Odpověď GitHubu je příliš velká.".into()));
        }
        body.to_vec()
    };
    Ok((status, headers, decoded))
}

fn decode_chunked(body: &[u8], limit: usize) -> Result<Vec<u8>> {
    let mut rest = body;
    let mut out = Vec::new();
    loop {
        let line_end = rest
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or_else(|| Error::Job("Neplatné kódování odpovědi GitHubu.".into()))?;
        let size_text = std::str::from_utf8(&rest[..line_end])
            .map_err(|_| Error::Job("Neplatné kódování odpovědi GitHubu.".into()))?;
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| Error::Job("Neplatné kódování odpovědi GitHubu.".into()))?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            break;
        }
        if out.len() + size > limit || rest.len() < size + 2 {
            return Err(Error::Job("Odpověď GitHubu je příliš velká.".into()));
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[size + 2..];
    }
    Ok(out)
}
