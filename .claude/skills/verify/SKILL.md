---
name: verify
description: Check a Bruno Native (native/, rust-port branch) change before committing it. Runs the test suite, clippy, fmt and the Cargo.lock package check, recounts the parity checklist, and reports only what failed, what was fixed and what was not checked.
---

# Verify a Bruno Native change

Run from the repository root. Stop at the first failing step and fix it before going on.

1. **Tests**, twice when timing-sensitive code changed:
   ```bash
   cd native && HOME=$(mktemp -d) cargo test --workspace 2>&1 | grep -E "^test result|FAILED|panicked"
   ```
   Every `test result` line must show `0 failed`. Sum passed and ignored for the report.
2. **Lints:** `cargo clippy --workspace --all-targets` shows 0 warnings; `cargo fmt --check` passes.
3. **Dependencies:** `grep -c '^name = ' Cargo.lock` equals the count before the change. No new `[[package]]` entries.
4. **QA leftovers:** `grep -rn 'ignore = "QA' src crates` lists only mismatches that are accepted and recorded in a decision row.
5. **Checklist:** `python3 native/tools/checklist_totals.py` (from the repo root). Every row you changed has an honest 状态 and 备注, and each new difference from JS has a Dn row.
6. **Windows and macOS lints from Linux:** C build scripts can't run for these targets here, so point them at stand-in compilers that only create empty outputs (lints don't link):
   ```bash
   cd native && rustup target add x86_64-pc-windows-msvc aarch64-apple-darwin
   F=$PWD/tools/fakecc
   for t in x86_64-pc-windows-msvc aarch64-apple-darwin; do v=${t//-/_}
     env CC_$v=$F/clang CXX_$v=$F/clang AR_$v=$F/llvm-lib CARGO_TARGET_DIR=/tmp/xcheck \
       cargo clippy --workspace --all-targets --locked --target $t -- -D warnings; done
   ```
   This catches code and imports that only compile or warn on one OS. Tests still need the CI run.
7. **Read the diff** for data loss: bytes outside the edited block of a .bru/.yml file must stay the same, and unsaved edits must survive quit, close and workspace switch.

The GUI is not launched here. Say in the report that the UI was checked only by tests, and that macOS and Windows are covered by the `Bruno Native tests` workflow after the push.

Report in a few lines: test counts, clippy/fmt/lock results, checklist totals, and anything not checked.
