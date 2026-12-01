# An app process holds one vault session, shared by every surface

`fundamental_app` logs in to the vault at most once per serve. A private `CredentialSource`
holds the app's vault client and logs in lazily, on the first surface that needs it: the SQL
pools when one of them leases its credential (`vault_dynamic`), the worker's NATS credential,
the sync server's CQL store, or the app's async state. Each takes the client from there, and no
surface logs in on its own. `Served::vault` hands the same client to the state and to probes
(`None` when `[vault]` is disabled). A login or lease the vault refuses is mapped to
`SERVE_011` (`AppError::CredentialSourceUnreachable`) in that one place, so it reads the same
whichever surface asked first, and is logged once, with its cause chain, on the line that says
the app stopped.

We decided this because the surfaces each logged in on their own: `open_pools`, the worker's
start and the CQL sync store each held a token and a renewer, only the pools mapped a refusal to
`SERVE_011`, and the client the pools logged in with was dropped once they opened, so an async
state that needed the vault logged in a fourth time.

The decision to lease stays in `fundamental_app`. `open_pools` still asks for the vault only
when a pool leases, so an app that needs none never logs in.

## Considered options

- **Logging in inside `SqlConnections::from_settings`**: it would keep the leasing rule with the
  pool crate, but a pool crate that logs in on its own cannot share the login with the worker and
  the state, and the app is that function's only production caller. Its signature is unchanged.
- **Logging in once at the start of every serve**: one session, but an app with no leasing pool,
  no worker and no CQL store would log in for nothing, and a check would need a vault.

## Consequences

- A failed login is not remembered: the next surface to ask tries again, and the start still
  fails on the first refusal.
- A state that fails because the vault refused it ends the start as `SERVE_011`, like every other
  surface; any other state failure is `SERVE_006` (`StateFailed`).
- The runtime reports any surface that fails to start as `RUN_001` with the surface's own error
  as its cause, so a worker or CQL store the vault refuses ends the start as `RUN_001` with
  `SERVE_011` directly under it; the pools and the state fail before the runtime starts, so
  their start's own code is `SERVE_011`.
- A new surface that needs the vault takes it from `Served`, never from `VaultClient::from_settings`.
