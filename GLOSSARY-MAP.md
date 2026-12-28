# Glossary Map

A context is a group of crates that share one language, and each context has one glossary under
`docs/glossary/`. A glossary is created when the context's first term is settled, so a link
below may point at a file that does not exist yet. Decisions that span contexts go in
`docs/adr/`; a decision that belongs to one context goes in `docs/adr/<context>/`.

## Contexts

- [Foundations](./docs/glossary/foundations.md): the traits, derives and primitives every other
  context builds on: models, errors, validation, schema reflection, canonical bytes, confusable
  text, telemetry.
  Crates: `core`, `macros`, `schema`, `canonical`, `canonical_macros`, `text`, `observability`.
- [Settings and secrets](./docs/glossary/settings-and-secrets.md): a project's settings and
  typed configuration, Vault credentials, field-level encryption and device keys.
  Crates: `manifest`, `config`, `secrets`, `encryption`, `keys`.
- [Persistence](./docs/glossary/persistence.md): repositories, transactions, queries and
  migrations, the engines that implement them, object storage, full-text search and seeding.
  Crates: `database`, `database_migrator`, `sql`, `sql_memory`, `cql`, `typeql`,
  `typeql_memory`, `typeql_check`, `offline`, `storage`, `search`, `seed`.
- [Durable work](./docs/glossary/durable-work.md): work that survives restarts and redelivery:
  the idempotent inbox, due jobs, fencing leases, NATS messaging and the surface supervisor.
  Crates: `inbox`, `jobs`, `lease`, `nats`, `runtime`.
- [Identity and access](./docs/glossary/identity-and-access.md): who a principal is and what
  it may do, and how often: JWT verification, relationship-based authorization and the action
  limiter.
  Crates: `auth`, `authz`, `limiter`.
- [Surfaces](./docs/glossary/surfaces.md): the App value and the ways an app is reached: the
  HTTP core, the API, rendered web pages, the native shell, WebSockets, Web Push and
  introspection.
  Crates: `app`, `server`, `api`, `web`, `native`, `ws`, `ws_client`, `ws_wire`, `push`,
  `introspect`.
- [Sync](./docs/glossary/sync.md): the offline mirror and sync overlay of a syncable model, and
  the endpoint devices sync against.
  Crates: `sync`, `sync_server`.
- [Shared documents](./docs/glossary/shared-documents.md): a text several people edit at once:
  the document, its updates and state vector, and the snapshot that opens without the log.
  Crates: `yrs`.
- [Language](./docs/glossary/language.md): localization: MessageFormat 2 catalogs, locale
  negotiation, message keys and a crate's typed messages.
  Crates: `i18n`, `i18n_keys`, `messages`, `messages_build`.
- [Build and tooling](./docs/glossary/build-and-tooling.md): the `fun` tool and what it drives:
  the build engine, the development loop, local origins, commands, packages and benchmarks.
  Crates: `cli`, `build`, `dev`, `local`, `command`, `package`, `bench`, `stored_names`.
- [Test support](./docs/glossary/test-support.md): what a workspace's tests run on: the
  headless browser, container fixtures, isolation guards and render snapshots.
  Crates: `test_browser`, `test_containers`, `test_isolation`, `test_render`.

## Relationships

- **Foundations → every context**: Foundations defines Model, Error and Validate and the derives
  for them; every other context builds on those.
- **Settings and secrets → Persistence, Durable work**: Vault supplies leased database
  credentials, Transit keys for field-level encryption and the NATS credentials.
- **Persistence → Durable work**: the inbox, jobs and leases commit their records in SQL
  transactions.
- **Persistence → Sync**: Sync derives the offline mirror of a server model and stores it in the
  offline database.
- **Surfaces → Sync**: a device reaches the sync endpoint over the WebSocket client and wire.
- **Durable work → Surfaces**: the App value runs its surfaces under the Runtime supervisor.
- **Identity and access → Surfaces, Sync**: a verified principal scopes each request and each
  sync session.
- **Language → Surfaces**: an app's words and languages are part of its App value and are
  formatted when a page renders.
- **Build and tooling → Persistence, Surfaces**: the build engine discovers migrations, seeds
  and pages; the `fun` tool runs them.
- **Test support → Persistence, Surfaces**: the fixtures give tests real engines, a real browser
  and rendered views.
