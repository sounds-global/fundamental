//! [`free_port`]: a loopback port nothing listens on.

use std::net::TcpListener;

/// A loopback port nothing listens on.
///
/// # Panics
/// When no loopback port can be bound, which fails the test.
pub fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .expect("a free loopback port")
}
