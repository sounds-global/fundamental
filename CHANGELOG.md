# Changelog

Every user-visible change, in the [Keep a Changelog](https://keepachangelog.com/en/1.1.0/)
format. Until 1.0 a minor version may break; a breaking change says what to do instead.

## [Unreleased]

The first public release.

### Added

- `fundamental_search` (the umbrella feature `search`, `fundamental::search`): the port an app
  searches through. `SearchIndex` declares a `SearchKind` with its search fields in order of
  weight and its filter fields, upserts and deletes `SearchDocument`s, and searches one or more
  `SearchGroup`s in one call. A search does not compile without a `TenantKey`, which `TenantKeys`
  mints for one tenant and a lifetime, and finds that tenant's documents only; an expired key
  (`SEARCH_006`) and one the index did not mint (`SEARCH_007`) are refused. Every word must
  match, the last also as the start of a word; an earlier field ranks first, then the newer
  document. `SearchWords` are text and never syntax, at most 512 bytes (`SEARCH_005`). A kind or
  field that was not declared is refused (`SEARCH_002` to `SEARCH_004`). `MemorySearchIndex`
  (feature `fake`) keeps the contract in memory with a time the test sets, and
  `Conformance::check` (feature `conformance`) holds any index to it, tenant isolation included.
- `MeilisearchIndex` (`fundamental_search`'s feature `meilisearch`, the umbrella feature
  `search-meilisearch`): `SearchIndex` and `TenantKeys` on a Meilisearch engine. Each kind is one
  index, declared once and left alone when its settings are right. A write returns when the engine
  has done its task; a search of several groups is one request, signed with the tenant key only.
  A tenant key is a tenant token with the tenant's filter for every kind declared before it was
  minted. `MeilisearchSettings::from_config` reads the address, the write key and the search key
  with its id from the section `[meilisearch]`; an address without TLS is refused unless its host
  is a loopback address. A failed task (`SEARCH_008`), a refused write key (`SEARCH_009`), a
  timeout (`SEARCH_010`), an answer that cannot be read (`SEARCH_011`), a failing (`SEARCH_012`)
  or unreachable engine (`SEARCH_013`), a refused request (`SEARCH_014`) and settings that cannot
  be used (`SEARCH_015`) are errors of their own; a timeout and a failing or unreachable engine
  are retryable.
- `IndexRelay` (`fundamental_search`'s feature `outbox`, the umbrella feature `search-outbox`):
  brings an index up to date from the app's outbox. The app implements `IndexChange` on its outbox
  row and `DocumentSource` for each kind; for each row the relay writes the document as it is then,
  or deletes it when it is gone, and marks the row relayed. `IndexRelay::reindex` writes every
  document of one tenant again and deletes those that are gone, while people search. Both read
  each document again after its write and send it again when it changed, so the newest stays when
  two processes send one document at once; one that still differs after three repeats fails the
  send (`SEARCH_018`, retryable) and its row stays pending. A kind without a source (`SEARCH_016`)
  and a document of another tenant than its row's (`SEARCH_017`) are refused. `SearchIndex::ids`
  lists the documents one tenant has in the index.
- `fundamental_push` (the umbrella feature `push`, `fundamental::push`): the port an app sends
  Web Push through. `PushSubscription::from_json` parses what a browser gives for its
  subscription and refuses a missing, malformed or wrongly sized value with its own
  `SubscriptionError` (`PUSH_001` to `PUSH_005`). Its address is not trusted: only `https` on
  port 443, with no user info and no IP address, on a host of `PushServiceHosts` or under one,
  is accepted (`PUSH_006` to `PUSH_011`). The list has the push services of Chrome, Firefox,
  Edge and Safari, and `allow` adds a host. `PushMessage` holds a payload, how long the service
  may hold it, a `PushUrgency` and a `PushTopic` under which a newer message replaces an older
  one; a payload over 3993 bytes, which would pass the 4096 of Web Push once encrypted, is
  refused (`PUSH_012`). `PushSender::send` answers a `PushOutcome`: `Delivered`, `Gone`,
  `Refused`, or `TryAgain` with the time the service asks for. `MemoryPushSender` (feature
  `fake`) records every message and gives the answer it is told to, and `Conformance::check`
  (feature `conformance`) holds any sender to the contract. Inside, a message is encrypted for
  one subscription as RFC 8291 says, with a new key pair and salt each time; a subscription key
  that is not on the P-256 curve is `PUSH_015`, and a random source that fails is `PUSH_016`.
- `fundamental_push::WebPushSender`: the adapter that sends to every browser's push service. It
  encrypts a message, signs the request with the app's VAPID key and posts it once. Created and
  accepted are `Delivered`, 404 and 410 `Gone`, 429 and 5xx `TryAgain` with the `Retry-After` the
  service gives in seconds or as a date, and anything else `Refused`; a service that is not reached
  within the time limit is `TryAgain`. `WebPushSettings` reads the private key, the contact and the
  time limit from configuration, `generate_vapid_key` makes a key, and `public_key` gives the half
  the browser needs. A signature is valid for twelve hours and reused per push service. Redirects
  are not followed, no proxy is used, and a host that resolves to a private or local address is
  refused (`PUSH_019`). A private key or contact that is not valid is `PUSH_017` or `PUSH_018`, and
  an HTTP client that cannot be made is `PUSH_020`. `fundamental_push::guide` goes from a new key
  pair to a first push.
- `fundamental_yrs` (the umbrella feature `yrs`, `fundamental::yrs`): shared documents on
  [`yrs`](https://docs.rs/yrs), the Rust port of Yjs. A `SharedDocument` is a Yjs document with
  a `DocumentId`: `apply_update` takes an encoded update, and one applied twice or two applied
  in either order give the same document; `state_vector` and `update_since` give a copy what it
  lacks; `snapshot` is the whole state as one update that `SharedDocument::from_snapshot` opens
  on its own. Bytes that are not an update are refused as `DocumentError::NotAnUpdate`
  (`YRS_001`) and leave the document unchanged, an update that decodes and cannot join the
  document is `YRS_002`, and bytes that are not a state vector are `YRS_003`. `Debug` shows a
  document's id and nothing written in it. The crate builds for `wasm32`. Reading hostile bytes
  costs time and memory in proportion to their length: a count the bytes cannot hold, a client
  id over 53 bits and a clock past 32 bits are refused before `yrs` decodes anything, in the
  browser too, where a panic cannot be caught.
- `fundamental_yrs::DocumentCursor`: a cursor, or one end of a selection, that moves with the
  text. `SharedDocument::cursor(text, index)` makes one before the character at an index of a
  named text, `to_bytes` and `DocumentCursor::from_bytes` carry it between people in Yjs's
  encoding of a relative position, and `SharedDocument::index_of` says where it is now: at
  the same character after others typed or deleted before it. Bytes that are not a cursor
  are refused as `DocumentError::NotACursor` (`YRS_020`), checked before `yrs` decodes them.
- `fundamental_yrs::DocumentStore`, the port an app's own tables implement to keep shared
  documents: `append` adds an update to a document's log and answers its sequence number,
  which rises from 1 with no gap also when callers append at once; `put_snapshot` keeps a
  snapshot that stands for every update up to a sequence number and refuses one the log has
  not reached (`YRS_005`); `load` answers a `StoredDocument`, the latest snapshot with the
  updates after it, and `StoredDocument::open` gives the `SharedDocument`. A document nobody
  wrote to loads empty. A store that fails answers `StoreError::Unavailable` (`YRS_004`).
  `MemoryDocumentStore` (feature `fake`) keeps documents in memory for tests, and after
  `set_unavailable(true)` fails every call as a store that cannot be reached does;
  `Conformance::check` (feature `conformance`) holds any store to the contract.
- `fundamental_yrs::wire` (feature `wire`, builds for the browser): the messages a hub and a
  client exchange about a shared document, in the JSON envelope of `fundamental_ws`. A
  `ClientMessage` is `{action, data}` (`document.open`, `document.update`, `document.close`)
  with the sender's number as `request_id` in its data. A `ServerMessage` is an answer with
  that `request_id` and a `ReplyStatus` (`acknowledged`, `refused`, `closed`) at its top level
  and never an `error` object, or a `ServerPush` of what others did as `{action, data}`.
  Updates and state vectors travel as `EncodedBytes`, base64 that `decode(limit)` refuses by
  its length before decoding anything (`YRS_006`), or as not base64 (`YRS_007`).
- `fundamental_yrs::hub` (feature `hub`): what a hub is built from. `DocumentGate` is the
  app's rule: `open` answers a `DocumentAccess` (read, write or no) and `update` answers yes
  or no for one change, with the document before and after it. `DocumentConnection` is the
  transport a hub answers on: `send` never waits and refuses when the queue is full
  (`YRS_008`) or the connection has ended (`YRS_009`). `DocumentClock` is where a hub reads
  the time. `MemoryConnection` and `HandSetClock` (feature `fake`) stand in for a socket and
  the time in tests.
- `fundamental_yrs::hub::DocumentHub` (feature `hub`), the server side of co-editing, built
  with `DocumentHubBuilder::new(store, gate, clock).build()`. `handle(&connection, message)`
  answers on the connection with the message's `request_id`: an open is answered with what
  the client lacks and the hub's state vector, an update is acknowledged once the store has
  it and the other connections with the document open were sent it, and a close ends the
  subscription. An update is tried on a copy of the document (`SharedDocument::copy`), shown
  to the gate with the document before it, and becomes the hub's document only when the copy
  took it whole, so one that is rejected halfway changes nothing. A refusal is answered
  `refused`; a connection that has not signed in, one the gate keeps out and an update for a
  document the connection has not opened all get the one answer `closed`, which does not say
  whether a document exists. Why a message was refused is logged once, never sent: at `debug`
  when the client's message was at fault, and at `error` when the gate or the store failed or
  the stored document no longer opens (`YRS_014`). An update or a
  state vector longer than `max_message_bytes` (1 MiB unless set) is refused undecoded.
  When the store does not keep an update the sender is answered `refused`, nobody is sent it
  and the hub's document stays as it was. A document stays in memory only while a connection
  has it open, and loads from the store again on the next open; `lost(&connection)` leaves
  every document of a connection that has ended. A subscriber whose queue is full is
  disconnected, the others are still sent the update, and it may connect and open again. One
  connection may have `max_open_documents` documents open at once (64 unless set); an open
  past that is answered `closed` (`YRS_016`).
- `fundamental_yrs::hub::DocumentLimits`, set with `DocumentHubBuilder::limits`: the most
  bytes one update may hold (`max_update_bytes`, 1 MiB unless set) and the most the document's
  snapshot may hold once the update is applied (`max_document_bytes`, 16 MiB unless set,
  `YRS_017`). A hub checks an update in this order: its size, decoding, applying it to a copy,
  the size of the copy, the gate, the store; so an update over a limit, or one whose few bytes
  declare more than they hold, is refused before the gate is asked. The gate's `update` is
  asked for every update of a writer, never once for a connection, and a client whose update
  was refused opens the document again to get the hub's state and go on. An open that is
  answered `closed` ends the subscription an earlier open of that document began on the
  connection, which before went on receiving updates.
- Presence on a shared document (feature `hub`): who is there and where their cursor is, in
  Yjs's awareness encoding. A client sends its own state as `document.presence`
  (`ClientMessage::Presence`), and the others who have the document open receive it as the
  push `document.presence` (`ServerPush::Presence`); `DocumentHub::routes` has the route. The
  hub puts a `PresenceIdentity` (id, name, colour) in the place of the state's `user`: the one
  the app's `DocumentIdentities`, set with `DocumentHubBuilder::identities`, give for the
  connection's principal, so a client that sends another person's name is shown under its
  own. A connection that opens a document is sent everyone who is there. Presence is never
  stored. The presences of one connection are joined: the others are sent at most one in 50
  milliseconds of the hub's clock, and `DocumentHub::tick`, which the routes call, sends the
  last one that waited. A presence longer than `max_presence_bytes` (4096 unless set), one
  that is not a single state (`YRS_018`), and one of a Yjs client another connection is shown
  as are refused; its bytes are read without reserving for a count they declare. When the
  identities fail the presence is refused and logged as an error (`YRS_019`). A hub without
  identities shows everyone unnamed (`UnnamedIdentities`). `DocumentHub` and
  `DocumentHubBuilder` have a sixth and a fifth type parameter for the identities, with a
  default.
- People leave a shared document (feature `hub`). When a connection closes a document, is
  `lost` or is ended by the hub, the others who have the document open are sent its presence
  with the state `null`, as Yjs's awareness marks a client that left, at once; a presence the
  hub still held of it is never sent. A connection that sent neither a presence nor an update
  for a document in 30 seconds of the hub's clock is taken away the same way by
  `DocumentHub::tick`, and is shown again with its next presence. A connection cannot change or
  remove the presence of another, also not of one that went silent. A connection that opens a
  document again keeps its presence.
- `DocumentHub::recheck(document)` (feature `hub`), for an app to call after access to a
  document changed: the hub asks the gate's `open` again for everyone who has the document
  open. A connection that may no longer read is sent the new push `document.closed`
  (`ServerPush::Closed`), gets no further update or presence and leaves the others' presence;
  its later messages for the document are answered `closed`. One that may only read stays and
  its updates are refused. A gate that fails counts as no access and is logged as an error.
- A unit of work on `fundamental_yrs::DocumentStore`, for what has to be kept together:
  `begin` starts one (the store's associated type `UnitOfWork`, for a database its
  transaction), `append_in` appends in it and answers the sequence number the update has once
  it is committed, and `commit` keeps all of it or nothing; one that is dropped keeps nothing.
  `append` is now a provided method, a unit of work of one append. An adapter written against
  the earlier port adds `UnitOfWork`, `begin`, `append_in` and `commit`, and may drop its own
  `append`. `MemoryDocumentStore` has `MemoryUnitOfWork`, and `Conformance::check` holds a
  store to it.
- `fundamental_yrs::hub::DocumentProjection` (feature `hub`), the app's function from a
  document to its read tables, set with `DocumentHubBuilder::projection`. A hub calls
  `project` for each update it accepted, after the gate said yes, with the store's unit of
  work that appends the update, the document as it is with the update, who made the change
  (`DocumentActor::Principal`, the principal of the connection, never anything in the
  message) and the time (`DocumentClock::time`, the system's unless a clock says otherwise;
  `HandSetClock` starts at the Unix epoch). The append and what the projection wrote through
  the unit of work are committed together. When the projection fails the update is not kept,
  nobody is sent it, the sender is answered `refused` and the failure is logged as an error
  (`YRS_021`). A refused update never reaches the projection. A hub built without one
  projects nothing (`NoProjection`). `DocumentHub` and `DocumentHubBuilder` have a seventh
  and a sixth type parameter for the projection, with a default.
- `DocumentHub::apply(document, update, actor)` (feature `hub`), for a change the app's own
  code makes on the server: it is appended and projected in one unit of work as a client's
  update is, and sent to everyone who has the document open and to the other hubs. The gate
  is not asked; the actor is the one the code names, `DocumentActor::Server` or a principal.
  `DocumentHub::reproject(document)` shows the projection a document as the store holds it,
  for an app that changed its read tables. Both answer a `HubError`, which is now public,
  when nothing was kept. No message of a client reaches either.
- Compaction of a shared document's log (feature `hub`). `DocumentHub::compact(document)`
  writes a snapshot that stands for every update the store has and then removes those updates
  with the new `DocumentStore::trim`, which answers how many it removed. An update that
  comes meanwhile is after the snapshot in the log; a compaction that stopped after its
  snapshot leaves a document that loads the same, and the next one removes the rest; a
  snapshot an app kept earlier still opens. The hub compacts on its own after an update that
  takes the log past its `CompactionPolicy` (more than 500 updates or 1 MiB since the last
  snapshot unless set with `DocumentHubBuilder::compaction`), once the update is
  acknowledged. An adapter written against the earlier port adds `trim`;
  `Conformance::check` holds a store to it.
- `fundamental_ws_client::keep_connected(url, session)` runs a session of another client on
  the crate's connection and its reconnect schedule: it connects, hands the session a
  `WsLink`, and after a failed connect or a session that answers `SessionOutcome::Lost` waits
  what the schedule of `SyncClient` draws before it connects again; `SessionOutcome::Done`
  ends it. A `WsLink` sends a request and awaits its reply (`request`), and `pushes` gives
  every server push that is not a `slice.change` as a `WsPush`.
- `fundamental_yrs::client` (feature `client`, builds for the browser and for native code):
  `DocumentClient`, the other side of a hub. `change` applies an update of the app's editor
  to the local document at once and keeps it until the hub acknowledged it; changes made
  while one is on its way or the connection is lost go as one update, after the open that
  exchanges state vectors. `state` is a `SaveState`: all acknowledged, waiting, offline or
  refused. What others wrote and their presence come as `DocumentEvent`s from the client's
  `DocumentEvents`, with the update that changed the document. A refused change puts the
  local document back on the server's (`DocumentEvent::Refused` carries its snapshot). After
  an answer or push `closed`, or a server message that cannot be read within
  `max_message_bytes` (16 MiB unless set), the client is closed (`DocumentEvent::Closed`)
  and opens nothing on a later connection. The client does no I/O and keeps nothing on
  disk; `client::serve(&client, &link)` runs it as the session of
  `fundamental_ws_client::keep_connected`.
- `fundamental_yrs::hub::DocumentBus`, the port that keeps the hubs on one store in step: a hub
  publishes each update once its store has it, and `DocumentHub::relay` sends what another hub
  published to the connections that have the document open, without appending it again. An
  update never comes back to the hub that published it. One that comes while a hub is loading
  the document waits for the load, so the first client to open a document on a hub misses
  nothing another hub accepted meanwhile. `LocalDocumentBus` is the bus between
  the hubs of one process (`new` for the first end, `join` for each other hub), set with
  `DocumentHubBuilder::bus`; a hub built without one is alone on its own.
- `DocumentHub::routes` (feature `hub`, the umbrella feature `yrs-hub`) mounts a hub on a
  `WsRouter` of `fundamental_ws`: one route for each of `document.open`, `document.update`
  and `document.close`. A socket is a `WsConnection` whose principal is the
  `AuthenticatedPrincipal` the app's login route bound; a message goes out with
  `WsContext::try_send` and a socket whose queue is full is closed as a slow peer. Once a
  socket has ended, whoever ended it, the hub leaves every document it had open. A message is
  handled on a task of its own, so a socket that ends halfway through an update does not keep
  the others from being sent it. The routes also run `relay`.
- `fundamental_ws::WsContext::send_buffer` answers how many messages the connection's
  outbound queue holds at most.
- `fundamental_ws::WsContext` lets a handler that sends to many connections keep a slow one
  from holding up the rest: `try_send` sends without waiting and answers `WsError::QueueFull`
  (`WS_015`) when the connection's outbound queue is full, `closed` completes once the
  connection has ended, and `close` ends it as a slow peer (close code `1008`, counted under
  `slow_peer`).
- `fun export [APP] [--out DIR] [--release]` writes a web app as a static site: it builds the
  app's web bundle, then runs the app's binary with `export <folder>`, which starts the app as
  it does to serve, short of opening a listener, and writes every page served at a fixed path
  as `<address>/index.html` with the bundle, stylesheets, assets and documents beside it
  (default `target/export/<app>`). `App::export` and `App::export_as` do the same from code,
  and `fundamental_server::StaticExport::to(folder).write(&router, &state)` exports any router:
  each page is rendered through the router in process as a navigation render. A page that
  answers anything but `200` fails the export by its address (`EXPORT_001`); an app running no
  web surface is `SERVE_018`; `fun export` fails with `CLI_133`. `fun build` is unchanged.
- A page whose address is captured (`pages/users/[id].rs`, `pages/docs/[...rest].rs`) says
  where a static export writes it: its page file exports
  `pub fn static_params(state: AppState) -> Result<Vec<P>, AnyError>`, handed the app's
  state (or `()` to take none), and each `P` (a string for one capture, an array or `Vec` of
  them for several, as `fundamental::web::StaticParams`) fills the template's captures in path
  order. `Route::static_params` is the same for a hand-built route, where the list may wait. An export of an app with a
  capturing page that lists nothing is refused, naming the route (`EXPORT_004`), before any
  file is written; a list that fails or does not fit the template is `EXPORT_005`,
  `EXPORT_006` or `EXPORT_008`. A page that cannot render without a request, because it sits
  behind a sign-in or answers `401` or `403`, fails the export by name (`EXPORT_007`) unless
  its page file leaves it out with `pub const STATIC_EXPORT: bool = false;`
  (`Route::static_export(false)`); `StaticExportReport::left_out` lists those. A retired
  template, which only redirects, is not exported.
- A static export writes a page at its address in every language the app's addresses serve,
  the unprefixed address in the default language, and the app's not-found page as `404.html`
  (`StaticExportReport::not_found`). `fun export --base /docs`
  (`StaticExport::base_path`, `export <folder> --base <path>` on the app's binary) exports a
  site served below the root of its host: every address a written page or stylesheet names
  from the root gets the base path before it, and the files stay where they were. A base
  path that is not one is `EXPORT_009`.
- `fundamental::web::navigate_in_place()` turns on navigation in place: an app calls it once
  in its bundle's hydration set-up (`hydrate_with(navigate_in_place)`), and from then on a
  followed link of the page's own origin fetches the next page and swaps only the outermost
  slot whose key differs, so each layout the two pages share stays as it is with its islands
  and their state. The islands of what leaves are disposed and those of what arrives brought
  to life; the title, the head's descriptive elements and `<html lang>` follow the page; the
  address becomes a history entry, and going back or forward swaps the same way. It works
  against a served app, which is asked for a navigation render, and against the files of
  `fun export` on any static host, under a base path too; an address with no page shows the
  not-found page in place. A link with a modifier key, a `target`, `download`,
  `rel="external"`, another origin, or inside `data-navigation="reload"` is left to the
  browser, and so is every navigation that cannot be made in place (a failed fetch, an answer
  that is not an HTML page, another build of the app), with the reason logged (`NAV_001` to
  `NAV_007`). `<html data-navigation>` reads `idle` or `busy`, and the document hears
  `fundamental:navigation` at each change. An app that does not opt in is navigated by the
  browser, as before.
- A navigation in place puts the reader where a page load would: the window is scrolled to
  the top of a new page or to the place its address names, going back or forward returns to
  where the entry was left (a reload too: the navigator sets `history.scrollRestoration` to
  `manual` and restores the position itself), focus moves to that place or to the new page's
  first `<h1>` without scrolling, and the page's title is written into a polite live region
  (`#fundamental-announcer`) for a screen reader to say.
- A navigation in place fetches the page of a link ahead of its click, when the pointer rests
  on the link, a finger touches it or the keyboard's focus reaches it (never for a reader
  whose browser says to save data); shows a thin line along the top of the window
  (`#fundamental-progress`, coloured by `--fundamental-progress`) only when a page takes
  longer than a moment; and makes the swap in a view transition where the browser has them,
  unless the reader asked for less motion.
- `[local.services.<name>]` in `fun.toml`: a project adds its own containers to its local
  instance — `image`, named `ports`, `env`, `volumes`, an optional `ready` check, `host` and
  `apex`. `fun local up` runs one container per service and instance
  (`fundamental-local-service_<project>_<slot>_<service>`), recreates it when its declaration
  changes and removes it when it leaves the manifest; `fun local forget` removes them and
  keeps their volumes. The port named `http` is served by the edge at
  `https://<host or name>.<apex>` with the instance's certificate and reaches every app as
  `<SERVICE>_ORIGIN`; every other port is published on the instance's loopback address and
  reaches every app as `<SERVICE>_<PORT>_ADDRESS`. `fun local env`, `fun local status` and
  `fun dev` show them. A wrong declaration is `LOCAL_029`, listing every problem; a service
  that is not ready within 60 seconds is `LOCAL_030`.
- `fundamental_core::model::TypeqlDb` marks TypeDB as a database, beside `SqlDb` and `CqlDb`, with
  the model traits `TypeqlEntity`, `TypeqlRelation` and `TypeqlAttribute`.
  `fundamental_core::model::typeql` holds a model's types as TypeQL declares them (`AttributeType`,
  `EntityType`, `RelationType`, `Owns`, `Role`, `Plays`, `Cardinality`, `ValueConstraint`,
  `ValueType`), each written by its `Display` as its `define` statement, and `check_label`, which
  says whether a name can be a TypeQL label. An attribute type can be abstract or a subtype of
  another, and a role can be abstract or specialise a role of its relation's supertype
  (`relates father as parent`). No backend reads them yet.
- `#[derive(Entity)]` makes a struct a TypeDB entity type and `#[derive(Attribute)]` makes a newtype
  an attribute type. An entity is labelled by its name in kebab case and identified by the one field
  marked `#[entity(id)]`, stored as its `@key`. A plain field is stored under an attribute type of
  the entity's own (`person-name`), so two entities with a `name` share nothing; a field of a derived
  attribute newtype is stored under that one shared type. A field is required, an `Option<T>` holds
  none or one and a `BTreeSet<T>` any number. `unique`, `regex`, `values` and `range` become the
  TypeQL constraints of the same names, and `name = "…"` gives a label. A `Vec` field, a type TypeDB
  has no value type for, a missing or second id, a unique `double`, a `regex` on a number and a
  label TypeQL would not take are each refused when the model compiles.
  `fundamental_core::model::typeql::AttributeValue` names the Rust types an attribute can hold. A
  derived entity hands out every value it owns as a `Value` under its attribute type's label
  (`each_owned`) and is read back from them (`from_owned`), refusing with a `DecodeRefusal` what
  the model cannot hold.
- `#[derive(Relation)]` makes a struct a TypeDB relation type. A field marked
  `#[relation(role(Player))]` is a role played by the entity `Player` and holds that entity's id:
  bare for exactly one player, in an `Option` for none or one, in a `BTreeSet` for any number.
  Every other field is an attribute the relation owns, as on an entity, and `#[relation(id)]`
  gives the relation a `@key` of its own. An entity declares the roles it plays with
  `#[entity(plays(Employment::employee))]`, which fills `EntityType::plays`. Both sides are
  checked while the crate compiles: a `plays` must name a role field whose player is that entity,
  a role's player must declare the `plays`, and a role field must hold its player's id type.
  `TypeqlRelation` gains `ROLE_FIELDS`, `PLAYERS` (each role's player entity and key attribute, as
  `RolePlayer`), `KEY`, `each_player`, `each_owned` and `from_parts`, which reads a relation back
  from `RolePlayers` and `OwnedValues`; `DecodeRefusal` gains `NoPlayer`, `TooManyPlayers` and
  `PlayerId`.
- TypeDB type inheritance in the derives. `#[entity(sub)]` and `#[relation(sub)]` mark the field
  that embeds the supertype's model: a subtype declares only what it adds
  (`entity post, sub content, …`), is identified by its supertype's id, and hands out and reads back
  its supertype's values with its own, through chains of any depth. `#[entity(abstract)]`,
  `#[relation(abstract)]` and `#[attribute(abstract)]` declare types with no instances of their own;
  `#[attribute(sub(Supertype))]` an attribute subtype (`attribute page-id, sub id;`). A role may
  narrow an inherited one with `#[relation(role(Player), specialises = Supertype::role)]`
  (`relates viewer as subject`), or be `abstract`; the narrowing field is the one stored, and the
  embedded supertype's field is read back as a copy of it. `#[derive(Subtypes)]` with
  `#[subtypes(of = Supertype)]` on an enum implements the new `TypeqlSubtypes`, which reads an
  instance as the variant of its exact type and refuses an unlisted type with
  `DecodeRefusal::UnlistedType`. `TypeqlEntity`, `TypeqlRelation` and `TypeqlAttribute` gain
  `ANCESTORS`, and `TypeqlRelation` gains `PLAYER_ANCESTORS`; a role is played by the entity it
  names or any subtype, and may be declared by any supertype. A subtype's hierarchy is checked
  while the crate compiles.
- `fundamental_typeql`: a TypeDB adapter over the official driver (`typedb-driver` 3.15.0).
  `TypeqlPool` connects to one database; `TypeqlRepository` stores, reads, updates, deletes, lists
  and counts a `#[derive(Entity)]` model by its key, on the pool or inside a `TypeqlTransaction`;
  `pool.transaction` runs work again when it conflicts with a concurrent commit;
  `pool.define::<E>()` declares a model's types for tests and first runs. Values are always bound,
  never written into query text. `TypeqlError` classifies server refusals by code (unique,
  cardinality, value constraint, conflict, timeout, schema lock). Everything runs through the
  object-safe `Backend` / `BackendTransaction` seam, so another engine can stand in through
  `TypeqlPool::from_backend`.
- `fundamental_typeql`: relations are stored and read. `TypeqlPool::relations::<R>()` and
  `TypeqlTransaction::relations::<R>()` give a `TypeqlRelationRepository` for a
  `#[derive(Relation)]` model: `insert` matches every player by its id and links it (a player
  that is not stored is `TypeqlError::PlayerNotFound`, naming the role; a relation with no
  player is `NoPlayers`), a relation with a `#[relation(id)]` is addressed by its key (`find`,
  `exists`, `delete`), one without by all its players (`RelationPlayers`, `find_by_players`,
  `delete_by_players`; the same players twice is `DuplicateRelation`), and `of_player`, `all`,
  `count`, `update` and `remove` work for both. `TypeqlPool::define_relation::<R>()` declares a
  relation type, and `TypeqlPool::definition()` defines several entities and relations in one
  schema transaction, relations before the entities that play their roles.
- `fundamental_typeql`: `Concept::Entity` and `Concept::Relation` carry an opaque `instance`
  token (`Concept::instance()`), equal for two answers exactly when they are the same instance.
  A backend written against the seam must fill it.
- TypeDB schema migrations: the model is the schema. `fundamental_typeql::migration` collects an
  application's `Entity`, `Relation` and `Attribute` models into one schema (`TypeqlSchema`), diffs
  it against the recorded snapshot `migrations/schema.tql`, and writes the next forward-only
  `migrations/typeql/NNNN_<name>.up.tql` with `fun migrate generate <name>`, one TypeQL schema
  query per statement, each classified safe, review or destructive. `TypeqlMigrations::check`
  fails CI while the models declare what no file makes; a type, ownership or role that disappears
  is refused until it is declared `retired` or `renamed`. `TypeqlMigrations::apply` runs each
  pending file in one schema transaction together with its row in an in-database ledger
  (`fundamental-migration`), so a refused migration leaves nothing behind, an edited applied file
  is refused, and instances starting together apply each migration exactly once. `Backend` gains a
  required `schema()` method and `TypeqlPool::schema()` returns the live schema as TypeQL text.
  Labels starting with `fundamental-` are reserved.
- `fundamental_typeql_memory` (umbrella feature `typeql-memory`, for `[dev-dependencies]`):
  TypeDB 3.15.0's own engine run inside the test process as a `Backend`.
  `MemoryTypedb::new()?.pool()` is a `TypeqlPool` on an empty database of its own. Repositories,
  relations, typed queries, hand-written TypeQL, functions, transactions and migrations run on it
  with no server, with the server's error codes, conflicts, schema lock and timeouts.
  `MemoryTypedb::connections` builds `TypeqlConnections` for named domains. The TypeDB suites run
  every case on both the memory backend and the pinned container; a differential test replays
  generated sequences on both and compares every answer and error code; a version test fails
  when the engine, the driver and the container image are not one version.
- `rustls-pemfile` (RUSTSEC-2025-0134) is permitted in the lockfile only where TypeDB's driver or
  engine brings it; builds without the `typeql` feature still link none.
- `fundamental_typeql::guide`: the TypeDB guide as rustdoc pages (setup, modelling, repositories,
  typed queries, hand-written TypeQL, migrations, operations, testing, errors, coming from SQL
  and CQL), with a worked example in `crates/typeql/examples/people_and_companies`.
- TypeDB models can be soft-deleted: `#[entity(soft_delete)]` and `#[relation(soft_delete)]`
  declare a `<label>-deleted-at` marker; repositories gain `soft_delete`, `soft_delete_at`,
  `restore`, `purge`, `find_with_deleted`, `with_deleted()` and `only_deleted()`; typed queries
  hide deleted instances and the relations of deleted players unless asked; `TypeqlTransaction`
  implements `RepositoryTransactionSoftDelete`; `TypeqlError::NotSoftDeletable` (`TYPEQL_030`).
  `delete` stays a removal, as in SQL.
- TypeDB models can hold encrypted fields: a `SecretString` or `SecretBytes` field (bare or
  `Option`) is stored as the framework's envelope in one `string` attribute, under the key
  `#[entity(encrypted = "…")]` / `#[relation(encrypted = "…")]` names or `"default"`,
  authenticated with the type label, the attribute label and the instance key. The cargo feature
  `encryption` on `fundamental_typeql`, enabled by the umbrella's `encryption`, adds
  `TypeqlPool::with_key_manager` and `TypeqlConnections::with_key_manager`. An encrypted field's
  query handle refuses comparison, search, sort and grouping at compile time and offers only
  `is_some()` / `is_none()`. Errors `TypeqlError::NoKeyManager` (`TYPEQL_031`) and
  `TypeqlError::Sealed` (`TYPEQL_032`). A ciphertext is bound to those labels, so `was` on an
  encrypted field, or on a type that has one, does not compile, and `TypeqlSchema::renamed`
  refuses them (`TYPEQL_MIG_001`); `TypeqlEntity::SEALED` and `TypeqlRelation::SEALED` list
  the labels.
- `typeql!` and `#[typeql::function]` refuse a comparison of two literals (`match 1 == 0;`) in
  any pattern of the query: TypeDB 3.15.0's planner panics on one, which ends a server. Bind one
  side to a variable with `let` (`let $x = 1; $x == 0;`), or drop the statement. Such a query
  is never sent at run time either: a `Query` built by hand (`Query::new`,
  `TypedQuery::from_parts`) and each statement of a migration file, the functions a `define`
  declares included, are read once when run and refused with `TypeqlError::InvalidQuery`
  (`TYPEQL_021`), leaving the transaction open. Queries the framework lowers and `typeql!`
  queries are not parsed again. The check lives in the new crate `fundamental_typeql_check`.
- TypeDB: the attribute type of an encrypted field carries a framework-owned marker, a
  `@regex` only an envelope matches (`SealedField::MARKER`), so the schema, the snapshot and
  the database tell an encrypted field from a plain `String`, and TypeDB refuses plain text
  written under one by hand (`CNT6`, `TYPEQL_003`). A stored field that becomes encrypted, or
  plain again, under the label it has is refused when its migration is generated or checked
  (`TYPEQL_MIG_012`, `TypeqlMigrationError::Resealed`) instead of generating nothing: move the
  values through a new field (guide: migrations, "Making a stored field encrypted").
  `TypeqlSchema::drift_from` reports an encrypted attribute that lacks its marker.
- TypeDB constraints are written and read as the server does. A `regex` reaches TypeDB with
  each backslash once, so `#[entity(regex = r"^\d+$")]` constrains digits and not a literal
  backslash; a schema written before holds the doubled pattern, which the next generated
  migration corrects with a `redefine … @regex("…")` review step. The live schema is read as
  the server prints it (`SchemaModel::parse_live`), so a `values` or `range` string with a
  backslash or a line break, and a number or time spelled otherwise than the server spells
  it, no longer drift forever; generated migrations and the snapshot write non-string
  constraint values in the server's spelling. A `regex` that is empty, ends in a lone
  backslash or holds a backslash before a double quote, and a constraint string with an odd run
  of backslashes before a double quote or at its end, do not compile (`TYPEQL_MIG_001` when
  registered by hand).
- Every value a TypeDB `values` or `range` constraint names is compared as the server spells
  it, whatever valid spelling the model uses, so no value kind drifts from its database:
  integers (`+7`, `007`), doubles (`1e3`, `0.10`), decimals (`1dec`), dates and datetimes,
  zoned datetimes (`Z`, `+0100`, zone names in any case) and durations (`P1W`, `P12M`,
  `PT90S`). The derive writes numbers in that spelling. A literal TypeDB does not take is
  refused when the models are read (`TYPEQL_MIG_001`) instead of failing a migration, and the
  derive refuses an integer past 64 bits, a double that is not finite and a duplicated value at
  compile time. `fundamental_typeql` now depends on `chrono-tz`, pinned to the version TypeDB
  builds with (0.9.0) so that the zones it knows are the server's; a test holds the two
  together.
- An app opens the TypeDB pools its settings declare (`[database.typeql]`,
  `[database.typeql.<domain>]`) when it serves, with the `app` and `typeql` features:
  connected before the state is built, leased credentials taken from the app's vault session,
  `fundamental_typeql_*` metrics on the admin port and a `typeql` readiness probe.
  `Served::typeql_connections`, `Served::typeql_pool` and `Served::with_typeql` (for tests)
  hand them to the state; `fundamental::app::typeql_pool` opens an app's pool for its migrate
  binary; `TypeqlConnections::unconnected` checks TypeDB settings without connecting, which
  `check-config` uses. A TypeDB credential that cannot be leased is
  `TypeqlError::CredentialUnleased` (`TYPEQL_033`, was `TYPEQL_015`), which a served app
  reports as `SERVE_011`. `fun new` / `fun add` no longer scaffold `typedb::connect`.
- A TypeDB pool on a Vault-leased credential keeps its lease renewed and rotated for as long
  as the pool, a clone of it or a repository taken from it is held, also after the
  `TypeqlConnections` it came from is dropped, so the pool `fundamental::app::typeql_pool`
  hands a migrate binary outlasts its first lease. `TypeqlPool::close` revokes the leased
  credential the pool ran on. A pool built by `TypeqlConnections::unconnected` never
  connects, and says so when used (`TypeqlError::Unconnected`, `TYPEQL_034`) instead of
  answering as a lost connection.
- Fixed: a SQL or CQL pool on a Vault-leased credential keeps its lease renewed and rotated
  for as long as the pool, a clone of it or a repository from it is held, also after the
  `SqlConnections` / `CqlConnections` it came from is dropped. Before, dropping the registry
  stopped renewal and the pool failed once its lease expired. Closing a `SqlPool`
  (`ConnectionPool::close`) or a `CqlPool` taken out of a registry now revokes the leased
  credential it ran on.
- Fixed: an app keeps renewing and rotating its pools' leased credentials for as long as it
  serves, including when its state holds only one pool (SQL and TypeDB). It dropped the pool
  registry once the runtime was assembled.
- `fun keys stale` and `fun keys reseal` retire a key version for a whole app: they run the
  app's migrate binary (`migrate stale`, `migrate reseal`) over every SQL, CQL and TypeDB
  model that has an encrypted field, with the app's own key manager, and print one line per
  model and a total. `stale` exits non-zero while any value is not under its field's current
  key (`CLI_130`), so a pipeline can gate retiring a key on it; `reseal` exits non-zero unless
  every model's run was clean (`CLI_131`), and names each key that is not held. `--model`,
  `--engine`, `--batch-size`, `--max-batches`, and `--dry-run` for `reseal`.
  `migrate_main!` takes `keys = <expr>`, the app's `SharedKeyManager`, for the two commands;
  without it the key manager is built from the app's `[encryption]` settings
  (`fundamental_db_migrator::key_manager`), and the commands refuse with `MIGRATE_KEYS_002`
  when that yields none. `TypeqlSchema::sealed_models()` lists the registered entities and
  relations that hold an encrypted field. **Breaking**: `MigrateCommand` has two more
  variants, `Stale(KeysArgs)` and `Reseal(KeysArgs)`; a migrate binary exits `3` when `stale`
  finds stale values or a `reseal` is not clean (`MIGRATE_KEYS_005`, `MIGRATE_KEYS_006`).
  `fundamental_db_migrator`'s `sql`, `cql` and `typeql` features enable its new `keys`
  feature, and `typeql` enables `fundamental_typeql/encryption`.
- TypeDB: a stored field can be converted between plain text and ciphertext in place, under
  its label, in three deploys. Mark the field `#[entity(sealing)]` (a `SecretString` that was
  a `String`) or `#[entity(unsealing)]` (a `String` that was a `SecretString`), also on a
  keyed relation: the model reads both forms and writes the new one, and its attribute type
  carries the marker of the transition (`SealedField::SEALING`, `SealedField::UNSEALING`).
  `repository.seal_stored(&options)` / `open_stored(&options)` convert what is stored in
  batches, beside traffic, and `stored_plain()` / `stored_sealed()` count what is left. The
  migration that ends a transition is refused while a value was not converted:
  `TYPEQL_MIG_020` (`StillPlain`, the server's check) and `TYPEQL_MIG_021` (`StillSealed`, a
  count the migrator makes before it drops the marker). `seal_stored`/`open_stored` on a
  transaction's repository is `TYPEQL_050`. `TYPEQL_MIG_012` now names both routes, and a
  migration that gives the encrypted-field marker over stored plain text reports
  `TYPEQL_MIG_020` instead of `TYPEQL_MIG_010`. `stale`/`reseal` leave a field in transition
  alone.
- Fixed: reading a TypeDB relation's players no longer puts a `select` between its two
  `match` stages. With it, TypeDB 3.15.0 panicked on the read under some query plans, which
  ends a server.
- TypeDB: a `try` block or `or` branch that joins can end a TypeDB 3.15.0 or 3.16.0-rc2
  server (typedb/typedb#8128). Nothing refuses such a query: keep the join outside the block
  with one statement in each branch, or ask two queries (guide: operations, "Known TypeDB
  defects"). The in-process backend reports the engine panic of that defect by name, with
  the issue, that a server would have exited, and what to write instead.
- SQL: every encrypted column carries a framework-owned marker, the check
  `fundamental_sealed_<column>`, which only an envelope passes. The `Model` derive declares
  it, the snapshot records it, and a drift check reports a missing or stray one. A deployment
  from before markers gains them in its next generated migration, which reads each table once
  and fails while a stored value is no envelope. `fun migrate generate` refuses a stored SQL
  column that changes between plain and encrypted in one step (`MIGRATE_025`), through a
  declared rename too, and names the two routes: in place, or through a new column. An
  encrypted SQL column's name is at most 41 bytes, so its checks fit the engine's 63-byte
  names.
- SQL: a `String` column is sealed where it is, and a `SecretString` column unsealed where it
  is, over three deploys with `#[model(sealing)]` / `#[model(unsealing)]`. The transition is
  recorded in the schema (`fundamental_sealing_<column>`, `fundamental_unsealing_<column>`).
  `SqlRepository::seal_stored` / `open_stored` convert the stored values in batches beside the
  application's writes, and `stored_plain` / `stored_sealed` count what is left without keys.
  The migration that ends a transition refuses while a value is left (`MIGRATE_026`,
  `MIGRATE_027`).
- SQL: `fun migrate generate` refuses a change to the columns a table's ciphertexts are
  sealed to (`MIGRATE_028`): a bound column retired, renamed, made `unbound` or encrypted, or
  a column entering the binding with values. Previously such a change was generated and left
  every encrypted value of the table unreadable. The snapshot records each table's bound
  columns; a snapshot from before records them at the next generate and cannot refuse a
  change made in that same step. The binding changes by a rebinding over three deploys with
  `#[model(rebinding)]` (with `unbound` for a column leaving it): `SqlRepository::rebind`
  seals the stored values to the new columns in batches, `rebind_pending` counts what is left
  without keys, and the migration that ends a rebinding refuses while a row is still sealed
  to the columns before (`MIGRATE_029`). Envelopes written during a rebinding carry a
  `"binding"` member. `#[model(unbound)]` is refused on every column that holds envelopes.
  `SqlRepository::stale` and `reseal` leave a column in transition and a model that is
  rebinding alone.
- `fundamental_core::model::is_envelope` and `ENVELOPE_PATTERN`: one definition of a stored
  envelope for every backend. `KeyManager::rebind` and `BindingHint` in
  `fundamental_encryption`.
- TypeDB: a build with the `typeql` feature has two TLS providers compiled into rustls:
  aws-lc-rs, and ring, which the TypeDB driver's gRPC stack (`tonic` 0.12) turns on and no
  feature of the driver turns off. With two, rustls picks neither for a
  `rustls::ClientConfig::builder()` that names none, and the driver builds its own
  configuration that way. `fundamental_typeql::install_tls_provider` makes aws-lc-rs the
  provider of the process, unless it already has one, whenever a TypeDB connection is opened
  and when an app built with `typeql` starts serving, so an encrypted TypeDB connection and
  a `wss://` connection in such an app work. A binary of your own that speaks TLS before
  either calls `fundamental::typeql::install_tls_provider()` at the top of `main`. One TLS
  provider in every build without TypeDB is now held against cargo's own resolution: no
  feature set of `fundamental` without `typeql` compiles ring into rustls, and in a build
  with TypeDB nothing but TypeDB's driver and test engine does. The WebSocket client names
  aws-lc-rs for a `wss://` socket itself, with the same roots and protocol versions as
  before, so a device-side binary that links TypeDB connects whether or not a provider was
  installed, and `MemoryTypedb::new` installs the provider as opening a connection to a
  server does.
- A YCQL model's encrypted columns are held to a record the migrator keeps
  (`fundamental_cql::migration::SealRecords`, the table `_fundamental_seal_records`): every
  `migrate` run and `migrate check` compares each registered YCQL model with it. A stored
  column that goes between plain and encrypted in one step is refused (`MIGRATE_030`), as is
  a change of the columns a table's ciphertexts are sealed to with no rebinding
  (`MIGRATE_033`). `#[model(sealing)]`, `#[model(unsealing)]` and `#[model(rebinding)]` work
  on `cql` models, with `stored_plain`/`seal_stored`, `stored_sealed`/`open_stored` and
  `rebind_pending`/`rebind` on `CqlRepository`. The migrate run that ends a transition or a
  rebinding counts what is left and refuses while there is one (`MIGRATE_031`, `MIGRATE_032`,
  `MIGRATE_034`). No migration file is written for a step: the deploy's migrate run records
  it. Each count and each run reads the whole table. An existing keyspace is adopted by its
  next migrate run, which refuses a column declared encrypted that still holds plain text
  (`MIGRATE_035`); until then `migrate check` names the tables in the new
  `MigrationCheck::unrecorded` and fails. YCQL enforces none of this in the store: see "On
  YCQL" in `fundamental_db::migration::generate`. `stale` and `reseal` leave a YCQL column in
  transition and a rebinding model alone.
- Fixed: `fun migrate status` on YSQL no longer logs an error (`42P01`, relation
  `_fundamental_migration_resolutions` does not exist) on a database where no failed migration
  was ever resolved. The table is made by the first resolution; the ledger now looks a table up
  before reading it.
- Fixed: `migrate check` on YCQL no longer reports the migrator's own lock table as drift.
- Reseal for encrypted fields on TypeDB, YSQL and YCQL. `repository.stale()` counts the
  instances or rows that hold a value not under its field's current key id and version, and
  `repository.reseal(&ResealOptions)` rewrites them in bounded batches, safely beside traffic
  and as often as needed, returning a `ResealReport` (rewritten, skipped, failed, with the keys
  not held). A value whose key is not held is reported and left untouched. Shared as
  `fundamental_db::RepositoryReseal`; `KeyManager::seal_state` and `KeyManager::reseal` in
  `fundamental_encryption`. New errors `TYPEQL_045`, `SQL_021`, `CQL_021`. Reads are unchanged:
  a value still opens under whichever held key its envelope names.
- `typeql!` and `#[typeql::function]` bodies take `{Type::alive($v)}` and
  `{Type::deleted($v)}`: the statements a repository and a typed query hide soft-deleted
  instances by, and the one `only_deleted()` asks with, written by the same code. A relation is
  hidden with any of its players; a subtype by its supertype's marker. `alive` of a model
  nothing hides, `deleted` of a model with no marker, and a query that names the `$d_<v>`
  variable `alive($v)` uses do not compile. Hand-written TypeQL is still sent as written.
  `QueryPart::Alive`, `QueryPart::Deleted` and `SoftDelete::hides()` are new.
- A model with encrypted fields read whole by hand-written TypeQL (`typeql!` rows, tuples,
  functions returning models) is opened with the pool's key manager; without one it is refused
  as `TYPEQL_031`. An attribute selected by its label still answers the stored envelope, and
  naming an encrypted field as `{Type::field}` in `typeql!` fails with an error that says why.
- The in-process TypeDB engine removes the database directories that killed test processes left
  in `/dev/shm` and the temporary directory (Linux).
- cli: TypeDB is a third backend. `fun new` and `fun add app` take `--db typeql` (alone or
  beside `sql`/`cql`) and write the app's `[database.typeql]` settings, features,
  `src/typedb.rs`, migrate binary and migrations test; `fun add migrations --engine typeql`
  wires an existing app. `fun generate model <Name> --db typeql` writes an entity, or with
  `--role name:Player` a relation, registers it in the crate's `models/typedb.rs`, makes each
  player play its role, and writes a test that stores it in the in-process engine. `@unique`
  and `@key` mark fields.
- local: `fun local up` (and `fun dev`) start a TypeDB 3.15.0 node, `fundamental-local-typedb`,
  on `127.0.0.1:1729` for a project whose apps have a `[database.typeql]` on this machine, and
  create the database and user the settings name; `fun local status` says whether it runs.
- TypeDB models are defined one at a time in any order: `pool.define::<E>()` and
  `define_relation::<R>()` declare the roles a model plays in relations not defined yet, and
  the relation's own define completes them. `pool.definition()…define()` is safe to repeat
  with functions: a new one is defined, a changed one redefined, an unchanged one left alone.
- A TypeDB read transaction is closed and not rolled back, which the server refuses: pool
  reads log no `TSV3` warning and `rollback()` on a read succeeds. `BackendTransaction` has a
  defaulted `close` for it. A transaction dropped without `commit` or `rollback` is counted
  in the metrics as rolled back.
- `#[derive(Identifier)]` needs no `#[identifier(no_sql, no_cql)]` in a crate that declares
  neither feature, such as a TypeDB-only app.
- `#[derive(TypeqlRow)]` names the variable a row reads and the query does not select;
  `Selects` has a second, defaulted type parameter for it.
- Hand-written TypeQL, checked. `typeql!` checks a query against TypeDB's grammar while the crate
  compiles, takes labels from the models (`{Person}`, `{Person::name}`, `{Employment::employee}`)
  and binds every value; `typeql!("…", name = value)` is the string form for text Rust cannot
  tokenise. `pool.query(&q)` and `tx.query(&q)` answer with `.rows()` into
  `#[derive(TypeqlRow)]` structs, checked against the query's `select` at compile time,
  `.tuples()`, and `.documents()` for nested `fetch`; a schema query is refused (`TYPEQL_020`).
  `#[typeql::function]` declares a TypeDB function as a Rust signature with a TypeQL body,
  callable from Rust and inside `typeql!`, registered with `TypeqlSchema::function` and migrated
  with `define fun` / `redefine fun` / `undefine fun` (`retired_function`). Error codes
  `TYPEQL_020`–`TYPEQL_024`.
- TypeDB models, typed further. Relations are addressed with types: `TypeqlRelation::Identity`
  (`ByKey<Id>` / `ByPlayers`) and generated `Roles` handles, as
  `of_player(|roles| roles.employee, &id)`; relation subtypes with specialised roles are stored,
  found, updated and deleted through the relation repository. A subtype's query handle exposes
  its supertypes' fields and traversals, `all_as::<Enum>()` reads a supertype as a
  `#[derive(Subtypes)]` enum, and `Subtypes` works for relations. `#[derive(Attribute)]` newtypes
  and `#[derive(Identifier)]` ids are ordered, searched and summed in typed queries as the value
  they wrap (`ValueNewtype`), and ids serve as `#[entity(id)]`, `#[relation(id)]` and role-field
  types. `was`, `retired(owns = […], roles = […])`, role `was` and field `was` on a model are
  forwarded to migrations as `TypeChanges`, and attribute supertypes are registered from a
  model's `ATTRIBUTE_ANCESTORS`. `#[entity(domain = "…")]` and `#[entity(connection = Type)]`,
  and the same on `#[relation(...)]`, route a model to a named connection. A concrete attribute
  type may have subtypes and a concrete relation may relate an abstract role, as TypeDB 3.15
  allows.
- `fun migrate` runs TypeDB migrations. An app's migrate binary declares
  `migrate_main!(…, typeql = (<connection>, <schema fn>))`, where the function returns the
  `TypeqlSchema` its `tests/migrations.rs` generates from, and enables `fundamental`'s `typeql`
  feature (`fundamental_db_migrator/typeql`); an app without it links no TypeDB driver. `apply`
  runs the `migrations/typeql/*.up.tql` files the database's ledger does not name; `status` lists
  each migration as applied, with its time and checksum, or pending; `check` refuses models no
  file makes (`TYPEQL_MIG_005`, with the statements) and files not applied (`MIGRATE_008`), and
  reports the statements the live schema is short of; `verify` checks that the models, the
  snapshot and the files agree, without a replay. `resolve` of a TypeDB migration is refused with
  `MIGRATE_TYPEQL_002`, since a failed file applied nothing; `regenerate` and `rebase` say they
  rewrite SQL files only. `fun migrate list` lists TypeDB files, and
  `fun migrate create <name> --engine typeql` writes the next numbered forward-only `.up.tql`
  stub. `MigrateRunner` gains `typeql_schema`, `apply_typeql`, `applied_typeql`, `check_typeql`,
  `status_typeql`, `verify_typeql` and `resolve_typeql`, with `TypeqlCheck`, `TypeqlStatus`,
  `TypeqlStatusEntry` and `TypeqlCommandError`.
- A failed migrate command prints the error's developer message under
  `migrate failed [<code>]: …` when it says more than the user-safe one.
- Typed TypeDB queries. `pool.repository::<E>().query()` (and the same inside a
  `TypeqlTransaction`) starts an `EntityQuery`: filters (`eq`, `ne`, `gt`…, `one_of`, `contains`,
  `starts_with`, `like`, `is_none`, set `contains`/`is_empty`, combined with `&`, `|`, `!`),
  traversal through the relations an entity plays in (`p.employments().any(|e| …)`), joins into
  tuples with `with`, `sort_by`/`limit`/`offset`, `count`, and aggregates (`sum`, `min`, `max`,
  `mean`, `median`, `std`), grouped with `group_by` and filtered with `having`. Field names, value
  types and roles are checked by the compiler through a handle that `#[derive(Entity)]` and
  `#[derive(Relation)]` generate. Each query lowers to one TypeQL query with every value bound;
  `to_query()` shows it. `#[entity(plays(Relation::role as name))]` names a role's traversal.
- `fundamental_typeql`: operations for TypeDB connections. `TypeqlConnections` holds one pool per
  named connection, loaded from `[database.typeql]` and `[database.typeql.<name>]`, and hands each
  model the pool of its domain (`repository::<E>()`, `relations::<R>()`). Pools record queries,
  transactions, conflict retries and errors through `DatabaseMetrics` (`PrometheusMetrics`,
  `TypeqlMetrics`), log slow queries with their TypeQL text and never their bound values, and open
  `db.typeql` tracing spans. `DriverBackend::rotate_credentials` moves every handle onto a new
  credential while open transactions finish on the old connection. `TypeqlPool::begin_with_options`
  and `BeginOptions` set a transaction's timeout and schema-lock wait. Health is reported per
  connection. The server's account of a refusal is kept on the error (`server_detail()`) and logged
  only at trace. The umbrella re-exports the crate as `fundamental::typeql` behind the `typeql`
  feature.
- `fundamental_db`: `DatabaseMetrics::record_error(operation, code)`, defaulted to a no-op.
- `fundamental_config`: `TypeqlSettings`, `DatabaseSettings::typeql`, `NamedDatabaseSettings::typeql`.
- `fundamental_test_containers`: a `typeql` feature with `TypedbServer` and a per-test
  `TypeqlDatabase`.
- `fun keys mint --missing` writes every key file the project's settings read as
  `${file:secrets/<purpose>/<version>.key}` that is not there yet, and prints each file it wrote. A
  file that is there is kept, so running it again writes nothing. It takes no purpose and no
  `--key-version`.
- `fun migrate`, `fun run` and `fun migrate verify` find an app's `migrate` and `commands`
  binaries where cargo finds them, `src/bin/<name>.rs` and `src/bin/<name>/main.rs`, so they need
  no `[[bin]]` entry and no `--bin`. A package with `autobins = false` has only the binaries it
  declares.
- `fundamental_limiter` (the `limiter` feature) limits an action. An app writes each limit as a
  `LimitRule`, a highest count in a fixed window, and `Limiter::ask` counts one call for one or
  more rules at a given moment: allowed, or refused with the seconds until every rule would allow
  it. Counters live behind the `LimitStore` port, one step to add one and answer the new count,
  and `MemoryLimitStore` keeps them in the process. A store gets a subject only as a digest keyed
  by a `Keyring<LimitSubjectKey>` together with the rule's name, and a store that fails is an
  error, never an allow.
- `fundamental_limiter::check_limit_store` holds an app's own `LimitStore` to the port's promises in
  one call: a count that starts at one, one step for each call, also for calls at once, a counter
  of its own for each rule, subject and window, and the clean-up. It comes with the `test-support`
  feature (fundamental's `limiter-test-support`), and the crate documentation shows a store on an
  app's own table.
- `Limiter::remove_ended` removes counters whose window ended before a given moment, at most a
  given number at a time, and answers how many went. A store does it in `LimitStore::remove_ended`,
  and one that fails is `LimiterError::CleanUpFailed`.
- `fundamental_encryption::KeyedTag` implements `Hash`, so a tag can key a map.
- The `fundamental_jobs` crate documentation has a section on repeating jobs: one in each style
  as a doc-tested example, the accepted spellings and bounds of `every`, what is promised and what
  is not, the poll interval as the floor, the refusals and running one by hand, retiring one with
  the one statement that removes its row, and when to use the periodic task instead.
- `#[job(every = "1m")]` declares a repeating job as a function: the marker's one kind repeats at
  that interval, and a surface that mounts it arms and fires it on its grid. The spelling is a
  whole number and one unit, `s`, `m`, `h` or `d`, from one second to 366 days; any other, zero or
  a value out of those bounds fails to compile, with the accepted spellings in the message. `every`
  combines with `name` and `isolation`; a `#[job]` without it does not repeat. Scheduling,
  moving or cancelling its marker by hand is refused, as for any repeating kind.
- A jobs surface, in its enum and its mounted form, arms the repeating kinds it serves when it
  starts, before its first claim, and again at every inventory: a repeating job needs no call to
  `schedule`, no migration and no seed. The second arming heals a row an older replica re-armed on
  a longer interval during a rolling deploy, and a row removed by hand. A surface whose kinds
  declare an invalid interval is refused with `JobError::InvalidKinds`, as before it starts.
- `Router::bare_refusals` answers a request that matches no route, or only another method's, with
  its status and no body, so a host that must give nothing away (a webhook host) does not return
  the JSON envelope that names the framework's error code. A `405` keeps its `Allow` header.
- `ScheduleJobs` is implemented for `fundamental_sql_memory::MemoryTransaction` (`jobs`'
  `sql-memory` feature, on with fundamental's `sql-memory`), so an app proves the jobs it
  schedules, moves, cancels and holds with no engine: one row per kind and subject, the same pair
  again leaves one, a rolled-back transaction leaves none. A memory database has no cluster
  clock, so the process clock stands in for it, and `hold` takes no lock: a writer outside the
  transaction is refused at its commit. A memory database now holds outbox rows, such as
  the jobs', sealed under a fixed local key it never reads back.
- `MigrateRunner::apply_memory` applies an app's SQL migrations to a
  `fundamental_sql_memory::MemoryDatabase`, so the set list a migration binary runs is tested
  with no engine: the same files in the same order, judged by the same guard, each applied once,
  and an edited applied one refused. `MemoryDatabase::applied_migrations` and `tables` say what
  is there; no SQL runs. It comes with fundamental's `migrator` and `sql-memory` features
  together (`fundamental_db_migrator`'s `memory`). `MemoryDatabase::apply_migrations` is the
  record underneath.
- `QueryExecutor::execute_across_leading_keys`, `execute_one_across_leading_keys` and
  `count_across_leading_keys` read a composite-key model over every leading key, such as every
  tenant's rows for staff or a background job. A tenant's own read still pins its key with
  `QueryBuilder::pin_key`, and no update or delete can run unpinned.
- The `fundamental_authz` documentation shows how to test permissions in memory: the app's
  authorizer over `MemoryTupleStore`, a guarded action, an approved role table, a row and its
  tuple in one transaction, a time window, and what stays with a real database, including that
  a memory transaction's commit can be refused as a conflict that is not retried.
- `fundamental_authz::backend::write_tuples` and `delete_tuples` write and delete relation
  tuples inside any transaction of `fundamental_sql::Repositories`, so a function written once
  commits a row and its tuple together on a pool and on a `MemoryDatabase`, or neither. On a
  memory database `MemoryTupleStore` reads them once the transaction commits. On a
  `SqlTransaction` they do what `SqlTupleStore::write_in` and `delete_in` do, which are
  unchanged.
- `fundamental_sql_memory::MemoryTransaction` queries: `query_where`, `count`, `count_where`,
  `delete_where`, `soft_delete`, `restore`, `find_with_deleted` and `purge` answer as
  `MemoryRepository` does and see the transaction's own writes. `update_where` is refused with
  the error it has outside a transaction.
- **Breaking**: `fundamental_sql::Repositories` runs a transaction:
  `transaction(level, async |tx| ...)` commits on `Ok` and rolls back on `Err`, and `tx` hands
  out each model's row operations through `rows::<M>()`, or `keyed_rows::<M>()` to find and
  delete by id (`fundamental_sql::RepositoriesTransaction`). On a `SqlPool` it is
  `SqlPool::transaction`, retries included; on a `MemoryDatabase` the closure runs once. A
  hand-written `Repositories` must add the `Transaction` type and the `transaction` method.
- `fundamental_sql_memory::MemoryTransaction`: `MemoryDatabase` is `Transactional<SqlDb>`, so
  an app's fast tests write through a transaction. Its `insert`, `update`, `upsert`,
  `insert_if_absent`, `find`, `exists` and `delete` hold rows as `MemoryRepository` does and see
  the transaction's own writes; `commit` makes them every clone's in one step, `rollback` or a
  drop discards them. Every isolation level behaves as `SERIALIZABLE`. A commit is refused,
  retryably, when a model it used was written outside it since. Savepoints are refused.
- The `fundamental_web` crate documentation says how a page reads its data, in a "Page data"
  section with an example that compiles: a mounted query action's `actions::use_<name>()` hook
  given to `<Query>`, `.blocking()` for the page's own data, the plain hook for secondary data,
  `.local()` for data only the browser reads, and a mutation's hook given to `<Mutation>` for a
  write. It lists when a `loader.rs` is the exception: data that must not be a public endpoint,
  data that depends on an object the page's policy granted, a layout's model, what only
  `LoadCx` reads (the page's own URL query, a parameter a policy declared public), and a static
  page. `Loader`, `LoadCx`, `PageData`, `PageRoute::loaded`, `ActionHook`, `Query`, the
  generated hooks and the `#[action]` `reactive` option point to it. The building blocks the
  generated hooks are made of (`use_query!`, `use_query_prefetch!`, `use_mutation`,
  `use_mutation_local`, `MutationFunction`, `QueryResource`, `QueryState`) are hidden from the
  documentation and say to use the hooks; they are still exported under the same names.
- The `fundamental_authz` crate documentation shows how to draw a page from a
  many-question check. An example that compiles and runs declares a few relations and guards a
  page and an action, each with its own `authorize(...)`. The page's handler asks every question
  in one `can_each` call for the subject built from the request's principal, and the view hides
  the buttons the answers rule out. The documentation states that the call draws and never
  protects, so every action keeps its guard. It also gives what one call guarantees (one read
  point, one zookie, the answers in the order asked), the 256-question limit, that an error
  fails the whole call, and how to pin freshness with a write's zookie through
  `at_least_as_fresh`.
- The authorization engine answers many questions in one read scope. `Questions` (in
  `fundamental_authz::authorizer`) holds one or more `object#relation@subject` questions in the
  order asked, built raw with `new` / `and` or typed with `can` / `and_can` as a single check is,
  and carries no caveat context. `Engine::check_many_in` answers them inside an open read scope:
  one answer per question in the order asked, a duplicate answered each time, all judged at the
  scope's one `now`, never from the set index. A sub-question several questions share is decided
  once, keyed by its subject, so a decision for one subject is never reused for another. Each
  question is held to the `EvalLimits` as if asked alone, so a set never fails on a bound where
  each question alone passes. Any error fails the whole call with no answers. A set of more than
  `Questions::LIMIT` (256) questions is refused with `AuthzError::TooManyQuestions`
  (`AUTHZ_031`) before any tuple is read. The answers draw a page; they never replace a guard.
- **Breaking:** in `fundamental_jobs`, a repeating job that answers done is due again. The fire
  transaction sets the row due at the next occurrence after the fire's instant by the database's
  clock, with its attempts reset and its last error cleared, instead of writing the fired mark;
  occurrences missed meanwhile are not replayed. The attempt answers the new
  `FireOutcome::Repeated`, which the drain counts apart (`repeated` in its log and span) and
  which the fire's span records as `next_due`. `FireOutcome` is not non-exhaustive: a `match` on
  it outside the crate adds the `Repeated` arm. One-shot jobs are unchanged.
- A failing repeating job in `fundamental_jobs` is never made to wait longer than one interval of
  its kind before it is tried again: the usual backoff applies, cut to the interval, so a long
  backoff cannot silence a one-minute job for a day. The failure is recorded as for any job, its
  attempts keep growing, and a success is due at the next grid instant with its attempts reset.
  One-shot jobs keep their backoff. In `fundamental_db`, `Relay::retry_cap` (default `None`,
  so every other relay is unchanged) and `RetryPolicy::retry_at_within` carry the cap.
- **Breaking:** the authorizer answers many questions in one call. `Authorizer::check_many` and
  its object-safe twin `DynAuthorizer::check_many` take `Questions` and a `Consistency` and
  return a `CheckManyResponse`: one answer per question in the order asked, and the one zookie
  they were all evaluated at. `NativeEngine` answers inside one `TupleStore::evaluate` call (on
  the SQL store, one read-only transaction), at the consistency given, never from the set index;
  a set over `Questions::LIMIT` is refused before a read scope opens, and any error fails the
  whole call. One `authz.check_many` span records the number of questions, the number allowed
  and the reads used. It is for drawing a page; every action keeps its `authorize(...)` guard.
  A hand-written `Authorizer` or `DynAuthorizer` must add `check_many`: it is required, because
  a default asking each question alone would break the one read point. Every `Authorizer`
  gets `DynAuthorizer::check_many` through the blanket implementation.
- Many permission questions are asked in the fluent form, next to `can`.
  `authz.can_each(subject, [Document::Editor, Document::Owner], "readme")` asks several
  relations of one namespace for one subject on one object, writing the subject and the object
  once; `.and_can(..)` and `.and_can_each(..)` add questions about other subjects, objects and
  namespaces to the same call. Awaiting the `CheckManyBuilder` yields one `bool` per question in
  the order asked, all from one read scope; `.response()` yields the `CheckManyResponse` with its
  one zookie. `consistency(..)` and `at_least_as_fresh(..)` tune it as they tune `can`, and its
  default freshness is `can`'s. An argument that fails to validate is the call's error when it is
  awaited. It takes no caveat context, a relation of another namespace than the object's does
  not compile, and `Questions::can_each` / `and_can_each` give the same typed form for building
  a set by hand. It works on every `Authorizer` and on `Arc<dyn DynAuthorizer>`. The answers draw
  a page; every action keeps its `authorize(...)` guard.
- `fundamental_bench::workloads::navigation`: a navigation render as a benchmark workload, a page
  in two nested layouts whose list a non-blocking resource loads, answered to a request carrying
  the navigation request header with the resource awaited and the document sent whole. It is
  `navigation/navigate` in `benches/instructions.rs` (with its count in
  `benches/baseline/aarch64.json`) and in `benches/wall.rs`. `NavigationRender::new` and
  `NavigationRender::render` return a `Result`: a runtime that cannot start, or a page that
  cannot be rendered or read, is `BenchError::Workload` (`BENCH_015`, status 500), naming the
  step that failed and keeping its cause as the error's source.
- Every page response, a refusal included, names the navigation request header
  (`NAVIGATE_HEADER`, now also exported by `fundamental_server`) in `Vary`, so a cache never
  hands a navigation render to a page load or a streamed page to the navigator. A navigation
  render is never stored by a shared cache: a `Cache-Control` that would allow it becomes
  `private, no-cache`. A page load keeps the cache headers it had.
- Navigation renders. A page request carrying the `Fundamental-Navigate` header
  (`NAVIGATE_HEADER`) is answered with the same document a page load gets, rendered in order
  with every resource resolved in place, non-blocking ones under a suspense boundary included,
  and sent whole once the last one has: no fallback content, no script that moves content into
  place and no serialised resource data. The answer carries `Fundamental-Navigation: render`
  (`NAVIGATION_RENDER_HEADER`, `NAVIGATION_RENDER`). Only the header's presence counts; its value
  is never read or logged. The status, the content security policy, the page head and the
  answer to a refused blocking query are the same as for a page load, and a request without the
  header is answered exactly as before. A value that is not visible ASCII counts as much as
  `1`. The `page.render` span records `navigation`.
- `HttpContext::has_header` and `RequestHeaders::contains` say whether a request carried a
  header, whatever its value. A header whose value is not visible ASCII now reaches the route
  as present, recorded with `RequestHeaders::with_unreadable`, and `header`, `get`, `get_all`
  and `iter` still never return it.
- `fundamental_jobs::JobInterval`, how often a repeating job is due: a whole number of seconds
  from one second up to 366 days. `JobInterval::new` refuses a zero interval, one below a
  second, one with a fraction of a second and one above 366 days, each with its own
  `JobIntervalError` variant (`JOBS_020` to `JOBS_023`) and a message that names the bound.
  `next_occurrence(instant)`
  answers the smallest whole multiple of the interval since the Unix epoch that lies strictly
  after `instant`: a 60-second interval is due on every whole minute, a one-day interval at UTC
  midnight, and an instant on the grid is followed by the next grid instant, never by itself.
  A next occurrence outside the years 2000 to 2200 the job table holds is refused with
  `JobOccurrenceError::OutOfRange` (`JOBS_024`), naming the interval and the instant. Nothing
  uses it yet; repeating jobs build on it.
- `fundamental_jobs::JobKind::every`, which says whether a job kind repeats and at what
  interval. Its default answer is `None`, so every existing kind and `#[job]` function stays
  one-shot, and one enum can mix one-shot and repeating variants. A drain, a surface and the
  by-hand firer now refuse a declared interval outside one second to 366 days, or with a
  fraction of a second, with the existing `JobError::InvalidKinds` (`JOBS_002`): the problem
  names the kind and the bound and comes with the other problems of the kind set. Nothing
  fires differently yet.
- `ScheduleJobs::schedule`, `reschedule` and `cancel` refuse a repeating kind, whether it is an
  enum variant or a `#[job]` marker, with the new `JobError::RepeatingKind` (`JOBS_025`), before
  any write: application code can neither move a repeating job off its grid nor stop it, and the
  job table is left as it was. `hold` works on a repeating kind as on any job, and one-shot kinds
  behave as before. `JobError` is non-exhaustive, so a match on it needs no new arm.
- `fundamental_jobs::JobsDrain::arm_repeating`, which arms the repeating jobs a drain serves, by
  the database's clock. For each repeating kind served, no row creates one about the kind's own
  stored name, due at the next occurrence; a pending row due later than the next occurrence is
  pulled earlier to it; a pending row due at or before it is left; a row carrying a fired mark,
  from when the kind was one-shot, has the mark cleared and is armed. Arming never moves a job
  later, never cancels, touches no row of a kind the drain does not serve, and converges on one
  row when many processes do it at once. Each change is logged at info with the job's name, the
  interval and the due times; a row left as it was is logged at debug. Nothing calls it yet; the
  surface will.
- `ManualJobs::fire` (and so `fun run jobs:<name>`) runs a repeating job once, now, with no
  `--subject`: it uses the job's reserved subject, creates the row due now or pulls it forward,
  fires it through the drain's fire, and a run that answers done answers `FireOutcome::Repeated`
  and leaves the row due at the next grid instant with no fired mark. A run that fails leaves the
  row pending with the error's code recorded. A subject given for a repeating job is refused
  before any write with the new `JobError::RepeatingSubject` (`JOBS_026`); a one-shot job still
  needs its subject.
- `fundamental_authz::backend::MemoryTupleStore`, a relation-tuple store held in a
  `MemoryDatabase`, so an app's tests build their real authorizer (`NativeEngine` over the app's
  schema) and get real decisions in milliseconds with no container. It implements every
  `TupleStore` read, write and delete as the SQL store does, keeping its tuples as rows of the SQL
  store's own tuple model; every read of one evaluation sees the tuples as they stood when it
  began; its clock follows the wall clock until a test fixes it with `set_now`; its zookies carry
  the new `BackendTag::Memory` (wire code `m`, name `memory`). It is behind the new `sql-memory`
  feature of `fundamental_authz` and of `fundamental`, which also re-exports
  `fundamental_sql_memory` as `fundamental::sql_memory`. Turn it on under `[dev-dependencies]`
  only: the store forgets everything when its database is dropped. It reads, writes and deletes
  tuples as `SqlTupleStore` does on YugabyteDB.
- `Arc<T>` is an `ErrorOverride` source whenever `T` is, delegating every override to the
  error it shares, so an `#[error(transparent)]` variant can forward an error held by two
  owners with its code, message, status, retryable flag, exit code and cause.
- Slots. `slot(identity, prefix, children)` wraps rendered content in a pair of HTML comments
  that carry a key, and adds no element, so selectors see the same tree as before. The key is
  an opaque hash of `identity` (a layout or a route) and `prefix`, the route template's prefix
  with each captured segment (`[team]`) filled in from the request: the same layout under
  `/teams/acme` and `/teams/zen` gets two keys, and the query string never changes one. A key
  holds no source path and no path segment in the clear. Every page now carries slot comments:
  the generated page tree wraps each layout's children in the layout's slot and the page in the
  innermost one, so the slots of a page mirror its layout chain, outermost first. The not-found
  page, the error page and the gate carry the root layout's slot only. No element is added and
  the app writes nothing.
- An island can be disposed. The island bootstrap brings each island to life beneath a reactive
  owner of its own, which it remembers for the island's element, and `window.__disposeWithin(node)`
  disposes every island inside that part of the page, the node itself included: each island's
  clean-up runs once, its effects stop, and its queries read no more after a write. An island
  in another's children is owned by that island too, and goes with it. Disposing a part again,
  or a part with no island, does nothing; the entry takes a node of the page and nothing else.
  A first load hydrates as before. This stands in for Leptos 0.9's own island disposal and goes
  at that upgrade. Known limit on Leptos 0.8: the island macro forgets the island's view state,
  which is not freed until the next full page load. The bootstrap's text changed, and with it
  the content security policy hash that admits it; the policy is otherwise the same. An app's
  island bundle exports the owner from `fundamental_web` by itself, so it writes nothing.
- Every document names the app's build once, in its head: `<meta name="fundamental-build"
  content="…">` (`BUILD_META`), put in at the end of the head, so an app's own document gets
  it without being changed. A navigation render carries the same name in the
  `Fundamental-Build` header (`BUILD_HEADER`). `BuildName::of` derives the name from the
  versions of the router's assets, which asset addresses already make public: a 16-character
  hex digest that two routers with the same asset versions share and that changes with the
  version of any one asset. It holds no secret, no host name and no time of build. A router
  with no versioned assets is named `unversioned` (`BuildName::UNVERSIONED`).
  The name is worked out once per router, when a page first asks for it, and kept until the
  router's assets change (`Router::build_name`); a request that renders no page never works it
  out. Every request (`HttpContext::build_name`) and page (`PageContext::build_name`) reads
  that one name. A page context built without one works it out from its asset addresses.
  `AssetAddresses::iter` lists a router's versioned assets.
- The test browser records how each request a page made was answered. `SeenRequest` carries
  the answer's `status`, a redirect keeping its own, and the `failure` the browser gives when no
  answer came, and `SeenRequest::failed` says whether the request failed: answered with a client
  or server error, or not at all. A request still waiting has not failed. `SeenRequest` is
  `#[non_exhaustive]`, so it can grow: read its fields, and build none outside the crate.
- Jobs as functions. `#[job]` on an `async fn name(ctx: JobContext<'_, State>, job:
  &FiringJob<Name>) -> Result<Fire, AnyError>` declares a durable job and emits the marker type
  `Name`, a job kind of one kind: schedule, move and cancel the job by it through `ScheduleJobs`.
  The job is named after the function; `#[job(name = "…")]` names it otherwise, which keeps the
  pending jobs of a function that is renamed, and `#[job(isolation = …)]` sets the fire
  transaction's isolation. A name that is not `[a-z][a-z0-9._-]{0,63}`, or a function of another
  shape, fails to compile with what a job function looks like. `mount_jobs! { LapseHold,
  SendReminder }` generates `register_jobs`, and an app passes
  `register_jobs(JobMounts::new(state))` to `JobsSurface::mounting`, or to
  `JobsSurface::serving_mounted` beside its enum-based kinds; `JobsDrain` has the same two. A
  surface or drain that fires only mounted jobs is a `MountedJobsSurface` or `MountedJobsDrain`.
  Two jobs of one name are refused with `JOBS_002` when the surface is built. `JobContext::new`
  builds the context in a test, so a job function is called directly. Each call of a job function
  runs in a `jobs.function` span carrying `job`, its name. `JobKind`, `JobHandler` and the
  surface's existing constructors are unchanged.
- `fun run jobs:<name> --subject <id>` fires a mounted job once by hand. It runs in the
  command's own process, so no app has to be running, and prints what the attempt found
  (`fired`, `postponed`, `deferred`, `already_fired`). The job is made due now, created if it
  was not pending and pulled forward if it was, then claimed and fired through the claim and the
  fire the surface uses: the same isolation, fired mark, `jobs.fire` span and events, and a job
  that fails stays pending with its failure recorded and is retried by a running surface. An app
  writes no command per job. Its `commands` binary lists one entry, `commands = […,
  fundamental::jobs::jobs]`, over a context that implements `JobsContext` and holds a
  `ManualJobs`, built with `ManualJobs::mounting(pool, register_jobs(JobMounts::new(state)),
  settings)` or, for enum-based kinds too, `JobsDrain::by_hand`. `ManualJobs::fire(name,
  subject)` is the same operation from code, in a `jobs.fire_by_hand` span. A name that is not
  mounted is refused with `JOBS_016` (`NotMounted`), which lists the mounted jobs; no
  `--subject` with `JOBS_017` (`SubjectRequired`); a claim that failed with `JOBS_018`
  (`ClaimFailed`); a job another process claimed first, or one set aside, with `JOBS_019`
  (`NotClaimed`). A job that fails exits non-zero with `JOBS_011` and the job's own error code.
  A job that already fired for that subject answers `already_fired` and does not fire again.
  `fun run --list` shows the entry as `jobs:<name>` without building anything, and `--list
  --verify` expects the binary to register `jobs:*`. When several apps serve `jobs:`, `fun run`
  refuses with the new `CLI_110` (`NamespaceServedBySeveralApps`) until `--app <name>` picks
  one. The `jobs` feature of `fundamental` now enables `command`.
- `Command::for_namespace` in `fundamental_command` makes a command that serves every name of
  its namespace no other command is registered under, for names only the context knows. Its
  function receives the name asked for (`NamespaceFn`). `CommandRunner` lists it as
  `<namespace>:*` and runs it for any `<namespace>:<name>`; a command registered under the
  exact address still wins. `Command::serves_namespace` and `Command::ANY_NAME` tell the two
  apart.
- A `JobsSurface` reports at start the pending jobs nothing in it serves. When jobs are pending
  under a kind the surface does not serve, which is what a job renamed or removed too early
  leaves behind, it logs one error in a `jobs.unserved_kinds` span with `surface`, `counts` (each
  such kind's name and how many jobs are pending under it) and `served`. The surface starts and
  fires its own jobs all the same, because another app may be the one serving that kind. It
  covers enum-based kinds and `#[job]` functions alike, and logs nothing when every pending kind
  is served. When the pending jobs cannot be counted, the surface logs a warning with `surface`
  and the error's `code` instead, and starts: the report never keeps a surface from starting.
- `#[slice]` and `#[projection]` take their name from the function they are on, so
  `#[slice(Animal)]` on `async fn mine` is the slice `mine` and
  `#[projection(ChannelSummary, sources(Message))]` on `async fn summarize_channel` is the
  projection `summarize_channel`. `name = "…"` gives another name, which is how a renamed
  function keeps the name devices already know. The form with the name alone
  (`#[slice(Animal, "mine")]`) still compiles and means the same. A name, given or taken from
  the function, that is not a stored name (`[a-z][a-z0-9._-]{0,63}`) fails to compile with a
  message that says why.
- A committed names file keeps a mounted job, slice or projection from being renamed or removed
  by accident. Each app has a `names.lock` beside its `Cargo.toml`, with a line `job <name>`,
  `slice <name>` or `projection <name>` for each name it has mounted. `mount_jobs!`,
  `mount_slices!` and `mount_projections!` read it when the app compiles: a name in the file
  that the list no longer mounts fails a plain `cargo build`, and the error names the name and
  the two ways on. Pin the old name on the renamed function with `name = "…"`, or list it in
  the mount macro as retired, as in `mount_jobs! { LapseHold, retired = ["send_reminder"] }`,
  which makes a removal a line a reviewer sees. A name both mounted and retired does not compile
  either. A name that is not in the file yet compiles, and an app without the file is not
  checked. A macro sees its own list only, so a crate with the file and two lists of one kind
  (two `mount_slices!`, say) does not compile, and the error names the files that hold them:
  mount every job, slice or projection of a crate from one list. Lists are counted as written
  in the crate's `src`, not as compiled, which is how `fun` reads the names it records: a
  second list under a `#[cfg]`, in a test module or in the file of another target is a second
  list. `fun dev` and `fun build` add
  the names an app mounts to its file before they build, writing the file when there is none,
  and never remove a line. `fun dev` records again before every rebuild, so a name mounted
  while it runs is in the file, and `fun dev <app> native` records too; a file that already
  holds every name is left untouched. `fun names check [--app <app>]`
  writes nothing and fails with `CLI_107` when an app mounts a name its file does not hold, so
  run it in CI beside the tests: a file that was never updated cannot merge. It reads the names
  from the sources, tracing each mounted marker to its `#[job]`, `#[slice]` or `#[projection]`
  function in the app or in a `domain/` or `crates/` crate of the project, and fails with
  `CLI_108` for a marker it cannot trace, as one declared in a crate outside the project, and
  for a list that is not markers and one `retired = ["…"]`; a line of the file that is not a
  kind and a name is `CLI_109`. An app whose `Cargo.toml` is not valid TOML is refused instead
  of read as mounting nothing. `fun new` and `fun add app` write the file with each app, and the project's README
  names the check. Each `#[projection]` marker gains a `NAME` constant, its stored name.
- The app's part surfaces, `SharedVerifier::verify` and the part hooks now say what they ran and
  how long it took. `part_surfaces` runs in a span carrying `parts` and `has_state`;
  `SharedVerifier::verify` runs in a span naming the verifier's type that never records the token; and a part's `probes`,
  `metrics` and `verifier`, the builder's probe and verifier, and the opening of the SQL pools
  each log one event with an `elapsed` field naming the part, probe or pools it ran for.
- `AppError::PartFailed { part, hook, source }` (`SERVE_017`, status 500, not retryable) names
  the part and the hook whenever a part's `install`, `surfaces`, `probes`, `metrics` or `check`
  fails, with the part's own error as its source. Every hook of a part now runs in a span with
  the part's name as its `part` field, so the line that says the app stopped says which part
  failed. `PreparationFailed`, `BackgroundUnbuilt` and `VerifierUnbuilt` are unchanged. The rule
  is recorded in `docs/adr/surfaces/0002-every-failure-from-a-part-hook-names-the-part.md`.
- `Served::vault` hands an app's async state, and a probe, the vault client every surface
  shares: the app logs in to the vault at most once per serve, on the first surface that needs
  it (a pool that leases its credential, the worker, the sync server's CQL store or the state),
  and the pools, the worker and the CQL store now take that client instead of logging in on
  their own. It returns `None` when `[vault]` is disabled. An app with no leasing pool, no
  worker and no CQL store still never logs in. The decision is recorded in
  `docs/adr/surfaces/0001-an-app-process-holds-one-vault-session.md`.
- The `App` docs show a production-shaped app, compiled and run as a doctest: its state
  awaited with `async_state` (the default pool, opened through the vault the settings name, and
  the session keys read from the vault), a readiness probe added through the builder, an app
  part that attaches the session verifier for its cookie session, adds a readiness probe of its
  own, prepares before the first request, runs a background surface over the state and adds a
  metric to `/metrics`, and the runtime's thread stack and log directives. Every fallible step
  has a span, and a session store error is logged with its whole chain. The README's
  `fundamental_app` row and the crate's docs point to it. New apps start from it.
- `App` takes runtime settings. `App::thread_stack_size` sets the stack, in bytes, each worker
  thread of the runtime `run()` builds gets, so a deep render tree does not overflow the
  default 2 MiB. `App::log_directives` adds log filter directives (such as `sqlx=warn`) the
  telemetry `serve()` boots with, applied after `[observability] log_level` and `RUST_LOG`, so
  production logs at the level the app chose; a directive that does not parse refuses the
  start with `OBS_001`, naming it. When either is given, both are logged once telemetry is
  installed, on a `the app's runtime settings` event whose `thread_stack_applied` says whether
  the stack reached the runtime the app is served on. `serve()` still runs on a runtime the
  caller owns, with the directives applied and the stack left to that runtime; `serve_until`
  keeps the caller's telemetry, so the directives do not reach it. Without either setting,
  `run()` behaves and logs exactly as before.
- An app part runs background surfaces built from the app's state. The new
  `AppPart::background` is handed what the app is served with and its state (the
  `async_state` or `state`), and returns the surfaces it runs over that state: a worker, an
  outbox pump, a sweeper. They are built once per serve, once the state is built and every part
  is prepared, after the part's own `surfaces`, each part's in a `background` span naming it
  with a `the part's background surfaces are built` event naming them and saying how long
  building them took. They start with the app's other surfaces and stop on the same shutdown
  signal, each logged as it starts and drains. One that fails to start stops the app with
  `RUN_001`, its cause kept and logged once, on the line that says the app stopped; a part whose
  background surfaces cannot be built stops the start with `SERVE_016`
  (`AppError::BackgroundUnbuilt`, naming the part, its cause kept) before any listener opens.
  Only a process that builds the state, one running the web or the API listener, builds them;
  one that declares a state and parts but runs neither listener warns that the state is not
  built and no part's background surfaces run, naming the parts. A check builds them over a `state` and starts none, and never over an `async_state`, which it
  never builds. `AppPart::surfaces` is unchanged and still built in every process.
  `background` returns none by default, so existing parts compile and behave unchanged.
- An app part prepares asynchronously before the app serves. The new `AppPart::prepare` is
  awaited once per serve, after the state is built and the web listener's router is built with
  every part's `install`, and before the admin port, the session verifier and any surface are
  built or any listener opens, so the first request sees what it prepared (an address registry
  loaded over the network, a cache warmed from the database). It is handed what the app is
  served with and that router (`None` when the process runs no web listener), and returns the
  new `PrepareFuture`. Parts are prepared in the order they were added, each in a `prepare`
  span naming the part, with a `the part is prepared` event saying how long it took. A failure
  stops the start with `SERVE_015` (`AppError::PreparationFailed`, naming the part, its cause
  kept), logged once on the line that says the app stopped, and nothing is served. A check
  never prepares a part. `prepare` does nothing by default, so existing parts compile and
  behave unchanged. The web listener's router, with the bundle, the dev tools and every part's
  `install`, is now built before the admin port in both a serve and a check, so an app whose
  part's `install` and admin settings both fail now reports the `install` error first.
- An app attaches a session verifier to its web listener, so a cookie credential source signs
  readers in. `App::verifier` takes a function that builds any `PrincipalVerifier` from what
  the app is served with and its state; a part returns one from the new `AppPart::verifier`,
  wrapped in the new `fundamental_auth::SharedVerifier`, any `PrincipalVerifier` with its type
  erased (also what `ApiServer::with_verifier` keeps, so a `SharedVerifier` passed to it is
  not wrapped twice). The verifier is built once per serve, once the state is built and before
  any listener opens, and the `the web listener verifies sessions` event says whether the app
  or which part gave it. A web listener that reads its session from a cookie with no verifier
  attached was already refused by `WebServer::serve` (`API_014`, `CredentialSourceWithoutVerifier`)
  as its listener was bound; the app now refuses it earlier, before any listener opens, with its
  own `SERVE_012` (`AppError::SessionUnverified`, naming the cookie), logged once on the line
  that says the app stopped. More than one verifier across the app and its parts is refused
  with `SERVE_013` (`AppError::VerifierGivenTwice`, naming the app and each part by its type),
  since which one verifies a session would otherwise depend on the order the parts were added
  in. A verifier that cannot be built refuses the start with `SERVE_014`
  (`AppError::VerifierUnbuilt`, naming the app or the part, its cause kept). A check builds
  the verifier only when it builds the state, so never for an `async_state`, whose missing
  verifier `serve` refuses. `AppPart::verifier` defaults to none, so existing parts compile
  unchanged, and an app that reads no session cookie serves as before. `fundamental_auth` is
  now a dependency of `fundamental_app` without the `sync` feature.
- An app's admin port serves `/metrics` and readiness probes it and its parts register.
  `/metrics` renders the process's metrics registry, which carries the framework's
  `fundamental_app_info{app, version} 1`, followed by every renderer a part returns from the new
  `AppPart::metrics`; a renderer that fails fails the scrape with its error logged once.
  `App::probe` and the new `AppPart::probes` add named `ReadinessProbe`s beside the default
  pool's `sql` probe: `/ready` answers not-ready (`ADMIN_001`, 503) while any fails, names every
  failing probe in its answer and logs each in a `readiness probe failed` warning. Two probes
  sharing a name, the default pool's `sql` among them, are refused at start-up with `ADMIN_004`,
  since `/ready` reports each probe by its name; a probe or renderer that cannot be built
  refuses the start with its own error. A metric the registry refuses is refused with
  `SERVE_008`, and a registry that cannot be encoded fails the scrape with `SERVE_009`, or
  `SERVE_010` when it encodes as bytes that are not UTF-8. Both `AppPart` methods default to
  none, so existing parts compile unchanged, and `/health` and `/ready` answer as before for an
  app that registers nothing. `/metrics` is always on: every app, one that registers nothing
  included, now answers it with 200 and at least `fundamental_app_info`, where it answered 404
  (`ADMIN_003`) before.
- `App::async_state` builds an app's state with an async function that receives what the app
  is served with (its settings, its SQL connections and its listed pages), so `main` can stay
  `app().run()` for an app that awaits a vault, a database or a message bus before serving.
  It runs once per serve, after the telemetry, the catalog, the SQL connections and the
  registration of the app's pages (which it receives as the listed pages), and before the web
  router is built over those pages (the shell, the address registry, the language and unlisted
  middleware, the bundle, the dev tools and each part's `install`), before the admin surface is
  declared and before any listener opens. The `the app's state is built` event, in
  the `serve` span, says how long it took. A failure stops the start with `SERVE_006`
  (`AppError::StateFailed`, not retryable, its cause's own flag kept in the chain), logged once
  with its cause chain on the line that says the app stopped. A check never runs it, since it
  does I/O, but still builds every router and listener setting, so a broken page or API
  registration is still found. The synchronous `App::state` keeps working.

- `App` opens an app's SQL pools through the credential source their settings name. A pool
  whose `[database.sql.credentials]` (or a named pool's) says `source = "vault_dynamic"` now
  connects on a credential leased from the `[vault]` the settings configure, renewed and rotated
  while the app serves, where `App` used to open every pool without a vault and refuse such a
  pool. The vault is logged in to only when a pool leases from it, so an app whose pools carry
  their credential in their URL starts exactly as before. A vault that cannot be reached or
  refuses the login or the lease stops the start with `SERVE_011`
  (`AppError::CredentialSourceUnreachable`, 503, not retryable), logged once with its cause
  chain on the line that says the app stopped.
- Every SQL pool `App` opens reports its metrics on the admin port's `/metrics`:
  `fundamental_sql_pool_connections{instance, state}`, `fundamental_sql_pool_connections_max`
  and `fundamental_sql_pool_waiters` by `instance`, read at the scrape, and the
  `fundamental_sql_*` counters and histograms the pools' queries, transactions and connection
  acquires record. An app that declares no pool registers none of them.

- `App::serve_until` serves an app under the telemetry its caller installed until a given
  future completes, for a host that owns its runtime and its telemetry, such as a test driving
  the app on loopback. The dev tools' log and trace drain is not mounted under it.

- `fun new` scaffolds into a directory that already exists, including a git repository, so an
  existing repository can be brought onto the current scaffold with its remote and history. It
  writes every scaffold file and never overwrites one: when any of them exists already, it
  refuses before the review and before writing anything, with `CLI_105`
  (`ScaffoldFilesExist`), which names every file in the way. It runs `git init` only when the
  target is not inside a git work tree, so an existing repository, its `.git` and its history
  are left as they are and no repository is nested in another; whether `git init` ran or was
  skipped, and why, is logged, with git's stderr when git fails or cannot tell. A path that
  does not exist yet is scaffolded as before, with one change: a new path inside a git work
  tree no longer gets a repository of its own. This replaces `CLI_001` (`DirectoryExists`),
  which `fun new` no longer returns: a run that relied on it to stop at an existing directory
  now stops only on a file in the way.

- `fun new --with models,actions,slices` chooses what the domain crate is set up for. Each
  choice brings its module, its dependencies and its Cargo features together, and the domain
  holds only what was chosen: `models` writes `src/models/` with `fundamental` and `serde`;
  `actions` writes `src/actions/` and also builds `fundamental` with `server` off the wasm
  target; `slices` writes `src/slices/` under the `sync` feature and declares `sync`, `device`
  and `sync-server`. A run at a terminal offers a multi-select of the choices with none ticked.
  Without the flag an unattended run chooses none, and `--with none` says so: the domain is a
  bare library crate, a `lib.rs` and a manifest with no dependency and no feature beyond what
  the project's app asks of it. A name that is no choice is refused with `CLI_090`
  (`UnknownDomainContent`), which lists the valid names, and nothing is written. `fun new`
  reviews what the domain holds before it writes. The `jobs` choice arrives with its
  generator.
- A choice is never a trap. `fun generate model`, `action` and `slice`, run against a domain
  that lacks their module, add the module, its dependencies and its Cargo features, and print
  each addition, as in: added the `actions` module to domain_acme. `fun generate model` and
  `slice` also add, and print, the `uuid` dependency a row's id is minted with, the engine's
  feature (`sql = ["fundamental/sql"]`) and the engine in the `server` feature, which is
  written whole when the domain lacks it. The dependency is taken from the
  workspace when the workspace declares it (`serde = { workspace = true }`), and from a version
  or the framework's git repository otherwise. A domain manifest edited so that its `features`,
  `dependencies` or `target` entry is not a table is refused with `CLI_011` (`TomlParse`),
  which names the entry, where a generator stopped with a panic.
- `fun add domain <name>` adds another domain to a project: it scaffolds `domain/<name>/` as
  the package `domain_<name>`, the same crate `fun new` writes for the same `--with` choice
  (prompted for at a terminal, none unattended), lists it in the root `[workspace] members` and
  declares it in `[workspace.dependencies]` after the domains already there. `--app main,web`
  adds it to each of those apps' `Cargo.toml`, asking it for the features the app asks of its
  first domain, except `events` and `authz`, which it asks only of a domain holding that
  module: on the dependency line of a worker or API app
  (`domain_billing = { workspace = true, features = ["server"] }`), and beside each
  `domain_<other>/<feature>` entry of a web app's `ssr` and `hydrate` lists. The new domain is
  given each such feature, written as `fun new` writes it for an app that asks it, and the
  output says so. A run at a terminal offers the project's apps,
  none ticked; unattended, no app is changed without `--app`. `--on shared` makes the new domain
  depend on `domain_shared = { workspace = true }`; it is never prompted for. There is no
  database option: engine features arrive with the first model generated into the domain. Every
  refusal comes before anything is written: a name that already exists, as a directory under
  `domain/` or a package the workspace declares, with `CLI_092` (`DomainExists`); a project
  whose `domain/` is itself its one domain crate with `CLI_093` (`SingleDomainLayout`), which
  spells out the manual move to `domain/<name>/`; an `--app` naming no app with `CLI_009`; an
  `--on` naming no domain with `CLI_087`, or one the workspace does not declare with `CLI_089`;
  an invalid name with `CLI_086`; an unknown `--with` name with `CLI_090`; and an `--app`
  whose `Cargo.toml` has a `dependencies` or `features` entry that is not a table with
  `CLI_011`.
- A file `fun` cannot read or write while it sets up or edits a domain fails with `CLI_102`
  (`FileIo`), and a manifest that is not valid TOML with `CLI_103` (`TomlSyntax`); each keeps
  the underlying error as its cause, so the log shows why. `CLI_007` and `CLI_011` remain for
  the failures described without one, such as a `features` entry that is not a table.
- `fun add surface web` and `fun add surface sync` add the `server` or `sync-server` feature a
  domain lacks, and say so, where the web surface refused such a domain with `CLI_054`.
- An app can depend on several domains. `fun add app` and `fun add surface web` take a list,
  `--domain shared,billing`, and the app depends on each domain under its own name
  (`domain_shared = { workspace = true, features = ["server"] }`, one line per domain), asks
  each for the features its surfaces need, and names each in the comments beside its mount
  lists, which are left empty. Without the flag, a project with one domain wires that domain
  without asking; with several, a run at a terminal offers a multi-select of the domains, none
  ticked, and an unattended run fails with `CLI_053`, which lists them. Confirming the
  multi-select with none ticked fails with `CLI_088` (`NoDomainChosen`), since an app depends
  on at least one domain. A name in the list that is no domain of the project is refused with
  `CLI_087`, and a domain named twice is taken once; a name is taken without the spaces around
  it. `fun add app` prints the chosen domains in its review. A domain at `domain/<name>/` is
  depended on through the root `[workspace.dependencies]`: when it does not declare a chosen
  domain, whether one was chosen or several, the command fails with `CLI_089`
  (`UndeclaredDomain`), which prints the line to add there, and writes nothing. This includes a
  project split by hand whose one domain the workspace does not declare: `fun add app` wrote
  such a domain as `domain = { package = …, path = … }` and now asks for that line first. Only
  the single crate at `domain/` keeps the alias `domain`. `fun add surface web`
  resolves and checks its domains before it writes anything, so a refusal leaves `fun.toml` as
  it was and the corrected command can be run again. A surface added later to an app that
  depends on several domains (`fun add surface api|sync|native|…`) names each of them, in the
  order the app's `Cargo.toml` lists them: the sync
  surface asks each for `sync-server`, and the comments and the native crate name each. A
  `--domain` given to a surface other than web is ignored, and the command now says so. The
  web setup `fun add surface web` prints names every chosen domain in its `server` feature
  comment and its `mount_actions!` example. `CLI_053` now also says that `fun add app` and
  `fun add surface web` take a list, and `CLI_087` lists the project's domains without
  saying the flag takes one.
- `fun generate action` and `fun generate slice` take `--app main,admin` and add the new item
  to each named app's mount list, so it is served without a hand edit:
  `fundamental::mount_actions! { domain_acme::CreateInvoice }` in the `src/lib.rs` of an API,
  web or native app, `fundamental::mount_slices! { domain_acme::slices::Mine }` in a sync app's,
  and, for a native sync app, the same slice in `mount_device_slices!` in
  `native/src/lib.rs`, whose `Cargo.toml` then depends on the domain with the `sync` feature
  its `slices` module is built under (`domain_acme = { workspace = true, features = ["sync"] }`).
  Each edit is printed. An item the list already names
  is not added again. A run at a terminal without the flag offers the apps that have a surface
  that serves the item and depend on the domain, none ticked; an unattended run without it edits
  no app and prints the line to paste, as before; once an app is wired, the line is no longer
  printed. Only a plain braced list on one line, as `fun new` writes it, is edited: when the list
  is missing, declared twice, spread over several lines or holds anything but paths, or the app
  has no surface that serves the item, the file is left as it is, and a warning says why and
  prints the line to paste. An `--app` naming no app is refused with `CLI_009`, one that does
  not depend on the domain with the new `CLI_094` (`AppWithoutDomain`), and one whose
  `Cargo.toml` cannot be read with that read error; all before anything is written.
- `fun generate projection <name> --source slices::MineRow,Message` scaffolds a projection: one
  file, `src/projections/<name>.rs` in the domain crate, holding a syncable `<Name>Row` model and
  its `#[projection(<Name>Row, sources(crate::slices::MineRow, crate::Message), "<name>")]`
  recompute handler, which starts empty. Each `--source` is a model by its path in the domain
  crate; at least one is required, and one that is no Rust path is refused with the new
  `CLI_095` (`InvalidProjectionSource`) before anything is written. `--with projections` on
  `fun new` and `fun add domain` sets a domain up for it: the `projections` module under the
  `sync-server` feature, with `fundamental`, `serde` and the `sync`, `device` and `sync-server`
  features. Run against a domain without the choice, the generator adds the module and what it
  needs, and prints each addition. `--app main` adds the projection to the app's
  `fundamental::mount_projections! { domain_acme::projections::Summary }`; without it the line
  is printed. `--domain`, the several-domains behaviour, the refusal to overwrite an existing
  file (`CLI_085`) and the edit of the mount list match the other generators. The prompt for
  `--with` lists `projections`, and the error for an unknown name lists it among the valid ones.
- `fun generate event <name>` scaffolds a message payload a publisher and a subscriber share:
  one file, `src/events/<name>.rs` in the domain crate, holding the public `<Name>` type with
  `#[derive(Serialize, Deserialize, Message)]` and `#[subject = "events.<name>"]`, its fields
  left to fill in. `--subject shop.orders.placed` binds it to another subject; one that no
  message can be published on (empty, a wildcard, a leading, trailing or doubled dot, or a
  character outside `[A-Za-z0-9._-]`) is refused with the new `CLI_096`
  (`InvalidEventSubject`), which carries the messaging error as its source, before anything is
  written. `--with events` on `fun new` and `fun add domain` sets a domain up for it: the
  `events` module, compiled under the new `events = ["fundamental/nats"]` feature so the
  domain still builds for the browser, with `fundamental` and `serde`. Run against a domain
  without the choice, the generator adds the module and the feature, and prints each addition.
  `--app main` adds the event to a worker app's
  `fundamental::mount_messages! { domain_acme::events::OrderPlaced }`, and makes the app's
  dependency on the domain ask for `events` when it does not yet; without the flag the line is
  printed, and an app without a worker surface is warned about and given the line. Handlers
  stay in the app. `--domain`, the several-domains behaviour, the refusal to overwrite an
  existing file (`CLI_085`), `--app` refusals and the edit of the mount list match the other
  generators. The prompt for `--with` lists `events`, and the error for an unknown name lists
  it among the valid ones.
- `fun generate namespace <name>` scaffolds an authorization object type beside the domain
  objects it protects: one file, `src/authz/<name>.rs` in the domain crate, holding the public
  `<Name>` enum with `#[derive(Namespace)]` and no relation yet, with how one is written in a
  comment. `--with authz` on `fun new` and `fun add domain` sets a domain up for it: the `authz`
  module, compiled under the new `authz = ["fundamental/authz-schema"]` feature, so a build that
  checks no permission, the browser's among them, does not compile the authorization crate.
  Run against a domain without the choice, the generator adds the module and the feature, and
  prints each addition. `--app main` adds the namespace to the schema the app assembles, the
  `assemble_schema! { domain_acme::authz::Document }` list in the `src/authz.rs` that
  `fun add authz` writes, and makes the app's dependency on the domain ask for `authz` when it
  does not yet; for an app without that file nothing is edited, and the line is printed with a
  note to run `fun add authz --app main`, which assembles it. Without the flag the line is
  printed. `--domain`, the several-domains behaviour, the refusal to overwrite an existing file
  (`CLI_085`), `--app` refusals and the edit of the list match the other generators. The prompt
  for `--with` lists `authz`, and the error for an unknown name lists it among the valid ones.
- `fun generate message <id>` adds a localized message to a domain: one line,
  `save_for_owner = Save for owner`, under the `[panel]` section of the source-language file
  `locales/en/messages.mf2` for the id `panel.save_for_owner`, so the next build makes it the
  typed function `domain_acme::m::panel::save_for_owner`. `--text 'Hello {$name}'` gives the
  message in MessageFormat 2, its placeholders becoming the function's arguments; without it
  the text is the id's last part as words. An id is dotted parts, each a lowercase letter then
  lowercase letters, digits and underscores, and none of `self`, `super` and `crate`, which no
  Rust path can name; any other is refused with the new `CLI_099` (`InvalidMessageName`). A part
  that is a keyword is printed as the raw identifier the build declares, `m::panel::r#type`.
  `fun messages check` reports the new message as unused until code says it. An id that any source-language file of the domain already declares
  is refused with the new `CLI_098` (`MessageExists`), which names the file, and a text that is
  not one line of MessageFormat 2 with the new `CLI_100` (`InvalidMessageText`); either way the
  file is left as it was. `--with messages` on `fun new` and `fun add domain` sets a domain up
  for its messages: the messages directory `locales/en/messages.mf2`, which starts with no
  message, the `build.rs` that builds it, the `fundamental::messages::messages!();` line that
  declares the module `m`, `fundamental` with its `messages` feature, and
  `fundamental_messages_build` under `[build-dependencies]`. The directory is the framework's
  `locales/`, the one `fun messages check` checks, and the domain builds for the browser. Run
  against a domain without the choice, the generator adds each of these and prints each
  addition; a domain whose `build.rs` does something else is refused with the new `CLI_101`
  (`BuildScriptTaken`), since `fun` never edits a build script it did not write. Nothing is
  mounted in an app, which says a domain's message by calling its function. `--domain` and the
  several-domains behaviour match the other generators. The prompt for `--with` lists
  `messages`, and the error for an unknown name lists it among the valid ones.
- `fun bench`: the workspace's benchmarks, one layer at a time, each a bench target of the
  layer's name in any member (so an app's own benches run the same way): `fun bench` counts
  instructions (`instructions`) under callgrind and checks them against
  `benches/baseline/<arch>.json`, naming every bench beyond its threshold (`CLI_084`), and
  `fun bench --save` rewrites that file with the toolchain it was measured with (refused before
  another layer, `fun bench --save wall`, rather than ignored); `fun bench wall`
  runs criterion; `fun bench load --each 20s --concurrency 1,8,32,128`, `fun bench soak
  --duration 10m` and `fun bench fault --writes 300` build with the `bench-live` profile and
  write their reports under `target/bench`. The counts are taken in a container (docker or
  podman) whenever one is here, even beside a host valgrind, since callgrind counts libc too
  and only the baseline's libc compares; the host's valgrind is used only without an engine.
  The container is built from the project's own toolchain, valgrind and the
  `gungraun-runner` the lockfile names, with the workspace mounted at its own path and built
  into `target/bench-container`. The committed `benches/baseline/aarch64.json` is the first
  baseline; `x86_64.json` is written by the `bench` workflow's `save-baseline` run.
- CI: a `bench` job on every pull request runs `fun bench` on an arm64 runner against the
  committed `aarch64.json`, in the same pinned container a developer machine uses, so libc, valgrind and toolchain match the baseline (installing valgrind on the runner
  would count a different libc). `.github/workflows/bench.yml`, run by hand, runs `wall`,
  `load`, `soak` and `fault` with the step time and soak duration as inputs and uploads the
  reports, and with `save-baseline` counts on x86_64 and arm64 and uploads each baseline.
- `BENCHMARKS.md`: the method of every layer, the machine, the command behind each number, and
  one measured run of each: the instruction counts, criterion's means, load at 1, 8, 32 and 128
  in flight, a ten-minute soak (memory flat at 46 to 47 MiB after the first minute, no failed
  call) and the three faults (no write lost or duplicated, every job fired). Linked from the
  README and CONTRIBUTING; AGENTS.md now asks a hot-path change to run `fun bench` and to commit
  a moved baseline with its reason.
- `fundamental_test_containers::DedicatedEngineNode` and `nats::DedicatedNatsServer`: a
  YugabyteDB node and a NATS server a fault run owns (`fundamental-test-fault-engine`,
  `fundamental-test-nats-08-fault`), configured as the shared ones are, so `restart`, `stop` and
  `start_again` disturb no suite. Each start reads the ports again and waits until the engine
  answers.
- `fundamental_test_containers::TcpProxy::retarget`: every new connection goes to another
  upstream, so a client keeps one address across a container restart, which Docker publishes on
  new host ports.
- `fundamental_bench`, a dev-only crate of benchmarks and stability runs (`publish = false`):
  `Baseline` and `Measured`, the committed instruction counts per architecture
  (`benches/baseline/<arch>.json`) and the check that names every bench that grew beyond its
  threshold (2% unless the file or the bench says otherwise), is no longer measured or is not in
  the baseline, all at once (`BENCH_001`); `Rss`, the process's resident memory read from
  `VmRSS` in `/proc/self/status` (kilobytes, so no page size and no `unsafe`).
- `fundamental_bench::Measured::read_summaries`: every callgrind instruction count gungraun wrote
  with `--save-summary=json` under its output directory, each bench named by its summary's
  directory (`<package>/<bench file>/<group>/<function>.<id>`).
- `fundamental_bench::Load`: a call driven in a closed loop at rising concurrency (1, 8, 32
  and 128 by default, each step warmed for a second and measured for 20), every latency in an
  HDR histogram, into a `Report` of `Step`s (requests, errors, throughput, p50, p95, p99 and max)
  written as JSON (`Report::write`) or a Markdown table (`Report::table`) and held to a bound with
  `Report::p99_below` (`BENCH_007`, naming each step that missed) and `Report::error_free`
  (`BENCH_006`).
- `fundamental_bench::Soak`: a call held at one concurrency for a duration (32 for ten minutes
  by default) while resident memory is sampled every ten seconds, into a `SoakReport` whose
  `judge` fails on any failed call (`BENCH_006`) and on the last third's average memory growing
  more than 10% over the first third's (`BENCH_009`), so the warm-up is judged against the
  steady state rather than an empty process.
- `fundamental_bench::Fault`: numbered writes made while a fault is injected, each retried until
  acknowledged, then read back into a `FaultReport` whose `judge` fails (`BENCH_011`) on an
  acknowledged write that is missing, a write found twice, or one the writer never got through,
  with the outage as the writer saw it (first refusal to next acknowledgement).
- `fundamental_bench::workloads` (feature `workloads`): the hot paths both bench harnesses
  measure, each as a setup and a call so they measure identical code: a page of plain Leptos
  parts rendered as a served page renders it (`render`), an `#[action]` mounted by
  `mount_actions!` and dispatched through the router with a JSON body (`action`), YSQL and YCQL
  statements built with ten filters (`query`), a 50-table schema diffed and its next migration
  generated (`migration`), a 100-row pulled page, a pushed row, its signed bytes and the
  WebSocket envelope encoded and decoded (`sync`), `fun.toml` with `fun.production.toml` loaded by
  the config loader and the manifest (`config`), and MessageFormat 2 messages with numbers,
  plurals and selections said in English and Dutch (`mf2`).
- `crates/bench/benches/instructions.rs` and `wall.rs`: each workload counted under callgrind by
  gungraun 0.20 (setup and one warm call before counting starts, the fixture dropped after it
  stops) and timed by criterion, the same call in both.
- `fundamental_bench::live` (feature `live`, built with debug assertions): `BenchApp`, an app
  served in process over a real YugabyteDB and NATS: one page, an `#[action]` that stores a row
  and schedules a job in one transaction and publishes an event under the row's message id,
  a `fundamental_jobs` worker and a sync slice over `SqlSliceStore` and WebSockets; and
  `LiveArgs`, the settings after `--` (`--each 20s`, `--concurrency 1,8,32,128`,
  `--duration 10m`, `--writes 300`). `benches/load.rs`, `soak.rs` and `fault.rs` drive it: each
  part at rising concurrency, the mix for a duration, and writes through a database restart, a
  NATS outage and a network partition, each acknowledged write checked as a row and an event
  exactly once and each job fired. The `bench-live` profile is `release` with debug assertions
  on, which the test containers' fixtures and a plain-text engine connection need.
- `ToRow::clustering_key_orders()`: the order each clustering column is stored in, written by
  `#[derive(Model)]` from `clustering_key = "desc"`. A page read bounds its translations by it;
  a hand-written `ToRow` that leaves the default (empty) reads them across the partition, with
  the same result.
- `fundamental_core::model::sql::{Lint, Level}`: the migration lints, each with a stable name
  (`hot_shard`), a stable code (`MIG_L06`), a default level and the fix its finding says, and
  the three levels a project sets them to: `refuse` blocks with no way out, `warn` blocks until
  the table's model accepts the lint with a reason, `allow` turns it off. Refused by default:
  `table_rewrite`, `key_split_changed`, `not_null_without_default`, `narrowed_type`, because
  each fails on a table with rows or cannot be undone. Warned by default: `destructive`,
  `blocking_index`, `ddl_beside_data`, `hot_shard`, `unindexed_reference`,
  `tenant_not_leading`, `backfill`, `large_colocated`. The words are `refuse | warn | allow`,
  not messages_build's `allow | warn | error`, because this `warn` blocks; aligning the two is
  a separate decision.
- `not_null_without_default` no longer fires on `ADD COLUMN … NOT NULL` to a table its own file
  creates, which holds no row yet, as `SET NOT NULL` there already did not.
- `narrowed_type` judges a `NUMERIC` by its digits before and after the point, so
  `NUMERIC(10, 2)` to `NUMERIC(10, 4)` and `NUMERIC(10)` to `NUMERIC(10, 2)` fire, where only a
  smaller precision or scale did; `FLOAT8` to `FLOAT4` and `TEXT` to `CHAR` fire too, and
  `TEXT` to a `VARCHAR` with no length, which is as unbounded, no longer does.
- `key_split_changed` is judged from the text too: `ALTER TABLE … ADD [CONSTRAINT …] PRIMARY
  KEY (…)`, recognised as `DdlStatement::AddPrimaryKey`, fires on a table its file did not
  create, since YugabyteDB stores rows by their key and writes every row again. The key it adds
  declares its sharding as a `CREATE TABLE`'s must (`GUARD_001`), where the statement used to
  pass unjudged as `Other`.
- `fundamental_db::migration::lints!()` compiles a project's lint levels into its migrator: the
  nearest `fun.toml` at or above the crate is included when it builds (an edit rebuilds it) and
  read by `Lints::from_toml`, so `guard = MigrationGuard::new(1_000, lints!()?, &[])` holds the
  release to the levels the laptop had. `Lints::read(env!("CARGO_MANIFEST_DIR"))`, which the
  first draft named here, read nothing on a host, where the source directory is absent, and
  silently fell back to the defaults. `Lints::read` stays for what runs beside the source (an
  owner's migrations test, the generator), and refuses a `[migrations]` setting written in
  `fun.local.toml` or an environment's file (`LINT_005`), since the levels are the same in
  every environment and a migrator compiles in `fun.toml` alone.
- `fundamental_db::migration::Lints`, the level of every migration lint for one project:
  `Lints::default()` is each lint at its default, `Lints::read(root)` what the nearest
  `fun.toml` sets over it, through `fundamental_manifest`, the one settings loader:
  `[migrations] colocated = true|false` (whether the database was created `WITH COLOCATION =
  true`, default false), `[migrations] tenant = "organisation_id"` (turns on
  `tenant_not_leading`) and `[migrations.lints] <lint> = "refuse" | "warn" | "allow"`. A lint or
  level there is none of is refused at its file and line (`LINT_002`, `LINT_003`). Unlike
  messages_build's policy, the levels are the same in every environment, so a migration a
  laptop refuses is refused in the release. In code: `Lints::default().with(Lint::Backfill,
  Level::Allow).tenant("organisation_id").colocated(true)`.
- A table's placement and writers, generated: `TableSchema::{set_colocated, set_tablets,
  add_writer, accept}` and the snapshot's `colocated`, `tablets` and `writers` (each written to
  `schema.json` only when set; an acceptance is the model's and never written there). A table
  out of colocation is created `… ) WITH (COLOCATION = false)` only in a colocated database
  (`[migrations] colocated = true`), since a table of any other already has its own tablets, and
  one split is created `… ) SPLIT INTO <n> TABLETS`. A writer is made when absent and granted
  `SELECT, INSERT, UPDATE, DELETE` (`SELECT` because an `UPDATE` or a `DELETE` reads what it
  filters on), and revoked all four once its model no longer names it. A table's colocation or
  tablets changed after it exists is refused as `MIG_L02 table_rewrite`, saying to create a new
  table and move to it, since the engine cannot change either in place; a changed key is
  refused as `MIG_L03 key_split_changed`. `generate::next_statements` takes the project's
  `&Lints`; an owner's migrations test reads them from the nearest `fun.toml`
  (`GenerateError::Lints` when they cannot be read).
- `#[model(colocated = false)]`, `#[model(tablets = N)]`, `#[model(written_by(role = "importer"))]`
  and `#[model(accept(<lint> = "reason"))]` on a SQL model. `tablets` with `colocated` left off
  takes the table out of colocation; with `colocated = true` it is a build error, and so is a
  key that does not lead with a hashed part, since `SPLIT INTO` splits by hash only. A writer is
  a lowercase identifier said once, and no role both reads (`read_by`, which narrows its rows)
  and writes. An acceptance names a lint there is (the error lists them) and a reason that is
  one: empty, `why`, `todo`, `tbd`, `fixme`, `ok` and the like are refused.
- The DDL recogniser reads what the lints judge: a `CREATE TABLE`'s columns with their types and
  defaults (`DdlColumn`, an identity column's default read as `identity`), its `WITH
  (COLOCATION = …)` and `SPLIT INTO <n> TABLETS`; whether a `CREATE INDEX` is online (`false`
  only for `NONCONCURRENTLY`); an `ADD COLUMN`'s type; `ALTER COLUMN … TYPE` and `SET DATA TYPE`
  (`AlterColumnType`), `ALTER COLUMN … SET NOT NULL` (`SetNotNull`); and a statement that moves
  rows, `UPDATE`, `DELETE`, `INSERT … SELECT` and `COPY` (`Data`). An `INSERT … VALUES` is a
  seed and stays `Other`.
- The migration lints, judged by `MigrationGuard` over a set's text before any of it runs,
  every finding that blocks reported at once as `GuardError::Linted` (`GUARD_008`), each line
  its code, name, file, what was found and the fix (`GuardError::lints()` lists them). One judge
  a file under `migration::lint::judge`, each tested firing and not firing: `destructive`,
  `table_rewrite` (a column retyped on a table its file did not create),
  `blocking_index` (`CREATE INDEX NONCONCURRENTLY` on such a table), `ddl_beside_data`,
  `hot_shard` (a table or index key led by a time, a serial or a `now()`/`nextval`/identity
  default, split `ASC` or `DESC`), `unindexed_reference` (a `UUID` `<x>_id` that leads no key
  or index where `<x>s` or `<x>` is a table of the set: a heuristic, so it warns),
  `tenant_not_leading` (with `[migrations] tenant`), `not_null_without_default` (also `SET NOT
  NULL` on an existing table), `narrowed_type` (`INT8` to `INT4`, `TEXT` to `VARCHAR(n)`, a
  smaller `NUMERIC`, `TIMESTAMPTZ` to `DATE`), `backfill` (`UPDATE`, `DELETE`, `INSERT …
  SELECT`, `COPY` on a table its file did not create) and `large_colocated` (in a colocated
  database: an outbox, a key on a time or sequence, or one led by the tenant, left colocated).
  A warning passes when the table's model accepts it (`Retirements` carries each owner table's
  acceptances), in the app's own files by `Exemption::accept(Lint::HotShard, "events", "…")`,
  and a destructive statement as before by its owner's declarations or `Exemption::drop_of`. A
  CQL or SQLite set is judged for `destructive` and `not_null_without_default` only.
  `MigrationError::Lints` lets `migrate_main!`'s `guard = MigrationGuard::new(1_000,
  lints!()?, &[])` stop on unreadable settings.
- An owner's migrations test judges the lints too, without a database: the owner's files
  under the project's levels, a warning passing when the table's model accepts it, refused as
  `GenerateError::Linted` with every finding; and `fun migrate generate` writes no file the
  lints would refuse. An acceptance whose lint fires on its table in no file is refused as
  stale, as clippy refuses an unfulfilled `#[expect]`. The generator writes what a model changes
  once its lints pass: a retyped column as `ALTER COLUMN … TYPE` (`table_rewrite`, and
  `narrowed_type` when the new type holds less, both refused by default), a column made
  required as `ALTER COLUMN … SET NOT NULL` and one added `NOT NULL` with no default
  (`not_null_without_default`, refused by default); each refusal names its lints' codes
  (`MIG_L02 table_rewrite, MIG_L10 narrowed_type: column `total` changed its type …`). With
  `destructive = "allow"` the commit-time drop check is off, and with `"refuse"` every drop is
  refused.
- Drift and verify see a table's placement and writers. `SchemaItem::{Colocation, Tablets,
  Writer(role)}` in `Snapshot::differences`, compared where the expected side says them: a
  colocation or tablet count the model leaves to the database is not compared, and a writer is
  a difference when the model names it and the table lets it write nothing. A role the table
  lets write that no model names is not, since a deployment's default privileges grant its own
  login every table; that limit replaces the colocation line in `DRIFT_BLIND_SPOTS`.
  `SchemaDiffer` reports `SchemaChange::ChangeWriter` and `SchemaChange::ChangePlacement`, the
  tablets only when the table has fewer than declared, since the engine splits a growing table
  on its own. `TableCatalog` reads `tablets` (`yb_table_properties.num_tablets`) and `writers`
  (the roles holding `INSERT`, `UPDATE` or `DELETE`, the owner and the connected role
  excepted), and the introspector puts both, with `colocated`, on the `TableSchema`.
- In a colocated database the generator refuses a table that stays colocated with a hashed key
  part, naming the fix (split it `ASC`/`DESC`, or `colocated = false`): measured on YugabyteDB
  2026.1.1.0, the engine refuses one (`42P16 cannot colocate hash partitioned table`), and every
  key a model leaves undeclared leads with `HASH`. `hot_shard` does not judge such a table,
  which has one tablet whatever its key. A container test proves the generated `WITH
  (COLOCATION = false) SPLIT INTO 4 TABLETS` and the writer's grant on a database created `WITH
  COLOCATION = true`, read back by `TableCatalog` as apart, four tablets and that writer.
- `table_rewrite` fires on a column added with a volatile default (`random()`,
  `gen_random_uuid()`, `uuid_generate_v4()`, `clock_timestamp()`, `nextval(…)`) to a table its
  file did not create, which the engine fills by writing every row again; a constant or a
  `now()` default does not fire. The recogniser reads an `ADD COLUMN`'s default for it.
- The lints' table (name, code, default, what fires, how to fix) heads the
  `fundamental_db::migration::lint` docs; the migration module, `migrations!` and
  `migrate_main!` docs say how levels, acceptances, placement and writers are declared.
- `fun migrate rebase [<upstream>] [-p <owner>]`, named after `git rebase`: when main gained a
  migration after this branch wrote its own, each owner's branch files are discarded and
  written again from its models on top of main's, as one file numbered after main's last
  (`removed …/0005_article_standfirst.up.sql`, `wrote …/0006_article_standfirst.up.sql`).
  It works mid-merge and mid-rebase, with `schema.json` still conflicted. The upstream defaults
  to the tip of `origin/main`, not the merge base, because during a merge `HEAD` is still the
  fork point, which lacks main's new file; it is resolved to one commit before cargo runs,
  and one that names none is refused (`CLI_081`, `RebaseUpstreamUnresolved`), saying to fetch
  it or name one. It runs every owner's `migrations` test with `FUNDAMENTAL_MIGRATION_MODE=rebase`
  and `FUNDAMENTAL_MIGRATION_BASE=<commit>`, clearing `FUNDAMENTAL_MIGRATION`; `generate` and
  `regenerate` now clear `FUNDAMENTAL_MIGRATION_BASE` too. `fun migrate regenerate` keeps its
  current use; this is the branch case the plan gave it.
- An owner's migrations test (`generate::the_models_are_their_migrations`) rebases when
  `FUNDAMENTAL_MIGRATION_MODE=rebase` and `FUNDAMENTAL_MIGRATION_BASE=<commit>` are set: main's
  files and snapshot are read through git from the repository the owner's crate is in, the
  branch's files are written again on top of them, and each file removed and written is
  printed. `rebase` without a base is refused naming `FUNDAMENTAL_MIGRATION_BASE`
  (`generate::BASE_VARIABLE`); any other mode is refused as neither `regenerate` nor `rebase`.
- `fundamental_db::migration::generate::rebase(set, &main)` writes an owner's branch migrations
  again on top of main's (`Main { files, snapshot }`, read through git by `Main::read`): every
  file of the set main lacks is removed, and what the models declare beyond main's snapshot is
  written as one file numbered after main's last, named as the newest branch file is, with the
  snapshot after it; when main already makes it, nothing is written and the snapshot is
  main's. It answers `Rebased { removed, written }`. Several branch files become one, because
  the models hold only where they end, not the steps between. Refused, each naming the fix:
  main's snapshot not after main's files (`MainUnreadable`), a main file missing from the tree
  (`MainFileMissing`: merge or rebase main first) or changed in it (`MainFileChanged`), and a
  branch file without the generator's line (`WrittenByHand`), which would be lost. Unlike a
  renumbering rebase, the file is written from the models, so it is right when main touched
  the same table. An owner main holds nothing of yet is left as it is (an empty `Main`), so
  `fun migrate rebase` over every owner does not fail on one the branch added.
- `fun migrate resolve <name> (--retry | --applied) --reason <text> [--app <app>] [--bin
  <bin>]` runs the app's migration binary with `resolve`, exactly one act required and a
  reason with it; `fun migrate status` now prints the binary's ledger (where each migration
  stands, a failed one with its step, statement and the engine's answer). The binary's
  arguments are handed over one word each, never through a shell.
- A migrate binary takes `resolve <name> (--retry | --applied) --reason <text>`:
  `MigrateCommand` now carries its arguments (`Verify { base }`, `Resolve { name, act, reason
  }`) and `MigrateCommand::parse` reads every word after the binary's name, refusing an unknown
  word, an extra argument, both acts or neither, a missing or empty reason and any other flag
  (`--rolled-back`, `--skip`): `run_main(args, run)` prints the usage line and exits `2`. A
  binary built with `migrate_main!` reads who resolves from `SUDO_USER` or `USER` (never the
  command line), asks the SQL wire and then the CQL wire for the name, and prints
  `sql: <name> resolved (retry) by <who>: steps n-m applied`; `status` prints each server
  wire's ledger instead of a count. Every runner call in the expansion is awaited as a
  `dyn Future`, so a binary with every backend stays within the compiler's query depth; a
  binary with a `cql` backend states `#![recursion_limit = "256"]`, as any crate awaiting the
  YCQL driver's futures does. The expansion is now compiled in the workspace's tests for each
  backend set.
- `MigrateRunner::status_sql(pool)` and `status_cql(pool)` return the `MigrationLedger` of
  every migration, embedded and on disk. `MigrateRunner::resolve_sql(pool, name, act,
  &resolution)` and `resolve_cql` settle a failed migration: `Resolve::Retry` runs the failed
  step and those after it again, refused on YSQL while one of those steps builds an index the
  live catalog holds unfinished (`MIGRATE_024`, `UnfinishedIndex`), since `CREATE INDEX IF NOT
  EXISTS` would pass over it; `Resolve::Applied` replays the migrations before it into an
  empty schema (keyspace, on YCQL) beside the app's, made with the app pool's configuration and
  removed after, reads the catalog, applies it there and reads it again, and records it applied
  only when the live catalog holds every table, column, key, index and check that changed, an
  unfinished index counting as missing (`MIGRATE_019`, naming each); a migration with no
  catalog effect is refused for `--applied` (`MIGRATE_020`); a name no file has is
  `MIGRATE_003`. The migration itself is replayed one step at a time (`StepReplay`), and every
  step from the failed one on must change the catalog or leave nothing behind (`SELECT`,
  `ANALYZE`, `VACUUM`, `SET`, `RESET`, `SHOW`, `EXPLAIN`): a backfill `UPDATE` after an `ADD
  COLUMN` is refused for `--applied` naming the step (`MIGRATE_023`, `StepNotInCatalog`),
  since the column is in the catalog whether or not its rows were written. The failed step is
  read before the replay, so a migration with nothing to settle is refused (`MIGRATE_017`)
  without making a scratch schema. `apply_sql` and `apply_cql` return a ledger refusal as
  `MigrationError::Ledger`, so a caller can match `Unresolved`.
- `fundamental_cql::drop_keyspace_with_tables`, out of `test_support`: the one statement
  sequence that removes a keyspace on both CQL engines (YugabyteDB refuses `DROP KEYSPACE` on
  a keyspace with tables), for the migrator's scratch keyspace as well as the test teardown.
- `CqlMigrator` records each statement of a migration as a step in the keyspace's
  `_fundamental_migration_steps` under the migration lease, as it starts and as it ends, and a
  failure with the error's code, its message and whether the answer was lost (a timeout or a
  broken connection; an unavailable replica or a refusal is an answer). While a pending
  migration has a failed step, `apply_all` refuses before running anything (`MIGRATE_016`); a
  step done with the same statement is skipped. `CqlMigrator::ledger`, `retry` and
  `mark_applied` match `SqlMigrator`'s (`ledger` reads only the ledger tables the keyspace
  has, so `status` creates nothing), recording each act in
  `_fundamental_migration_resolutions` under the lease (YCQL has no transaction to share with
  the act's ledger change, and no `current_user`, so no login is recorded). The introspector
  leaves out all three ledger tables. `CqlError::MigrationFailed`'s position is now `step`,
  beside `total` and the `statement` text, and `CqlError::Ledger` carries a `LedgerError`.
  The offline (SQLite) runner keeps its single-ledger shape: an on-device store has no
  operator to resolve a failed step, and a failed migration there rolls back whole.
- `SqlMigrator` runs a migration one statement per step, each committed with the row that
  records it done in `_fundamental_migration_steps` (name, step, total, statement hash,
  `running`/`done`/`failed`, the SQLSTATE and the engine's message, whether the answer was
  lost, when), and records the migration in `_fundamental_migrations` (unchanged in shape)
  with its last step. A step is recorded as started before its statement is sent, so a
  migrator that stopped mid-step is recorded as failed with its answer lost by the next one;
  a step already done with the same statement is skipped, so a run carries on where the last
  stopped, except that a done `SET` or `RESET` runs again on the new connection, since the
  steps after it rely on the setting (a `SET statement_timeout` before an index build); a
  `CONCURRENTLY` statement runs outside the step's transaction. The migration lock
  is a session advisory lock held on one connection for the whole apply, which is closed
  rather than pooled afterwards, so two replicas never interleave steps. A store with nothing
  pending is read without the lock and without DDL, as before. While a pending migration has a
  failed step, `apply_all` refuses before running anything (`LedgerError::Unresolved`,
  `MIGRATE_016`): an unattended deploy that ran a timed-out statement again under the same
  load would repeat the outage. A conflict the 24-attempt budget did not outlast rolled back
  and is not recorded. Why: on YugabyteDB, DDL inside a transaction block is not atomic unless
  transactional DDL is on, so one transaction per migration could leave its first statements
  applied with nothing recorded (Prisma's P3009 state).
- `SqlMigrator::ledger(pool, migrations)` reads the `MigrationLedger` without the lock or any
  DDL; `SqlMigrator::retry(pool, (name, sql), &resolution)` runs the failed step and those
  after it again, refused (`MIGRATE_018`) when the failed step's answer was lost and its
  statement cannot run again; `SqlMigrator::mark_applied(pool, (name, sql), &resolution,
  &proof)` records it applied on a `CatalogProof`. Each records the act in
  `_fundamental_migration_resolutions` (act, who, why, the database login `current_user`, the
  step and SQLSTATE it settled) in one transaction with the act's own ledger change; a name
  with no failed step is `MIGRATE_017`.
- `SqlError::MigrationFailed` names `step`, `total` and the `statement`, as the step ledger
  does, and `SqlError::Ledger` carries a `LedgerError`. The introspector leaves out, and the
  pooled-schema wipe keeps, all three ledger tables.
- The migration ledger's vocabulary in `fundamental_db::migration`: `MigrationLedger` (every
  migration on disk with its `LedgerState`: applied with its time and the resolution that
  settled it, failed with its `FailedStep` — step n of m, the statement from the file, the
  engine's code and message, whether the answer was lost — running, pending, or blocked behind
  a failed one), whose `Display` is what `migrate status` prints; `StepRecord`/`StepState` for
  the step table; `Resolve` (`Retry` or `Applied`, and no third act), `Resolution` (who, read
  from `SUDO_USER` then `USER` and never given, and a non-empty reason) and `Resolved`;
  `CatalogProof::check`, which proves a migration's effect (the catalog before it and after it,
  replayed) is in the live catalog, an index whose build did not finish counting as missing;
  `LedgerError` (`MIGRATE_016`–`MIGRATE_022`), reached as `MigrationError::Ledger`; and the
  ledger's table names with `is_ledger_table`. It replaces `MigrationStatus`,
  `format_status` and `MigrationManager::status`, which read nothing from a database.
- `ddl::why_not_rerunnable(statement)`: whether running a migration statement a second time
  leaves what running it once left, judged by its shape. `CREATE … IF NOT EXISTS`,
  `CREATE OR REPLACE`, `DROP … IF EXISTS`, an `ALTER TABLE` whose every action is
  `ADD COLUMN IF NOT EXISTS`, `DROP … IF EXISTS` or an `ALTER COLUMN … SET/DROP/TYPE`, an
  `INSERT … ON CONFLICT`, `GRANT`, `REVOKE`, `COMMENT ON`, `SET` and `SELECT` run again; a
  `RENAME`, an `ADD CONSTRAINT`, a `CREATE` or `DROP` without its guard, an `UPDATE`, a
  `DELETE`, an `INSERT` without `ON CONFLICT`, a `DO` block and anything else are named with
  the reason. `migrate resolve --retry` asks it of the step that failed.
- `fun migrate verify [--app <app>] [--base <revision>]`: one step for CI and a developer's
  machine (after `fun local up`) that runs each app's migration binary with `verify <commit>`,
  replaying its SQL migrations from scratch and as the upgrade from the base, and failing on
  any difference from the committed snapshots and the models. The base defaults to
  `git merge-base HEAD origin/main` and is resolved to one commit before any binary runs; with
  no `--app`, every app with a migration binary is verified, each even when another fails.
  Exit codes match `check` and `apply`; a base that names no commit is `CLI_079`, and no app
  with a migration binary is `CLI_080`. `fun new` writes no CI file yet, so a generated
  project adds the step to its own CI.
- `MigrateCommand::Verify`: a migrate binary takes `verify <base>`, and `run_main`'s usage
  line is `apply | status | check | verify <base>`. A binary built with `migrate_main!` runs
  `MigrateRunner::verify_sql` with its SQL connection for it, with no change to the app's
  code; an app with no `sql` backend is refused (`MIGRATE_011`).
- `MigrateRunner::verify_sql(pool, base)` replays every SQL migration into two empty schemas
  beside the app's, made with the app pool's own configuration and removed after: once from
  scratch, and once as the real upgrade, each file as the commit `base` holds it (read with
  `git`) and then the branch's new files, through the production runner and guard. Both
  catalogs are read back and compared with the union of the owners' committed
  `migrations/schema.json`, with the models and with each other, and every difference is named
  (`MigrationError::Unverified`); an index whose build did not finish is named too. Before
  anything runs, a file the base holds that the branch changed or removed, or a new file
  numbered before one at the base, is refused. A set outside the project's repository, or one
  not generated from its models, counts as already at the base, and a table such a set made is
  compared only with the models. Main's binary is not built: its files are applied by the
  branch's runner, one build instead of two, since an applied file never changes.
  `Verification` says what was replayed.
- `MigrationError` gains what `fun migrate verify` refuses, each with its code:
  `Unverified` (`MIGRATE_011`, every `SchemaDifference` a replay found), `AppliedFileChanged`
  (`MIGRATE_012`), `FileBeforeBase` (`MIGRATE_013`), `BaseFileGone` (`MIGRATE_014`) and
  `BaseUnreadable` (`MIGRATE_015`). Each file refusal names every file of its kind at once.
- `SqlIntrospector` reads a covering index's `INCLUDE` columns into `TableIndex::include`
  (`CatalogIndex::include` names them), so a schema read back compares them; before, they read
  as none. `SqlIntrospector::unusable_indexes(pool)` names each index whose build did not
  finish, which keeps its name and which the planner never uses.
- `Snapshot::differences(&found)` names every way a schema found differs from a snapshot as
  `SchemaDifference`s: a table either side lacks, a column's type, nullability or default, the
  key's split (`(organisation_id HASH, id ASC)` against `((organisation_id, id) HASH)`), an
  index's key, split, uniqueness, condition or `INCLUDE` list, a check's expression and a
  reader's rows, each printed with the expected and the found value. Values are compared as the
  engine means them (`INT8` is `BIGINT`, `kind IN ('a')` is `kind = ANY (ARRAY['a'::text])`,
  `char_length(s) BETWEEN 1 AND 9` is `char_length(s) >= 1 AND char_length(s) <= 9`), and
  column order is not compared, since a later column is always appended.
- `App::sync(register_slices)` with `App::projections(register_projections)`: the app's live
  slice-sync server over its default SQL pool at `[apps.<name>.sync]`, built from the pools and
  the token verifier the app already has, so a generated `main` no longer wires a store, a
  verifier and `LiveSyncServer` by hand. Its tables are checked and its verifier loaded when
  the runtime starts it; a check resolves its address and pool and connects nothing. A slice
  that asks for change capture is still refused (`SYNC` `NoChangeCapture`), as before. Behind
  `fundamental_app`'s `sync` feature, which the umbrella's `sync_server` turns on beside `app`.
  With its `cql` feature (the umbrella's `cql`) an app that declares no SQL database syncs over
  its default CQL keyspace instead, its capture tables derived from the mounted slices and its
  outbox made when the server starts; the connections are kept until the server has stopped.
- `App::sync_store(SyncStore::Cql)` names the store an app's sync server uses when it
  declares both engines; without it the SQL pool wins. A store the manifest declares no
  database for is refused by a check (`AppError::SyncStoreUndeclared`, `SERVE_005`). `fun new`
  and `fun add app` with `--db sql,cql --sync-store cql` write the line, so the explicit choice
  is kept rather than syncing over SQL.
- `App::worker(register_workers)`: the app's `#[subscribe]` handlers, from `mount_workers!`,
  run as a worker under the app's one runtime. It connects to NATS from `[messaging.nats]`
  and the secret store when the runtime starts it, never when the app is built: a check
  resolves its messaging settings, refusing an app with none, and opens no connection.
  `App::messages(describe_messages)` hands the dev tools its messages. Behind
  `fundamental_app`'s `worker` feature, which the umbrella's `nats` turns on beside `app`.
  `App::provide_to_workers(|served| ..)` gives every handler a value built from what the app is
  served with, such as the `Inbox` an inbox handler needs, when the worker starts and never
  when it is checked.
- `App::socket(|router| router.route(on_ping_route()))`: the app's WebSocket server at
  `[apps.<name>.socket]` under its one runtime, with `App::socket_config(WsConfig::public)`
  for its settings beyond the address. Behind `fundamental_app`'s `socket` feature, which the
  umbrella's `ws` turns on beside `app`.
- `App::api(register_api)`: the app's HTTP API, its routes over the same state as its pages,
  served by its own listener at `[apps.<name>.api]` under the app's one runtime; the dev tools
  ride it when the app serves no pages. `App::api_router()` is what a test answers API
  requests with, as `router()` is for pages.
- An `App` runs the surfaces its settings enable and builds no other: `App::surfaces(&settings)`
  names them, each one the app declares a builder for that `FUNDAMENTAL_SURFACES` (or
  `enabled` in `[apps.<name>.<surface>]`) lets run, so a disabled one binds no port and opens no
  connection. What runs is chosen by configuration, never by code: every surface in one
  process in development, one unit per surface in production. `.pages(..)` is optional, and an
  app without it binds no web listener. The admin listener runs whenever
  `[apps.<name>.admin]` declares it (name `admin` in `FUNDAMENTAL_SURFACES` for the one unit
  that answers health), publishing the app's name when `.admin(..)` declares nothing more.
- `AppSettings::with_surfaces(["worker"])` runs only the surfaces named, as
  `FUNDAMENTAL_SURFACES` does, for a test or an embedder that should not set the process
  environment; `AppSettings::declares_surface("admin")` says whether the app declares one.
- `mount_workers! { on_hello, billing::book }` lists the `#[subscribe]` handlers an app's
  worker runs and generates `register_workers(&WorkerContext)`, which starts each one's
  listener with what its form takes, and `describe_workers()`. Every NATS form of
  `#[subscribe]` now emits `{fn}_worker(&WorkerContext)` beside `{fn}_listener`, so a core,
  set, JetStream and inbox handler start the same way; an inbox handler takes the `Inbox`
  provided to the context (`WorkerContext::provide`), and is refused with `NATS_026` when none
  was. A path that names no handler does not compile. Separate from `mount_messages!`
  because messages are types and workers are functions, as `mount_responders!` already lists
  responders; an explicit list, like `mount_actions!`, rather than a link-time registry.
- `ReceivedMessage::delivered(payload)`: a message as a subscriber receives it, on its
  subject with no reply and no headers, so a test calls a `#[subscribe]` handler directly,
  `on_hello(ReceivedMessage::delivered(Hello { .. })?).await`, with no NATS server.
  `Inbound::delivered(event, delivery)` is the same for an inbox-form handler.
- An `App` whose manifest declares no `[apps.<name>]` is refused when it is served or checked
  (`AppError::Undeclared`, `SERVE_003`), naming the key: a renamed crate or section fails at
  once rather than starting on defaults it was never given.
- An `App` told to run a surface it does not run (`FUNDAMENTAL_SURFACES=worker` for an app
  whose `app()` has no `.worker(..)`, or a misspelt name) is refused when it is served or
  checked (`AppError::SurfaceNotRun`, `SERVE_004`), naming the surface: a production unit
  would otherwise start, run nothing it was given and look healthy.
  `AppSettings::named_surfaces()` gives the names the process was told.
- `AppSettings::load("my_svc")` loads `[apps.my-svc]` when the manifest declares no
  `[apps.my_svc]`: a crate's name (`CARGO_PKG_NAME`) is its package's with each `-` read as
  `_`, as Cargo and `fun new` write it, so the name an app's own crate gives finds the section
  its app was declared under. The exact key still wins, and two keys that both spell the name
  find neither.
- `#[action]` over a generic state: `async fn browse<S: NewsroomReader>(ctx: HttpContext<S>,
  query: ArticleQuery)` implements `ServerAction<S>` for every `S` meeting the handler's
  bounds and builds `browse_route::<S>()`, so a domain publishes one action over a
  capability trait and each application serves it by implementing that trait for its state
  and listing the marker in `mount_actions!`, with no turbofish at the mount. The marker,
  its `Action`, `path()` and the browser stub stay free of the state. The handler is
  refused, with the reason, when it is generic over anything else, takes a lifetime or
  const parameter, or names the state in its input or output, which cross to the browser.
  Chosen over a runtime lookup of the state (Leptos `use_context`, Actix `web::Data`),
  which fails per request rather than when the application compiles.
- `Retirements` and `MigrationGuard::inspect_sql_passing`: a destructive statement in an
  owner's embedded file (`<owner>/<file>`) passes the guard when the owner declares it, with
  nothing new written for a generated file: a column, check or index retired on the model
  (`DROP COLUMN`, `DROP CONSTRAINT`, `DROP INDEX`), a table in `retired = […]` (`DROP TABLE`),
  a column whose `was` names the old one (`RENAME COLUMN`), a rename whose new name was later
  retired or renamed again, a reader's policy whose role the model no longer `read_by`
  (`DROP POLICY t_read_by_r ON t`, and `t_written` once no role reads `t`: the file the
  generator writes when `read_by` is taken off), and any statement of a file named in
  `drops_by_hand`. A `DROP POLICY p ON t` is named `t.p`, and a `DROP INDEX CONCURRENTLY i` is
  named `i`, not the keyword. One owner's
  declarations pass nothing of another's, and a file of the app's own directory still needs
  `Exemption::drop_of`. The model is where the acknowledgement lives, as Rails
  strong_migrations reads `ignored_columns`, rather than a comment in the SQL (squawk, Atlas)
  or a whole-run flag (Prisma's `--accept-data-loss`). `inspect_sql` passes no declarations.
  `SqlMigrator::passing(retirements)` judges a set through them, and `MigrateRunner` passes
  its registered sets' declarations in `apply_sql` and `apply_sql_through`, so an app's start
  refuses only a drop nothing declares.
- `generate::check`, each owner's fast migrations test, makes the guard's judgement without a
  database: a file that drops or renames what no model declares fails it
  (`GenerateError::UndeclaredDrop`, naming the fix: retire it, say `was`, or
  `drops_by_hand = ["<file>"]`), and so does a file named in `drops_by_hand` that is not one of
  the owner's or needs no naming (`DropsNothingByHand`). So an undeclared drop fails the owner's
  commit, never an app's start.
- `migrations!(…, drops_by_hand = ["0002_…"])` names an owner's files that drop or rename by
  hand what no model retires or says `was`, as `needs_createrole` names files: written before
  the generator, they are the one place the owner says so
  (`EmbeddedMigrations::dropping_by_hand`, `files_dropping_by_hand`).
- A YCQL or offline model with `Localized` text names its companion table:
  `ModelSchema<CqlDb>::translation_schema()` and `ModelSchema<Offline>::translation_schema()`
  are generated, as `ModelSchema<SqlDb>`'s already was. `migration::render::create_cql_table`
  and `create_sqlite_table` write a YCQL or SQLite table schema as its `CREATE TABLE`.
- The messages build and `fun messages check` refuse a call the runtime cannot make, naming the
  file and the message, in every language: a function outside `:string`, `:integer`, `:number`,
  `:percent`, `:currency` and `:brand` (MF2's own `:datetime` too, which the runtime does not
  register), and `:brand` with no operand, a variable, or a literal outside `name`, `legal-name`,
  `site-domain` and `platform-domain`. Such a message compiled before and said nothing when
  read. `fundamental_messages_build::FUNCTIONS` and `BRAND_TERMS` name what is accepted.
- A message says the brand with the MF2 function `:brand`: `{name :brand}`, `{legal-name :brand}`,
  `{site-domain :brand}`, `{platform-domain :brand}` (`fundamental_messages::BrandTerm`). The words
  come from the one `BrandTerms` the process installs with `install_brand_terms`; a second install
  is refused (`BrandTermsInstalled::Already`, `MESSAGES_001`), so no catalog can say another
  brand. With no brand installed the message says nothing and the caller's own words answer
  (warned once), never a sentence with a hole in it. This replaces Fluent's `-brand-name` term,
  which MF2 does not have: no message spells the brand and no call site passes it. A custom
  function over a closed vocabulary, rather than a general `:term` with app-named terms, so the
  messages build can refuse a misspelt one.
- `Router::live_reload()` (and `live_reload_when(bool)`, `serves_live_reload()`): in development
  every open page learns when the bundle it loads changes on disk. It mounts
  `GET /_fundamental/live`, a same-origin server-sent-events stream (`hello` with the process's
  boot id and `retry: 250`, so a page reconnects to a restarted server in a quarter second rather
  than a browser's default seconds, then `css <stamp>` when only stylesheets changed and `reload` for a script or wasm),
  and serves its client at `/_fundamental/live.js` from memory, so the CSP needs no exception. A
  stylesheet swaps in place; any other change, or a reconnect to a restarted server, reloads the
  page. Each connection polls the disk-served mounts every 200 ms on its own thread, holds a
  change 100 ms so both `wasm-bindgen` files land first, and ends with the page. Same-origin SSE
  rather than a dev server's websocket on its own port, so it works through the local HTTPS proxy
  and adds no dependency; a router with no disk-served mount mounts nothing. A handler reads
  `HttpContext::serves_live_reload()`, a page `PageContext::live_reload()`, and
  `PageContext::hydration_script` then adds `<script type="module" src="/_fundamental/live.js">`
  by itself, so every shell (Site's `Document`, an app's own) loads the client with no code
  change. The free `hydration_script(url)` has no router to ask and never adds it.
- `Router::end_open_streams()` ends every stream the router holds open, today each open page's
  live reload stream, and the server backend calls it as it begins to stop. A graceful stop waits
  for every response to finish, and a page left open in a browser never finishes its stream, so
  every `fun dev` restart sat out the dev loop's 10-second grace before being killed. The page
  reconnects to the next server and reloads on its new boot id.
- A `Site` in development serves its bundle from disk (`StaticSource::for_development`) and
  turns on `Router::live_reload`, so a stylesheet `fun dev` rebuilds is served at once (it was held
  in memory from startup, and a CSS-only edit restarts nothing) and swaps in the open page.
- `fun new` gives a web app beside another server surface (a worker, a socket, an API) the same
  live reload: its generated `main.rs` mounts the bundle with
  `static_dir_from(.., StaticSource::for_development(development))` and
  `.live_reload_when(development)`, and its `pages/document.rs` calls
  `ctx.hydration_script(..)`, which adds the client when the router serves it; `fun add surface web`
  prints the same wiring.
- An app's islands in a crate of their own, by convention: when `apps/<app>/islands/Cargo.toml`
  exists (package `<app>_islands`, `fundamental::build::IslandsCrate`), `fun build` and `fun dev`
  compile the browser bundle from it, still named `<app>.js`, so a page or view edit rebuilds the
  server alone. Without the directory the bundle is built from the app crate as before; a native
  webview bundle is always built from the app crate. In such an app `PagesBuild` hydrates no page
  and refuses an `#[island]` in a page, layout, 404 page or gate (`BUILD_040`), naming each file:
  nothing compiles it to wasm any more, so it would render on the server and never hydrate.
  `fun new` writes `apps/<app>/islands/` for a web app (not one that syncs or runs native, whose
  browser build is the app crate's) and `fun add surface web` writes it beside an existing app,
  each registering it as a workspace member: a `lib.rs` that links the domain and exports
  `hydrate`, and a `Cargo.toml` whose browser dependencies sit behind its own `hydrate` feature,
  which the wasm build turns on, so a workspace build never unifies Leptos's `hydrate` with the
  server's `ssr`.
- `fundamental_site` (`fundamental::Site`, umbrella feature `site`): one `Site` value per app,
  declared once and served by its binary's whole `main`, `fn main() -> ExitCode { app::site().run() }`.
  `Site::new(name)` (or `site!(name)`, which names the bundle beside the calling crate and its
  version) takes `.catalog(fn)`, `.languages(LocalePolicy)` (which installs
  `LocaleChoice::with_arrivals()` and refuses a policy that reads no cookie, `SERVE_001`),
  `.appearance(PreferencePolicy)` (written as `<html data-theme>`), `.addresses(fn)`,
  `.pages(register_pages)`, `.look(fn)`, `.icons(&[SiteIcon])`, `.document(Document)`,
  `.font_source` and `.image_source`, `.indexing(Indexing)`, `.unlisted(prefix)` (kept out of the
  sitemap and answered with `X-Robots-Tag: noindex`), `.state(|served| ..)`, `.admin(|app| ..)`
  (any `ServiceDeclaration`) and `.part(impl SitePart<S>)`. Building one does no I/O.
  `Site::router()` is the router the binary serves, short of its parts, for a test to answer
  requests with; `Site::listed_pages()` the route table's own fixed-path pages a sitemap lists.
  `Site::serve()` loads the configuration under the bootstrap subscriber and installs its
  telemetry (with the dev tools' drain under `introspect`), installs the catalog, connects the
  databases, serves the bundle from the release's package (`App::web_bundle_dir`), mounts the dev
  tools, builds the state, installs each part, and runs the admin listener (probing the default
  pool), the web listener and each part's surfaces under one `Runtime`. `Site::check(&app)` builds
  all of it over unconnected pools and starts nothing; `Site::run()` dispatches
  `<app> check-config [manifest]` to `check_release` and `check`, serves otherwise, and exits with
  the error's exit code (`1` when that code is `0` or out of range, so a failure never exits as a
  success). A site with no state is refused (`SERVE_002`). `SitePart` is the public
  seam a kit implements later (`install`, and `surfaces` and `check` with empty defaults): a
  published site's robots and sitemap documents and its record sources, a mail sender, audit
  sealers. Rendering `sitemap.xml` and `robots.txt` and the record sources stay in their kit; the
  public side lists the route table's pages (`Served::listed_pages`), so an app types no list.
  A separate `site` feature rather than part of `web`, because serving a site connects databases
  and installs telemetry, which a `web` build such as a native app's pages needs neither of.
- `LocalePolicy::with_region(Locale::new("en", Some("GB")))` and `regional(&locale)`: the region
  each offered language is written for, as a shared link's `og:locale` and a date say it.
  Negotiation and addresses are unchanged, so a page stays at `/` rather than moving to `/en-gb`.
- `Router::page_paths()`: every page the router serves at a fixed path (a `GET` route answering
  `text/html` whose template captures nothing), sorted: the route table's own pages, as a sitemap
  lists them, so no app types that list by hand.
- `fundamental_web::Document`: the HTML shell every page of a site wears, declared once and
  installed on the router (`Document::install`), so an app needs no `pages/document.rs`:
  `default_document` wraps each page in it. It writes the style and font links (`.head(fn)`), the
  icons (`.icons(&[SiteIcon])`, also served at their paths by `install`), `<html data-theme>` from
  a preference (`.theme(name)`; no attribute when the reader pinned none), the title of a page
  that names none (`.title(site_name)`; a page's own title wins), the page's own head and
  the hydration script (`.bundle(js_path)`). `SiteIcon` is one icon, served and linked from one
  `const` list. `ShareCard::new(site_name)` writes `og:type`, `og:site_name`, `og:title`,
  `og:description`, `og:url`, `og:locale` in the region the site writes the page's language in
  (`en_GB`) with each other language as `og:locale:alternate`, and a JSON-LD `WebPage` only when
  the page has a canonical URL. `Document::locales` holds each language's region, and
  `PageContext::regional_locale()` gives the page's language in it (`en-GB`), for a date written
  by region. `PageContext::with_document` and `document()` carry the installed shell.
- `Router::with_extension(value)` and `HttpContext::extension::<T>()`: a value the whole surface
  hands every handler, one per type, such as the document shell every page wears. Typed at both
  ends, as `http::Extensions` is, rather than a map of names two libraries could collide on.
  `HttpContext::with_extension` attaches one in a handler's own test.
- `.at(..)` on a generated action hook:
  `actions::use_sessions().at(move || Sessions::path(handle.get()))` calls an action whose path
  holds captures at the path its marker fills. In the browser the hook
  fetches that path (`ClientAction::call_at`); on the server the dispatcher runs the route at it,
  its segments resolved and its guards run. A query reads the path again when what it reads
  changes; a mutation reads it when it submits. It combines with `.source(..)`, `.local()` and
  `.blocking()` in any order. Captures stay in the path, never in the input, as Axum's `Path` and
  `Query` are apart; a capture action used without `.at(..)` is refused at run time, not at
  compile time, to keep the hook's surface small.
- `ActionDispatcher::dispatch_at::<M>(target, body)`: a page's server render calls a mounted
  action at its own path, so `ctx.param` and an object guard see the action's captures, not the
  page's, and a `GET` or `DELETE` action reads its input from the target's query. A path the
  action's route does not serve is refused with `ServerError::ActionPathMismatch` (`API_034`).
  The router's declared segments resolve on the dispatched call before the action's own chain,
  so its guards read the record's id, as over HTTP.
- `fundamental_web::ActionRequest`: one action call shaped for the wire. A `GET` or `DELETE`
  input goes in the query string, urlencoded as the server decodes it (`()` adds none); any other
  method's input is a JSON body. A path that still holds a `{capture}` is refused with
  `WebClientError::Transport`, naming each capture and `.at(..)`.
- `ClientAction::call_at(path, input)`: calls an action at its `ActionPath`, its path with each
  capture filled by the marker's `path(..)`; `call(input)` keeps the declared path.
- `fundamental_core::action::ChangeId`: the id of one change a write made, serialized as its
  UUID string, so a page can undo exactly the change its write answered.
- `fundamental_core::action::Outcome<T>`: what a write answers, `{changed, change, said}`, built
  with `Outcome::changed(value).change(id).said(words)` or `Outcome::nothing()`.
- `Error::field_errors`: the refusal of each field an error names. `ValidationErrors` answers
  every error it holds; `ErrorOverride::override_field_errors` passes them on through `AnyError`,
  `#[overrides]` and `#[error(transparent)]`.
- `#[derive(Error)]` takes `#[error(field = "email")]`: the variant answers one field error at
  that field, with its user-safe message, and keeps the field when converted to a
  `ValidationError`. An `#[overrides]` field that refuses fields of its own refines it; one
  that refuses none leaves the declared field in place.
- `#[derive(Error)]` takes `#[source]` on an `Option<E>` field, as `thiserror` does: `source()`
  is the `E` when the field holds one and `None` when it is empty, so a variant whose cause is
  present only on some paths keeps one code instead of splitting in two.
- `ServerResponse::from_error` adds `"fields": [{field, code, message}]` to the error envelope
  when the error refuses fields, each with its user-safe message; an error that refuses none keeps
  the envelope as it was.
- `WebClientError::from_error_response` decodes the envelope's `fields` into `RemoteFault`
  (`RemoteFault::fields`, `with_fields`), so `field_errors()` answers them in the browser.
- `MutationScope::refusal(field)`: the words that refuse one field in the latest answer, to draw
  beside it; `MutationScope::outcome()`: the latest write's change id and words.
- A page reads again after a write: a `<Mutation>` whose write went through bumps a count of
  writes that `<AsyncDefaults>` and `AsyncDefaultsConfig::provide` hold, and every query built by
  `use_query!` or `use_query_prefetch!` (so every `<Query>` over an action hook) tracks it and
  refetches. No keys, as Remix revalidates its loaders after an action. An island that writes
  and queries installs its defaults with `config.provide()`.
- A streamed page waits for its blocking resources before it answers: `render_page_stream`
  takes the body's first chunk once every blocking resource has resolved, then reads the status,
  headers and title the page set, so what a blocking resource's content sets is in the response.
  A page with none sends its shell and fallbacks at once, as before. As Leptos's own integrations
  do before they read `ResponseOptions`.
- `.blocking()` on a server query hook (`actions::use_<name>().blocking()`, before or after
  `.source(..)`): the page's status, headers, `<title>` and first chunk wait for it, and its
  content is sent in place with no fallback, so a page's primary query names it. Built with
  Leptos's `Resource::new_blocking` (`use_query_prefetch!(@blocking ..)`); every other query keeps
  streaming. There is no `.local().blocking()`: a browser-only query cannot hold the server's
  answer, and the type does not offer it.
- A blocking query that fails answers the whole page as a loader's `PageRefusal` does: a `401` is the
  gate (the step-up gate for `PageError::StepUpRequired`), any other client status the not-found page (`404`), a server status the error page,
  logged once. A page refuses one way whether its loader or its primary query refused, as
  Next.js's `notFound()` and SvelteKit's `error(404)` do.
- `BuildError::TailwindIo` (`BUILD_041`): a file or directory the pinned Tailwind works with
  could not be read or written: a scratch directory, the stylesheet's `input.css` or
  `output.css`, the binary's cache directory, its download or the cached binary itself. It
  names the path and keeps the `io::Error` as its cause, where these failures were
  `BuildError::Tailwind` (`BUILD_038`) with the error flattened into its text. `fun build`
  forwards it as `BUILD_041` with that cause. `BUILD_038` remains for failures told in words:
  no pinned binary for the platform, no cache directory, a failed or refused download, and a
  stylesheet build that `tailwindcss` refuses.
- `BuildError::TailwindSpawn` (`BUILD_042`): a program the pinned Tailwind needs could not be
  started, either the `tailwindcss` binary that builds the stylesheet or the `curl` that
  fetches it. It names the program and keeps the `io::Error` as its cause, so a missing binary
  is told apart from a stylesheet `tailwindcss` refused without reading the text. `fun build`
  forwards it as `BUILD_042` with that cause.

### Changed

- `fundamental_local::Caddyfile::render` takes the project's `LocalServices` after its
  origins, and `UpReport` has a `services` field; `fun dev` runs `fun local up` for a project
  that declares `[local.services]` without `[local.origins]` too.
- **Breaking**: savepoints are a capability of their own. `savepoint`, `rollback_to_savepoint` and
  `release_savepoint` moved from `TransactionScope` to the new `fundamental_db::Savepoints`, which
  `SqlTransaction` and `EffectTransaction` implement: import `Savepoints` where the three were
  called through `TransactionScope`. `TransactionScope` keeps no method, so an engine without
  savepoints implements it and leaves `Savepoints` out. `MemoryTransaction` does that: a savepoint
  on it no longer compiles, where it was refused at run time with `DB_002`.
- A database names its own isolation levels: the new `fundamental_db::Isolated` gives each
  database marker its `Isolation` (`SqlDb` and `TestDb`: `IsolationLevel`; `TypeqlDb`:
  `Snapshot`, now in `fundamental_db` and re-exported by `fundamental_typeql`).
  `Transactional<D>` requires `D: Isolated` and `begin` takes `D::Isolation`, so code generic
  over `Transactional<SqlDb>` begins at an `IsolationLevel` as before, and an implementation
  names no level. `TransactionOptions` is generic over the level
  (`TransactionOptions<I = IsolationLevel>`), and `TransactionOptions::deferrable` is offered
  at `IsolationLevel` alone. **Breaking** only for code generic over `Transactional<D>` for
  any `D: Database`: it bounds `D: Isolated`.
- **Breaking**: `ConnectionPool` no longer requires `Transactional`, so a pool of an engine
  without transactions implements it: `CqlPool` now does. Code generic over `ConnectionPool<D>`
  that begins a transaction adds the bound `Transactional<D>`.
- **Breaking**: `fun migrate apply`, `status`, `check` and `resolve` without `--app` run the one
  app of the project that has a migration binary, where they ran an app named `main` before. A
  project with several refuses with the new `CLI_111` (`AmbiguousMigrateApp`): pass
  `--app <name>`. One with none refuses with `CLI_080`.
- **Breaking**: `DateTimeFormatter::new` returns a formatter for every locale, not an `Option`:
  drop the `None` branch. A language ICU carries writes its dates and times in its own words
  (`8. Oktober 2026`, `8 de octubre de 2026`). Where it has no relative words,
  `relative_days` writes the date itself in its words (`10 oct 2026`) and `relative`, which has
  no date to write, falls back to ISO 8601 (`P3D`); a language ICU carries no words for writes
  everything in ISO 8601 (`2026-10-10`). `DateTimeFormatter::has_relative_words` says which. `Catalog::date_time_formatter`
  no longer writes a page's dates in the source locale when its language has no relative
  words: it writes them in the page's language and warns once per locale.
- `DateTimeFormatter::relative` writes its phrases with ICU4X's relative-time formatter
  (`icu_experimental` 0.7.0, pinned exactly), so every language ICU carries has them:
  `übermorgen` in `de`, `dentro de 3 días` in `es`, `après-demain` in `fr` instead of `P2D` and
  `P3D`. Phrases in `en` and `nl` read as before. The framework's own copy of CLDR's relative words for `en` and `nl` is
  gone.
- `MoneyFormatter` takes the currency symbol, where it goes and how the sign is shown from CLDR
  through ICU4X, for every locale ICU carries, and keeps the reader's region: `2.500,00 €` in
  `de`, `2500,00 €` in `es-ES`, `€ 2.500,00` in `en-NL`. The digits are still the amount's own,
  never rounded, so `€ 0,0025` keeps every digit. English writes the euro as CLDR does, tight
  and with the sign in front (`€2,500`, `-€1.70`, was `€ 2,500` and `€ -1.70`); Dutch and the
  dollar in both languages read as before. A locale ICU carries no currency data for still writes
  `EUR 2500.00`.
- The ICU4X crates move from 2.3 to 2.4, which carries Unicode 18 and CLDR 49.
  `fundamental_canonical`'s registry profile checks against Unicode 18.0
  (`UnicodeData::REGISTRY`): a code point assigned in Unicode 18 is no longer refused as
  unassigned, and nothing accepted before is refused now. Dates and numbers in `en` and `nl` read
  as before.
- Three dependencies move off versions with open RustSec advisories, so a project on
  `fundamental` passes `cargo deny check advisories` for them once its lock moves
  (`cargo update -p fundamental`): `fundamental_offline` takes rusqlite 0.41, whose
  `libsqlite3-sys` 0.39 bundles SQLite 3.54 or later (RUSTSEC-2026-0459);
  `fundamental_keys` takes ed25519-dalek 3, on curve25519-dalek 5.1 (RUSTSEC-2026-0620), and
  p256 0.14, on crypto-bigint 0.7 (RUSTSEC-2026-0387). No public API changes. `fundamental_nats`
  still reaches curve25519-dalek 4 through async-nats, whose newest release (0.53) requires
  nkeys 0.4 on ed25519-dalek 2, so a project with the `nats` feature sees RUSTSEC-2026-0620
  until async-nats moves.
- A hand-written `Relation` whose `relation_name()` is not a valid relation name is refused
  with `AuthzError::InvalidName` (`AUTHZ_001`, 400) by `can`, `grant`, `revoke`, `list` and the
  typed `Questions` and `LockedQuestions` forms, where it used to panic. A grant or revoke so
  refused writes nothing. `#[derive(Namespace)]` only emits valid names, so derived relations
  are unaffected.
- `fun new`, `fun add` and `fun generate` no longer write a `sqlx-sqlite` patch, and
  `fundamental` no longer carries a `sqlx-sqlite` stub: it depends on sqlx 0.9.1, whose
  `sqlx-sqlite` accepts the `libsqlite3-sys` rusqlite pulls, so a project with a native app and
  a SQL database resolves with no patch. The patch `fun` used to write named a version cargo no
  longer picks, so every cargo command in the project warned that it "was not used in the crate
  graph". A project created before this change keeps its `[patch.crates-io]` line, which no
  command touches: delete it when you update `fundamental`. The line points `sqlx-sqlite` at the
  `fundamental` git repository, which no longer holds a `sqlx-sqlite` package, so once the
  project's lock moves to a newer `fundamental` commit, cargo refuses to resolve the workspace
  until the line is gone. This replaces the earlier entries saying that every app workspace
  carries the patch and that `fun add` and `fun generate` add it.
- `fun new` ends by naming the URL the workspace fetches `fundamental` from, the https URL of
  the public repository, and keeps the hint that a local checkout is used by changing the `git`
  line to a `path`. It no longer says `fundamental` is pulled from git over SSH or asks you to
  check your key: the https URL it writes needs no key. The workspace manifest, the native
  crate's manifest and the note all read the one URL, so they cannot disagree. The files
  `fun new` writes are unchanged.
- `ManualJobs::fire` now returns `Result<FireOutcome, JobError>`, where it returned
  `Result<FireOutcome, AnyError>`, so a caller matches on `NotMounted`, `SubjectRequired`,
  `ClaimFailed`, `NotClaimed` and the rest without downcasting; a job's own failure arrives as
  `JobError::HandlerFailed` with the job's error code, as from `JobRelay::fire`. Code that passed
  the error on with `?` into an `AnyError` compiles unchanged; code that downcast it matches the
  `JobError` instead. `fun run jobs:<name>` prints the same outcomes, refusals and error codes.
  The `jobs.fire_by_hand` span no longer logs the error it returns, and a refused mount
  (`JOBS_002` from `JobsSurface::mounting`, `serving_mounted`, `JobsDrain::mounting` or
  `ManualJobs::mounting`) is no longer logged at `error!` by the jobs crate: the application that
  handles the returned `JobError` logs it, once. Inside the framework, a job that fails is
  logged once, by the outbox drain's `warn!` as it records the failure on the row and defers the
  job, now with the error's whole source chain where it logged only the top error: the `jobs.fire`
  span no longer logs its error at `error!`, and the separate "job handler failed" `warn!` is
  gone. On a running surface that is the only log of the failure. A job fired by hand also
  returns the failure from `ManualJobs::fire`, which the application logs as it handles it:
  `fun run jobs:<name>` logs it at `error!`, as it does any failed command.
- Every program `fun` starts (`fun run`, `fun bench`, `fun test`, the styles shell of
  `fun build web`, `fun seed`, `fun migrate`, `fun-<name>`, git and the build steps) now opens a
  span carrying the program and its arguments, and logs a non-zero exit at `debug!` with its code.
  Every error code, status and message is unchanged.
- `fun messages check` now reports cargo's own standard error when `cargo metadata` exits
  non-zero, as the `problems` of `MessagesUnreadable` (`CLI_076`), where it reported only that
  the output could not be parsed. Its code is unchanged.
- `fun migrate generate` now logs at `warn!`, with the cause, a workspace `cargo metadata` cannot
  read before it falls back to running every package's migration test, where it fell back
  without a word. The fallback itself is unchanged.
- A failing `install`, `surfaces`, `probes`, `metrics` or `check` of an `AppPart` now comes
  back from `App::serve` and `App::check` wrapped in `AppError::PartFailed`, where it came back
  as the part's own error. Match `PartFailed`, then take the part's error from its `source`.
- A `tailwindcss` or `curl` the pinned Tailwind cannot start now reports
  `BuildError::TailwindSpawn` (`BUILD_042`, "Tailwind could not start '<program>'") with its
  `io::Error` as the cause, where it was `BuildError::Tailwind` (`BUILD_038`) with the error
  flattened into its text. Code that matched `BUILD_038` for these two failures matches
  `BUILD_042` instead; `BUILD_038` remains for failures told in words.
- `SERVE_011` (`AppError::CredentialSourceUnreachable`) now answers for the app's whole vault
  session, not only the database pools: a login the vault refuses stops the start with it
  whichever surface asked first (a leasing pool, the worker, the sync server's CQL store or the
  state, which no longer wraps it in `SERVE_006`), logged once with its cause chain. Its
  message no longer names only the database pools. A worker or CQL store whose login the vault
  refuses used to report the secrets error's own code, or `RUN_001` once the runtime wrapped
  it; it now ends the start as `SERVE_011`, and a warning names the surface that was starting.
- The app's router build logs which step it was in. Registering the app's look and `pages`
  runs in a `registered_pages` span naming the app, and installing the shell, the address
  registry and the language and unlisted middleware over them in a `router_over` span naming
  the app and whether it is in development, so an event a failed `pages` registration logs
  shows the step it came from. The router built is unchanged.
- A program `fun` cannot start now reports `CLI_032` ("Could not start <program>") with the
  `io::Error` that says why kept as its cause and shown in the error's detail. `cargo build`,
  `cargo tauri build` and `cargo tauri <platform> init` in `fun build`, `wasm-pack` in
  `fun build wasm`, the `css_command` shell, the native runs of `fun dev`, `git` and a
  `fun-<name>` command reported `CLI_007` ("Could not write project files"); `cargo nextest`
  and `cargo metadata` in `fun test` reported `CLI_060`, `cargo bench` and the container engine
  in `fun bench` `CLI_082`, and `cargo metadata` in `fun messages check` `CLI_076`, each with the
  cause flattened into text. A seeder or migration binary that cannot start keeps `CLI_005` or
  `CLI_017` and now keeps its cause too, its message naming the binary. `fun migrate rebase`
  failing to read the current directory reports `CLI_102`. A script that matched one of the old
  codes for a program that would not start matches `CLI_032` instead. `fun build` now opens a
  `cargo_build` span carrying the app and whether it is a release build, as each native build
  step does, and the native runs of `fun dev` open a `run_native` span carrying the same.
- `cargo metadata` that starts but cannot say where the workspace builds, in `fun build`,
  `fun dev` and `fun package`, now reports `CLI_106` (`CargoMetadataFailed`, "cargo metadata
  could not say where the build goes: <reason>"), where it was `CLI_032`. The reason is cargo's
  standard error, or a missing `target_directory`; an answer that is not JSON keeps the parser's
  error as its cause. A script that matched `CLI_032` for these matches `CLI_106` instead.
- **Breaking:** in `fundamental_sql`, a database credential the vault will not lease is now
  `SQL_020` (`SqlError::CredentialUnleased`, 503, not retryable) with the vault's error kept as
  its source, where it was `SQL_008` (`SqlError::Config`, 500) carrying only the vault's text.
  Code that matched a lease failure as `SqlError::Config` matches `SqlError::CredentialUnleased`
  instead, and reads the vault's own error from its `source`.

- `App::state` now runs where `App::async_state` does: once the app's pages are registered, and
  before the web router is built over them and the admin surface is declared, where it ran after
  the web router and the admin surface. A start whose state fails beside its web router or its admin
  declaration now reports the state's error. Each serve also logs `the app's state is built` with how long it took, and runs in one
  `serve` span carrying the app and its environment.

- **Breaking:** `fun generate model --db` refuses a database it does not know with `CLI_016`
  (`InvalidDatabase`, "Unknown database 'duckdb'; expected none, sql, or cql") and writes
  nothing, as `fun generate slice --db` and `fun new --db` do. It accepted any name, generated
  the model with the `sql` feature and wrote its migration pair into `migrations/<name>/`, so a
  typo such as `--db sqll` left a stray directory nobody reads. A script that passed another
  name passes `sql` or `cql`. `fun migrate create --engine` and `fun add migrations --engine`
  still take any name, since there it is only a migration directory.
- A file or directory `fun` cannot read, write, create, list or copy now fails with `CLI_102`
  (`FileIo`), which names the path and keeps the I/O error as its cause, where it failed with
  `CLI_007` ("Could not write project files") and the cause flattened into text, even for a
  failed read. This covers `fun build` copying public assets and the native stylesheet and
  rewriting a wasm `package.json`, `fun package` reading the app and creating the package's
  directory, `fun add migrations` creating its directory, `fun run --list` reading command
  sources, resolving an app's binaries, and adding a workspace member. A migrations tree that
  cannot be read, in `fun add migrations` and `fun migrate list`, and a pinned `tailwindcss`
  that cannot be found or fetched now forward their `BUILD_0xx` code with its cause, where they
  failed with `CLI_007`. A wasm `package.json` that `fun build wasm --npm-name` cannot parse
  as JSON now fails with `CLI_104` (`Json`), which names the file and keeps the parser's error
  as its cause, where it failed with `CLI_007`. `CLI_007` remains for a failure with no file
  path, such as a process that cannot be started. A script that matched `CLI_007` for these
  failures matches `CLI_102`, `CLI_104` or `BUILD_0xx`.
- **Breaking:** `fun add app` adds a Cargo feature its surfaces need from a domain when the
  domain lacks it, and prints each addition, where it refused with `CLI_054`
  (`DomainFeatureMissing`, now removed): `server` for any app, `sync-server` for a sync server
  and `device` for the browser or native bundle of a syncing web app, with `sync` and the
  `fundamental` dependency they rest on. It still refuses, now with `CLI_091`
  (`DomainFeatureConflict`), when the domain defines the feature without an entry the feature
  needs (`server = []` rather than `server = ["fundamental/server", …]`), and writes nothing;
  the generators and `fun add surface` refuse such a definition the same way. A script that
  matched `CLI_054` matches `CLI_091` for the conflict, and needs no step for a missing feature.
- **Breaking:** a domain created by `fun new` holds only what `--with` chose. Unattended without
  the flag it is a bare crate, where it held `models`, `actions`, `slices` and `projections`
  modules and every sync feature: pass `--with models,actions,slices` for the modules a script
  relied on, or let the generators add them. `fun new` no longer writes an empty
  `src/projections/`; it arrives with the `projections` choice. A `server` feature a model
  generator writes into a domain that has none is now `server = ["fundamental/server", "<engine>"]`,
  where it was `server = ["<engine>"]`.
- **Breaking:** `fun new` creates the domain crate at `domain/<name>/` as the package
  `domain_<name>`, no longer directly at `domain/` as the package `domain`. The name comes from
  the new `--domain <name>` flag, a prompt in an attended run, or the project name by default,
  always with hyphens written as underscores (`fun new my-app` gives `domain/my_app/` and
  `domain_my_app`); it follows the rules of a project name, and one that breaks them is refused
  as an invalid domain name (`CLI_086` inside `CLI_004`). The root `Cargo.toml` lists the crate
  as a member and declares it under `[workspace.dependencies]`, and each app depends on it under
  its own name (`domain_acme = { workspace = true, features = ["server"] }`) instead of the
  fixed alias `domain`, so its features read `domain_acme/server` and code names its items
  `domain_acme::…`. Comments in generated code and the hints `fun generate` and `fun add
  surface` print use that name and the crate's real path (`fun generate model` says
  `Generated model Post (domain_acme)` where it said `(domain crate)`), and a generator reads
  the domain crate before it writes anything, so one it cannot read fails with nothing
  generated. A project whose `domain/` is itself a
  crate keeps working with every command, and keeps its `domain` alias: `fun add app`,
  `fun add surface` and `fun generate` read which layout a project has. A script that reads
  `domain/Cargo.toml` or builds with `-p domain` in a newly created project uses
  `domain/<name>/Cargo.toml` and `-p domain_<name>` instead; an existing project needs no
  change.
- **Breaking:** `fun add authz` keeps the engine wiring and the schema assembly in the app and
  no longer declares sample namespaces there; namespaces belong to the domain's `authz` module.
  The `src/authz.rs` it writes assembles every namespace the app's domains declare (a `pub enum`
  deriving `Namespace` in a domain's `src/authz/mod.rs`, or in a child module it re-exports with
  `pub use <name>::*;`) in one `assemble_schema! { … }` list, which an empty project leaves
  empty and `fun generate namespace --app` adds to, beside the `NativeEngine` builder, the
  `AppState` and its `HasAuthorizer`. It now also wires the module in: the app's `src/lib.rs`
  declares `pub mod authz;`, its `fundamental` asks for `authz`, and its dependency on each
  domain that declares a namespace asks for that domain's `authz`. Each edit it makes is
  reported, and one the app already has is left as it is; a web app does all three in its
  server build (`ssr`). An app `fun.toml` does not declare is refused with
  `CLI_009`, and an existing `src/authz.rs` with the new `CLI_097` (`AuthzModuleExists`), where
  it was overwritten. A project whose app declares its own `User` and `Document` from an
  earlier `fun add authz` keeps working; to follow the convention, run
  `fun generate namespace user` and `fun generate namespace document`, move their relations
  there, and list them in the app's schema.
- **Breaking:** the worker template keeps its sample message in the domain and its handler in
  the app. `fun new --surfaces worker` adds the `events` choice to the domain and writes the
  `Hello` message to `src/events/hello.rs` there; the app's `mount_messages!` and
  `#[subscribe]` handler name it as `domain_acme::events::Hello`, and the app no longer
  declares a `Hello` of its own. `fun add app` with a worker surface and `fun add surface
  worker` write the same sample into the app's first domain, adding the `events` module and
  feature it lacks and keeping a `hello.rs` it already has (still declared in `events/mod.rs`
  unless that already declares `mod hello` in any form, with a warning when the file does not
  declare a top-level `pub struct Hello`), and print each addition. A worker
  app asks each of its domains for `events` (`features = ["server", "events"]`, or
  `domain_acme/events` in a web app's `ssr` list), and each domain is given the feature when it
  lacks it; `fun add surface worker` prints the feature to enable by hand when the app's
  manifest has no list to add it to. An existing worker app needs no change; to follow the
  convention, move its message types into the domain's `events` module and name them by that
  path.
- **Breaking:** a domain keeps its slices in a `slices` module and its projections in a
  `projections` module, where it kept both in one `sync` module. `fun new` scaffolds
  `src/slices/` compiled under the `sync` feature and `src/projections/` under `sync-server`,
  and no `src/sync/`; the domain's Cargo feature names (`server`, `sync`, `device`,
  `sync-server`) do not change. `fun generate slice` writes `src/slices/<name>.rs`, declares
  `#[cfg(feature = "sync")] pub mod slices;` when the crate root lacks it, and prints
  `mount_slices! { domain_acme::slices::Mine }`; the comments beside an app's `mount_slices!`
  and `mount_projections!` name `<domain>::slices::<Slice>` and
  `<domain>::projections::<Projection>`, and the comment beside a native sync app's
  `mount_device_slices!` names `<domain>::slices::<Slice>`. The generator writes to `slices`
  even in a project that has a `sync` module, which it leaves untouched. An existing project
  moves each slice file from `src/sync/` to `src/slices/`, renames `pub mod sync;` to
  `pub mod slices;` in the crate root (keeping its `#[cfg(feature = "sync")]`), moves any
  projection into a `projections` module gated on `#[cfg(feature = "sync-server")]`, and
  changes every `<domain>::sync::…` path in its apps' `mount_slices!` and
  `mount_projections!` to the new module.
- **Breaking:** every `fun generate` subcommand (`model`, `action`, `slice`) chooses its
  domain crate with `--domain <name>`, the flag `fun add app` already uses. `--crate` is
  removed with no alias: use `--domain <name>` instead. In a project with several domains, a
  run at a terminal that omits the flag now offers a select of the domains; an unattended run
  still fails with `CLI_053`, which lists them and now names `--domain`.
- **Breaking:** a `--domain` value that names no domain (`fun generate`, `fun add app`,
  `fun add surface`) fails with its own error, `CLI_087`, which names the value and lists the
  project's domains. It was reported as `CLI_053`, "several domain crates", even in a project
  with one domain: a script that matches `CLI_053` for a mistyped name matches `CLI_087`
  instead. `CLI_053` still means several domains and no `--domain`.
- **Breaking:** `fun generate model --domain <name>` in a project with no `domain/` directory
  fails with `CLI_052` (no domain crate) and writes nothing. The flag was ignored there, as
  `--crate` was, and the model went into the app: leave the flag out to write into the app.
- A YCQL page read (`CqlQuery::execute`) reads its records' translations in one companion
  query instead of one per record: two round trips for a page, where there were one plus one
  per row. The page comes from one partition, so the read is by that partition, bounded to the
  range the page's first clustering column covers, and each translation is matched to its
  record on the clustering values the database sent for both, grouped in a map; the
  `cql/page_translations` bench (`--features internal-benches --bench translations`) measures
  that matching linear: 2.9 µs, 31.7 µs and 328 µs for 10, 100 and 1,000 records. The agreed
  design had the derive generate a key comparison over the key fields' Rust types; that would
  have needed `PartialEq` on each of them, the very bound it was to avoid, so the wire values
  are compared instead and a model needs no new bound. A projection without the clustering
  columns still reads each row's translations by its key. Every scalar key kind is hashed by
  its value, a `timeuuid` time-series key included: hashed by its kind alone, a whole page
  would share one bucket and be matched in quadratic time.
- `OfflineStore::all`, `query_filtered` and `hydrate_translations` match translations to their
  records through a map keyed by the record's key, linear in rows plus translations, where a
  scan of every translation per record was quadratic. Measured by the `offline/all_translated`
  bench (`cargo bench -p fundamental_offline --bench store`, pinned to one performance core),
  each record with two translations: 10 rows 33.8 µs to 34.9 µs, 100 rows 346 µs to 320 µs,
  1,000 rows 8.87 ms to 3.14 ms, 5,000 rows 140 ms to 16.4 ms. The key is compared as stored,
  a `REAL` by its bits, so `db::Value` keeps no `Eq` that NaN would break. A record given twice
  in one slice is hydrated both times.
- `MigrationGuard::new(min_hash_fanout, lints, exempt)` takes the project's `Lints` where it
  took a `DestructivePolicy`: `DestructivePolicy::Refuse` is `Lints::default()`, and
  `DestructivePolicy::Allow` is `Lints::default().with(Lint::Destructive, Level::Allow)`.
  `MigrationGuard` is `Clone`, no longer `Copy`, since the levels are read at start. A
  destructive statement and a `NOT NULL` column added with no default are the lints
  `destructive` (warn) and `not_null_without_default` (refuse), refused as `GuardError::Linted`
  in place of `GuardError::Destructive` (`GUARD_005`) and `GuardError::UnbackfillableColumn`
  (`GUARD_006`), whose codes are left unused. An app's `migrate.rs` writes
  `MigrationGuard::new(1_000, lints!()?, &[])`.

- An owner's migrations test (and so the commit hook) reports a stale snapshot as `<owner>:
  migrations/schema.json is not the schema after its last migration; if main gained a
  migration after this branch wrote its own, run `fun migrate rebase -p <owner>``, instead of
  saying to regenerate the newest file by hand. A `schema.json` a merge left conflicted
  (`<<<<<<<`) and two files that share a number are reported the same way, for their owner,
  where a conflicted snapshot used to be an `Unreadable` error naming none, and two files of
  one number passed when the merge kept the snapshot of the one that sorts last.
- `fundamental_db::migration::Revision` is public: the repository at one commit, read through
  `git` with a hook's `GIT_*` variables cleared. It moved from `fundamental_db_migrator`, whose
  `migrate verify` uses it from there, so one reader of a commit serves `migrate verify` and
  `fun migrate rebase`; `Revision::snapshot(dir)` reads a crate's `migrations/schema.json` as
  the commit holds it.
- `DRIFT_BLIND_SPOTS`, which `fun migrate check` prints, names what the drift comparison truly
  cannot see: foreign keys and colocation and tablets, which a model does not declare yet, and
  functions and triggers, which no table's shape holds. It no longer says keys, defaults and
  indexes go uncompared, since they are compared.
- `fun new` writes every app, whatever its surfaces, as `pub fn app() -> fundamental::App<()>`
  in its library, one builder line per surface (`.pages`, `.api`, `.worker`, `.socket`,
  `.sync`) beside each surface's handlers and mount macro, and the same one-line
  `fn main() -> ExitCode { <crate>::app().run() }`. The hand-built `#[tokio::main]` that
  wired a `Runtime` and gated each surface on `surface_enabled` is gone, and with it a web
  app's `pages/document.rs` (its pages wear the app's document shell) and the per-app tracing
  setup (the `App` installs telemetry). An app crate asks for `fundamental`'s `app` feature
  and each surface's.
- `fun add surface worker|socket|api|sync` adds the surface's one builder line to `app()` in
  the app's `lib.rs`, right after `fundamental::app!()`, with its handlers, its mount macro
  and its `fundamental` feature, and leaves `main.rs` alone: the line is generated, so the
  command writes it rather than printing five to fifteen lines of `Runtime` wiring. `sync`
  also asks the domain for `sync-server`, where `fun new` asks for it: in the `domain`
  dependency's features, or a web app's `ssr` list. A library
  with no `app()` built by `fundamental::app!()` is the developer's own and is left as it is;
  the exact line is printed instead. `web` and `native` are added as before.
- Breaking: the loaded settings of the active app, `fundamental_config::App` (re-exported as
  `fundamental::App`), are now `AppSettings`: write `AppSettings::load("www")` and
  `use fundamental::AppSettings`, and nothing else changes. `App` is the name of the app
  itself, the one value its binary runs, so the settings it is served with take the name that
  says what they are. `AdminSurface::from_app` follows as `AdminSurface::from_settings`.
- Breaking: `fundamental_site` is now `fundamental_app` (`crates/app`), because the value runs
  every surface of an app, not only its pages. Write `fundamental::App` for `fundamental::Site`,
  `fundamental::app!` for `site!`, `AppPart` for `SitePart`, `AppError` for `SiteError`, the
  umbrella feature `app` for `site`, `pub fn app()` for `pub fn site()` and `www::app().run()`
  for `www::site().run()`. `Served::app()` is `Served::settings()`, which returns the
  `AppSettings`, and an `AppPart::check` takes `&AppSettings`. Its logs say `app = <name>`.
- Breaking: `fundamental::app!()` takes no name: it is `App::new(env!("CARGO_PKG_NAME"))`, so
  the app's key in `[apps.<name>]` and its telemetry's service name come from its crate and are
  never typed. Write `fundamental::app!()` for `site!("www")`. A second deployment of the same
  code runs under `FUNDAMENTAL_INSTANCE`, and a name readers see (a paid tier's, say) belongs in
  the brand or the catalog. `App::new(name)` stays for a layout whose package and key differ.
- `fundamental_web::Refusal` is now `PageRefusal`: a loader returns
  `Result<Model, PageRefusal>` (`use fundamental::web::{LoadCx, PageRefusal}`), and nothing
  else changes. Two public `Refusal` types answered two questions: the page's answer
  (404, 401, 400, error page) and an error's refusal drawn at its field
  (`fundamental_core::error::Refusal`, which keeps its name, as `Error::field_errors` and
  `MutationScope::refusal` mean that one). The page's answer takes the page's name, beside
  `PageError`, `PagePolicy` and `PagePath`, as SvelteKit's `error()` in a load and Axum's
  `Rejection` name theirs. No alias is kept: one name per thing.
- The migration generator's `Refusal` is now `UndeclaredChange`, and
  `GenerateError::Refused` carries them as `undeclared`: a schema change the models do not
  say the meaning of. No third public type is named `Refusal`.
- OTLP exports over HTTP with protobuf bodies by default (`protocol = "http/protobuf"`, also
  `"http"`, at `http://localhost:4318`), and `tonic` is no longer linked: gRPC is the
  `fundamental_observability` feature `otlp-grpc` (`fundamental`'s `observability-otlp-grpc`),
  its default endpoint port 4317. `protocol = "grpc"` in a build without it is refused when
  the process starts and by its check (`OBS_017`), and a protocol no exporter speaks
  (`OBS_018`), so a process never starts exporting nothing. Over HTTP the endpoint is the
  collector's base address and each signal goes to `/v1/traces` or `/v1/logs` under it, as
  the specification resolves `OTEL_EXPORTER_OTLP_ENDPOINT`; before, an `http` endpoint was
  posted to as written. HTTP is the specification's SDK default, and the Go, JavaScript and
  Python SDKs keep gRPC in its own package; an app exporting to a gRPC-only collector turns
  on `observability-otlp-grpc` and sets `protocol = "grpc"`. An `https://` collector is
  spoken to over rustls on aws-lc-rs with the platform's verifier; before, the HTTP exporter
  had no TLS backend and refused that scheme on every export.
- One TLS provider, aws-lc-rs, is compiled into every build: `reqwest` is 0.13 with its
  `rustls` feature (aws-lc-rs and the platform's verifier, and one `reqwest` in the tree
  where there were two), `async-nats` without `ring`, `sqlx` with `tls-rustls-aws-lc-rs`,
  `rcgen`, `rustls-webpki`, `testcontainers` and `RemoteBridge`'s client identity on
  aws-lc-rs. Before, both providers were compiled, so a `rustls::ClientConfig::builder()`
  that named neither panicked. aws-lc-rs over ring because it is rustls' own default, keeps
  the post-quantum `X25519MLKEM768` key exchange ring's provider lacks, and is already the
  one `jsonwebtoken` needs for constant-time RSA (RUSTSEC-2023-0071); `ring` remains only as
  a primitives library. NATS and YCQL still install aws-lc-rs as the process default, so an
  app whose own dependencies compile `ring` as well keeps connecting.
- The OS keychain is the `fundamental_keys` feature `os-keychain` (`fundamental`'s
  `keys-os-keychain`, which `native` turns on): `KeyringSeedStore`, `KeyringSecretStore`
  and, with `keys-hd`, `KeychainSealer`. `StoredSigner`, `MemorySeedStore`, `SecretStore`
  and `open_device_key` need no keychain. Before, every build with `auth` linked `keyring`,
  and on Linux through it `libdbus`, a C library and a session bus no server uses. A
  desktop app built on `native` changes nothing; one that names `keys` alone for the
  keychain adds `keys-os-keychain`.

- `ServerAction<S>`: an action's server half is generic over the state of the router it is
  mounted on, and `type State` is gone. `#[action]` over `HttpContext<TeamApi>` implements
  `ServerAction<S>` for every `S` that `TeamApi` is read out of (`FromRef`), its route
  projected into `S`; `Router::action::<M>()` takes `M: ServerAction<S>` and mounts
  `M::route()` as built, and `mount_actions!` bounds each marker by `ServerAction<S>`. A
  state parameter rather than an associated type, because an associated type cannot be
  generic, and an action over a generic state is served over many. Mounts written with
  `#[action]` and `mount_actions!` are unchanged. A hand-written impl names its state:
  `impl ServerAction<AppState> for X { fn route() -> Route<AppState> { … } }` in place of
  `impl ServerAction for X { type State = AppState; fn route() -> Route<AppState> { … } }`,
  and `<X as ServerAction>::route().project::<S>()` becomes `<X as ServerAction<S>>::route()`.
- The migration guard reads an `ALTER TABLE` action of `DROP COLUMN`, `DROP CONSTRAINT` or
  `RENAME COLUMN` as destructive (`DdlStatement::Destructive`, object `<table>.<name>`): each
  removes data, or a name running code reads, which before passed unjudged as `Other`.
  `ddl::recognise_all` reads every action of a multi-action `ALTER TABLE`, so
  `ADD COLUMN a …, DROP COLUMN b` judges both; `recognise` answers the first. `GUARD_005`
  says how to declare one.
- `MigrateRunner::cql_model`, `offline_model` and `syncable_cql_model` register the model's
  `<table>_i18n` companion, as `sql_model` does, and the YCQL and SQLite introspectors read
  companions like any table rather than hiding them: `check_cql` and `check_offline` compare a
  localized model's companion with its definition, and report it missing until a migration
  creates it. Write that migration from `translation_table_sql()`.
- A YCQL model's `<table>_i18n` companion is keyed by the record's own key columns instead of
  a text `entity_id` joining them: it shares the record's partition key and clusters by its
  clustering columns, then the field and the language, so a record's translations live in its
  partition. `KeyedRepository::delete`, `delete_many`, `CqlBatch::delete_batch` and `purge` now
  remove them too (a key deleted and written again no longer picks up the old translations),
  and `insert_many`, `update_many` and `CqlBatch::insert_batch` write them rather than dropping
  them; soft delete keeps them. A batch writes its rows first and each record's translations
  after, cleared then written: YCQL refuses a batched delete of more than one row, and a clear
  in the rows' batch would share their write time and win. `insert_if_not_exists` and
  `update_if_exists` write the translations when they apply. `RepositoryTranslation<_, CqlDb>`
  returns the records' keys typed, `ToRow::KeyValues` (the repository's `Id`), not rendered
  strings: compare with `[(organisation, id)]` where you compared with `["org\u{1}id"]`.
  `translation_table_sql()` is written from `ModelSchema<CqlDb>::translation_schema()`; create
  the companion again (`DROP TABLE <table>_i18n` and run it) where one exists.
- An offline model's `<table>_i18n` companion is keyed by the record's own key column, with
  its SQLite type, instead of a text `entity_id`: `find_ids_by_translation` returns the key as
  the record holds it (`Value::Integer(7)`, not `Value::Text("7")`), a delete by key or by
  filter compares like with like, and a page of records reads only its own translations,
  rather than the whole companion. The companion's `CREATE TABLE` is written from
  `ModelSchema<Offline>::translation_schema()`. A cache built before is dropped and rebuilt
  once (its schema version changes); nothing in it was the only copy.
- `TableSchema::translations` takes the engine (`MigrationDatabase`) and builds the companion
  for YCQL and SQLite as well as YSQL, keyed by the record's own key columns: on YCQL it shares
  the record's partition key and clusters by its clustering columns, then the field and the
  language, so a record's translations live in its partition; on SQLite it carries the record's
  key column with its own type. Pass `MigrationDatabase::SqlDb` where `translations()` was called.
- `fundamental_i18n_keys::fluent_argument` is renamed `argument_name`, with the same behaviour
  (`{0}` is the argument `arg0`).
- `CatalogBuilder::build()` returns `Catalog`, not `Result<Catalog, CatalogError>`: compiled MF2
  catalogs cannot fail to parse at startup, so drop the `?` or `.expect(..)`.
- `FluentTranslator` is renamed `CatalogTranslator` (one name per thing: it reads a `Catalog`).
  Its `lookup`, `own_words` and `carries` read only the app's own and the crates' MF2 catalogs.
- `ErrorCodeIndex` and `ErrorCodeSite` moved from `fundamental_i18n_tooling` to
  `fundamental_messages_build`, the crate that already reads a crate's error codes for the
  messages check: import `fundamental_messages_build::ErrorCodeIndex`. Same API and behaviour.
- `fun dev` builds a web app's islands at the same time as its server: `DevLoop::alongside(step)`
  runs a step beside every cargo build (a rebuild succeeds only when both do; either failing
  restarts nothing), and the bundle's styles and assets stay a `prebuild` step, so a stylesheet
  lands in `dist/` before the wasm and the server finish compiling. `fun dev --help` says how a
  change travels: styles first, islands beside the server, the open page live-reloaded.
- `DevLoop::style_only(test)` names the changed paths the `prebuild` step alone answers. A change
  made only of them runs the prebuild step and skips cargo and the `alongside` step, since no binary
  can change; any other path in the same change runs the whole build. Changes that arrive while the
  loop waits for quiet now count toward the rebuild too.
- `fun dev` rebuilds only the styles when every changed file is a `.css` file in a `styles` tree
  (`styles/`, `apps/<app>/styles/`, `domain/<name>/styles/`): no cargo build, no islands build,
  no restart, and the open page swaps its stylesheet. A `.css` file elsewhere may be compiled into
  a binary, so it still runs the whole build.
- `WasmBuild` passes its target directory to cargo as `--target-dir`, and `fun build` and
  `fun dev` give it `<target>/wasm`: the browser bundle compiles under its own cargo lock, so it
  never waits on the server build, and both commands share one wasm cache.
- `fun new` with a web surface and no other server surface writes the binary as one line,
  `fn main() -> ExitCode { app::site().run() }`, and declares `pub fn site()` in `lib.rs` (its
  pages, its actions for the dev tools, no state), so the tests answer the router the binary
  serves; the app's `ssr` feature asks for `fundamental/site`. Such an app writes no
  `pages/document.rs`: its pages wear the site's shell, `.document(Document::new().title(app))`
  (with Tailwind, `.head(style_links)` linking `app.css` by version), so the icons, theme and share
  card it adds there reach every page. A web app beside a worker, socket,
  api or sync surface keeps its hand-composed `Runtime` until those surfaces are site parts.
- `ActionHook` takes a fourth type parameter, the path it calls its action at (`DeclaredPath` by
  default), so a type that named `ActionHook<M, O, S>` keeps compiling.
- A server-rendered query hook sends its input where the action's route reads it: a `GET`
  action's `.source(..)` input as the query string, through `ActionDispatcher::dispatch_at`. It
  was sent as a JSON body the route never read, so a `GET` filter failed on the server.
- A browser action call sends a `GET` or `DELETE` input as the query string, as the route reads
  it: a `GET` filter was dropped after hydration, and a `DELETE` input was sent as a JSON body
  the route never read. The `fetch` and the Tauri `invoke` transports shape their call with
  `ActionRequest`; `fundamental_invoke` gives the path's query to the bridged request.
- An `#[action]` marker's `path(..)` answers `fundamental_core::action::ActionPath<Marker>`, the
  filled path typed by its action, instead of `String`. It derefs to `str` and displays as the
  path, so `FormAction::parse(&X::path(h))` and links keep compiling; call `.into_string()` where
  a `String` is needed.
- `ActionTransport::call` takes the path as `Cow<'static, str>`, so a transport sends a filled
  path as well as a declared one. A transport of your own takes `path: Cow<'static, str>` and
  reads it with `&path`.
- `render_page_stream` and `render_page_stream_with` return `Result<StreamedResponse, AnyError>`:
  the error is the page's answer when a blocking query failed. Write
  `render_page_stream(&ctx, page, document).await?` where the result was used as the response;
  the generated page routes do.
- `<Mutation>` takes only a write that answers `Outcome<T>`: a mutation `#[action]` returns
  `Result<Outcome<T>, _>` and `MutationScope::value` gives `Option<Result<Outcome<T>, AnyError>>`.
  Return `Outcome::changed(value)` (or `Outcome::nothing()`) where the action returned `value`.
- The `mutation_success` default is drawn from the write's `Outcome<()>` (its words and change
  id), through the new `AsyncSuccessView`: `AsyncDefaultsConfig::mutation_success` and
  `<AsyncDefaults mutation_success>` take a closure `|outcome: Outcome<()>| view! { … }` where
  they took a view with no argument. The built-in default says the outcome's words in a
  `role="status"` line.

### Removed

- `ConnectionPool::resize`: no pool could do it. `SqlPool`'s only logged a warning and answered
  `Ok`, and nothing called it. Change a pool's size in its configuration.

- `CLI_001` (`DirectoryExists`): `fun new` no longer refuses a directory for existing. Match
  `CLI_105` (`ScaffoldFilesExist`) instead, which it returns when a file it writes is in the way.

- `fundamental_db::migration::DestructivePolicy`, replaced by the `destructive` lint's level.

- `fundamental_core::model::ColumnDef`: nothing built or read it. A table's columns are
  described by `table_schema()`, and its indexes, unique ones too, by `SqlModel::INDEXES`.
- The Fluent-era source tables: `I18N_ENTRIES` on every `#[derive(Error)]` and
  `#[derive(Model)]` type, `ReturnPathError::I18N_ENTRIES`, `validate::VALIDATION_I18N_ENTRIES`
  and the `i18n::SourceEntry` they held. Nothing read them; the words are each crate's MF2
  messages. `entity_label`, `entity_label_plural` and `field_label` stay.
- `CqlModel::translation_entity_id`: a YCQL record's translations are addressed by its key,
  `ToRow::to_key_values()`.
- `TranslationSettings`' Fluent-only fields `catalog_dir`, `loading` (and `LoadingStrategy`),
  `keys_out` and `keys_module`: only the Fluent tooling read them. `[i18n]` keeps `enabled`,
  `source_locale`, `default_locale`, `supported_locales` and `fallback_chain`, which say which
  languages an app serves; the `[messages]` table holds what a missing translation does. The
  fields go rather than the whole table because the languages served are still read, and an
  old key in `[i18n]` is ignored, not refused.
- `fundamental_i18n_keys::fluent_identifier`, `fluent_term` and `with_terms_unresolved`, and
  `scan_template`'s reading of `{ -term }`: nothing maps a dotted id to a Fluent identifier any
  more, and MF2 has no terms (say the brand with `{name :brand}`).
- The `t!` macro, `#[derive(Localize)]` (its `localized_name()`, `#[localize]`,
  `#[localize_args]`), `fundamental_core::i18n::TranslationKey` and the hidden
  `fundamental_core::i18n::kind` argument dispatch only `t!` called. Say a word with the typed
  function a crate's messages build generates (`m::panel::save()`), and a closed value's words
  with `#[derive(Messages)]` on it; ask by id only where the id is data, with
  `fundamental_core::i18n::translate(key, args, fallback)`. An error's template no longer reads
  a Fluent term (`{ -brand-name }`): say the brand in its MF2 message with `{name :brand}`.
- `fundamental_i18n` holds no Fluent catalogs: `CatalogBuilder::with_locale` and
  `with_defaults`, `Catalog::from_sources`, `load_dir`, `LoaderError`, `CatalogError`, the
  re-export of `fluent_identifier`, and the `fluent` dependency are gone. An app words its own
  text, and any crate's message, in its own MF2 messages: `.with_own_messages(&crate::m::CATALOGS)`
  in place of `with_locale`; a library registers its words with `.with_messages(&lib::m::CATALOGS)`
  in place of `with_defaults`, and the app's own messages rank above it as before.
- The `fundamental_i18n_tooling` crate and the umbrella's `fundamental::i18n::tooling` module:
  the Fluent catalog sync and check (`sync_catalogs`, `check_catalogs`, the `.ftl` writer and
  the typed `keys` module). A crate's words are MF2 messages now: `fundamental_messages_build`
  builds and checks them, and `fun messages check [--ci]` is the gate. `ErrorCodeIndex` lives
  on in `fundamental_messages_build`.

### Fixed

- A `fun` command that edits `fun.toml` (`fun add ...` and the others) no longer leaves an
  untracked file in the project. The `.fun/` folder that holds the manifest's lock ignores
  itself: it gets a `.gitignore` holding `*` when it has none, the way Cargo's `target/` does,
  so a project need not list `.fun/` in its own `.gitignore`. A `.gitignore` already in
  `.fun/` is left as it is.
- The sample home page (`pages/index.rs`) of a web app with an islands crate, written by
  `fun new --surfaces web` and `fun add surface web`, no longer says to write an `#[island]` in
  `apps/<app>/islands`, where the app's pages cannot reach it. It says an island lives in a crate
  the islands crate uses, the domain crate by default, that the page renders it from that crate,
  that it is never written in `pages/`, and that this crate needs a direct `leptos` dependency with the
  `islands` feature, an `ssr` feature and a `hydrate` feature. The commented `Counter` sample is
  `pub`, to put in that crate. This matches the islands crate's own header and what
  `fun add surface web` prints. The sample page of an app without an islands crate is unchanged.
- `fun generate action <name> --app <app>` leaves a web app compiling. It imports the action's
  marker by name in the app's `src/lib.rs` and lists it by its bare name:
  `use domain_acme::CreateInvoice;` and `fundamental::mount_actions! { CreateInvoice }`, written
  in one edit of the file, with the import and the list entry each printed. The form is the
  same for an API, a web and a native app, for every app `--app main,admin` names and for the
  apps chosen at a terminal; a project made by an older `fun` imports `domain::<Marker>`. This
  replaces the earlier statement that `--app` writes
  `fundamental::mount_actions! { domain_acme::CreateInvoice }`: in a web app `mount_actions!`
  reaches each marker from its generated `actions` module, where a crate name is not found, so
  that line failed to build. The bare name also puts the client stub at `actions::<name>`, the
  call `fun generate action` prints for an island. Entries already in a list are left as they
  are, and the slice, projection, message and namespace lists are written as before.
- `fun generate action --app` knows an action an app already serves in either spelling: listed
  by its path (`domain_acme::CreateInvoice`, as an earlier `fun` wrote it), or imported by name
  (`use domain_acme::CreateInvoice;`, in a group or alone) and listed bare. Either is reported as
  already listed and the app's `src/lib.rs` is left byte for byte as it was. When that file
  already imports or lists a different item under the action's bare name, such as an action of
  the same name from another domain, it is left as it is: a warning says the name is taken and
  prints the import and the list entry to add by hand. No alias is written, and the action file
  is still generated in its domain. A `src/lib.rs` that does not parse as Rust is left with a
  warning too. Whether the file imports the action is read from its top-level `use` items alone:
  a file whose only `use domain_acme::CreateInvoice;` sits indented inside a `mod` gets a
  top-level import with the bare entry, where it was given the bare entry with no import and no
  longer built.
- Every action mount line `fun generate action` prints to paste compiles when pasted into the app
  it is printed for, a web app included: `use domain_acme::CreateInvoice;`, then
  `fundamental::mount_actions! { CreateInvoice }`, the form `--app` writes. That covers the lines
  printed when no app is chosen, which named the macro without its `fundamental::` path, the
  lines beside a mount list that is absent or no longer a plain braced list, and those for an
  app with no surface that serves actions. No line it prints lists an action by its crate path,
  and the island call it prints, `actions::create_invoice(req).await`, is the stub those lines
  produce. The lines printed for slices, projections, events and namespaces are unchanged.
- The `mount_actions!` example `fun add surface web` prints, and the comment above the empty
  `mount_actions!` list in the `src/lib.rs` `fun new` writes for a web app, compile when copied
  into that app: the marker imported by name, then listed bare, the form `fun generate action`
  writes and prints, from the same function. For one domain, `use domain_acme::CreateThing;`
  and `fundamental::mount_actions! { CreateThing }`; for several, one import per domain in the
  order the domains are given, each sample marker named after its domain so the imports do not
  clash: `use domain_shared::CreateSharedThing;`, `use domain_billing::CreateBillingThing;` and
  `fundamental::mount_actions! { CreateSharedThing, CreateBillingThing }`. This replaces the
  earlier statement that the `fun add surface web` hint resolves when copied as written: it
  listed `domain_<name>::CreateThing` by its crate path, which does not build in a web app,
  and so did the library comment's `domain_<name>::<Action>`. The setup text of the other
  surfaces is unchanged.
- An island brought to life after the page's first walk (in content put into the page by
  script, through the bootstrap's entry for a swapped part) loads its own data. It never takes a
  resource value, error or pending chunk the server serialised into the first page: those belong
  to the first page's islands and may be for another record. Leptos 0.8 matches a value to an
  island by a counter that runs on for the life of the page and never ends its first hydration
  in islands mode, so an island hydrated later could show another island's record whenever the
  first load left a value unread (an island its bundle lacked, or one that failed to start).
  `fundamental::web::hydrate` now serves that data to the first walk only, and the bootstrap ends
  the first hydration once the walk is done. The islands of the first load still use their
  serialised values and make no extra request. This stands in for what Leptos 0.9 does itself.
- `fun generate slice` writes a `pub` resolver, so the marker it emits can be listed in an
  app's `mount_slices!`. The resolver was private, and the mount line `--app` adds did not
  compile.
- `fundamental_app` builds with feature `sync` and without `cql`.
- A failed Tailwind download no longer leaves its partial file in the cache directory: one guard
  removes it on every path out of the fetch that does not install it (a failed `curl`, a digest
  mismatch or unreadable file, a failed `chmod`, a failed rename), and a removal that fails is
  logged with the path and the error.
- `#[derive(Messages)]`, `#[derive(Model)]`, `#[derive(Schema)]` and `#[derive(Validate)]` read
  a field as an `Option` the way `#[derive(Error)]` already did: `Option<T>`, `option::Option<T>`,
  `std::option::Option<T>` or `core::option::Option<T>`. A type named `Option` under another path,
  such as `my::Option<T>`, is no longer taken for one. `#[derive(Model)]` used to recognise only a
  bare `Option<T>` as a nullable column, so a `std::option::Option<T>` field is now nullable too.

- The `CLI_105` (`ScaffoldFilesExist`) message agrees with the number of files in the way. With
  one, the usual case for `fun add app` and `fun add surface native`, it reads "<file> already
  exists; a scaffold never overwrites a file. Move it aside and run it again"; with several it
  lists every file as before. Its code, status (409) and `files` field are unchanged.

- `fun add app` and `fun add surface native` never replace a file, as `fun new` never does.
  Before, a file already under `apps/<name>/` or `apps/<app>/native/` that `fun.toml` did not
  list, such as a leftover, was silently overwritten. Now each command checks every file of its
  crate first and refuses with `CLI_105` (`ScaffoldFilesExist`), naming each file in the way:
  `fun add app` before its review, `fun add surface native` before it saves `fun.toml`, so a
  refusal leaves the project as it was. Move the files aside and run the command again.
  `fun add domain` writes its crate the same way. `CLI_105` keeps its code and status; its
  message now reads "a scaffold never overwrites a file" instead of naming `fun new` alone.

- A `fun` prompt that cannot run on the terminal keeps the terminal's error as the cause of its
  `CLI_003` failure, so the failure's log carries the whole chain instead of a flattened string.
  Its code, message and status are unchanged. A domain name the prompt refuses and asks again
  for is logged at `debug` with the answer and the rule it broke.

- The surfaces and databases multi-selects that `fun new` and `fun add app` offer turn an answer
  outside their choices into a `CLI_003` failure naming the select, the position and the number
  of choices, as every other `fun` select does, instead of panicking.

- `fundamental_build::tailwind::utilities` no longer leaves a `fundamental-tailwind-<pid>-<n>`
  directory in the system temp directory when writing its `input.css` fails or `tailwindcss`
  refuses the stylesheet. Its scratch directory, like the one each Tailwind run makes, is now
  removed on every path out, and a directory that cannot be removed is logged as a warning with
  its path and the error.

- Tailwind runs started at the same time no longer fail to load their native addon. The
  standalone `tailwindcss` extracts that addon to a fixed name under the temp directory, so two
  processes raced on one file; `fun build` could hit this when it builds the stylesheets of
  several apps at once. Each run now gets a temp directory of its own, removed afterwards, and
  the directory is a field of its span. Runs that start together before the pinned binary is
  cached each download it into a file of their own, rather than one shared by the whole process.

- A download of the pinned `tailwindcss` that fails, or whose digest is not the published one,
  and whose partial file cannot then be removed from the cache directory, is now logged as a
  warning with the file's path and the error, instead of leaving the file there without a word.
  The fetch still fails with its own `BUILD_038` error.

- The `mount_actions!` hint `fun add surface web` prints names each domain's action by its
  marker type, one per domain in the order the domains are given. It used to print
  `domain_<name>::actions::create_thing`, a path into a private module that names the action's
  function instead of its marker type.
- Every failed `fun` command is now logged, once, as one error event under a `command` span
  that names the verb (`migrate verify`) and carries the parsed arguments, with the error's code
  and its whole cause. `fun keys`, `fun messages check`, `fun migrate generate`, `rebase` and
  `resolve`, and the `fun authz` verbs used to report their failure on the terminal without
  logging it. `fun package` failing in its build and `fun migrate verify` failing in an app's
  migration binary still log one event, not two. What `fun` prints and its exit codes are
  unchanged.
- `fun` logs a failure once, as one error event from the command that failed, carrying the
  whole cause. A failed write under `fun new`, `fun add` or `fun generate` used to log the same
  error again from every step between the failing one and the command. Each step below the
  command still opens its span with its path or root, so the error event follows the span of the
  step that failed. `fun build`, `fun package`, `fun dev`, `fun migrate create`, `list`,
  `check`, `apply`, `status` and `resolve`, `fun seed`, and `fun add migrations` and `seeds`
  now log their failure the same way, where it used to be logged only when a shared step
  failed. `fun migrate verify` runs each app under a span naming it, records the app whose
  failure it returns as `failed_app`, and logs every other app's failure as an error naming
  that app, where those were dropped. `fun seed` and `fun migrate` run outside a project log
  that they fall back, at `debug`, where they logged an error.
- More of `fun`'s fallible steps open a `debug` span naming their inputs, so a failure in them
  is logged with what led to it. `fun package` checks the work tree and picks its output
  directory under a span carrying the project root and profile; reading an `authz` module file
  under `fun add authz` carries its path; parsing a database engine flag carries its value;
  picking a domain or engine from a prompt carries how many there were to choose from; and
  adding a surface's or a domain's feature to an app's manifest carries the app, surface kind,
  domain package and feature. Nothing else about these steps changed.
- `fun dev`'s steps now open a `debug` span naming their inputs, so a failure in `fun dev` is
  logged with the step it came from. Splitting the targets carries the targets; deciding what
  a set of apps runs carries its apps and the surfaces named; deciding what one app runs
  carries the app, the surfaces named and whether the app was the manifest's sole one, taken
  because none was named; planning the build carries the apps, the surfaces and whether a
  local instance is set; running a set of servers carries its apps and surfaces; and running a
  native app carries the app and platform.
  What `fun dev` runs and prints is unchanged.
- `fun dev <app> native` logs a native program that cannot start, or that exits non-zero, once,
  from the dispatch, under the `run_and_check` span naming the platform and the program. It used
  to log a second error line for the same failure from inside that span. Nothing else about
  `fun dev` changed.
- The generators no longer add a second `mod` declaration when the module is already declared
  in another form. `fun generate action`, `slice`, `projection`, `event`, `namespace` and
  `model` used to append `mod <name>;` to a `mod.rs` that held `pub mod <name>;`,
  `pub(crate) mod <name>;` or the module behind an attribute or a `cfg` gate, and the domain
  stopped compiling. Any top-level `mod <name>`, inline or not, now counts as the declaration. A
  `mod <name>;` that sits only inside an inline module, such as `mod inner { mod <name>; }`, no
  longer counts: it does not declare the top-level module, so the generator now appends one where
  it used to leave the file alone. A `mod.rs` that does not parse is still matched line by line,
  with a warning carrying the parse error.
- The generators no longer add a second `pub use <name>::*;` when the module is already
  re-exported in another form. `fun generate action`, `slice`, `projection`, `event` and
  `namespace`, and the worker sample that `fun new`, `fun add app` and `fun add surface worker`
  write into a domain's `events` module, matched the re-export only as the whole line, so
  `pub use hello :: *;` or `pub use hello::*; // greeting`, which `fun add authz` already reads
  as a re-export, got a second glob line. Any public glob `use` of the module now counts, read
  the way `fun add authz` reads it; a named re-export (`pub use hello::Hello;`) or a glob that
  is not `pub` still does not. Only a top-level glob counts, as for `fun add authz`, so a
  `pub use hello::*;` line inside an inline `mod` or a `/* ... */` comment, which used to count,
  now gets a top-level glob appended. A `mod.rs` that does not parse is still matched line by
  line, with a warning carrying the parse error.
- `fun generate action` no longer adds a second `pub use actions::*;` to a domain crate's
  `src/lib.rs` that already re-exports `actions` in another form, such as
  `pub use actions :: *;` or `pub use actions::*; // actions`. The crate root is now read the
  way the domain's `mod.rs` files are: any top-level public glob `use` of `actions` counts, a
  named re-export or a glob of another module does not, and a glob that sits only inside an
  inline `mod` now gets a top-level one appended. A `src/lib.rs` that does not parse is still
  matched line by line, with a warning carrying the parse error.
- `fun add domain` writes the root `Cargo.toml` once, listing the domain in `[workspace] members`
  and declaring it in `[workspace.dependencies]` together, so a failure between the two can no
  longer leave a member listed with no workspace dependency. The new domain's `Cargo.toml` holds
  each `--on` dependency from the start. `fun add app` and `fun add surface` list their members
  the same way, and a root `Cargo.toml` that is not valid TOML now fails them with `CLI_103`
  (`TomlSyntax`), which keeps the parser's error as its cause, where it failed with `CLI_011`.
- `fun add surface`, `fun add authz`, `fun generate event` and `fun generate namespace` now edit
  an app's `Cargo.toml` whatever way it writes the feature list they add to: a dependency
  written as its own `[dependencies.domain_shop]` table, an inline table without spaces
  (`domain_shop={workspace=true,features=["server"]}`), or a feature list over several lines.
  Such a manifest used to be left as it was, with a warning to enable the feature by hand. The
  feature is still added first in its list, the rest of the manifest keeps its formatting, and
  each command writes the manifest once. A manifest with no list to add to is still left as it
  is, with the warning and the feature to enable by hand. `fun add surface` now also warns when
  the app's `fundamental` has no feature list to ask for the surface's own feature (`ws`,
  `nats`, `api`, `sync_server`), naming the feature and the list it looked for, where it used to
  leave the manifest without a word.
- `mount_messages!` takes a message named by its path in another module or crate
  (`mount_messages! { domain_acme::events::Hello }`). It read the `::` after the first segment
  as the `:` of its `sets:` form and failed with `expected sets:`, so only a message in scope
  under its bare name could be mounted.
- `fun generate model`, `fun generate action` and `fun generate slice` no longer replace a file
  that exists. A second run for the same name used to overwrite the file and every edit made
  to it; it now fails with `CLI_085`, naming the file, and writes nothing: no module line, no
  manifest edit, no migration. There is no `--force`: to generate the file again, move or
  delete it first, or pick another name.
- `fun generate action` for an action that already exists is refused with `CLI_085` before it
  asks which apps to wire, as the slice, projection, event and namespace generators are. It
  used to check for the file only when it wrote it, so at a terminal it first showed the app
  select and only then refused. Its `generated action` event now also carries
  `actions_declared`, whether the run added the `actions` module, as the other generators'
  events carry theirs.
- `fun new ""` (and an empty `--app`) is refused as an invalid name (`CLI_004`) instead of
  panicking in the name validation.
- `fun add surface sync` says so when it could not ask the app's domain crate for its
  `sync-server` feature (the app's `Cargo.toml` names no domain with a feature list): it prints
  `enable `<domain>/sync-server` on the app's domain dependency` and logs a warning naming the
  manifest, where it used to report the surface as added `with its handlers and its features`.
  `<domain>` is the domain crate the app's `Cargo.toml` names; when it names none, it is the
  project's only domain crate (`domain_acme`), and the fixed `domain` only in a project with
  several domain crates or none.
- Two processes fetching the pinned Tailwind at once on a new machine no longer fail: each
  downloads into its own file before the verified binary is moved into place.
- A YCQL page read with its translations is `Send` again: the companion query's bound values
  are `Sync`, so `fundamental_authz`'s YCQL tuple store, whose reads are awaited on a
  multi-threaded runtime, compiles with the workspace's features.
- `fundamental_test_containers`' `sql` fixtures are fenced by `debug_assertions`, as `cql`'s
  are: they are built on `fundamental_sql::test_support`, which exists only with them, so a
  `cargo bench` whose dev-dependencies take the crate with `sql` failed to compile.
- `cargo bench -p fundamental_cql --features internal-benches` compiles again:
  `fundamental_test_containers`' `cql` module, built on `fundamental_cql::test_support`, is
  fenced by `debug_assertions` as that module is, so a bench build's dev-dependencies no
  longer reach for it.
- The migration ledger's resolutions table is made by the first resolution (or, on YCQL, the
  first status read) rather than by every first apply, so a fresh schema or keyspace — every
  test fixture's — pays for one catalog write fewer.
- `SqlMigrator`'s ledger reads are awaited behind a `dyn Future`, so `check_sql` stays within
  the compiler's default query depth (128) in an app's migrate binary that sets no
  `recursion_limit`; the step ledger had made it 130 deep under some feature graphs.
- `fundamental_keys` builds for `wasm32` without `keys-hd`: `WebCryptoAead` and
  `AEAD_NONCE_LEN` are exported only with `keys-hd`, whose `KeyError::Seal` and `Unseal` they
  answer and without which they never compiled. A browser crate that seals bytes turns on
  `keys-hd`.
- `keys-hd` without `os-keychain` or `keys-hd-password` builds with no unused code: the
  native seed-at-rest helpers are compiled only with a sealer that uses them.
- `SqlModel::INDEXES` lists a unique index as unique and a partial one with its condition,
  as the table is made: `#[derive(Model)]` wrote every index as a plain one.
- Not changed, and now held by a conformance case: `SqlModel::into_stored` leaves a
  `Localized` field whole, because a translation's `Checked` is whole milliseconds, which
  the companion table writes (`to_timestamp(ms / 1000.0)`) and reads back
  (`round(extract(epoch …) * 1000)`) exactly; only moments are cut to the microsecond.
