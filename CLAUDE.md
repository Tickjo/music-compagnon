# Music Compagnon

Windows app (Rust, egui) that shows the music playing in the browser on Discord, a desktop overlay, the taskbar and Minecraft.
Read `HANDOVER.md` (state, map, weak points) and `PRODUCT_DESTINATION.md` (what "good" means) before larger work.

## Checks
```
cargo test --workspace --locked --no-fail-fast
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test -p mc-bot --features discord --locked   # real Discord connection code
for f in extension/tests/*.test.js; do node "$f" || exit 1; done   # hook.test.js takes about 35 s
```
Stream Deck end-to-end tests run inside `cargo test` (skipped without Node). Windows-only code is compiled only by CI.

## Rules
- Lose no functionality. A successful build is not proof; say what could not be tested.
- One test per bug. Separate refactors from behaviour changes.
- The owner wants changes committed directly on `main` (no work branches). Pushing to `main` deploys the relay and bot on Render once checks pass: run all checks first.
- Tags `v*` publish a release: only on the owner's request.
- UI strings go through `crate::i18n` with an English pair in `src/i18n/en.rs`.
- Playback position for display: `state::live_position` (handles playback speed).
- Settings files are written with `config::write_private` (atomic).
- No secret in logs, config, repo or client code. Never break the update signing chain (`assets/update_public_key.txt`).
- Version lives in `Cargo.toml` and `Cargo.lock`; update both changelogs and both release notes.
