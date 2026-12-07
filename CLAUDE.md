# Building

- While testing in dev, build with `cargo build --release --features dev`, unless told otherwise. This enables dev-only menu options such as "Use fake data (dev only)".
- For normal releases, use plain `cargo build --release` (no `dev` feature).

# Cloud (Linux) workflow

On Linux, such as a Claude Code cloud session, use `scripts/cloud.sh`. It cross-compiles with MinGW (`x86_64-pc-windows-gnu`) and runs the exe under Wine. The first run installs what it needs on its own.

- `scripts/cloud.sh build`: dev build (the rule above), copied to `dist/ClaudeUsageWidget-dev.exe`. Use `build --release` for `dist/ClaudeUsageWidget.exe`.
- `scripts/cloud.sh test`: `cargo test --release` with the tests run under Wine.
- `scripts/cloud.sh snapshots`: pixel-exact renders of many option combinations on Windows 11 light and dark taskbar colors (`src/snapshot.rs`), in `dist/snapshots.png`. Use this to judge any visual change, light theme included.
- `scripts/cloud.sh screenshot [--menu] [--set Name=Value]...`: runs the dev build with fake data in a Wine taskbar. Output: `dist/screen.png`, `dist/widget.png`, `dist/widget-zoom.png`, and `dist/menu.png` with `--menu`. `--set` writes a DWORD under `HKCU\Software\ClaudeUsageWidget` (e.g. `--set Rings=1`). Each run starts from fresh settings.
- `scripts/cloud.sh all`: build, test, snapshots and screenshot. `scripts/cloud.sh stop`: quit Wine and the virtual display.
- After a visual change, run `snapshots` and look at `dist/snapshots.png`. After a menu or behavior change, run `screenshot --menu`.
- Wine limits: its taskbar is only 20 px tall, and it doesn't alpha-blend the widget, so the widget is drawn on black at the top of the screen. Light theme can't be judged live; use `snapshots`. Wine 9.0 crashes whenever `TMPDIR` is set; the script unsets it for every Wine call. The GNU exe differs slightly from the MSVC exe that CI releases.
