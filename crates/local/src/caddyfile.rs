use crate::{InstanceFacts, LocalOrigins, LocalServices, Platform};

/// One instance's edge configuration: Caddy serving each declared origin on the instance's
/// address and port 443, proxying to the app's declared port, and each service that has a port
/// named `http` at its own name, proxying to that port.
///
/// - No admin API, no ACME, no `:80`.
/// - Every forwarded header a client sends is removed and none added: any local process can
///   send from any loopback address, so an address proves nothing.
/// - Only `GET`/`HEAD` under `/_fundamental/` is compressed, as in production.
/// - Any other host is `421`, and an SNI that disagrees with `Host` is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caddyfile(String);

/// Where the edge's container sees the instance's directory, holding `tls.pem` and this file.
pub(crate) const EDGE_DIR: &str = "/etc/fundamental";

/// The headers a client may send to claim where a request came from or what it was for.
const FORWARDED: &[&str] = &[
    "Forwarded",
    "X-Forwarded-For",
    "X-Forwarded-Host",
    "X-Forwarded-Proto",
    "X-Forwarded-Port",
    "X-Real-Ip",
];

impl Caddyfile {
    /// Renders the edge of the instance `facts` describes, serving `origins` and `services`,
    /// for `platform`.
    #[must_use]
    pub fn render(
        facts: &InstanceFacts,
        origins: &LocalOrigins,
        services: &LocalServices,
        platform: Platform,
    ) -> Self {
        let address = facts.address;
        let bind = platform.edge_bind(address);
        let mut out = format!(
            "# Written by `fun local up` for {key}; recreated, never reloaded.\n{{\n    admin off\n    auto_https off\n    persist_config off\n    default_bind {bind}\n    servers {{\n        strict_sni_host on\n    }}\n}}\n\n(fundamental_edge) {{\n    tls {EDGE_DIR}/tls.pem {EDGE_DIR}/tls.pem\n",
            key = facts.key,
        );
        for header in FORWARDED {
            out.push_str(&format!("    request_header -{header}\n"));
        }
        out.push_str("}\n");
        for origin in origins.iter() {
            let Some(name) = origin.name(facts) else {
                continue;
            };
            out.push_str(&format!(
                "\n# {var}: {app} {surface}\n",
                var = origin.var(),
                app = origin.app(),
                surface = origin.surface(),
            ));
            out.push_str(&proxied(&name, &upstream(facts, platform, origin.port())));
            out.push_str("    @fundamental_bundle {\n        method GET HEAD\n        path /_fundamental/*\n    }\n    encode @fundamental_bundle zstd gzip\n}\n");
        }
        for service in services.iter() {
            let Some(port) = service.http_port() else {
                continue;
            };
            for name in service.names(facts) {
                out.push_str(&format!(
                    "\n# {var}: service {service} http\n",
                    var = service.origin_var(),
                    service = service.name(),
                ));
                out.push_str(&proxied(&name, &upstream(facts, platform, port)));
                out.push_str("}\n");
            }
        }
        out.push_str("\nhttps://:443 {\n    import fundamental_edge\n    respond 421\n}\n");
        Self(out)
    }

    /// The configuration's text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Where the edge reaches `port` of the instance: its address on Linux (host network), the
/// host's loopback through `host.docker.internal` on macOS.
fn upstream(facts: &InstanceFacts, platform: Platform, port: u16) -> String {
    match platform {
        Platform::Linux => format!("{}:{port}", facts.address),
        Platform::MacOs => format!("host.docker.internal:{port}"),
    }
}

/// The site `name` up to and including its proxy to `upstream`, left open.
fn proxied(name: &str, upstream: &str) -> String {
    let mut site = format!(
        "https://{name}:443 {{\n    import fundamental_edge\n    reverse_proxy {upstream} {{\n"
    );
    for header in FORWARDED
        .iter()
        .filter(|header| header.starts_with("X-Forwarded"))
    {
        site.push_str(&format!("        header_up -{header}\n"));
    }
    site.push_str("    }\n");
    site
}

#[cfg(test)]
mod tests {
    use std::fs;

    use fundamental_manifest::Manifest;

    use super::Caddyfile;
    use crate::{
        InstanceFacts, InstanceKey, InstanceLabel, InstanceRole, LocalProject, LoopbackAddress,
        Platform, RootFingerprint,
    };

    #[test]
    fn a_wildcard_origin_is_one_site_for_every_name_under_its_label() {
        let dir = tempfile::tempdir().expect("a directory");
        fs::write(
            dir.path().join("fun.toml"),
            "[project]\nname = \"acme\"\n\n[apps.www.web]\nport = 3000\n\n[local]\napexes = [\"acme.test\"]\n\n[local.origins]\nPREVIEW_ORIGIN = { app = \"www\", host = \"*.preview\", apex = \"acme.test\" }\n",
        )
        .expect("a manifest");
        let project = LocalProject::from_manifest(&Manifest::discover(dir.path()).expect("found"))
            .expect("a project");
        let key = InstanceKey::new(project.name().clone(), InstanceRole::Main);
        let facts = InstanceFacts {
            suffixes: project
                .apexes()
                .iter()
                .map(|apex| (apex.clone(), key.role().suffix(apex)))
                .collect(),
            key,
            address: LoopbackAddress::new(9).expect("an address"),
            tls: "/s/tls.pem".into(),
            root: "/s/root.pem".into(),
            fingerprint: RootFingerprint::of_der(&[]),
        };

        let text = Caddyfile::render(
            &facts,
            project.origins(),
            project.services(),
            Platform::Linux,
        );

        assert!(
            text.as_str().contains("https://*.preview.acme.test:443 {\n    import fundamental_edge\n    reverse_proxy 127.0.0.9:3000 {"),
            "{}",
            text.as_str()
        );
    }

    #[test]
    fn the_edge_serves_each_origin_at_the_instances_names_and_nothing_else() {
        let dir = tempfile::tempdir().expect("a directory");
        fs::write(
            dir.path().join("fun.toml"),
            "[project]\nname = \"acme\"\n\n[apps.www.web]\nport = 3000\n\n[local]\napexes = [\"acme.test\"]\n\n[local.origins]\nWWW_ORIGIN = { app = \"www\", host = \"www\", apex = \"acme.test\" }\n",
        )
        .expect("a manifest");
        let project = LocalProject::from_manifest(&Manifest::discover(dir.path()).expect("found"))
            .expect("a project");
        let key = InstanceKey::new(
            project.name().clone(),
            InstanceRole::Lane(InstanceLabel::parse("fix-login").expect("a label")),
        );
        let facts = InstanceFacts {
            suffixes: project
                .apexes()
                .iter()
                .map(|apex| (apex.clone(), key.role().suffix(apex)))
                .collect(),
            key,
            address: LoopbackAddress::new(9).expect("an address"),
            tls: "/s/tls.pem".into(),
            root: "/s/root.pem".into(),
            fingerprint: RootFingerprint::of_der(&[]),
        };
        let linux = Caddyfile::render(
            &facts,
            project.origins(),
            project.services(),
            Platform::Linux,
        );
        let text = linux.as_str();
        for expected in [
            "admin off",
            "auto_https off",
            "default_bind 127.0.0.9",
            "strict_sni_host on",
            "https://www.fix-login.acme-lane.test:443 {",
            "reverse_proxy 127.0.0.9:3000 {",
            "request_header -X-Forwarded-For",
            "request_header -Forwarded",
            "request_header -X-Real-Ip",
            "header_up -X-Forwarded-For",
            "respond 421",
            "method GET HEAD\n        path /_fundamental/*",
            "encode @fundamental_bundle zstd gzip",
        ] {
            assert!(text.contains(expected), "missing {expected:?} in\n{text}");
        }
        assert!(!text.contains(":80"), "{text}");
        assert_eq!(
            text.matches("encode ").count(),
            1,
            "only the bundle is compressed, never an answer a session reads: {text}"
        );
        assert!(
            !text.contains("https://www.acme.test"),
            "a lane never serves main's name"
        );
        let mac = Caddyfile::render(
            &facts,
            project.origins(),
            project.services(),
            Platform::MacOs,
        );
        for expected in [
            "reverse_proxy host.docker.internal:3000",
            "default_bind 0.0.0.0",
        ] {
            assert!(mac.as_str().contains(expected), "{}", mac.as_str());
        }
    }

    #[test]
    fn a_service_with_an_http_port_is_a_site_under_each_of_its_apexes() {
        let dir = tempfile::tempdir().expect("a directory");
        fs::write(
            dir.path().join("fun.toml"),
            "[project]\nname = \"acme\"\n\n[local]\napexes = [\"acme.test\", \"shop.test\"]\n\n[local.services.mail]\nimage = \"axllent/mailpit:v1.21\"\nports = { smtp = 1025, http = 8025 }\n\n[local.services.queue]\nimage = \"nats:2.11\"\nports = { client = 4222 }\n\n[local.services.files]\nimage = \"minio/minio:latest\"\nports = { http = 9000 }\nhost = \"s3\"\napex = \"shop.test\"\n",
        )
        .expect("a manifest");
        let project = LocalProject::from_manifest(&Manifest::discover(dir.path()).expect("found"))
            .expect("a project");
        let key = InstanceKey::new(project.name().clone(), InstanceRole::Main);
        let facts = InstanceFacts {
            suffixes: project
                .apexes()
                .iter()
                .map(|apex| (apex.clone(), key.role().suffix(apex)))
                .collect(),
            key,
            address: LoopbackAddress::new(9).expect("an address"),
            tls: "/s/tls.pem".into(),
            root: "/s/root.pem".into(),
            fingerprint: RootFingerprint::of_der(&[]),
        };

        let linux = Caddyfile::render(
            &facts,
            project.origins(),
            project.services(),
            Platform::Linux,
        );
        let text = linux.as_str();

        for expected in [
            "# MAIL_ORIGIN: service mail http\nhttps://mail.acme.test:443 {\n    import fundamental_edge\n    reverse_proxy 127.0.0.9:8025 {\n        header_up -X-Forwarded-For\n",
            "https://mail.shop.test:443 {\n    import fundamental_edge\n    reverse_proxy 127.0.0.9:8025 {",
            "# FILES_ORIGIN: service files http\nhttps://s3.shop.test:443 {\n    import fundamental_edge\n    reverse_proxy 127.0.0.9:9000 {",
        ] {
            assert!(text.contains(expected), "missing {expected:?} in\n{text}");
        }
        for absent in ["1025", "4222", "queue", "s3.acme.test", "encode "] {
            assert!(!text.contains(absent), "{absent:?} in\n{text}");
        }
        let mac = Caddyfile::render(
            &facts,
            project.origins(),
            project.services(),
            Platform::MacOs,
        );
        assert!(
            mac.as_str()
                .contains("reverse_proxy host.docker.internal:8025 {"),
            "{}",
            mac.as_str()
        );
    }
}
