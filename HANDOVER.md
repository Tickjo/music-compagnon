# Music Compagnon: handover (written 2026-12-23, at v1.18.1, commit f875db8)

Read this file and `PRODUCT_DESTINATION.md` first. Treat everything here as a starting point and check it against the code.

## Your mission (the owner's words, summarised)
Improve **everything** in the workflow and the system to get higher-quality output, and **fix every problem you can find**. You may use Graphify.

## The owner and how to work with them
- Usually writes in French; answer in the language they use. Plain, short answers. They are not a professional developer: give click-by-click steps for GitHub, Render and the Discord portal.
- They send lists of changes and bugs, often with screenshots or phone videos, and often name the version number.
- If you stop mid-task they write "Tu t'es arrêté, continue". Give short progress updates and finish.
- **They create tags and releases themselves** (the tag must be `v<Cargo version>`). Pushing to `main` has been the normal workflow. Don't set GitHub secrets.
- Rules they have relied on: lose no functionality, never call something done only because it compiles, say clearly what could not be tested.

## Repository map (`Tickjo/music-compagnon`, public)
| Path | What |
|---|---|
| `src/` | Windows app (Rust 2024, egui/eframe). `state.rs` hub, `gui.rs` + `gui/` UI, `local.rs` player, `lyrics.rs`, `party.rs` friends, `voice/` Discord bot shared pieces (account, queue, secrets; the personal bot was removed), `globalbot/` Discord bot client |
| `relay/` | `mc-relay`, "listen with friends" server (Render: `music-compagnon-relais`) |
| `bot/` | `mc-bot`, global Discord bot server (Render: `music-compagnon-bot`) |
| `extension/` | Browser extension (MV3), tests in `extension/tests` |
| `android/` | Standalone Android app (Kotlin), v0.6.2 |
| `minecraft-mod/` | Fabric mod (Java), Minecraft 1.21.11 only |
| `streamdeck/` | Stream Deck plugin and fake host for tests |
| `installer/` | Inno Setup script |
| `legacy/` | Old Node bridge (candidate for removal; ask first) |
| `render.yaml`, `*/DEPLOY.md` | Hosting |

About 38,000 lines of Rust. Largest files: `gui.rs` (~2070), `state.rs`, `party.rs`, `gui/playlists.rs`, `globalbot/mod.rs`, `local.rs`.

## Build, test, release
```
cargo test --workspace --no-fail-fast
cargo clippy --workspace --all-targets -- -D warnings
for f in extension/tests/*.test.js; do node $f; done   # hook.test.js takes about 35 s
```
- CI: `build.yml` (Windows tests + installer test, relay and bot Docker images, mod jar), `android.yml`, `release.yml` (on `v*` tags). The Windows job takes 15–22 min.
- Version lives in `Cargo.toml` **and** `Cargo.lock`. Update `CHANGELOG.md`, `CHANGELOG.en.md`, `RELEASE_NOTES.md`, `RELEASE_NOTES.en.md`.
- Every UI string goes through `crate::i18n` with an English pair in `src/i18n/en.rs`; a test enforces it.
- UI can be checked on Linux under Xvfb with `MUSIC_OVERLAY_HOME` set to a temporary folder. Windows-only code is only compiled by CI.
- Release signing uses the `MC_SECRET_KEY` secret; the public key is `assets/update_public_key.txt`. Never break this chain: installed apps update through it.

## Security rules that must stay
- No secret in logs, config files, the repo or client code. The Discord bot token lives only in Render (`DISCORD_BOT_TOKEN`).
- OAuth tokens go over `wss://` only (`ws://` for localhost). Servers validate everything; clients are not trusted.

## State at handover
v1.18.1 is released and CI on `main` is green. Latest changes: lyrics as voice-channel status, big-lyrics animation, overlay music note, playlist scrollbar and opening on the current track.

**Owner actions still to confirm:** re-invite the bot (new permission "Set Voice Channel Status") and redeploy `music-compagnon-bot` (and the relay, if it is behind) on Render.

## Never verified on the real thing
Previous work was done on Linux with fake servers. Ask the owner to check these, one short list at a time:
- Real Discord: OAuth, bot joining, audio, channel status, join message, "local music" activity name.
- Windows: audio output and volume leveling, visualizer, taskbar, tray, folder picker.
- Real Deezer / YouTube / Spotify pages and accounts; Spotify playlists and queue (needs reconnecting the account).
- Real MP3 libraries, online cover and lyrics lookups.
- Android quick-settings tile activation.
- Relay and bot on Render: sleep and wake-up, memory use, traffic, proxy hop count.

## Known weaknesses: good places to start
1. **CI gaps:** clippy, formatting, extension JS tests and Stream Deck tests are not run in CI.
2. **Formatting:** the code is not `rustfmt` formatted (thousands of diff hunks) and has no `rustfmt.toml`. Reformat in one isolated commit, after agreeing a line width.
3. **Large files** mixing UI and logic (see above).
4. **No project instructions:** there is no `CLAUDE.md`. Create one from this file and keep it current.
5. **No dependency checks** (no Dependabot, `cargo audit` or `cargo deny`).
6. **Fragile integrations:** Deezer and YouTube support reads page internals and can break when the sites change. There is no automatic detection of that.
7. **Timing-dependent tests** have failed on Windows CI before. When one fails, look for a real race before raising a timeout.
8. **Lyrics sync** complaints have recurred; the root cause was never confirmed on a real setup.
9. **Public repo:** audit `legacy/`, `minecraft-mod/` and the git history for old local tokens (the first audit reported some in the original zip files). Not checked thoroughly.
10. **Android** lags far behind the PC app and has little test coverage.

## Suggested way of working
1. Explore with Graphify (`Tickjo/music-compagnon` is indexed). Check that its `commitSha` matches `HEAD`. On the free plan only `README.md` is indexed among documents, so read this file directly.
2. Audit first and show the owner a short ranked list of problems, then fix in small commits with a test for each bug.
3. Separate refactors from behaviour changes.
4. Get an independent review of risky changes (security, updater, servers).
5. Finish each round with: what changed, what was not verified, what the owner must do.
