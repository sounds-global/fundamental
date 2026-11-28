# Domain Docs

How the engineering skills should consume this repo's domain documentation when exploring the codebase.

## Before exploring, read these

This repo is multi-context: a context is a group of crates that share one language.

- **`GLOSSARY-MAP.md`** at the repo root: it lists every context, the crates in it, and its
  glossary at `docs/glossary/<context>.md`. Find the context of the crate you're working in and
  read its glossary, plus any other relevant to the topic.
- **`docs/adr/`**: system-wide decisions. Read the ADRs that touch the area you're about to work in.
- **`docs/adr/<context>/`**: decisions scoped to one context.

If any of these files don't exist, **proceed silently**. Don't flag their absence; don't suggest creating them upfront. The `/domain-modeling` skill (reached via `/grill-with-docs` and `/improve-codebase-architecture`) creates them lazily when terms or decisions actually get resolved.

A new crate is added to its context's crate list in `GLOSSARY-MAP.md` in the commit that adds it.

## File structure

```
/
├── GLOSSARY-MAP.md
├── docs/
│   ├── glossary/
│   │   ├── persistence.md             ← one glossary per context
│   │   └── surfaces.md
│   └── adr/                           ← system-wide decisions
│       ├── persistence/               ← context-specific decisions
│       └── surfaces/
├── cli/
└── crates/
```

## Use the glossary's vocabulary

When your output names a domain concept (in an issue title, a refactor proposal, a hypothesis, a test name), use the term as defined in that context's glossary. Don't drift to synonyms the glossary explicitly avoids.

If the concept you need isn't in the glossary yet, that's a signal: either you're inventing language the project doesn't use (reconsider) or there's a real gap (note it for `/domain-modeling`).

## Flag ADR conflicts

If your output contradicts an existing ADR, surface it explicitly rather than silently overriding:

> _Contradicts ADR-0007 (event-sourced orders), but worth reopening because…_
