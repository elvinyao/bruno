# Bruno Native (rust-port)

A Rust/egui port of the Bruno desktop app. The goal is parity with the dotenv build on
`claude/switchable-dotenv-git-panel`: every button, tab and input of the JS app works the same
way here. Work happens only on the `rust-port` branch; never touch `main` or the dotenv branch,
and never force-push.

## Where things are

- Crates: `crates/files` (.bru/.yml), `crates/git` (git CLI), `crates/http` (reqwest), `crates/script` (QuickJS). App: `src/`.
- JS reference (read-only): `packages/bruno-app/src`, `packages/bruno-electron`, `packages/bruno-lang`, `packages/bruno-filestore`, `packages/bruno-converters`.
- Parity checklist: `docs/rust-port/parity-checklist.md` (totals, batch plan, decisions D1–Dn, progress log) and `docs/rust-port/checklist/0[1-8]*.md` (rows `| ID | 区域 | JS 来源 | 行为 | 状态 | 备注 |`, 状态 is 已有 / 部分 / 缺失).

## Rules

- Match JS behaviour and on-disk bytes. Read the row's JS source before writing code.
- A deliberate difference from JS gets a decision row (next free Dn) with the reason. The user's own choices are recorded in D10, D13, D14 and D16; don't reverse them.
- Mark a row 已有 only when it fully matches JS; otherwise 部分 with what differs in 备注.
- No new crates. `Cargo.lock` must keep its package count (`grep -c '^name = ' Cargo.lock`). A crate already in the lock may become a direct dependency if the count stays the same; mention it in the report.
- Never launch the GUI and never run real npm in tests. Tests use temp dirs, point `HOME` at a temp dir, and bind servers to 127.0.0.1 port 0.
- Disk and network work stays off the UI thread. Never lose a user's unsaved edits: quit, close collection and workspace switch must ask.
- Never write a file the app didn't create in a way that drops bytes it doesn't understand.

## How a batch runs

1. PM picks rows from the batch plan. Dev implements them with tests.
2. QA (tests only; real mismatches become `#[ignore = "QA Bx: …"]` tests) and Review (read-only; BLOCKER / SHOULD-FIX / NIT) run in parallel.
3. Rework fixes the findings and un-ignores fixed QA tests.
4. Run the `verify` skill. Recount with `python3 native/tools/checklist_totals.py`, add the progress-log row, commit, then commit the log row with the hash.
5. Push only to `rust-port`. When the user says 暂停 or stop, stop at once and push nothing.
