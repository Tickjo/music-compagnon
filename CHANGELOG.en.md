# Version history (newest first). One "##" line per version, one "-" bullet per change.

## 1.19.2
- **PhoneBox**: the phone page no longer uses shortcuts. Only one remains, which opens the app. Click "Update the phone"; the phone must be on the same Wi-Fi as the PC.
- **Minimized window**: the taskbar panel and the overlay no longer disappear.
- **Overlay in games**: when a game is in front (Fortnite for example), the mouse goes through the overlay.
- **Android app 0.7.0**: same look as on PC. Fixes: status left behind when switching player, retry after a Discord error, empty player when the status is off.

## 1.19.1
- **PhoneBox**: support added. A "Music Compagnon" page on your phone controls playback, services, the overlay and playlists (turn it on in Features → Phone).
- **Deezer play queue**: clicking a track jumps to it without replacing the queue. The extension moves to 1.14.4: reload the Deezer tab after updating.
- **Deezer shuffle**: the "Shuffle" button turns on Deezer's shuffle mode and the play queue is refreshed.
- **Shuffle button**: next to the playlists button, in the app and on PhoneBox, it turns the platform's shuffle mode on or off (local files, Deezer, Spotify).
- **PhoneBox**: covers in "Up next", in playlists and on their cards.

## 1.19.0
- **New look**: home screen with cover art and lyrics side by side, icon bar on the left, less text.
- **Menu**: "Features" moves to second place and the bot uses the Discord logo. Full-size lyrics open from the button next to the timing control.
- **Menu**: the button that stops the services is removed.
- **Colour**: the default violet becomes blue (a colour you picked yourself is kept).

## 1.18.9
- **Discord bot**: "Refresh servers" picks up a server joined after signing in.
- **Discord bot**: the volume you had set applies from the first track.
- **Interface**: unnecessary explanatory text removed.
- **Settings**: the "Diagnostics" card is removed.

## 1.18.8
- **Playlists**: covers are shown in the queue (local player and Discord bot).
- **Discord bot**: an authorised friend sees covers in the playlist menu (the host has to be up to date too).
- **Discord bot**: the host role can be handed to someone else in the channel ("Make host" button or `/transfer`).
- **Setup**: the extension is installed even when only "Spotify app" is ticked.
- **Updates**: a window warns at startup when the app is more than 10 versions behind.

## 1.18.7
- **Discord bot**: an authorised friend has the "Playlists" button and can start the host's playlists.
- **Discord bot**: the voice channel queue is shown in the playlist menu; click a track to jump to it.
- **Setup**: the first screen asks for platforms and browser; only the chosen browser's extensions address is shown.
- **Spotify**: "Spotify web" and "Spotify app" (Premium) are two separate choices, on the dashboard, in shortcuts, on Stream Deck and in listening parties.
- **Spotify app**: the account is linked from the "Setup guide" and is no longer in Settings.

## 1.18.6
- **Discord bot**: `/play` suggests the tracks of the current playlist and `/playlist` the list of playlists while you type.
- **Discord bot**: new `/playlist-view` command, with pages for long playlists.
- **Discord bot**: the voice channel status shows your choice of lyrics, title and artist, or nothing (in the app or with `/status`, which replaces `/lyrics`).
- **Discord bot**: title and artist are read from the file's tags.
- **Local music**: covers are loaded as soon as a folder is added and kept on the PC; progress is shown.

## 1.18.5
- **Discord bot**: a song starts as soon as its first seconds are uploaded, without waiting for the whole file; a loading icon shows while it is prepared.
- **Discord bot**: the lyrics in the voice channel status lag less.
- **Discord bot**: commands inside Discord (`/help`): join, leave, play a track or a playlist, pause, resume, stop, next, previous, restart, jump, queue, now playing, volume, shuffle, repeat, lyrics, allow or remove someone.

## 1.18.4
- **Discord bot**: the player is shown again on the “Discord bot” page and on the dashboard, even before the bot is started.
- **Discord bot**: the player's “Stop and leave the channel” button now really makes the bot leave.
- **Setup tutorial**: the “Discord” and “Discord bot” steps are removed.

## 1.18.3
- **Lyrics on YouTube**: they are found again when the channel is named "… - Topic" or "…VEVO", or when the video title contains "(Official Video)" or "Artist - Title".
- **Discord bot**: there is now a single bot, with nothing to create. The personal bot (with your own token) is removed and its token is erased from the computer; your music folders are kept.
- **Discord bot**: the server list updates by itself when you join a voice channel.

## 1.18.2
- **Playback speed**: at speeds other than 1×, the big lyrics, the progress bar in the window and "Listen with friends" no longer drift.
- **Saving**: lyrics settings and history can no longer be damaged if the PC stops while saving.

## 1.18.1
- **Discord bot**: the current lyric line is shown as the voice channel status (both bots, "Lyrics in the voice channel status" checkbox). The bot needs the "Set Voice Channel Status" permission: invite it again. Lines that follow each other very quickly may be skipped.
- **Big lyrics**: lines no longer re-wrap while their size animates.
- **Overlay and dashboard**: the music note is also shown during the intro and the parts without lyrics.
- **Playlists menu**: the scrollbar on the right works (click and drag).
- **Playlists menu**: it opens on the list and track currently playing.

## 1.18.0
- **Big lyrics**: smooth scrolling from one line to the next (size, opacity and colour change continuously).
- **Big lyrics**: a music note is shown during the intro when the lyrics do not start right away, and during instrumental breaks.
- **Local files**: volume leveling (on by default, next to the volume slider): each track is measured (EBU R128) and brought to the same level without clipping. A file is only measured once.
- **Queue** in the Playlists menu: for local files (click an upcoming track to jump to it) and for Spotify (display only, Spotify does not allow jumping in it).
- **Local playlists**: Shuffle also works for loose files; error messages no longer overlap the tabs.
- **Global bot**: when the bot is removed from the channel while a track is being sent, the message explaining it is no longer replaced by an error.

## 1.17.1
- **Spotify**: new “Spotify” tab in the Playlists menu when an account is linked through the official API and is not known to be free. It lists your playlists and their tracks; clicking a track starts the playlist from it on your active Spotify device, and “Shuffle” starts it shuffled.
- **Spotify**: Spotify no longer reports the Premium plan reliably: while it is unknown the tab stays available, and it disappears if Spotify refuses a command because the account is free.
- **Spotify**: signing in now asks for permission to read playlists. **If you were already signed in, disconnect and reconnect your Spotify account** (Settings) to grant it; otherwise the tab says so.
- **Discord voice bot**: the “Your audio files” step is removed (add folders from the Playlists menu, “Local files” tab). Server and channel selection is grouped with the player in a single card.

## 1.17.0
- **Global Discord bot**: new “Global bot” option on the “Discord voice bot” page (next to “My own bot”). One hosted bot for everyone: no bot or token to create, you sign in with your Discord account, join a voice channel and click “Start the bot here”.
- **Global bot**: your music stays on your computer. Each track is converted to Opus and sent to the bot (the next one is prepared ahead). Only your own audio files are streamed, never Deezer, Spotify or YouTube.
- **Global bot**: you allow people in your voice channel (up to 8) to control playback: pause, resume, next, previous, shuffle, repeat, volume. They see what is playing and get a remote on their dashboard. The server checks on every command that they are allowed and in the channel, and rate-limits them.
- **Global bot**: the player (or the remote) is on the dashboard, and the “Playlists” button opens the usual menu. The bot only joins the channel you are in, leaves by itself after a while without playback or without people, and the session ends if you leave or the bot is removed from the channel.
- **Global bot**: the server (`bot/`, hosted on Render, see `bot/DEPLOY.md`) keeps the bot token secret. The app only sends your Discord sign-in token (“identify” and “guilds” permissions), checked once and never stored.

## 1.16.0
- **Playback icons**: the “Previous”, “Play / Pause”, “Next”, “Stop”, “Shuffle” and “Repeat” buttons (“Now playing” card, voice bot page, Playlists menu) are now Lucide icons (ISC license). The text stays as a tooltip on hover.
- **Discord voice bot**: when it joins a voice channel, the bot writes in the channel's chat “Music Compagnon joined the voice channel **channel** and was invited by **name**”. The name is the Discord account connected in the app, which starts the music (Discord does not say who added the bot to the server without one more permission). One message per arrival, not per track; no mention is ever interpreted.
- **Discord voice bot**: the bot now also asks for the right to write a message. For a bot already invited, click “Invite the bot” again; without that right the music plays normally and the app shows a note.

## 1.15.2
- **Local files**: the cover no longer disappears after a few seconds. The player re-published its state without the cover found online, so it only showed until the next heartbeat; it is now kept for the whole track.
- **Local files**: the online cover lookup is always on (the option is removed), and so are lyrics (the “Lyrics” switch in Features, on the Stream Deck and in keyboard shortcuts is removed).
- **Local files**: folders are chosen in the Playlists menu (“Local files” tab): “+ Folder” button (Windows picker), drag and drop, “Refresh” and ✕ to remove a folder. The dashboard's “Local files: my music folders” card is gone; with no folder, a card points to that menu.
- **Local files**: “Shuffle” and “Repeat” are in the “Now playing” card, next to the player buttons.
- **Discord status**: a local file shows “Listening to local music” instead of the Discord application's name (Deezer). The name is sent to Discord in the field made for it; I could not check that Discord displays it. Other platforms are unchanged.

## 1.15.1
- **Local files**: the dedicated page is gone. The player stays the “Now playing” card of the dashboard, and adding folders, shuffle, repeat and options are in a dashboard card (shown when the platform is enabled).
- **Local files**: the “Shuffle” button of the Playlists menu did not work properly (it always started on the first track). It now shuffles the playlist and starts on a random track; a plain click on a track keeps the shuffle setting.
- **Discord voice bot**: the “Playlists” button opens the standard Playlists menu, limited to local files; a click starts the music in the voice channel (so does “Shuffle”).
- **Covers and lyrics of files**: without tags, a file name like “Artist - Title” gives the artist and title (a leading track number is removed), which improves the lyrics lookup (lrclib). If the file has no cover, one is looked up online (iTunes then Deezer) and shown in the app and the Discord status; can be turned off.

## 1.15.0
- **New “Local files” platform**: the app plays your own audio files (mp3, flac, ogg, wav, m4a, aac) with a built-in player. The Discord status, overlay, lyrics, shortcuts and Stream Deck follow like for the other platforms. Real playback on Windows only.
- You pick one or more folders (Windows picker, drag and drop or path); they are remembered. Each folder becomes a playlist, subfolders included. New “Local files” page (player, volume, shuffle, repeat) and a folder-choice card on the dashboard until you have one.
- Cover, artist, album and lyrics are read from the file (embedded lyrics or a `.lrc` file with the same name, otherwise looked up online). For the Discord status, which does not accept images from your computer, the cover can be looked up on iTunes (artist and title sent to Apple): can be turned off.
- Playlists menu: two separate tabs, “Deezer” and “Local files”.
- Audio library shared between the voice bot and “Local files”: your folders are added only once (the bot's are picked up automatically).
- **Discord voice bot**: setup (bot and account) moves into the setup guide; “Refresh servers” sits in the server/channel step; “Playlists” button; the bot's player also shows on the dashboard.
- **Discord voice bot**: much gentler volume (quadratic curve and lower gain: about 10 dB less at 100 %, 22 dB at 50 %).

## 1.14.1
- Discord voice bot: the “Sign in with Discord” button opened File Explorer instead of the browser (the authorization link is long). Links now open through the Windows method meant for links, Spotify sign-in included.

## 1.14.0
- **Discord voice bot** (new tab): the bot joins a voice channel on your server and plays **your own audio files** (mp3, flac, ogg, wav, m4a, aac), with play, pause, resume, previous / next track, stop, volume, shuffle and repeat. It never streams Deezer, Spotify or YouTube (their terms of use forbid it).
- The bot runs inside the app, with no server to host: you create your own Discord application, paste the bot token (encrypted on the computer with Windows, never written in the settings or the log) and the Client ID. A step-by-step guide is on the page.
- Discord account sign-in through OAuth2 (PKCE, no secret, only the “identify” and “guilds” permissions): the app only offers servers where you are a member **and** the bot is present, then the voice channels where the bot really has the rights (view, connect, speak), with the reason when it does not.
- Playlists: folders (subfolders included) and single files, added by path or drag and drop. Deleted or unreadable files are skipped, and playback stops with a message if the whole queue fails.
- Edge cases handled: bot removed from the channel, deleted channel, lost voice connection (automatic reconnection then a clean stop), bot stopped, refused token, leaving the channel after a period without playback (adjustable).

## 1.13.0
- Listen with friends: your own line in the participants list showed the old title (the relay does not send you your own updates). It now updates right away.
- "Everyone" mode: when the track changes, a friend's player takes a while to load the new one. Meanwhile the old track still playing is no longer taken for an action of theirs, so it is no longer republished (the old track no longer comes back in a loop). Not tried with real players: please confirm.
- **Setup guide**: after the first setup, the tab shows a menu where you pick the step to review (extension, connection, Discord, Minecraft mod, Stream Deck, troubleshooting) instead of redoing the wizard. Each card shows whether the step is done. The first-run wizard remains available at the bottom of the menu.
- The emojis and symbols of the interface (✔, ⚠, ▶, ⏸, ★, 🌐, ♪, button arrows) are replaced by real icons from the open source **Papicons** set (Association Papillon, MIT license).

## 1.12.3
- English: the **keyboard shortcuts** page (groups, actions, error messages) and the **Help and feedback** section (field hints such as "What you think of Music Compagnon…", etc.) are now translated.
- English **log**: log lines (Log tab, copy, console) follow the app language and switch automatically, including lines already written. Reports sent to the developer stay in French.
- Android 0.6.2: turning the status on from the **tile** now re-reads the playback sessions several times (1 to 20 s) and re-enables the notification-access service if it is not bound, so the music already playing is seen right away instead of waiting for you to open the app. Not tried on a phone: please confirm (otherwise send me the "Diagnostic" line shown in the app).

## 1.12.2
- Discord, YouTube at ×2 (or any other speed): the progress bar now shows the **real** position and duration (no longer compressed), and the position is re-sent to Discord every 4.1 s (Discord's limit) to stay reasonably accurate; jumps of a few seconds between two updates are normal.
- Discord, fast forward / rewind (YouTube's ← → keys, clicking the bar): jumps of 2 s or more are now detected (before: more than 5 s, so the 5 s arrow keys went unnoticed) and sent without waiting for the usual 3.5 s spacing, within Discord's limit of 5 updates per 20 s.
- Android 0.6.1: turning the status on from the **tile** now starts it right away (an invisible activity gives the Discord SDK the Activity it requires, instead of waiting for you to open the app); turning it off from the tile now really **removes** the status from Discord (the removal request was not sent before the SDK stopped). Not tried on a phone: please confirm.

## 1.12.1
- Deezer, personal MP3s (added by hand to a playlist, e.g. downloaded from YouTube): Deezer does not update its Media Session for them, so the app showed the **previous** track's title, artist and cover. Title, artist and album are now read from Deezer's player (file tags), with no stale cover. No Deezer link or search is generated for these files any more (it would lead to another track); they are not shared in "Listen with friends", since friends cannot open them.
- The extension is now 1.14.1: reload it after updating.

## 1.12.0
- "Listen with friends": the host can **hand the host role over** to a participant who is present ("Make host" button next to each person). The relay checks that the host is the one asking and that the person is online; it must be redeployed to support it.
- YouTube, sync: during an **ad**, the app no longer publishes "position 0" (which sent every friend back to the start of the video) and no longer reopens the video for a friend who sees an ad. It does nothing until the ad ends.
- YouTube, display: the title and channel now come from the page's player, which is always up to date, instead of the Media Session, which briefly keeps the previous video's title with the new thumbnail (YouTube Music unchanged).
- Deezer, MP3 files: when Deezer does not fill in the title on the page, it is read from its player (title, artist, album from the file's tags).
- Launching Music Compagnon while it is already open brings it to the front again, even when minimized or hidden in the notification area (the request used to wait for the interface, which does not run while the window is minimized).
- Extension popup: version, app status and last command received; for each platform, title, artist, position, volume, number of tabs and script version. Clickable: a platform to go to its tab (or open its site), "Refresh tab", the "Application" row to reconnect, the session code to copy it. The extension is now 1.14.0: reload it after updating. The "old script" warning was wrongly shown since 1.9: fixed.

## 1.11.1
- "Listen with friends": you can change platform (Deezer, Spotify, YouTube, Twitch) during a session, without leaving or recreating the room. Other participants see the change immediately. The relay must be up to date to forward it.

## 1.11.0
- "Listen with friends": new **Who controls playback** choice — "Host only" (as before) or "Everyone": every participant can then pause, resume, seek or change track for everybody. The mode is chosen when the session is created and the host can change it at any time; it is shown on the dashboard and on the page. A person's action is never echoed back to them.
- YouTube: a video you are already watching is no longer replaced by the session's one (the track to open is shown instead); the session's video only replaces a YouTube tab left on the **home page**.
- Fix: the session's video no longer opens **twice** when no YouTube tab is open.
- Extension: the extension popup now shows a group-listening tracker (state, code, mode, participants and what they listen to). The extension is now 1.13.0: reload it after updating.

## 1.10.0
- "Listen with friends": the host's track is now also started automatically on **YouTube** (the video opens at the right second, in your open YouTube tab or in a new one) and on **Spotify** (through your linked Spotify account, Premium required: "Official Spotify" setting). Without a linked Spotify account, or if you are not on the host's platform, an "Open on my platform" button opens the track page or a search; once you start the track, play / pause and position sync.
- Track identifiers received from others are checked per platform (11 characters for YouTube, 22 for Spotify, digits for Deezer) before use; the browser only opens https addresses of Deezer, Spotify and YouTube.
- OBS overlay: every setting (cover, lyrics, bar, cover color or fixed color, size, background opacity, position, always visible) is now set in the app, "Features" page, and applies immediately in OBS, without editing the address or reloading the source. The old options in the address still work and take priority.
- Extension: new "open a track" command (YouTube). The extension is now 1.12.0: reload it after updating.

## 1.9.0
- New: "Listen with friends". A button under "Now playing" on the dashboard (and a menu entry) opens a page to create a session and get an 8-character invitation code, or join a friend's by entering their code.
- First use: pick a nickname (2 to 24 characters), kept for later sessions; choose your music platform (Deezer, Spotify, YouTube, Twitch).
- The host starts, the others follow: the track starts automatically if you and the host are both on Deezer; pause / play and position sync on any platform when the track is the same; otherwise the app shows you the track to start yourself. "Follow the host automatically" can be unticked at any time.
- Live on the dashboard: connection state (connected, reconnecting…, disconnected), nicknames present (host, offline), number of participants, what everyone is listening to, session age and expiry, joins and leaves.
- Reliability: automatic reconnection after a drop (the seat is kept for 45 s), one device per participant, host replaced automatically if they leave, the host can remove someone, session expires after 2 h of inactivity.
- Security: codes drawn randomly by the system, wrong attempts limited per IP address, all received data re-validated (nicknames, tracks, sizes), encrypted connection (wss://) required outside the local network, secret token never shared.
- The relay server provided must be hosted (the `relay` folder, Docker image and `relay/DEPLOY.md` guide, free with no credit card on Render thanks to the `render.yaml` file) and its address pasted in the app.
- If the relay is hosted for free and asleep, the app waits up to 2 minutes while it wakes up instead of showing an error; new `RELAY_PROXY_HOPS` setting to read the right IP address behind a proxy.
- The project's public relay is preset: nothing to enter to play with friends (the address can be changed under "Relay server").

## 1.8.2
- Deezer commands (volume especially): volume orders now have their own queue and only the latest one counts, instead of each waiting for the previous one behind play / next; the check is faster.
- Volume hotkeys: quick presses add up, instead of all starting from the displayed volume (refreshed about once a second).
- Extension: if the browser has just woken the extension, the command retries briefly instead of failing at once ("no Deezer tab"). The extension is now 1.11.1: reload it after updating.
- Visualizer: the "dots" style is removed (settings that used it switch to "bars").
- Overlay: new "Over the lyrics" checkbox to draw the visualizer behind the lyric line instead of above it.
- Listening history: "Erase history" now asks for confirmation first, in red.
- Lyrics timing: 0.10 s steps instead of 0.25 s.

## 1.8.1
- Audio visualizer: five styles to choose from (bars, mirror, curve, dots, segments), identical in the overlay and the taskbar. Turn it on in settings or from the notification icon menu; no sound is recorded or sent anywhere.
- Taskbar: the visualizer now sits in its own strip to the right of the playback buttons (the panel gets wider) instead of running behind the text.
- Overlay: the visualizer stops above the lyrics strip and no longer covers it.
- Overlay: a lyric line that is too long now scrolls gently left then right, pausing briefly at each end; a short line stays centered.
- Lyrics: when several versions exist (original, romanized, translated…), "Other version" opens a menu listing every version found with a preview, instead of cycling through them one by one. Your choice is remembered per track.
- Lyrics: manual per-track timing adjustment (− and + buttons, 0.25 s steps, click the value to reset), saved for next time.
- Lyrics sync: support for the LRC [offset:] tag, mm:ss:cc timestamps and word-by-word <mm:ss.xx> tags; search results are ranked by how close their duration is to the track's.
- Discord: the "Listen on…" button and its setting are removed.
- Discord lyrics in the status: updates are now evenly spaced (4.1 s) to stay under Discord's limit instead of sending a burst and then stalling. New option "Also show the next lyric line" (line ⏵ next) shows more text with the same number of updates.
- Listening history: the list refreshes as soon as you open the menu, no restart needed.
- Listening history: new platform filter (All, Deezer, Spotify, YouTube…) with track counts; statistics follow the filter, each recent track shows its platform, and the CSV export has a "platform" column.
- "Release notes" now opens a page listing the detailed changes of every version, starting from this one, instead of showing the banner again.

## 1.8.0
- Lyrics: "Big lyrics" window and a blurred cover background.
- App and installer in English: pick the language on the wizard's first screen, in Settings → Language and in the installer.
- Crash report, Diagnostic card, "What's new" banner and a logo in the README.
- App appearance: solid color, gradient or cover color.
- Romanized lyrics take priority for Japanese; translations in another script are ignored.
- Installer: repair, update and uninstall, Desktop shortcut and Windows startup ticked by default; tested on a real Windows on every build. SignPath is removed.
- Android 0.6.0: automatic updates (detected on GitHub, download checked by hash, one-tap install), battery saver (notification and service only while Deezer or Spotify is playing) and English UI when the phone is in English.
