# Music Compagnon: product destination

Where the product should end up. Sections 1–3 come from what the owner has asked for and built. Section 4 is a **proposal** from the previous assistant: confirm it with the owner before treating it as a goal.

## 1. The product in one sentence
Listen to music anywhere (Deezer, Spotify, YouTube, Twitch, local files) and have it show up, and be controllable, everywhere: Discord, desktop overlay, taskbar, Minecraft, Stream Deck, OBS, phone, and with friends.

## 2. What it must feel like
- **One app, one click.** No manual configuration files, no editing URLs. Setup is guided, and every setting is in the UI.
- **Always in sync.** Title, artist, cover, position and lyrics are right, including skips, seeks, ×2 speed, ads and personal MP3s.
- **Controls work every time**, with no lag (volume especially).
- **Looks finished.** Consistent design, real icons (Papicons / Lucide), no emoji as UI, smooth animations, no layout jumps.
- **Fully bilingual** (French and English), logs included.
- **Free to run** for the owner and friends (free hosting only).
- **Safe by default.** Secrets encrypted or server-side only, nothing sensitive in logs, the repo or client code.

## 3. Feature pillars (all exist today)
| Pillar | Content |
|---|---|
| Sources | Browser extension (Deezer, Spotify, YouTube, Twitch), optional Spotify Web API, built-in local file player |
| Surfaces | Discord Rich Presence, overlay, taskbar, big lyrics window, Minecraft mod, Stream Deck, OBS page, Android app |
| Social | "Listen with friends" (relay), personal Discord voice bot, global Discord voice bot with lyrics in the channel status |
| Comfort | Playlists and queue, history and stats, hotkeys, auto-update, feedback and crash reports |

The Discord bots play **only the user's own audio files**. Streaming Deezer, Spotify or YouTube audio into a voice channel breaks their terms: the owner chose not to do it. Keep it that way.

## 4. Proposed definition of "high quality" (to confirm)
1. Every user-visible feature has been tried once on real hardware and services, and the result is written down (see HANDOVER.md, "Never verified").
2. CI blocks a release on: Rust tests, clippy, formatting, extension and Stream Deck JS tests, Android tests.
3. No source file above about 800 lines without a reason.
4. A new user gets from installer to a working Discord status in under 3 minutes without help.
5. A failure always says what to do next, in the user's language.
6. Releases are reproducible, signed, and have a short human changelog in both languages.
