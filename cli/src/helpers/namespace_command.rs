//! [`NamespaceCommand`], a whole namespace an app's `commands` binary serves.

/// A namespace one framework command serves whole, as an app lists it in `commands_main!`.
///
/// `fun run <namespace>:<name>` forwards any name of it to the app's `commands` binary, which
/// knows the names and refuses the others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NamespaceCommand {
    pub namespace: &'static str,
    /// The one-line help shown by `fun run --list`.
    pub description: &'static str,
    pub app: String,
    /// Relative to the project root.
    pub declared_in: String,
}

/// A framework command that serves a namespace: the tails of the paths `commands_main!` lists it
/// by (through the umbrella crate or its own), the namespace, and its help line.
struct Framework {
    listed_as: &'static [&'static [&'static str]],
    namespace: &'static str,
    description: &'static str,
}

/// Every framework command that serves a namespace.
const FRAMEWORK: &[Framework] = &[Framework {
    listed_as: &[&["jobs", "jobs"], &["fundamental_jobs", "jobs"]],
    namespace: "jobs",
    description: "Fire a mounted job once: `fun run jobs:<name> --subject <id>`",
}];

impl NamespaceCommand {
    /// The name the `commands` binary lists a namespace-wide command under.
    const ANY_NAME: &'static str = "*";

    /// The namespace `app` serves by listing the path `segments` in `commands_main!`, when that
    /// path names a framework command that serves one, such as `fundamental::jobs::jobs`.
    pub(crate) fn listed_as(segments: &[String], app: &str, declared_in: &str) -> Option<Self> {
        let ends_with = |tail: &[&str]| {
            segments.len() >= tail.len()
                && segments
                    .iter()
                    .rev()
                    .zip(tail.iter().rev())
                    .all(|(segment, expected)| segment == expected)
        };
        let framework = FRAMEWORK
            .iter()
            .find(|framework| framework.listed_as.iter().any(|tail| ends_with(tail)))?;
        Some(Self {
            namespace: framework.namespace,
            description: framework.description,
            app: app.to_owned(),
            declared_in: declared_in.to_owned(),
        })
    }

    /// The address the `commands` binary's own `--list` prints: `<namespace>:*`.
    pub(crate) fn address(&self) -> String {
        format!("{}:{}", self.namespace, Self::ANY_NAME)
    }

    /// The address as a developer types it: `<namespace>:<name>`.
    pub(crate) fn usage(&self) -> String {
        format!("{}:<name>", self.namespace)
    }

    /// The half of the address after the namespace, as the `commands` binary lists it.
    pub(crate) fn name(&self) -> &'static str {
        Self::ANY_NAME
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> Vec<String> {
        text.split("::").map(str::to_owned).collect()
    }

    #[test]
    fn the_jobs_command_serves_the_jobs_namespace() {
        let served = NamespaceCommand::listed_as(
            &path("fundamental::jobs::jobs"),
            "worker",
            "apps/worker/src/bin/commands.rs",
        )
        .expect("a framework command");
        assert_eq!(served.namespace, "jobs");
        assert_eq!(served.app, "worker");
        assert_eq!(served.address(), "jobs:*");
        assert_eq!(served.usage(), "jobs:<name>");
        assert_eq!(served.name(), "*");
    }

    #[test]
    fn the_jobs_command_is_known_by_its_crate_path_too() {
        assert!(NamespaceCommand::listed_as(&path("fundamental_jobs::jobs"), "a", "f").is_some());
        assert!(NamespaceCommand::listed_as(&path("jobs::jobs"), "a", "f").is_some());
    }

    #[test]
    fn an_apps_own_command_serves_no_namespace() {
        assert!(NamespaceCommand::listed_as(&path("hello"), "a", "f").is_none());
        assert!(NamespaceCommand::listed_as(&path("jobs"), "a", "f").is_none());
        assert!(NamespaceCommand::listed_as(&path("module::reindex"), "a", "f").is_none());
    }
}
