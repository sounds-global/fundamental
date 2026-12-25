//! [`LocalTypedb`] — the machine's TypeDB node, holding each project's graph databases.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use tracing::{info, instrument};

use crate::tool::{ask, run};
use crate::{LocalError, TypedbLogin, TypedbStore};

/// The machine's one TypeDB node, on `127.0.0.1:1729` in plain text, its data in a named volume.
///
/// The node keeps the server's own `admin`, which only this machine's loopback reaches; an app
/// whose settings name another user gets that user, with the password the settings write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTypedb;

/// How long a new node may take to answer before `up` gives up on it.
const READY_WITHIN: Duration = Duration::from_secs(120);

/// The sign-in of the user every TypeDB server starts with.
const ADMIN: &str = r#"{"username":"admin","password":"password"}"#;

/// Asks the node's HTTP endpoint from inside its container, which holds `bash` and no HTTP
/// client: signs in with `$3`, sends `$1 $2` with the body on stdin's first line, and prints the
/// status when it is a success or 404.
const ASK: &str = r#"set -euo pipefail
LC_ALL=C
body=
IFS= read -r body || true
ask() {
  exec 3<>/dev/tcp/127.0.0.1/8000
  printf '%s %s HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\n%sContent-Length: %s\r\n\r\n%s' "$1" "$2" "$3" "${#4}" "$4" >&3
  cat <&3
  exec 3<&-
}
answer=$(ask POST /v1/signin '' "$3")
token=${answer#*\"token\":\"}
if [ "$token" = "$answer" ]; then
  printf '%s\n' "$answer" >&2
  exit 1
fi
token=${token%%\"*}
answer=$(ask "$1" "$2" "Authorization: Bearer $token"$'\r\n' "$body")
status=${answer#* }
status=${status%% *}
case "$status" in
  2??|404) printf '%s\n' "$status" ;;
  *) printf '%s\n' "$answer" >&2; exit 1 ;;
esac
"#;

impl LocalTypedb {
    /// The engine, by its release tag: the one the framework's driver is held to.
    pub const IMAGE: &'static str = "typedb/typedb:3.15.0";
    /// The container's name, and its volume's.
    pub const CONTAINER: &'static str = "fundamental-local-typedb";

    /// `docker run` for the node.
    pub(crate) fn start_args() -> Vec<String> {
        [
            "run",
            "-d",
            "--name",
            Self::CONTAINER,
            "--restart",
            "unless-stopped",
            // The HTTP endpoint on 8000 is asked from inside the container and never published.
            "-p",
            "127.0.0.1:1729:1729",
            "-v",
            "fundamental-local-typedb:/var/lib/typedb/data",
            Self::IMAGE,
            "--diagnostics.reporting.metrics=false",
            "--diagnostics.reporting.errors=false",
        ]
        .map(str::to_owned)
        .to_vec()
    }

    /// `docker exec` asking the node `method path`, the body read from stdin.
    pub(crate) fn ask_args(method: &str, path: &str) -> Vec<String> {
        [
            "exec",
            "-i",
            Self::CONTAINER,
            "bash",
            "-c",
            ASK,
            "http",
            method,
            path,
            ADMIN,
        ]
        .map(str::to_owned)
        .to_vec()
    }

    /// The body that sets a user's password, as one line of JSON.
    pub(crate) fn password_body(login: &TypedbLogin) -> String {
        let mut escaped = String::with_capacity(login.password().len());
        for c in login.password().chars() {
            match c {
                '"' => escaped.push_str("\\\""),
                '\\' => escaped.push_str("\\\\"),
                c if c.is_control() => {
                    let _ = write!(escaped, "\\u{:04x}", u32::from(c));
                }
                c => escaped.push(c),
            }
        }
        format!("{{\"password\":\"{escaped}\"}}\n")
    }

    /// Whether the node's container runs.
    ///
    /// # Errors
    ///
    /// [`LocalError::ToolFailed`] (`LOCAL_012`) when Docker cannot be asked.
    pub fn running() -> Result<bool, LocalError> {
        let filter = format!("name=^{}$", Self::CONTAINER);
        let running = run(
            "docker",
            &[
                "ps",
                "-q",
                "--filter",
                &filter,
                "--filter",
                "status=running",
            ],
            None,
        )?;
        Ok(!running.trim().is_empty())
    }

    /// Starts the node unless it runs, waits until it answers, and creates each missing database
    /// and user; a user that is there gets the password its settings write.
    ///
    /// # Errors
    ///
    /// [`LocalError::ToolFailed`] (`LOCAL_012`) when Docker or a request fails;
    /// [`LocalError::TypedbNotReady`] (`LOCAL_028`) when the node does not answer in time.
    #[instrument(skip_all, fields(stores = stores.len()))]
    pub fn ensure(self, stores: &[TypedbStore]) -> Result<(), LocalError> {
        Self::start_unless_running()?;
        Self::wait_until_ready()?;
        for store in stores {
            Self::create_unless_held(store.database())?;
            if let Some(login) = store.login() {
                Self::hold_login(login)?;
            }
        }
        Ok(())
    }

    fn start_unless_running() -> Result<(), LocalError> {
        if !Self::running()? {
            // A stopped node of an earlier start; its data stays in the volume.
            let _ = ask("docker", &["rm", "-f", Self::CONTAINER]);
            run("docker", &Self::start_args(), None)?;
            info!(container = Self::CONTAINER, "local.typedb_started");
        }
        Ok(())
    }

    fn wait_until_ready() -> Result<(), LocalError> {
        let started = Instant::now();
        while ask("docker", &Self::ask_args("GET", "/v1/databases")).is_err() {
            if started.elapsed() > READY_WITHIN {
                return Err(LocalError::TypedbNotReady {
                    seconds: READY_WITHIN.as_secs(),
                });
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        Ok(())
    }

    /// Whether the node holds what `path` names.
    fn holds(path: &str) -> Result<bool, LocalError> {
        Ok(run("docker", &Self::ask_args("GET", path), None)?.trim() == "200")
    }

    /// Sends a request that must change the node, so a 404 is a failure.
    fn change(method: &str, path: &str, body: Option<&[u8]>) -> Result<(), LocalError> {
        let args = Self::ask_args(method, path);
        let status = run("docker", &args, body)?;
        if status.trim().starts_with('2') {
            return Ok(());
        }
        Err(LocalError::ToolFailed {
            argv: format!("docker exec {} {method} {path}", Self::CONTAINER),
            status: status.trim().to_owned(),
            stderr: "the node holds nothing by that name".to_owned(),
        })
    }

    fn create_unless_held(database: &str) -> Result<(), LocalError> {
        let path = format!("/v1/databases/{database}");
        if Self::holds(&path)? {
            return Ok(());
        }
        Self::change("POST", &path, None)?;
        info!(database, "local.typedb_database_created");
        Ok(())
    }

    fn hold_login(login: &TypedbLogin) -> Result<(), LocalError> {
        let path = format!("/v1/users/{}", login.name());
        let method = if Self::holds(&path)? { "PUT" } else { "POST" };
        let body = Self::password_body(login);
        Self::change(method, &path, Some(body.as_bytes()))?;
        info!(user = login.name(), "local.typedb_login_ensured");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::LocalTypedb;
    use crate::TypedbLogin;

    #[test]
    fn the_node_answers_on_loopback_only_and_keeps_its_data_in_a_volume() {
        let joined = LocalTypedb::start_args().join(" ");
        assert!(joined.contains("-p 127.0.0.1:1729:1729"), "{joined}");
        assert!(!joined.contains("8000"), "{joined}");
        assert!(
            joined.contains("-v fundamental-local-typedb:/var/lib/typedb/data"),
            "{joined}"
        );
        assert!(joined.contains("typedb/typedb:3.15.0"), "{joined}");
    }

    #[test]
    fn the_node_is_never_the_container_the_tests_share() {
        assert_eq!(LocalTypedb::CONTAINER, "fundamental-local-typedb");
        let asked = LocalTypedb::ask_args("GET", "/v1/databases");
        assert!(
            LocalTypedb::start_args()
                .iter()
                .chain(&asked)
                .all(|arg| !arg.contains("fundamental-test-typedb"))
        );
    }

    #[test]
    fn a_request_is_arguments_of_one_script_never_split_by_a_shell() {
        let args = LocalTypedb::ask_args("POST", "/v1/databases/library");
        assert_eq!(
            args[..5],
            ["exec", "-i", LocalTypedb::CONTAINER, "bash", "-c"]
        );
        assert_eq!(args[7..9], ["POST", "/v1/databases/library"]);
        assert_eq!(args.len(), 10);
    }

    #[test]
    fn a_password_travels_on_stdin_as_one_line_of_json() {
        let login = TypedbLogin::new("librarian".to_owned(), "a \"b\"\\c\nd".to_owned());
        let body = LocalTypedb::password_body(&login);
        assert_eq!(body, "{\"password\":\"a \\\"b\\\"\\\\c\\u000ad\"}\n");
        let args = LocalTypedb::ask_args("POST", "/v1/users/librarian");
        assert!(args.iter().all(|arg| !arg.contains("a \"b\"")), "{args:?}");
    }
}
