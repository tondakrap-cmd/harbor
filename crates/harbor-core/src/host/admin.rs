//! One pkexec child per local worker. Only typed host requests cross the two
//! inherited pipes. No addressable socket, reusable token, password or shell.
use super::*;
use std::{
    io::{self, BufRead, BufReader, Read},
    process::{Child, ChildStdout},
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
struct Connection {
    child: Child,
    reader: Option<BufReader<ChildStdout>>,
    used: Instant,
}
impl Drop for Connection {
    fn drop(&mut self) {
        // EOF also ends the helper when the parent crashes.
        self.child.stdin.take();
        self.reader.take();
        let _ = self.child.wait();
    }
}
#[derive(Default)]
pub(super) struct Session(Option<Connection>);
impl Session {
    pub(super) fn request(
        &mut self,
        settings: &HostSettings,
        read_only: bool,
        request: HostRequest,
    ) -> Result<HostResponse> {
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
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .map_err(|e| {
                    Error::Unsupported(format!(
                        "Nelze spustit pkexec. Ověřte instalaci polkit ({e})."
                    ))
                })?;
            self.0 = Some(Connection {
                reader: Some(BufReader::new(child.stdout.take().expect("piped"))),
                child,
                used: Instant::now(),
            });
        }
        let conn = self.0.as_mut().expect("opened");
        let result = conn
            .child
            .stdin
            .as_mut()
            .expect("piped")
            .write_all(&data)
            .and_then(|_| frame(conn.reader.as_mut().expect("piped"), REPLY_LIMIT))
            .and_then(|bytes| serde_json::from_slice::<Reply>(&bytes).map_err(io::Error::other));
        match result {
            Ok(reply) => {
                conn.used = Instant::now();
                reply.map_err(Error::Unsupported)
            }
            Err(_) => {
                // In particular, never replay a write after losing its response.
                self.0 = None;
                Err(Error::Unsupported("Ověření pkexec bylo zrušeno nebo relace skončila. Ověřte stav a podle potřeby akci zopakujte.".into()))
            }
        }
    }
}

pub(crate) fn serve(args: &[String]) -> i32 {
    let [service, dir, mode] = args else { return 2 };
    // SAFETY: geteuid takes no arguments and cannot fail.
    if unsafe { libc::geteuid() } != 0 || !matches!(mode.as_str(), "read" | "manage") {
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
    use std::os::unix::net::UnixStream;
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
        assert_eq!(send(&mut session, IDLE), pid);
        assert_ne!(send(&mut session, Duration::ZERO), pid);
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
