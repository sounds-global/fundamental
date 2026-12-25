//! A service of `[local.services]` run for one instance: served by the edge at its own name over
//! HTTPS, its other port on the instance's address, recreated when its declaration changes, its
//! volume kept. All on [`LoopbackPool::TESTS`], and only containers this test started are removed.

use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use fundamental_local::{
    Checkout, InstanceFacts, InstanceKey, InstanceLabel, InstanceRole, LocalEdge, LocalMachine,
    LocalProject, LocalState, LoopbackPool, Platform, ServiceContainers, ServiceName,
};
use time::OffsetDateTime;

/// The edges of the tests' pool.
const EDGE: LocalEdge = LocalEdge::in_pool(LoopbackPool::TESTS);
/// The service containers of the tests' pool, the only ones this test starts or removes.
const SERVICES: ServiceContainers = ServiceContainers::in_pool(LoopbackPool::TESTS);

/// Serialises every test on the tests' address pool, with the lock the edge's tests hold.
fn one_at_a_time() -> fs::File {
    let path = std::env::temp_dir().join("fundamental-local-edge-tests.lock");
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .expect("the lock file opens");
    file.lock().expect("the lock is granted");
    file
}

/// The platform this machine runs containers on; on macOS the tests' pool must be aliased.
fn platform() -> Platform {
    let platform = Platform::current().expect("a platform local origins run on");
    if platform == Platform::MacOs {
        let missing: Vec<String> = LoopbackPool::TESTS
            .addresses()
            .take(4)
            .filter(|address| TcpListener::bind((address.ip(), 0)).is_err())
            .map(|address| address.to_string())
            .collect();
        assert!(
            missing.is_empty(),
            "the tests' pool is not on loopback; run `sudo ifconfig lo0 alias <address> up` for {}",
            missing.join(", ")
        );
    }
    platform
}

/// Removes what the test started, whatever its outcome: the instance's service containers, its
/// edge, and the volume the service kept.
struct Started(InstanceKey);

impl Drop for Started {
    fn drop(&mut self) {
        if let Err(error) = SERVICES.remove(&self.0) {
            eprintln!("the services of {} were not removed: {error}", self.0);
        }
        if let Err(error) = EDGE.remove(&self.0) {
            eprintln!("the edge of {} was not removed: {error}", self.0);
        }
        let volume = SERVICES.volume(&self.0, &files(), "data");
        let removed = Command::new("docker")
            .args(["volume", "rm", "-f", &volume])
            .output();
        if !removed.is_ok_and(|out| out.status.success()) {
            eprintln!("the volume {volume} was not removed");
        }
    }
}

fn files() -> ServiceName {
    ServiceName::parse("files").expect("a name")
}

/// A project whose one service is the pinned Caddy the edge runs, as its image ships: a file
/// server on port 80, and its admin endpoint moved onto every interface by `CADDY_ADMIN`.
fn declared(root: &Path, greeting: &str) -> LocalProject {
    written(
        root,
        &format!(
            "\n[local.services.files]\nimage = \"{image}\"\nports = {{ http = 80, admin = 2019 }}\nenv = {{ CADDY_ADMIN = \"0.0.0.0:2019\", GREETING = \"{greeting}\" }}\nvolumes = {{ data = \"/data\" }}\nready = {{ http = \"/\", port = \"admin\" }}\n",
            image = LocalEdge::IMAGE
        ),
    )
}

fn written(root: &Path, services: &str) -> LocalProject {
    fs::create_dir_all(root).expect("a checkout");
    fs::write(
        root.join("fun.toml"),
        format!(
            "[project]\nname = \"serviceproof\"\n\n[local]\napexes = [\"serviceproof.test\"]\n{services}"
        ),
    )
    .expect("a manifest");
    LocalProject::load(root).expect("a project")
}

fn up(machine: &LocalMachine, project: &LocalProject, checkout: &Checkout) -> InstanceFacts {
    let report = machine
        .up(project, checkout, OffsetDateTime::now_utc())
        .expect("up");
    assert!(
        LoopbackPool::TESTS.holds(report.facts.address),
        "a test's instance is on {}, not the tests' pool",
        report.facts.address
    );
    let ran: Vec<&str> = report
        .services
        .iter()
        .map(|service| service.name().as_str())
        .collect();
    let declared: Vec<&str> = project
        .services()
        .iter()
        .map(|service| service.name().as_str())
        .collect();
    assert_eq!(ran, declared, "up reports every service it runs");
    report.facts
}

/// What `docker <args>` prints, trimmed.
fn docker(args: &[&str]) -> String {
    let out = Command::new("docker")
        .args(args)
        .output()
        .expect("docker runs");
    assert!(out.status.success(), "docker {args:?}: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// `curl` trusting `root` alone, `name` pinned to `address`, until the edge answers.
fn eventually(root: &Path, name: &str, address: Ipv4Addr) -> String {
    let started = Instant::now();
    loop {
        let out = Command::new("curl")
            .args(["-sS", "--max-time", "5", "--cacert"])
            .arg(root)
            .args(["--capath", "/nonexistent", "--resolve"])
            .arg(format!("{name}:443:{address}"))
            .arg(format!("https://{name}/"))
            .output()
            .expect("curl runs");
        let body = String::from_utf8_lossy(&out.stdout).into_owned();
        if out.status.success() || started.elapsed() > Duration::from_secs(20) {
            assert!(
                out.status.success(),
                "{name} at {address} never answered: {out:?}"
            );
            return body;
        }
        thread::sleep(Duration::from_millis(250));
    }
}

/// The first line the program behind `address:port` answers a `GET /config/` with.
fn asked(address: Ipv4Addr, port: u16) -> String {
    let mut stream = TcpStream::connect((address, port)).expect("the port accepts");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("a bound");
    write!(
        stream,
        "GET /config/ HTTP/1.1\r\nHost: {address}:{port}\r\nConnection: close\r\n\r\n"
    )
    .expect("asked");
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer.lines().next().unwrap_or_default().to_owned()
}

/// The service is served at its name by the edge, its other port answers on the instance's
/// address, and its variables say so.
fn is_served(project: &LocalProject, facts: &InstanceFacts) {
    let name = "files.served.serviceproof-lane.test";
    let page = eventually(&facts.root, name, facts.ip());
    assert!(page.contains("Caddy"), "the image's own page: {page}");
    let admin = asked(facts.ip(), 2019);
    assert!(admin.starts_with("HTTP/1.1 "), "the admin port: {admin}");
    assert_eq!(
        project.services().variables(facts),
        [
            (
                "FILES_ADMIN_ADDRESS".to_owned(),
                format!("{}:2019", facts.address)
            ),
            ("FILES_ORIGIN".to_owned(), format!("https://{name}")),
        ]
    );
}

/// Whether the volume the service keeps is still a volume on this machine.
fn volume_is_kept(key: &InstanceKey) -> bool {
    let volume = SERVICES.volume(key, &files(), "data");
    !docker(&[
        "volume",
        "ls",
        "-q",
        "--filter",
        &format!("name=^{volume}$"),
    ])
    .is_empty()
}

#[test]
fn a_service_runs_for_its_instance_and_is_served_at_its_name() {
    let _serial = one_at_a_time();
    let dir = tempfile::tempdir().expect("a directory");
    let machine = LocalMachine::with_edges(LocalState::at(dir.path().join("state")), platform());
    let root = dir.path().join("checkout");
    let project = declared(&root, "one");
    let checkout = Checkout::new(
        root.canonicalize().expect("real"),
        InstanceRole::Lane(InstanceLabel::parse("served").expect("a label")),
    );
    let key = InstanceKey::new(project.name().clone(), checkout.role().clone());
    let _started = Started(key.clone());
    let container = SERVICES.container(&key, &files());
    assert_eq!(
        container,
        "fundamental-local-service-77_serviceproof_lane-served_files"
    );

    let facts = up(&machine, &project, &checkout);
    assert!(SERVICES.running(&key, &files()).expect("docker answers"));
    is_served(&project, &facts);
    docker(&["exec", &container, "sh", "-c", "echo kept > /data/proof"]);

    // The same declaration leaves the container running; a changed one recreates it.
    let first = docker(&["inspect", "-f", "{{.Id}}", &container]);
    up(&machine, &project, &checkout);
    assert_eq!(docker(&["inspect", "-f", "{{.Id}}", &container]), first);
    let changed = declared(&root, "two");
    let facts = up(&machine, &changed, &checkout);
    assert_ne!(docker(&["inspect", "-f", "{{.Id}}", &container]), first);
    let env = docker(&["inspect", "-f", "{{json .Config.Env}}", &container]);
    assert!(env.contains("\"GREETING=two\""), "{env}");
    assert_eq!(docker(&["exec", &container, "cat", "/data/proof"]), "kept");
    is_served(&changed, &facts);

    // `forget` stops the service and keeps what it kept; the next `up` finds it.
    machine
        .forget(&changed, &checkout)
        .expect("nothing is left");
    assert!(SERVICES.present(&key).expect("docker answers").is_empty());
    assert!(volume_is_kept(&key), "a volume outlives its container");
    up(&machine, &changed, &checkout);
    assert_eq!(docker(&["exec", &container, "cat", "/data/proof"]), "kept");

    // A service taken out of the manifest is removed by the next `up`, and its origin with it.
    let bare = written(&root, "");
    up(&machine, &bare, &checkout);
    assert!(SERVICES.present(&key).expect("docker answers").is_empty());
    assert!(!EDGE.present(&key).expect("docker answers"));
    assert!(volume_is_kept(&key), "and still its volume stays");
}
