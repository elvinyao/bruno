# Bruno Native

A Rust/egui port of the Bruno desktop app, aiming at parity with the JS app on the
`claude/switchable-dotenv-git-panel` branch. Development rules are in [CLAUDE.md](CLAUDE.md);
what is done, partly done and missing is tracked in the
[parity checklist](../docs/rust-port/parity-checklist.md) and its
[per-area tables](../docs/rust-port/checklist/).

## Toolchain

Rust **1.97.0**, the same version CI uses (`.github/workflows/native-tests.yml`):

```bash
rustup toolchain install 1.97.0 --profile minimal -c clippy,rustfmt
rustup override set 1.97.0   # run inside native/
```

On Linux, eframe needs the X11/Wayland/GL development packages, for example on Debian/Ubuntu:

```bash
sudo apt-get install libx11-dev libxcursor-dev libxrandr-dev libxi-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libgl-dev libegl-dev
```

## Build and run

All commands run in `native/`:

```bash
cargo run -p bruno-native                       # debug build, opens the app
cargo build --release --locked -p bruno-native  # target/release/bruno-native
```

`--locked` keeps `Cargo.lock` as committed; the port adds no new crates.

## Tests

Tests never open a window, write only to temp dirs and bind servers to 127.0.0.1. Point `HOME` at
a temp dir so they cannot touch your real Bruno settings:

```bash
HOME=$(mktemp -d) cargo test --workspace --locked --no-fail-fast
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --check
```

Tests marked `#[ignore = "QA …"]` are known differences from the JS app; the matching checklist
rows are marked 部分.

Before committing, run the `verify` skill (`.claude/skills/verify/SKILL.md`), which runs the steps
above, checks the `Cargo.lock` package count and recounts the checklist with:

```bash
python3 native/tools/checklist_totals.py   # from the repository root
```

CI runs the same checks on Linux, macOS and Windows for every push to `rust-port` and every pull
request that touches `native/`. A push whose run passes on Linux and Windows publishes a Windows
x64 ZIP release built from that commit; macOS still runs but does not hold the release back, since
GitHub often has no macOS runner free.
