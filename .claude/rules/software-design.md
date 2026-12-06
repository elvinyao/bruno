---
paths:
  - "packages/**/*"
  - "docs/fork/specs/**"
  - "docs/fork/adr/**"
---

# Software Design Principles

Complexity is whatever makes code hard to understand or change. It shows up as **change
amplification** (a small change touches many files), **cognitive load** (how much a reader must
hold in mind) and **unknown unknowns** (not knowing what else must change). Its causes are
dependencies and obscurity. Naming, comments and extraction are covered in `conventions.md`; this
rule covers module design.

## Deep modules — pull complexity down

- A module earns its interface by hiding a lot behind it. Prefer a small interface over a large
  implementation; avoid shallow wrappers whose interface is as complex as what they do.
- Make the common case effortless. Absorb defaults, normalization and edge cases inside the
  module instead of handing callers flags or raw errors to deal with.
- Example: `getProcessEnvVars(collectionUid)` (`packages/bruno-electron/src/store/process-env.js`).
  Every send path — HTTP, GraphQL introspection, the Runner, gRPC, WebSocket, OAuth2 — gets
  `process.env` values from this one call; none of them knows the precedence of OS env, workspace
  `.env` and collection `.env`.

## Information hiding over temporal decomposition

- Split code by the design decision each module hides, not by the order things happen in. A
  `read → transform → write` chain where every step knows the same raw shape is one decision
  leaked across three modules.
- Example: only the `bruno-filestore` parsers and stringifiers (`src/formats/bru`, `src/formats/yml`)
  know the on-disk shape of requests; the app, Electron and the CLI pass parsed objects around.
- Adjacent layers offer different abstractions. A pass-through method or a variable threaded
  through layers that never use it is a sign the decision lives in the wrong place: move it down,
  or into a leaf package (`feature-parity.md`, "Prefer unifying over copying").

## Define errors out of existence

- Prefer semantics in which the edge case behaves normally: a missing optional file reads as empty
  (no `.env` means no extra variables in `getProcessEnvVars`) instead of an error every caller must
  catch.
- Handle an error at the lowest layer that can resolve it completely, or collect many
  fine-grained errors into one handler at a boundary (e.g. one place that turns a CLI option's
  validation errors into a message and an exit code).
- Fail fast on internal corruption rather than inventing a fragile recovery path. A client still
  surfaces malformed or hostile *responses* clearly (see `CLAUDE.md`).

## Design it twice

- For a new module, a cross-package change or a new persisted shape, sketch at least two genuinely
  different interfaces before choosing. Compare depth, what each hides, change amplification and,
  in this fork, upstream-merge cost (new files vs. hook points in `docs/fork/UPSTREAM-SYNC.md`).
- Record the comparison in the feature spec's decisions section or as an ADR (`/adr`).
- A name that is hard to pick or a contract that is hard to describe in one sentence is a design
  red flag: rethink the abstraction before polishing the wording.

## Scope

- Upstream files change only at hook points (fork rule in `CLAUDE.md`). Don't redesign upstream
  code in passing; note the debt in the feature spec instead.
- New fork code in new files gets the full treatment: working code is not enough, leave module
  boundaries deeper and cleaner than you found them.
