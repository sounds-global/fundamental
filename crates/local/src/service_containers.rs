//! [`ServiceContainers`] — the containers of each instance's local services.

use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use fundamental_core::fs::replace_file;
use tracing::{debug, info, instrument};

use crate::tool::run;
use crate::{
    InstanceFacts, InstanceKey, LocalError, LocalService, LocalServices, LocalState, LoopbackPool,
    Platform, ServiceName, ServiceReady,
};

/// The containers of the services instances declare in `[local.services]`, one per service and
/// instance, named `fundamental-local-service_<project>_<slot>_<service>`.
///
/// Every port is published on a loopback address only: the instance's own, and on macOS the
/// port named `http` on `127.0.0.1`, where the edge reaches an app too. A volume is a named
/// Docker volume of the instance, `<container>_<volume>`, which no verb removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServiceContainers {
    pool: LoopbackPool,
}

/// The label holding the digest of what a service's container was started with.
const SERVES: &str = "fundamental.local.service";
/// The label naming the project a container belongs to.
const PROJECT: &str = "fundamental.local.project";
/// The label naming the instance's slot, `main` or `lane-<label>`.
const SLOT: &str = "fundamental.local.slot";

/// How long a service may take to run and answer before `up` gives up on it.
const READY_WITHIN: Duration = Duration::from_secs(60);
/// How long one question to a service may take.
const ASKED_WITHIN: Duration = Duration::from_secs(2);
/// How long a connection must stay open to count as accepted: Docker accepts a published port
/// itself and closes at once when nothing listens behind it.
const HELD_FOR: Duration = Duration::from_millis(300);

impl ServiceContainers {
    /// The machine's services, on `127.0.0.x`.
    pub const MACHINE: Self = Self::in_pool(LoopbackPool::MACHINE);

    /// The services of `pool`.
    #[must_use]
    pub const fn in_pool(pool: LoopbackPool) -> Self {
        Self { pool }
    }

    /// The container of `service` in the instance `key`, its parts joined by `_`, which no
    /// project name, slot or service name holds.
    #[must_use]
    pub fn container(self, key: &InstanceKey, service: &ServiceName) -> String {
        format!("{}{service}", self.prefix(key))
    }

    /// The Docker volume holding `volume` of `service` in the instance `key`.
    #[must_use]
    pub fn volume(self, key: &InstanceKey, service: &ServiceName, volume: &str) -> String {
        format!("{}_{volume}", self.container(key, service))
    }

    /// What the name of every service container of the instance starts with.
    fn prefix(self, key: &InstanceKey) -> String {
        let pool = if self.pool == LoopbackPool::MACHINE {
            "fundamental-local-service_".to_owned()
        } else {
            format!("fundamental-local-service-{}_", self.pool.block())
        };
        format!("{pool}{}_{}_", key.project(), key.slot())
    }

    /// Whether the container of `service` in the instance `key` runs.
    ///
    /// # Errors
    ///
    /// [`LocalError::ToolFailed`] (`LOCAL_012`) when Docker cannot be asked.
    pub fn running(self, key: &InstanceKey, service: &ServiceName) -> Result<bool, LocalError> {
        let name = format!("name=^{}$", self.container(key, service));
        let listed = run(
            "docker",
            &["ps", "-q", "--filter", &name, "--filter", "status=running"],
            None,
        )?;
        Ok(!listed.trim().is_empty())
    }

    /// Every service container of the instance `key`, running or not, by name.
    ///
    /// # Errors
    ///
    /// [`LocalError::ToolFailed`] (`LOCAL_012`) when Docker cannot be asked.
    pub fn present(self, key: &InstanceKey) -> Result<Vec<String>, LocalError> {
        let prefix = self.prefix(key);
        let filters = [
            format!("name=^{prefix}"),
            format!("label={PROJECT}={}", key.project()),
            format!("label={SLOT}={}", key.slot()),
            format!("label={SERVES}"),
        ];
        let mut args = vec!["ps", "-a", "--format", "{{.Names}}"];
        for filter in &filters {
            args.extend(["--filter", filter]);
        }
        Ok(run("docker", &args, None)?
            .lines()
            .map(str::trim)
            .filter(|name| name.starts_with(&prefix))
            .map(str::to_owned)
            .collect())
    }

    /// Removes every service container of the instance `key`; its volumes stay.
    ///
    /// # Errors
    ///
    /// [`LocalError::ToolFailed`] (`LOCAL_012`) when Docker cannot be asked or a container
    /// cannot be removed.
    pub fn remove(self, key: &InstanceKey) -> Result<(), LocalError> {
        for container in self.present(key)? {
            run("docker", &["rm", "-f", &container], None)?;
            info!(%container, "local.service_removed");
        }
        Ok(())
    }

    /// Runs every service of `services` for the instance `facts` describes and waits for each
    /// to be ready, after removing the containers of services no longer declared.
    ///
    /// A service whose container already runs exactly what is declared is left running; any
    /// other is recreated, its volumes kept. That is read from the container's label, never
    /// remembered, so an interrupted `up` is finished by the next.
    ///
    /// # Errors
    ///
    /// [`LocalError::ToolFailed`] (`LOCAL_012`) when Docker cannot start a container;
    /// [`LocalError::ServiceNotReady`] (`LOCAL_030`) when one does not run or answer in time;
    /// [`LocalError::Io`] (`LOCAL_022`) when an environment file cannot be written.
    #[instrument(skip_all, fields(instance = %facts.key))]
    pub(crate) fn ensure(
        self,
        state: &LocalState,
        facts: &InstanceFacts,
        services: &LocalServices,
        platform: Platform,
    ) -> Result<(), LocalError> {
        let present = self.present(&facts.key)?;
        self.remove_undeclared(&facts.key, services, &present)?;
        for service in services.iter() {
            let env = Self::write_env(state, &facts.key, service)?;
            let start = self.start_args(facts, service, platform, env.as_deref());
            let held = present.contains(&self.container(&facts.key, service.name()));
            self.start_unless_serving(facts, service, &start, held)?;
            self.wait_until_ready(facts, service, platform)?;
        }
        Ok(())
    }

    /// Removes each of the instance's `present` containers whose service is not in `services`.
    fn remove_undeclared(
        self,
        key: &InstanceKey,
        services: &LocalServices,
        present: &[String],
    ) -> Result<(), LocalError> {
        let declared: Vec<String> = services
            .iter()
            .map(|service| self.container(key, service.name()))
            .collect();
        for container in present.iter().filter(|name| !declared.contains(name)) {
            run("docker", &["rm", "-f", container], None)?;
            info!(%container, "local.service_removed: no longer declared");
        }
        Ok(())
    }

    /// Writes the service's environment where Docker reads it, readable by the developer only,
    /// so no value is on a command line or in a log; `None` for a service that declares none.
    fn write_env(
        state: &LocalState,
        key: &InstanceKey,
        service: &LocalService,
    ) -> Result<Option<std::path::PathBuf>, LocalError> {
        if service.env().is_empty() {
            return Ok(None);
        }
        let dir = state.services_dir(key);
        state.private_dir(&dir)?;
        let path = dir.join(format!("{}.env", service.name()));
        let lines: String = service
            .env()
            .iter()
            .map(|(name, value)| format!("{name}={value}\n"))
            .collect();
        replace_file(&path, lines.as_bytes())
            .map_err(|error| LocalError::io(&path, "written", error))?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
            .map_err(|error| LocalError::io(&path, "made private", error))?;
        Ok(Some(path))
    }

    /// `docker run` for `service` in the instance `facts` describes, all but the digest label.
    pub(crate) fn start_args(
        self,
        facts: &InstanceFacts,
        service: &LocalService,
        platform: Platform,
        env: Option<&Path>,
    ) -> Vec<String> {
        let mut args: Vec<String> = [
            "run",
            "-d",
            "--name",
            &self.container(&facts.key, service.name()),
            "--label",
            &format!("{PROJECT}={}", facts.key.project()),
            "--label",
            &format!("{SLOT}={}", facts.key.slot()),
            "--restart",
            "unless-stopped",
        ]
        .map(str::to_owned)
        .to_vec();
        for (name, port) in service.ports() {
            let address = published(platform, facts, name);
            args.extend(["-p".to_owned(), format!("{address}:{port}:{port}")]);
        }
        if let Some(env) = env {
            args.extend(["--env-file".to_owned(), env.display().to_string()]);
        }
        for (volume, path) in service.volumes() {
            let held = self.volume(&facts.key, service.name(), volume);
            args.extend(["-v".to_owned(), format!("{held}:{path}")]);
        }
        args.push(service.image().to_owned());
        args
    }

    /// Starts the container with `start` unless one already runs exactly that, removing the
    /// instance's own container of another declaration first.
    fn start_unless_serving(
        self,
        facts: &InstanceFacts,
        service: &LocalService,
        start: &[String],
        held: bool,
    ) -> Result<(), LocalError> {
        let container = self.container(&facts.key, service.name());
        let digest = Self::digest(start, service);
        if serves(&container, &digest)? {
            return Ok(());
        }
        if held {
            run("docker", &["rm", "-f", &container], None)?;
        }
        let mut labelled = start.to_vec();
        labelled.splice(1..1, ["--label".to_owned(), format!("{SERVES}={digest}")]);
        run("docker", &labelled, None)?;
        info!(%container, %digest, image = service.image(), recreated = held, "local.service_started");
        Ok(())
    }

    /// The digest a service's container is labelled with: every argument and every variable of
    /// its environment, length-prefixed.
    fn digest(args: &[String], service: &LocalService) -> String {
        let mut hasher =
            blake3::Hasher::new_derive_key("fundamental local service 2026-12-25 served");
        let env = service
            .env()
            .iter()
            .flat_map(|(name, value)| [name.as_str(), value.as_str()]);
        for part in args.iter().map(String::as_str).chain(env) {
            hasher.update(&(part.len() as u64).to_le_bytes());
            hasher.update(part.as_bytes());
        }
        hasher.finalize().to_hex()[..32].to_owned()
    }

    /// Waits until the service's container runs and its `ready` check, if any, holds.
    fn wait_until_ready(
        self,
        facts: &InstanceFacts,
        service: &LocalService,
        platform: Platform,
    ) -> Result<(), LocalError> {
        let started = Instant::now();
        loop {
            let Some(waiting) = self.waiting_for(facts, service, platform)? else {
                return Ok(());
            };
            if started.elapsed() > READY_WITHIN {
                return Err(LocalError::ServiceNotReady {
                    service: service.name().to_string(),
                    seconds: READY_WITHIN.as_secs(),
                    waiting,
                    container: self.container(&facts.key, service.name()),
                });
            }
            debug!(service = %service.name(), %waiting, "local.service: not ready yet");
            thread::sleep(Duration::from_millis(500));
        }
    }

    /// What the service is still waited for, or `None` when it is ready.
    fn waiting_for(
        self,
        facts: &InstanceFacts,
        service: &LocalService,
        platform: Platform,
    ) -> Result<Option<String>, LocalError> {
        if !self.running(&facts.key, service.name())? {
            return Ok(Some("its container is not running".to_owned()));
        }
        Ok(service
            .ready()
            .and_then(|ready| unanswered(ready, service, facts, platform)))
    }
}

/// Whether `container` runs and was started with what `digest` names.
fn serves(container: &str, digest: &str) -> Result<bool, LocalError> {
    let name = format!("name=^{container}$");
    let serving = format!("label={SERVES}={digest}");
    let listed = run(
        "docker",
        &[
            "ps",
            "-q",
            "--filter",
            &name,
            "--filter",
            "status=running",
            "--filter",
            &serving,
        ],
        None,
    )?;
    let serves = !listed.trim().is_empty();
    debug!(%container, %digest, serves, "local.service: asked what the container runs");
    Ok(serves)
}

/// The loopback address the port named `name` is published on: the instance's own, but for the
/// port named `http` where the edge reaches an app.
fn published(platform: Platform, facts: &InstanceFacts, name: &str) -> Ipv4Addr {
    if name == LocalService::HTTP {
        platform.app_address(facts.address)
    } else {
        facts.ip()
    }
}

/// The part of `ready` that does not hold yet, in words.
fn unanswered(
    ready: &ServiceReady,
    service: &LocalService,
    facts: &InstanceFacts,
    platform: Platform,
) -> Option<String> {
    let at = |name: &str, port: u16| SocketAddr::from((published(platform, facts, name), port));
    if let (Some(path), Some(port)) = (ready.http(), service.http_port())
        && !http_answers(at(LocalService::HTTP, port), path)
    {
        return Some(format!(
            "`GET {path}` on its port `http` ({port}) does not answer 2xx or 3xx"
        ));
    }
    if let Some(name) = ready.port()
        && let Some(port) = service.ports().get(name)
        && !port_accepts(at(name, *port))
    {
        return Some(format!("its port `{name}` ({port}) accepts no connection"));
    }
    None
}

/// Whether `GET path` at `address` is answered with a 2xx or 3xx status.
fn http_answers(address: SocketAddr, path: &str) -> bool {
    let Ok(mut stream) = TcpStream::connect_timeout(&address, ASKED_WITHIN) else {
        return false;
    };
    let bounded = stream.set_read_timeout(Some(ASKED_WITHIN)).is_ok()
        && stream.set_write_timeout(Some(ASKED_WITHIN)).is_ok();
    let request = format!("GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n");
    if !bounded || stream.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let mut line = String::new();
    if BufReader::new(stream).read_line(&mut line).is_err() {
        return false;
    }
    status_of(&line).is_some_and(|status| (200..400).contains(&status))
}

/// The status of an HTTP answer's first line.
fn status_of(line: &str) -> Option<u16> {
    let mut parts = line.split_whitespace();
    parts
        .next()
        .filter(|version| version.starts_with("HTTP/"))?;
    parts.next()?.parse().ok()
}

/// Whether `address` accepts a connection and keeps it.
fn port_accepts(address: SocketAddr) -> bool {
    let Ok(mut stream) = TcpStream::connect_timeout(&address, ASKED_WITHIN) else {
        return false;
    };
    if stream.set_read_timeout(Some(HELD_FOR)).is_err() {
        return false;
    }
    match stream.read(&mut [0_u8; 1]) {
        Ok(0) => false,
        Ok(_) => true,
        Err(error) => matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Write;
    use std::net::{Ipv4Addr, SocketAddr, TcpListener};
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::thread;

    use super::{ServiceContainers, http_answers, port_accepts, status_of};
    use crate::{
        InstanceFacts, InstanceKey, InstanceLabel, InstanceRole, LocalProject, LocalService,
        LocalState, LoopbackAddress, LoopbackPool, Platform, ProjectName, RootFingerprint,
        ServiceName,
    };

    fn key(project: &str, role: InstanceRole) -> InstanceKey {
        InstanceKey::new(ProjectName::parse(project).expect("a name"), role)
    }

    fn lane(label: &str) -> InstanceRole {
        InstanceRole::Lane(InstanceLabel::parse(label).expect("a label"))
    }

    fn facts(octet: u8) -> InstanceFacts {
        InstanceFacts {
            suffixes: Vec::new(),
            key: key("acme", lane("fix-search")),
            address: LoopbackAddress::new(octet).expect("an address"),
            tls: "/s/tls.pem".into(),
            root: "/s/root.pem".into(),
            fingerprint: RootFingerprint::of_der(&[]),
        }
    }

    fn service(declared: &str) -> LocalService {
        let dir = tempfile::tempdir().expect("a directory");
        fs::write(
            dir.path().join("fun.toml"),
            format!(
                "[project]\nname = \"acme\"\n\n[local]\napexes = [\"acme.test\"]\n\n[local.services.mail]\n{declared}"
            ),
        )
        .expect("a manifest");
        let project = LocalProject::load(dir.path()).expect("a project");
        project.services().iter().next().expect("mail").clone()
    }

    const MAIL: &str = "image = \"axllent/mailpit:v1.21\"\nports = { smtp = 1025, http = 8025 }\nenv = { MP_SMTP_AUTH_ACCEPT_ANY = \"1\" }\nvolumes = { data = \"/data\" }\n";

    fn name(text: &str) -> ServiceName {
        ServiceName::parse(text).expect("a name")
    }

    #[test]
    fn no_two_instances_or_services_share_a_container_or_a_volume() {
        let machine = ServiceContainers::MACHINE;
        let a_lane = machine.container(&key("a", lane("b-main")), &name("mail"));
        let other_main = machine.container(&key("a-lane-b", InstanceRole::Main), &name("mail"));
        assert_eq!(a_lane, "fundamental-local-service_a_lane-b-main_mail");
        assert_eq!(other_main, "fundamental-local-service_a-lane-b_main_mail");
        assert_eq!(
            machine.volume(&key("a", InstanceRole::Main), &name("mail"), "data"),
            "fundamental-local-service_a_main_mail_data"
        );
        assert_ne!(
            machine.volume(&key("a", InstanceRole::Main), &name("mail"), "data-b"),
            machine.volume(&key("a", InstanceRole::Main), &name("mail-data"), "b"),
        );
    }

    #[test]
    fn a_test_service_is_named_apart_from_every_machine_service() {
        let main = key("a", InstanceRole::Main);
        let tests = ServiceContainers::in_pool(LoopbackPool::TESTS).container(&main, &name("mail"));
        assert_eq!(tests, "fundamental-local-service-77_a_main_mail");
        assert!(!tests.starts_with("fundamental-local-service_"), "{tests}");
    }

    #[test]
    fn a_service_is_published_on_the_instances_address_and_keeps_its_volumes() {
        let mail = service(MAIL);
        let env = Path::new("/s/services/mail.env");
        let linux = ServiceContainers::MACHINE
            .start_args(&facts(9), &mail, Platform::Linux, Some(env))
            .join(" ");
        for expected in [
            "run -d --name fundamental-local-service_acme_lane-fix-search_mail",
            "--label fundamental.local.project=acme",
            "--label fundamental.local.slot=lane-fix-search",
            "--restart unless-stopped",
            "-p 127.0.0.9:8025:8025",
            "-p 127.0.0.9:1025:1025",
            "--env-file /s/services/mail.env",
            "-v fundamental-local-service_acme_lane-fix-search_mail_data:/data",
        ] {
            assert!(linux.contains(expected), "missing {expected:?} in {linux}");
        }
        assert!(linux.ends_with(" axllent/mailpit:v1.21"), "{linux}");
        assert!(!linux.contains("0.0.0.0"), "{linux}");
        assert!(
            !linux.contains("MP_SMTP_AUTH_ACCEPT_ANY"),
            "no variable is on the command line: {linux}"
        );
    }

    #[test]
    fn on_macos_the_http_port_is_published_where_the_edge_reaches_an_app() {
        let mail = service(MAIL);
        let mac = ServiceContainers::MACHINE
            .start_args(&facts(9), &mail, Platform::MacOs, None)
            .join(" ");
        assert!(mac.contains("-p 127.0.0.1:8025:8025"), "{mac}");
        assert!(mac.contains("-p 127.0.0.9:1025:1025"), "{mac}");
        assert!(!mac.contains("--env-file"), "{mac}");
    }

    #[test]
    fn a_change_in_what_a_service_declares_is_a_different_container() {
        let digest = |declared: &str, octet| {
            let mail = service(declared);
            let args =
                ServiceContainers::MACHINE.start_args(&facts(octet), &mail, Platform::Linux, None);
            ServiceContainers::digest(&args, &mail)
        };
        let base = digest(MAIL, 9);
        assert_eq!(base, digest(MAIL, 9));
        assert_eq!(base.len(), 32);
        for changed in [
            digest(&MAIL.replace("v1.21", "v1.22"), 9),
            digest(&MAIL.replace("= \"1\"", "= \"0\""), 9),
            digest(&MAIL.replace("MP_SMTP_AUTH_ACCEPT_ANY", "MP_OTHER"), 9),
            digest(&MAIL.replace("1025", "2525"), 9),
            digest(&MAIL.replace("/data", "/var/data"), 9),
            digest(MAIL, 10),
        ] {
            assert_ne!(changed, base);
        }
    }

    #[test]
    fn the_environment_is_written_for_the_developer_alone() {
        let dir = tempfile::tempdir().expect("a directory");
        let state = LocalState::at(dir.path().join("state"));
        let key = key("acme", InstanceRole::Main);
        let path = ServiceContainers::write_env(&state, &key, &service(MAIL))
            .expect("written")
            .expect("a service with an environment");
        assert_eq!(path, state.services_dir(&key).join("mail.env"));
        assert_eq!(
            fs::read_to_string(&path).expect("read"),
            "MP_SMTP_AUTH_ACCEPT_ANY=1\n"
        );
        let mode = fs::metadata(&path).expect("there").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let none = ServiceContainers::write_env(&state, &key, &service("image = \"a:1\"\n"));
        assert_eq!(none.expect("nothing to write"), None);
    }

    /// A listener answering each connection with `answer`, then closing it.
    fn answering(answer: &'static str) -> SocketAddr {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a listener");
        let address = listener.local_addr().expect("an address");
        thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.write_all(answer.as_bytes());
            }
        });
        address
    }

    #[test]
    fn an_http_check_holds_on_a_success_or_a_redirect_only() {
        assert_eq!(status_of("HTTP/1.1 204 No Content\r\n"), Some(204));
        assert_eq!(status_of("220 mail ESMTP\r\n"), None);
        let ok = answering("HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n");
        assert!(http_answers(ok, "/readyz"));
        let moved = answering("HTTP/1.1 302 Found\r\nlocation: /\r\n\r\n");
        assert!(http_answers(moved, "/"));
        let failing = answering("HTTP/1.1 503 Service Unavailable\r\n\r\n");
        assert!(!http_answers(failing, "/readyz"));
        let closed = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .and_then(|listener| listener.local_addr())
            .expect("a port nothing listens on");
        assert!(!http_answers(closed, "/readyz"));
    }

    #[test]
    fn a_port_check_holds_when_the_connection_is_kept() {
        let greeting = answering("220 mail ESMTP\r\n");
        assert!(port_accepts(greeting), "a program that greets");
        let silent = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a listener");
        assert!(
            port_accepts(silent.local_addr().expect("an address")),
            "a program that waits for the client to speak"
        );
        let dropped = answering("");
        assert!(
            !port_accepts(dropped),
            "a publisher with nothing behind it closes at once"
        );
        drop(silent);
    }
}
