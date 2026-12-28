//! One pkexec child per local worker. Only typed requests cross an unnamed
//! socket pair. Unlike a pipe it cannot be reopened through /proc/PID/fd.
use super::*;
use std::{
    io::{self, BufRead, BufReader, Read},
    net::Shutdown,
    os::{
        fd::{AsFd, OwnedFd},
        unix::{fs::OpenOptionsExt, net::UnixStream},
    },
    process::Child,
    thread::JoinHandle,
};

const IDLE: Duration = Duration::from_secs(60 * 60);
const REQUEST_LIMIT: usize = 1024 * 1024;
const REPLY_LIMIT: usize = 128 * 1024 * 1024;
type Reply = std::result::Result<HostResponse, String>;

fn frame(input: &mut impl BufRead, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input.take(limit as u64 + 1).read_until(b'\n', &mut bytes)?;
    if bytes.len() > limit || bytes.pop() != Some(b'\n') {
        return Err(io::Error::other("neúplná nebo příliš velká zpráva"));
    }
    Ok(bytes)
}
fn file_error(error: io::Error) -> Error {
    Error::File(error.to_string())
}

// Unless Yama forbids it (ptrace_scope=0 is common on RHEL and its rebuilds),
// another process of this user could trace the client or copy the session
// socket with pidfd_getfd. The kernel refuses both for a non-dumpable process.
// The flag stays set until exit. exec resets it, so child processes keep theirs.
fn protect_process() -> io::Result<()> {
    let off: libc::c_ulong = 0;
    // SAFETY: PR_SET_DUMPABLE takes one integer and touches no memory.
    if unsafe { libc::prctl(libc::PR_SET_DUMPABLE, off, off, off, off) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

// None means only that the file requires elevated permissions. A missing
// file is a normal, empty configuration and must not trigger authentication.
fn local_config(host: &Host) -> Result<Option<HarborConfig>> {
    let path = format!("{}/{}", host.config_dir()?, HARBOR_CONFIG_FILE);
    let read = || -> io::Result<String> {
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path)?;
        if !file.metadata()?.is_file() {
            return Err(io::Error::other("Konfigurace musí být běžný soubor."));
        }
        let mut text = String::new();
        file.read_to_string(&mut text)?;
        Ok(text)
    };
    let (exists, raw) = match read() {
        Ok(text) => (true, text),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (false, String::new()),
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return Ok(None),
        Err(e) => return Err(file_error(e)),
    };
    Ok(Some(HarborConfig {
        entries: parse_config(&raw),
        path,
        exists,
        raw,
    }))
}

struct Connection {
    child: Child,
    channel: BufReader<UnixStream>,
    diagnostic: Option<JoinHandle<String>>,
    used: Instant,
}
impl Drop for Connection {
    fn drop(&mut self) {
        // EOF also ends the helper when the parent crashes.
        let _ = self.channel.get_mut().shutdown(Shutdown::Both);
        let _ = self.child.wait();
    }
}
#[derive(Default)]
pub(super) struct Session(Option<Connection>);
impl Session {
    pub(super) fn request(
        &mut self,
        host: &Host,
        read_only: bool,
        request: HostRequest,
    ) -> Result<HostResponse> {
        if matches!(request, HostRequest::ReadConfig) {
            if let Some(config) = local_config(host)? {
                return Ok(HostResponse::Config(config));
            }
        }
        let settings = &host.settings;
        let mut command = Command::new("/usr/bin/pkexec");
        command
            .arg(std::env::current_exe().map_err(|e| Error::File(e.to_string()))?)
            .args([
                "--harbor-local-admin",
                &settings.service,
                &settings.config_dir,
                if read_only { "read" } else { "manage" },
            ]);
        self.exchange(command, request, IDLE)
    }

    fn exchange(
        &mut self,
        mut command: Command,
        request: HostRequest,
        idle: Duration,
    ) -> Result<HostResponse> {
        let mut data =
            serde_json::to_vec(&request).map_err(|e| Error::Validation(e.to_string()))?;
        data.push(b'\n');
        if data.len() > REQUEST_LIMIT {
            return Err(Error::Validation("Požadavek je příliš velký.".into()));
        }
        if self
            .0
            .as_mut()
            .is_some_and(|c| c.used.elapsed() >= idle || !matches!(c.child.try_wait(), Ok(None)))
        {
            self.0 = None;
        }
        if self.0.is_none() {
            // Before the socket exists. Without the protection, do not elevate.
            protect_process().map_err(|e| {
                Error::Unsupported(format!(
                    "Relaci pkexec nelze ochránit před jinými procesy ({e})."
                ))
            })?;
            let (client, peer) = UnixStream::pair().map_err(file_error)?;
            let input = peer.try_clone().map_err(file_error)?;
            let mut child = command
                .stdin(Stdio::from(OwnedFd::from(input)))
                .stdout(Stdio::from(OwnedFd::from(peer)))
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| {
                    Error::Unsupported(format!(
                        "Nelze spustit pkexec. Ověřte instalaci polkit ({e})."
                    ))
                })?;
            // Release the command's copies of the peer so an early exit gives EOF.
            drop(command);
            let mut stderr = child.stderr.take().expect("piped");
            let diagnostic = std::thread::spawn(move || {
                let mut prefix = Vec::new();
                let _ = stderr.by_ref().take(4096).read_to_end(&mut prefix);
                let _ = io::copy(&mut stderr, &mut io::sink());
                first_line(&String::from_utf8_lossy(&prefix))
                    .chars()
                    .take(300)
                    .collect()
            });
            self.0 = Some(Connection {
                channel: BufReader::new(client),
                diagnostic: Some(diagnostic),
                child,
                used: Instant::now(),
            });
        }
        let conn = self.0.as_mut().expect("opened");
        let result = conn
            .channel
            .get_mut()
            .write_all(&data)
            .and_then(|_| frame(&mut conn.channel, REPLY_LIMIT))
            .and_then(|bytes| serde_json::from_slice::<Reply>(&bytes).map_err(io::Error::other));
        match result {
            Ok(reply) => {
                conn.used = Instant::now();
                reply.map_err(Error::Unsupported)
            }
            Err(_) => {
                // In particular, never replay a write after losing its response.
                let diagnostic = conn.diagnostic.take();
                let _ = conn.channel.get_mut().shutdown(Shutdown::Both);
                let status = conn.child.wait().ok().and_then(|s| s.code());
                self.0 = None;
                let reason = match status {
                    Some(126) => "Ověření pkexec bylo zrušeno.",
                    Some(127) => "Ověření nebo spuštění přes pkexec selhalo.",
                    _ => "Správcovská relace pkexec skončila bez odpovědi.",
                };
                let detail = diagnostic.and_then(|t| t.join().ok()).unwrap_or_default();
                Err(Error::Unsupported(format!(
                    "{reason} {detail} Ověřte stav a podle potřeby akci zopakujte."
                )))
            }
        }
    }
}

// Fail closed if an old launcher passes ordinary pipes to this helper.
fn unnamed_socket(fd: impl AsFd) -> bool {
    let Ok(fd) = fd.as_fd().try_clone_to_owned() else {
        return false;
    };
    let stream = UnixStream::from(fd);
    stream.local_addr().is_ok_and(|a| a.is_unnamed())
        && stream.peer_addr().is_ok_and(|a| a.is_unnamed())
}

pub(crate) fn serve(args: &[String]) -> i32 {
    let [service, dir, mode] = args else { return 2 };
    // SAFETY: geteuid takes no arguments and cannot fail.
    if unsafe { libc::geteuid() } != 0 || !matches!(mode.as_str(), "read" | "manage") {
        return 2;
    }
    if !unnamed_socket(io::stdin()) || !unnamed_socket(io::stdout()) {
        return 2;
    }
    // Called at CLI entry before starting the UI, runtime or reader thread.
    std::env::set_var("PATH", "/usr/sbin:/usr/bin:/sbin:/bin");
    if std::env::set_current_dir("/").is_err() {
        return 2;
    }
    let Ok(host) = Host::new(HostSettings {
        service: service.clone(),
        config_dir: dir.clone(),
        access: HostAccess::Local,
        elevation: Elevation::None,
    }) else {
        return 2;
    };
    run_loop(host, mode == "read", io::stdin(), io::stdout(), IDLE);
    0
}

fn run_loop(
    host: Host,
    read_only: bool,
    input: impl Read + Send + 'static,
    mut output: impl Write,
    idle: Duration,
) {
    // The helper enforces its own deadline even for a partial message or a hung UI.
    let (send, recv) = mpsc::sync_channel(0);
    std::thread::spawn(move || {
        let mut input = BufReader::new(input);
        while let Ok(bytes) = frame(&mut input, REQUEST_LIMIT) {
            let Ok(req) = serde_json::from_slice::<HostRequest>(&bytes) else {
                break;
            };
            if send.send(req).is_err() {
                break;
            }
        }
    });
    while let Ok(request) = recv.recv_timeout(idle) {
        let reply = dispatch(&host, read_only, request).map_err(|e| e.to_string());
        if serde_json::to_writer(&mut output, &reply).is_err()
            || output
                .write_all(b"\n")
                .and_then(|_| output.flush())
                .is_err()
        {
            break;
        }
    }
}

fn dispatch(host: &Host, read_only: bool, request: HostRequest) -> Result<HostResponse> {
    use std::{os::unix::fs::MetadataExt, path::Path};
    match &request {
        HostRequest::Status { .. } => return Err(Error::Permission),
        HostRequest::Control(_) | HostRequest::WriteConfig { .. } if read_only => {
            return Err(Error::Permission)
        }
        HostRequest::Logs {
            source: LogSource::File(file),
            ..
        }
        | HostRequest::SlowLog { path: file } => {
            path(file)?;
            let file = Path::new(file);
            if !matches!(
                file.extension().and_then(|s| s.to_str()),
                Some("err" | "log" | "slow")
            ) || !file.symlink_metadata().is_ok_and(|m| m.is_file())
            {
                return Err(Error::Validation(
                    "Vyberte běžný soubor protokolu MariaDB (.log, .err, .slow).".into(),
                ));
            }
        }
        HostRequest::ReadConfig | HostRequest::WriteConfig { .. } => {
            let dir = std::fs::canonicalize(host.config_dir()?)
                .map_err(|e| Error::File(e.to_string()))?;
            for ancestor in dir.ancestors() {
                if !ancestor
                    .metadata()
                    .is_ok_and(|m| m.is_dir() && m.uid() == 0 && m.mode() & 0o022 == 0)
                {
                    return Err(Error::Validation(
                        "Adresář konfigurace musí spravovat root.".into(),
                    ));
                }
            }
            // Perform all following file operations through the validated directory,
            // not through a user-selectable alias that could change between commands.
            let mut settings = host.settings.clone();
            settings.config_dir = dir.to_str().ok_or(Error::Permission)?.to_owned();
            if dir
                .join(HARBOR_CONFIG_FILE)
                .symlink_metadata()
                .is_ok_and(|m| !m.is_file() || m.uid() != 0 || m.mode() & 0o022 != 0)
            {
                return Err(Error::Permission);
            }
            return handle(&Host::new(settings)?, request);
        }
        _ => (),
    }
    handle(host, request)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_session_reuses_process_and_renews_after_idle() {
        let mut session = Session::default();
        let send = |s: &mut Session, idle| {
            let mut command = Command::new("/bin/sh");
            command.args([
                "-c",
                r#"while read -r line; do echo '{"Ok":{"Controlled":"ok"}}'; done"#,
            ]);
            assert!(matches!(
                s.exchange(command, HostRequest::ReadConfig, idle),
                Ok(HostResponse::Controlled(_))
            ));
            s.0.as_ref().unwrap().child.id()
        };
        let pid = send(&mut session, IDLE);
        // A separate process of this user must not be able to reopen the
        // live request channel. Probe only our dummy child, without writing.
        use std::os::fd::AsRawFd;
        let fd = session.0.as_ref().unwrap().channel.get_ref().as_raw_fd();
        assert!(unnamed_socket(
            session.0.as_ref().unwrap().channel.get_ref()
        ));
        assert!(!unnamed_socket(std::fs::File::open("/dev/null").unwrap()));
        let probe = Command::new("/bin/sh")
            .args(["-c", r#": >> "$1""#, "probe"])
            .arg(format!("/proc/{}/fd/{fd}", std::process::id()))
            .output()
            .unwrap();
        assert!(!probe.status.success(), "reopened the request channel");
        // Allow any tracer, as ptrace_scope=0 does. The kernel must still
        // refuse to copy the socket. Root may always do so.
        // SAFETY: the child only makes async-signal-safe system calls.
        unsafe {
            assert_eq!(libc::prctl(libc::PR_GET_DUMPABLE), 0);
            if libc::geteuid() != 0 {
                libc::prctl(libc::PR_SET_PTRACER, libc::PR_SET_PTRACER_ANY);
                let target = libc::getpid();
                let child = libc::fork();
                if child == 0 {
                    let pidfd = libc::syscall(libc::SYS_pidfd_open, target, 0);
                    let copy = libc::syscall(libc::SYS_pidfd_getfd, pidfd, fd, 0);
                    let refused =
                        pidfd >= 0 && copy < 0 && *libc::__errno_location() == libc::EPERM;
                    libc::_exit(if refused { 0 } else { 1 });
                }
                let mut status = -1;
                assert_eq!(libc::waitpid(child, &mut status, 0), child);
                assert_eq!(status, 0, "copied the request channel");
            }
        }
        assert_eq!(send(&mut session, IDLE), pid);
        assert_ne!(send(&mut session, Duration::ZERO), pid);
    }
    #[test]
    fn cancelled_authentication_drains_and_sanitizes_stderr() {
        let mut session = Session::default();
        let mut command = Command::new("/bin/sh");
        command.args([
            "-c",
            r#"printf 'cancelled\033\nsecond line\n' >&2; head -c 262144 /dev/zero >&2; exit 126"#,
        ]);
        let error = session
            .exchange(command, HostRequest::Control(ServiceAction::Restart), IDLE)
            .err()
            .unwrap()
            .to_string();
        assert!(
            error.contains("zrušeno") && error.contains("cancelled"),
            "{error}"
        );
        assert!(!error.contains('\x1b') && !error.contains("second line"));
        assert!(session.0.is_none());
    }
    #[test]
    fn readable_or_missing_config_never_starts_pkexec() {
        let dir = std::env::temp_dir().join(new_profile_id());
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join(HARBOR_CONFIG_FILE);
        let host = Host::new(HostSettings {
            access: HostAccess::Local,
            elevation: Elevation::Pkexec,
            config_dir: dir.to_str().unwrap().into(),
            ..Default::default()
        })
        .unwrap();
        let mut session = Session::default();
        let mut read = || match session
            .request(&host, true, HostRequest::ReadConfig)
            .unwrap()
        {
            HostResponse::Config(config) => config,
            _ => panic!("missing config response"),
        };
        assert!(!read().exists);
        std::fs::write(&file, "[mariadb]\nmax_connections=150\n").unwrap();
        let config = read();
        assert!(config.exists);
        assert_eq!(
            config.entries,
            vec![("max_connections".into(), "150".into())]
        );
        assert!(session.0.is_none());
        use std::os::unix::fs::PermissionsExt;
        // SAFETY: geteuid takes no arguments and cannot fail.
        if unsafe { libc::geteuid() } != 0 {
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
            assert!(local_config(&host).unwrap().is_none());
        }
        std::fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink("/dev/null", &file).unwrap();
        assert!(local_config(&host).is_err());
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn idle_timeout_closes_even_a_partial_request() {
        let (mut client, server) = UnixStream::pair().unwrap();
        client.write_all(b"{").unwrap();
        let host = Host::new(HostSettings {
            access: HostAccess::Local,
            ..Default::default()
        })
        .unwrap();
        let start = Instant::now();
        run_loop(host, true, server, io::sink(), Duration::from_millis(40));
        assert!(start.elapsed() >= Duration::from_millis(40));
    }
    #[test]
    fn readonly_and_invalid_requests_never_run() {
        let host = Host::new(HostSettings {
            access: HostAccess::Local,
            ..Default::default()
        })
        .unwrap();
        assert!(dispatch(&host, true, HostRequest::Control(ServiceAction::Restart)).is_err());
        assert!(dispatch(
            &host,
            true,
            HostRequest::WriteConfig {
                entries: vec![],
                profile: String::new()
            }
        )
        .is_err());
        assert!(dispatch(
            &host,
            false,
            HostRequest::SlowLog {
                path: "/etc/passwd".into()
            }
        )
        .is_err());
        assert!(frame(&mut &b"1234\n"[..], 4).is_err());
    }
}
