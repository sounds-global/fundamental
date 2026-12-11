# Stack

The shared practice notes and the stacks this repository is built with, Fundamental's own among
them (its source is this repository). A session looks a ticket's stacks up
here before it implements: the shared notes for these stacks first, then the project's own notes
in `practices/`, then the stack's source through Gortex, then its documentation online. See
`practices/README.md`.

afk reads both tables without a model, so keep their columns. A stack name is lower-case letters,
digits and hyphens, at most 24 characters: it is the stack's folder in the shared practice notes.
"Source in Gortex" is the name Gortex lists the stack's source repository under (`gortex repos`),
and "Path in source" the folder inside it when the stack is part of a larger repository. An empty
source means the stack is looked up from the notes and its documentation only. afk also reads the
optional third table, "Related repositories": work started in this repository may change the
repositories it lists, through `afk do`, like a stack source.

## Shared practice notes

| Clone URL | Name in Gortex |
|---|---|
| git@github.com:sounds-global/practices.git | practices |

## Stacks

| Stack | Source in Gortex | Path in source | Documentation |
|---|---|---|---|
| rust | | | https://doc.rust-lang.org/ |
| leptos | | | https://book.leptos.dev/ |
| axum | | | https://docs.rs/axum/0.8/axum/ |
| tokio | | | https://docs.rs/tokio/latest/tokio/ |
| tauri | | | https://v2.tauri.app/ |
| sqlx | | | https://docs.rs/sqlx/0.9/sqlx/ |
| scylla | | | https://rust-driver.docs.scylladb.com/ |
| nats | | | https://docs.rs/async-nats/latest/async_nats/ |
| opentelemetry | | | https://opentelemetry.io/docs/languages/rust/ |
| github-actions | | | https://docs.github.com/en/actions |
| fundamental | fundamental | | https://github.com/sounds-global/fundamental#readme |

## Related repositories

| Repository in Gortex | Why |
|---|---|
| fundamental-private | its private half: the mdbook guide (docs/book) and private crates live there |
