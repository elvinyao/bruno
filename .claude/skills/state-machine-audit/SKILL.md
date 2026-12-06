---
name: state-machine-audit
description: Find implicit state machines in a Bruno module — flag clusters, nullable lifecycle
  fields, multi-step IPC partial failures, UI mode combos — and propose tests.
argument-hint: "<path-or-module> [--save docs/fork/state-machines/<name>.md]"
---

# Implicit state machine audit

Target: `$ARGUMENTS`

Find the places in the target where lifecycle states and transitions exist in practice without
being modelled explicitly, and report what can go wrong between them. This is read-only: change
no code, and write a file only when `--save <path>` is given with a path under `docs/fork/`.

## Where they hide

Search the target systematically. The examples are real; use them to calibrate, not as the scope.

1. **Flag clusters** — two or more fields whose combinations encode one mode. E.g.
   `collection.mountStatus` read together with `collection.isLoading`
   (`components/Sidebar/Collections/index.js`); a tab's `preview` flag in `slices/tabs.js`; an
   item's `requestState` next to its `response`.
2. **Nullable lifecycle fields** — fields that become populated in a fixed order. E.g. `item.draft`
   vs. the saved item, `collection.draft.root` vs. `collection.root`, a tab whose uid is still the
   pathname until `syncTabUid` remaps it.
3. **Multi-step side effects that can fail partway** — a sequence of writes with no rollback.
   E.g. environment rename in `bruno-electron/src/ipc/collection.js` (environment file, then the
   secret store, then `extends` references in other environments); the `tasks` middleware
   (queued task → file event → `addTab`).
4. **Event ordering across processes** — chokidar and `main:*` events that can arrive before the
   renderer is ready for them. E.g. a watcher `add` before the collection is mounted, or an IPC
   load issued for a collection that is not open yet.
5. **String status dispatch** — `status === '…'` / `mode === '…'` branches for the same value
   spread over several files.
6. **UI mode clusters** — `editing` / `saving` / `error` / modal-open state in components that
   allows combinations the UI can't render (see `.claude/rules/ui-design.md`).

Trace each candidate through its reducers, thunks, IPC handlers and components before reporting
it; a cluster that is always set and cleared together is not a machine.

## Report, per machine

1. **Name & location** — `file:line` for every field and branch that takes part.
2. **States** — a table mapping field combinations to the implied state; mark combinations the
   code doesn't prevent but can't handle.
3. **Transitions** — a small Mermaid `stateDiagram-v2`, including error, retry and partial-failure
   paths.
4. **Risks** — illegal or missing transitions, re-entry after a partial failure (what a retry
   sees), and races between main-process events and renderer state.
5. **Handoffs**
   - Jest cases: reducer / slice transitions, thunk and IPC handler partial failures (name the
     spec file each belongs in).
   - Playwright cases worth adding, for `/write-e2e-test`.
   - Whether the machine should stay implicit (simple, well tested) or become an explicit status
     field; suggest `/adr` when making it explicit is a structural change.

End with a ranked list: the machines most likely to produce a user-visible bug first.
