//! [`LocalServices`] — the containers a project adds to its local instance.

use std::collections::BTreeMap;

use fundamental_core::address::TestApex;
use fundamental_manifest::{KeyPath, Manifest};
use toml::Value;

use crate::{
    ApexSource, InstanceFacts, LocalError, LocalOrigins, LocalService, OriginHost, OriginVar,
};

/// Every service of a project's local instance, parsed from `[local.services]`:
///
/// ```toml
/// [local.services.mail]
/// image = "axllent/mailpit:v1.21"
/// ports = { smtp = 1025, http = 8025 }
/// ```
///
/// `fun local up` runs each as a container of the instance. The port named `http` is served by
/// the edge at `https://mail.<apex>` and reaches every app as `MAIL_ORIGIN`; every other port is
/// published on the instance's address and reaches every app as `MAIL_<PORT>_ADDRESS`. A service
/// has no `[local.origins]` entry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalServices {
    services: Vec<LocalService>,
    /// The apex each app is served under, which picks the origin it is given of a service
    /// served under several.
    app_apexes: BTreeMap<String, TestApex>,
}

impl LocalServices {
    /// Parses `table`, judging each entry against `apexes` and the project's `origins`.
    ///
    /// # Errors
    ///
    /// [`LocalError::ServicesInvalid`] (`LOCAL_029`) listing every problem at once.
    pub fn parse(
        table: &toml::Table,
        manifest: &Manifest,
        apexes: &ApexSource,
        origins: &LocalOrigins,
    ) -> Result<Self, LocalError> {
        let mut problems = Vec::new();
        let mut services = Vec::new();
        for (name, value) in table {
            match LocalService::parse(name, value, apexes.apexes()) {
                Ok(service) => services.push(service),
                Err(mut found) => problems.append(&mut found),
            }
        }
        problems.extend(shared_names(&services, origins));
        problems.extend(shared_variables(&services, origins));
        problems.extend(shared_ports(&services));
        if problems.is_empty() {
            let app_apexes = app_apexes(manifest, apexes, origins);
            Ok(Self {
                services,
                app_apexes,
            })
        } else {
            Err(LocalError::ServicesInvalid {
                problems: problems.join("\n"),
            })
        }
    }

    /// Every service, in name order.
    pub fn iter(&self) -> impl Iterator<Item = &LocalService> {
        self.services.iter()
    }

    /// Whether the project declares no service.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.services.is_empty()
    }

    /// Whether the edge serves any of them: whether one has a port named `http`.
    #[must_use]
    pub fn any_origin(&self) -> bool {
        self.services
            .iter()
            .any(|service| service.http_port().is_some())
    }

    /// Every service's variables for the instance `facts` describes, as `fun local env` prints
    /// them: a service served under several apexes has its origin under the first.
    #[must_use]
    pub fn variables(&self, facts: &InstanceFacts) -> Vec<(String, String)> {
        self.services
            .iter()
            .flat_map(|service| service.variables(facts, None))
            .collect()
    }

    /// What `fun dev` gives `app`: every service's variables, each origin under the app's own
    /// apex when the service is served under it.
    #[must_use]
    pub fn environment(&self, facts: &InstanceFacts, app: &str) -> BTreeMap<String, String> {
        let own = self.app_apexes.get(app);
        self.services
            .iter()
            .flat_map(|service| service.variables(facts, own))
            .collect()
    }
}

/// A problem for each name a service would share with an app's origin or another service.
fn shared_names(services: &[LocalService], origins: &LocalOrigins) -> Vec<String> {
    let mut problems = Vec::new();
    let mut served: BTreeMap<(String, &TestApex), String> = origins
        .iter()
        .filter_map(|origin| match origin.host() {
            OriginHost::Label(label) => Some((
                (label.as_str().to_owned(), origin.apex()),
                format!("`{}` in `[local.origins]`", origin.var()),
            )),
            OriginHost::Suffix | OriginHost::EveryLabelUnder(_) => None,
        })
        .collect();
    for service in services.iter().filter(|s| s.http_port().is_some()) {
        for apex in service.apexes() {
            let at = (service.host().as_str().to_owned(), apex);
            let holder = format!("the service `{}`", service.name());
            if let Some(other) = served.insert(at, holder) {
                problems.push(format!(
                    "`{}`: {other} is already served at {} under {apex}",
                    service.name(),
                    service.host()
                ));
            }
        }
    }
    problems
}

/// A problem for each variable that is not a service's to use, or that two things would set.
fn shared_variables(services: &[LocalService], origins: &LocalOrigins) -> Vec<String> {
    let mut problems = Vec::new();
    let mut set: BTreeMap<String, String> = origins
        .iter()
        .map(|origin| (origin.var().to_string(), "`[local.origins]`".to_owned()))
        .collect();
    for service in services {
        for variable in service.variable_names() {
            if let Err(why) = OriginVar::parse(&variable) {
                problems.push(format!("`{}`: {why}", service.name()));
            }
            let setter = format!("the service `{}`", service.name());
            if let Some(other) = set.insert(variable.clone(), setter) {
                problems.push(format!(
                    "`{}`: its variable `{variable}` is already set by {other}",
                    service.name()
                ));
            }
        }
    }
    problems
}

/// A problem for each port number two services would both publish on the instance's address.
fn shared_ports(services: &[LocalService]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut published: BTreeMap<u16, String> = BTreeMap::new();
    for service in services {
        for (port, number) in service.ports() {
            let publisher = format!("`{port}` of the service `{}`", service.name());
            if let Some(other) = published.insert(*number, publisher) {
                problems.push(format!(
                    "`{}`: its port `{port} = {number}` is already published on the instance's address by {other}",
                    service.name()
                ));
            }
        }
    }
    problems
}

/// The apex each app is served under: its brand's in a project with brands, and otherwise the
/// apex of its first origin in `[local.origins]`.
fn app_apexes(
    manifest: &Manifest,
    apexes: &ApexSource,
    origins: &LocalOrigins,
) -> BTreeMap<String, TestApex> {
    let mut own = BTreeMap::new();
    for origin in origins.iter() {
        own.entry(origin.app().as_str().to_owned())
            .or_insert_with(|| origin.apex().clone());
    }
    let apps = manifest
        .get(&KeyPath::from_segments(["apps"]))
        .and_then(Value::as_table);
    for (app, settings) in apps.into_iter().flatten() {
        let brand = settings.get("brand").and_then(Value::as_str);
        if let Some(apex) = brand.and_then(|code| apexes.brand(code)) {
            own.insert(app.clone(), apex.clone());
        }
    }
    own
}

#[cfg(test)]
mod tests {
    use std::fs;

    use fundamental_core::Error as _;
    use fundamental_manifest::Manifest;

    use crate::{
        InstanceFacts, InstanceKey, InstanceLabel, InstanceRole, LocalError, LocalProject,
        LoopbackAddress, RootFingerprint,
    };

    const BASE: &str = "[project]\nname = \"acme\"\n\n[apps.www.web]\nport = 3000\n\n[apps.shop.web]\nport = 3100\n\n[local]\napexes = [\"acme.test\", \"shop.test\"]\n\n[local.origins]\nWWW_ORIGIN = { app = \"www\", host = \"www\", apex = \"acme.test\" }\nSHOP_ORIGIN = { app = \"shop\", host = \"www\", apex = \"shop.test\" }\n\n";

    const MAIL: &str = "[local.services.mail]\nimage = \"axllent/mailpit:v1.21\"\nports = { smtp = 1025, http = 8025 }\nenv = { MP_SMTP_AUTH_ACCEPT_ANY = \"1\" }\nvolumes = { data = \"/data\" }\nready = { http = \"/readyz\", port = \"smtp\" }\n";

    fn project(services: &str) -> Result<LocalProject, LocalError> {
        let dir = tempfile::tempdir().expect("a directory");
        fs::write(dir.path().join("fun.toml"), format!("{BASE}{services}")).expect("a manifest");
        Manifest::discover(dir.path())
            .map_err(LocalError::from)
            .and_then(|manifest| LocalProject::from_manifest(&manifest))
    }

    fn facts(project: &LocalProject, role: InstanceRole) -> InstanceFacts {
        let key = InstanceKey::new(project.name().clone(), role);
        InstanceFacts {
            suffixes: project
                .apexes()
                .iter()
                .map(|apex| (apex.clone(), key.role().suffix(apex)))
                .collect(),
            key,
            address: LoopbackAddress::new(7).expect("an address"),
            tls: "/s/tls.pem".into(),
            root: "/s/root.pem".into(),
            fingerprint: RootFingerprint::of_der(&[]),
        }
    }

    fn problems(services: &str) -> String {
        let error = project(services).expect_err("refused");
        assert_eq!(error.error_code(), "LOCAL_029");
        assert_eq!(error.http_status_code(), 400);
        error.to_string()
    }

    #[test]
    fn a_service_is_an_image_its_named_ports_and_what_it_keeps() {
        let project = project(MAIL).expect("a valid service");
        let services: Vec<_> = project.services().iter().collect();
        assert_eq!(services.len(), 1);
        let mail = services[0];
        assert_eq!(mail.name().as_str(), "mail");
        assert_eq!(mail.image(), "axllent/mailpit:v1.21");
        assert_eq!(mail.http_port(), Some(8025));
        assert_eq!(mail.ports().get("smtp"), Some(&1025));
        assert_eq!(
            mail.env()
                .get("MP_SMTP_AUTH_ACCEPT_ANY")
                .map(String::as_str),
            Some("1")
        );
        assert_eq!(
            mail.volumes().get("data").map(String::as_str),
            Some("/data")
        );
        assert_eq!(mail.host().as_str(), "mail");
        let ready = mail.ready().expect("a health check");
        assert_eq!(
            (ready.http(), ready.port()),
            (Some("/readyz"), Some("smtp"))
        );
        assert!(project.services().any_origin());
    }

    #[test]
    fn a_service_is_served_under_every_apex_unless_one_is_named() {
        let everywhere = project(MAIL).expect("valid");
        let main = facts(&everywhere, InstanceRole::Main);
        let mail = everywhere.services().iter().next().expect("mail");
        assert_eq!(mail.names(&main), ["mail.acme.test", "mail.shop.test"]);

        let narrowed =
            project(&format!("{MAIL}host = \"inbox\"\napex = \"shop.test\"\n")).expect("valid");
        let lane = InstanceRole::Lane(InstanceLabel::parse("fix-login").expect("a label"));
        let lane = facts(&narrowed, lane);
        let mail = narrowed.services().iter().next().expect("mail");
        assert_eq!(mail.names(&lane), ["inbox.fix-login.shop-lane.test"]);
    }

    #[test]
    fn the_http_port_is_an_origin_and_every_other_port_an_address() {
        let project = project(MAIL).expect("valid");
        let main = facts(&project, InstanceRole::Main);
        assert_eq!(
            project.services().variables(&main),
            [
                (
                    "MAIL_ORIGIN".to_owned(),
                    "https://mail.acme.test".to_owned()
                ),
                ("MAIL_SMTP_ADDRESS".to_owned(), "127.0.0.7:1025".to_owned()),
            ]
        );
    }

    #[test]
    fn an_app_is_given_the_origin_under_its_own_apex() {
        let project = project(MAIL).expect("valid");
        let main = facts(&project, InstanceRole::Main);
        let origin = |app: &str| {
            project
                .services()
                .environment(&main, app)
                .remove("MAIL_ORIGIN")
        };
        assert_eq!(origin("www").as_deref(), Some("https://mail.acme.test"));
        assert_eq!(origin("shop").as_deref(), Some("https://mail.shop.test"));
        assert_eq!(origin("worker").as_deref(), Some("https://mail.acme.test"));
        let narrowed = super::LocalServices::clone(
            self::project(&format!("{MAIL}apex = \"acme.test\"\n"))
                .expect("valid")
                .services(),
        );
        assert_eq!(
            narrowed
                .environment(&main, "shop")
                .get("MAIL_ORIGIN")
                .map(String::as_str),
            Some("https://mail.acme.test"),
            "a service not served under the app's apex is given where it is served"
        );
    }

    #[test]
    fn a_brand_projects_app_is_given_the_origin_under_its_brand() {
        let dir = tempfile::tempdir().expect("a directory");
        fs::write(
            dir.path().join("fun.toml"),
            format!(
                "[project]\nname = \"acme\"\n\n[apps.www]\nbrand = \"shop\"\n\n[apps.www.web]\nport = 3000\n\n[local]\nbrands = {{ acme = \"acme.test\", shop = \"shop.test\" }}\n\n{MAIL}"
            ),
        )
        .expect("a manifest");
        let project = LocalProject::load(dir.path()).expect("a project");
        let main = facts(&project, InstanceRole::Main);
        assert_eq!(
            project
                .services()
                .environment(&main, "www")
                .get("MAIL_ORIGIN")
                .map(String::as_str),
            Some("https://mail.shop.test")
        );
    }

    #[test]
    fn a_service_without_a_port_named_http_has_no_origin() {
        let project = project(
            "[local.services.queue]\nimage = \"nats:2.11\"\nports = { client = 4222, monitor = 8222 }\n",
        )
        .expect("valid");
        let main = facts(&project, InstanceRole::Main);
        let queue = project.services().iter().next().expect("queue");
        assert!(
            queue.names(&main).is_empty(),
            "nothing is guessed from a number"
        );
        assert!(!project.services().any_origin());
        assert_eq!(
            project.services().variables(&main),
            [
                (
                    "QUEUE_CLIENT_ADDRESS".to_owned(),
                    "127.0.0.7:4222".to_owned()
                ),
                (
                    "QUEUE_MONITOR_ADDRESS".to_owned(),
                    "127.0.0.7:8222".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn every_problem_in_the_services_is_reported_at_once() {
        let message = problems(
            "[local.services.My_Mail]\nimage = \"a:1\"\n\n[local.services.noimage]\nports = { http = 80 }\n\n[local.services.option]\nimage = \"--privileged\"\n\n[local.services.ports]\nimage = \"a:1\"\nports = { http = 0, big = 70000, a = 25, b = 25, Bad = 1 }\n\n[local.services.env]\nimage = \"a:1\"\nenv = { \"A=B\" = \"1\" }\n\n[local.services.vol]\nimage = \"a:1\"\nvolumes = { data = \"data\", one = \"/x\", two = \"/x\" }\n\n[local.services.host]\nimage = \"a:1\"\nhost = \"a.b\"\n\n[local.services.apex]\nimage = \"a:1\"\napex = \"other.test\"\n\n[local.services.ready]\nimage = \"a:1\"\nports = { smtp = 25 }\nready = { http = \"readyz\", port = \"imap\" }\n\n[local.services.empty]\nimage = \"a:1\"\nready = {}\n",
        );
        for expected in [
            "`My_Mail` is not a service name",
            "`noimage`: `image` names no image to run",
            "`option`: image `--privileged` is not an image reference",
            "`ports`: port `http = 0` is not a port",
            "`ports`: port `big = 70000` is not a port",
            "`ports`: ports `a` and `b` are both 25",
            "`ports`: port name `Bad`",
            "`env`: env `A=B` is not an environment variable name",
            "`vol`: volume `data = \"data\"` is not an absolute path",
            "`vol`: volumes `one` and `two` are both kept at /x",
            "`host`: host `a.b` is not one lower-case DNS label",
            "`apex`: apex `other.test` is not one of the project's apexes",
            "`ready`: `ready.http` asks the port named `http`",
            "`ready`: `ready.http = \"readyz\"` is not a path",
            "`ready`: `ready.port` names `imap`",
            "`empty`: `ready` names neither",
        ] {
            assert!(
                message.contains(expected),
                "missing {expected:?} in {message}"
            );
        }
    }

    #[test]
    fn an_unknown_key_is_refused() {
        let message = problems("[local.services.mail]\nimage = \"a:1\"\ncommand = \"serve\"\n");
        assert!(
            message.contains("`mail` is not `{ image, ports, env, volumes, host, apex, ready }`")
                && message.contains("command"),
            "{message}"
        );
        let message =
            problems("[local.services.mail]\nimage = \"a:1\"\nready = { tcp = \"smtp\" }\n");
        assert!(message.contains("tcp"), "{message}");
    }

    #[test]
    fn a_service_never_takes_a_name_or_a_variable_that_is_held() {
        let message = problems(
            "[local.services.www]\nimage = \"a:1\"\nports = { http = 80 }\napex = \"acme.test\"\n\n[local.services.inbox]\nimage = \"a:1\"\nports = { http = 81 }\n\n[local.services.mail]\nimage = \"a:1\"\nports = { http = 82 }\nhost = \"inbox\"\napex = \"shop.test\"\n\n[local.services.a]\nimage = \"a:1\"\nports = { b-c = 1 }\n\n[local.services.a-b]\nimage = \"a:1\"\nports = { c = 1 }\n\n[local.services.fundamental]\nimage = \"a:1\"\nports = { http = 83 }\n",
        );
        for expected in [
            "`www`: `WWW_ORIGIN` in `[local.origins]` is already served at www under acme.test",
            "`www`: its variable `WWW_ORIGIN` is already set by `[local.origins]`",
            "`mail`: the service `inbox` is already served at inbox under shop.test",
            "`a-b`: its variable `A_B_C_ADDRESS` is already set by the service `a`",
            "`fundamental`: `FUNDAMENTAL_ORIGIN` is in the `FUNDAMENTAL_` namespace",
            "`a-b`: its port `c = 1` is already published on the instance's address by `b-c` of the service `a`",
        ] {
            assert!(
                message.contains(expected),
                "missing {expected:?} in {message}"
            );
        }
    }

    #[test]
    fn a_service_without_a_port_shares_no_name() {
        project("[local.services.www]\nimage = \"a:1\"\nports = { worker = 9000 }\n")
            .expect("no origin, so no name to share");
    }

    #[test]
    fn a_project_without_services_declares_none() {
        let project = project("").expect("valid");
        assert!(project.services().is_empty());
        assert!(!project.services().any_origin());
    }
}
