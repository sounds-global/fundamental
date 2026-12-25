//! [`LocalService`] — one container a project adds to its local instance.

use std::collections::BTreeMap;

use fundamental_core::address::{DnsLabel, TestApex};
use serde::Deserialize;

use crate::{ApexSet, InstanceFacts, ServiceName, ServiceReady};

/// One parsed `[local.services.<name>]` entry: an image `fun local up` runs for the instance.
///
/// ```toml
/// [local.services.mail]
/// image = "axllent/mailpit:v1.21"
/// ports = { smtp = 1025, http = 8025 }      # name -> the port the program in the image listens on
/// env = { MP_SMTP_AUTH_ACCEPT_ANY = "1" }   # passed into the container
/// volumes = { data = "/data" }              # name -> where the container keeps it
/// ready = { http = "/readyz" }              # what `up` waits for
/// host = "inbox"                            # served at inbox.<apex>; default: the service's name
/// apex = "acme.test"                        # only this apex; default: every apex of the project
/// ```
///
/// Only the port named `http` is served by the edge, at `https://<host>.<apex>`; every other
/// port is published on the instance's own address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalService {
    name: ServiceName,
    image: String,
    ports: BTreeMap<String, u16>,
    env: BTreeMap<String, String>,
    volumes: BTreeMap<String, String>,
    host: DnsLabel,
    apexes: Vec<TestApex>,
    ready: Option<ServiceReady>,
}

/// One entry as written.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ServiceRow {
    #[serde(default)]
    image: Option<String>,
    #[serde(default)]
    ports: BTreeMap<String, i64>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    volumes: BTreeMap<String, String>,
    #[serde(default)]
    host: Option<String>,
    #[serde(default)]
    apex: Option<String>,
    #[serde(default)]
    ready: Option<ReadyRow>,
}

/// `ready` as written.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadyRow {
    #[serde(default)]
    http: Option<String>,
    #[serde(default)]
    port: Option<String>,
}

impl LocalService {
    /// The name of the one port the edge serves.
    pub const HTTP: &'static str = "http";

    /// Parses the entry `name`, judging its `apex` against `apexes`.
    ///
    /// # Errors
    ///
    /// Every problem in the entry, each a sentence for [`LocalError::ServicesInvalid`].
    ///
    /// [`LocalError::ServicesInvalid`]: crate::LocalError::ServicesInvalid
    pub(crate) fn parse(
        name: &str,
        value: &toml::Value,
        apexes: &ApexSet,
    ) -> Result<Self, Vec<String>> {
        let row = value.clone().try_into::<ServiceRow>().map_err(|error| {
            vec![format!(
                "`{name}` is not `{{ image, ports, env, volumes, host, apex, ready }}`: {}",
                error.message()
            )]
        })?;
        let mut problems = Vec::new();
        let parsed = ServiceName::parse(name);
        if parsed.is_none() {
            problems.push(format!(
                "`{name}` is not a service name: a lower-case letter, then up to {} lower-case letters, digits and single inner `-`",
                ServiceName::MAX - 1
            ));
        }
        let image = row.image(name, &mut problems);
        let ports = row.ports(name, &mut problems);
        row.check_env(name, &mut problems);
        row.check_volumes(name, &mut problems);
        let host = row.host(name, &mut problems);
        let apexes = row.apexes(name, apexes, &mut problems);
        let ready = row.ready(name, &ports, &mut problems);
        match (parsed, host) {
            (Some(name), Some(host)) if problems.is_empty() => Ok(Self {
                name,
                image,
                ports,
                env: row.env,
                volumes: row.volumes,
                host,
                apexes,
                ready,
            }),
            _ => Err(problems),
        }
    }

    /// The service's name, the key of its table.
    #[must_use]
    pub const fn name(&self) -> &ServiceName {
        &self.name
    }

    /// The image its container runs, as written.
    #[must_use]
    pub fn image(&self) -> &str {
        &self.image
    }

    /// Every port the program in the image listens on, by its name.
    #[must_use]
    pub const fn ports(&self) -> &BTreeMap<String, u16> {
        &self.ports
    }

    /// The port named `http`, which the edge serves, when the service has one.
    #[must_use]
    pub fn http_port(&self) -> Option<u16> {
        self.ports.get(Self::HTTP).copied()
    }

    /// What the container is given as its environment.
    #[must_use]
    pub const fn env(&self) -> &BTreeMap<String, String> {
        &self.env
    }

    /// Each volume's name and where the container keeps it.
    #[must_use]
    pub const fn volumes(&self) -> &BTreeMap<String, String> {
        &self.volumes
    }

    /// The label its origin is served at, in front of the instance's suffix.
    #[must_use]
    pub const fn host(&self) -> &DnsLabel {
        &self.host
    }

    /// Every apex its origin is served under, in name order.
    #[must_use]
    pub fn apexes(&self) -> &[TestApex] {
        &self.apexes
    }

    /// What `up` waits for, when the service declares it.
    #[must_use]
    pub const fn ready(&self) -> Option<&ServiceReady> {
        self.ready.as_ref()
    }

    /// The variable its origin reaches every app under, `MAIL_ORIGIN`.
    #[must_use]
    pub fn origin_var(&self) -> String {
        format!("{}_ORIGIN", ServiceName::variable_part(self.name.as_str()))
    }

    /// The variable the address of its port `port` reaches every app under, `MAIL_SMTP_ADDRESS`.
    #[must_use]
    pub fn address_var(&self, port: &str) -> String {
        format!(
            "{}_{}_ADDRESS",
            ServiceName::variable_part(self.name.as_str()),
            ServiceName::variable_part(port)
        )
    }

    /// Every variable the service gives an app: its origin when it has a port named `http`, and
    /// the address of every other port.
    #[must_use]
    pub fn variable_names(&self) -> Vec<String> {
        self.ports
            .keys()
            .map(|port| {
                if port == Self::HTTP {
                    self.origin_var()
                } else {
                    self.address_var(port)
                }
            })
            .collect()
    }

    /// Every name the edge of the instance `facts` describes serves the service at
    /// (`mail.acme.test`, `mail.fix-login.acme-lane.test`); none without a port named `http`.
    #[must_use]
    pub fn names(&self, facts: &InstanceFacts) -> Vec<String> {
        if self.http_port().is_none() {
            return Vec::new();
        }
        self.apexes
            .iter()
            .filter_map(|apex| self.name_under(facts, apex))
            .collect()
    }

    /// The variables for that instance, the origin under `own` when the service is served under
    /// it and under its first apex otherwise.
    #[must_use]
    pub fn variables(
        &self,
        facts: &InstanceFacts,
        own: Option<&TestApex>,
    ) -> Vec<(String, String)> {
        let apex = own
            .filter(|apex| self.apexes.contains(apex))
            .or_else(|| self.apexes.first());
        self.ports
            .iter()
            .filter_map(|(port, number)| {
                if port == Self::HTTP {
                    let name = self.name_under(facts, apex?)?;
                    Some((self.origin_var(), format!("https://{name}")))
                } else {
                    Some((
                        self.address_var(port),
                        format!("{}:{number}", facts.address),
                    ))
                }
            })
            .collect()
    }

    fn name_under(&self, facts: &InstanceFacts, apex: &TestApex) -> Option<String> {
        facts
            .suffix(apex)
            .map(|suffix| suffix.name(Some(self.host.as_str())))
    }
}

impl ServiceRow {
    /// The image, which Docker must read as an image and never as an option.
    fn image(&self, name: &str, problems: &mut Vec<String>) -> String {
        let image = self.image.clone().unwrap_or_default();
        if image.is_empty() {
            problems.push(format!("`{name}`: `image` names no image to run"));
        } else if image.starts_with('-')
            || image.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            problems.push(format!(
                "`{name}`: image `{}` is not an image reference",
                image.escape_debug()
            ));
        }
        image
    }

    /// The ports, each named as a service is and each number once.
    fn ports(&self, name: &str, problems: &mut Vec<String>) -> BTreeMap<String, u16> {
        let mut ports = BTreeMap::new();
        let mut numbers: BTreeMap<u16, &str> = BTreeMap::new();
        for (port, number) in &self.ports {
            if !ServiceName::is_name(port) {
                problems.push(format!(
                    "`{name}`: port name `{}` is not a lower-case letter, then lower-case letters, digits and single inner `-`",
                    port.escape_debug()
                ));
                continue;
            }
            let Some(number) = u16::try_from(*number).ok().filter(|number| *number > 0) else {
                problems.push(format!(
                    "`{name}`: port `{port} = {number}` is not a port (1 to 65535)"
                ));
                continue;
            };
            if let Some(other) = numbers.insert(number, port) {
                problems.push(format!(
                    "`{name}`: ports `{other}` and `{port}` are both {number}"
                ));
            }
            ports.insert(port.clone(), number);
        }
        ports
    }

    /// The environment, each line of the file Docker reads it from one name and one value.
    fn check_env(&self, name: &str, problems: &mut Vec<String>) {
        for (variable, value) in &self.env {
            if value.contains(['\n', '\r', '\0']) {
                problems.push(format!(
                    "`{name}`: the value of env `{}` holds a line break, which a container's environment file cannot carry",
                    variable.escape_debug()
                ));
            }
            let mut bytes = variable.bytes();
            let shaped = bytes
                .next()
                .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
                && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
            if !shaped {
                problems.push(format!(
                    "`{name}`: env `{}` is not an environment variable name",
                    variable.escape_debug()
                ));
            }
        }
    }

    fn check_volumes(&self, name: &str, problems: &mut Vec<String>) {
        let mut paths: BTreeMap<&str, &str> = BTreeMap::new();
        for (volume, path) in &self.volumes {
            if !ServiceName::is_name(volume) {
                problems.push(format!(
                    "`{name}`: volume name `{}` is not a lower-case letter, then lower-case letters, digits and single inner `-`",
                    volume.escape_debug()
                ));
            }
            let absolute = path.len() > 1
                && path.starts_with('/')
                && !path.chars().any(|c| c == ':' || c.is_control());
            if !absolute {
                problems.push(format!(
                    "`{name}`: volume `{volume} = \"{}\"` is not an absolute path in the container",
                    path.escape_debug()
                ));
            }
            if let Some(other) = paths.insert(path, volume) {
                problems.push(format!(
                    "`{name}`: volumes `{other}` and `{volume}` are both kept at {path}"
                ));
            }
        }
    }

    /// The label the origin is served at: `host`, or the service's name.
    fn host(&self, name: &str, problems: &mut Vec<String>) -> Option<DnsLabel> {
        let written = self.host.as_deref().unwrap_or(name);
        let host = DnsLabel::parse(written);
        if host.is_none() && self.host.is_some() {
            problems.push(format!(
                "`{name}`: host `{}` is not one lower-case DNS label",
                written.escape_debug()
            ));
        }
        host
    }

    /// The apexes the origin is served under: `apex`, or every apex of the project.
    fn apexes(&self, name: &str, declared: &ApexSet, problems: &mut Vec<String>) -> Vec<TestApex> {
        let Some(written) = self.apex.as_deref() else {
            return declared.iter().cloned().collect();
        };
        match TestApex::parse(written).filter(|apex| declared.contains(apex)) {
            Some(apex) => vec![apex],
            None => {
                problems.push(format!(
                    "`{name}`: apex `{}` is not one of the project's apexes ({declared})",
                    written.escape_debug()
                ));
                Vec::new()
            }
        }
    }

    /// What `up` waits for, each part naming a declared port.
    fn ready(
        &self,
        name: &str,
        ports: &BTreeMap<String, u16>,
        problems: &mut Vec<String>,
    ) -> Option<ServiceReady> {
        let row = self.ready.as_ref()?;
        if row.http.is_none() && row.port.is_none() {
            problems.push(format!(
                "`{name}`: `ready` names neither `http` (a path) nor `port` (a port's name)"
            ));
        }
        if let Some(path) = row.http.as_deref() {
            if !ports.contains_key(LocalService::HTTP) {
                problems.push(format!(
                    "`{name}`: `ready.http` asks the port named `http`, and the service declares none"
                ));
            }
            if !path.starts_with('/') || path.chars().any(|c| c.is_whitespace() || c.is_control()) {
                problems.push(format!(
                    "`{name}`: `ready.http = \"{}\"` is not a path starting with `/`",
                    path.escape_debug()
                ));
            }
        }
        if let Some(port) = row
            .port
            .as_deref()
            .filter(|port| !ports.contains_key(*port))
        {
            problems.push(format!(
                "`{name}`: `ready.port` names `{}`, which is not one of the service's ports",
                port.escape_debug()
            ));
        }
        Some(ServiceReady {
            http: row.http.clone(),
            port: row.port.clone(),
        })
    }
}
