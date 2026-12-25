//! [`ServiceReady`] — what `fun local up` waits for before it calls a local service ready.

/// A service's `ready`: what must answer before `up` reports it.
///
/// ```toml
/// ready = { http = "/readyz" }   # a GET on the port named `http` answers 2xx or 3xx
/// ready = { port = "smtp" }      # the named port accepts a connection and keeps it
/// ```
///
/// Both may be written, and then both must hold. A service without `ready` is ready once its
/// container runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceReady {
    pub(crate) http: Option<String>,
    pub(crate) port: Option<String>,
}

impl ServiceReady {
    /// The path asked on the port named `http`, when one is written.
    #[must_use]
    pub fn http(&self) -> Option<&str> {
        self.http.as_deref()
    }

    /// The name of the port that must accept a connection, when one is written.
    #[must_use]
    pub fn port(&self) -> Option<&str> {
        self.port.as_deref()
    }
}
