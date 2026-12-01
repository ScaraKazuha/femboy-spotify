# ♡ femboy spotify ♡

A cute, pastel-pink Spotify client written in Rust. ✧

![femboy spotify](docs/screenshot.png)

| | |
|---|---|
| ![Femboy Workspace: looks and palettes](docs/shots/workspace.jpg) Femboy Workspace ♡ (the settings) | ![the dark look](docs/shots/dark.jpg) the dark look |
| ![a playlist](docs/shots/playlist.jpg) a playlist | ![the full view](docs/shots/full-view.jpg) the full view (`F11`) |
| ![lyrics](docs/shots/lyrics.jpg) lyrics | ![the Spotify look](docs/shots/spotify-look.jpg) Spotify (for normies) |

*(screenshots from demo mode: with your account you see your real playlists and album covers)*

## Features

- **built-in player**: music plays right in the app, no official Spotify app needed
  (one sign-in for everything)
- also a **Spotify Connect remote**: play on your phone, speaker or any device with the
  Spotify app (switch devices from the devices button)
- home screen with a big custom banner, shortcut tiles, and Spotify's own mixes
  (Daily Mixes, Release Radar, your top mixes...)
- **DJ X**: press the headphones buddy to start Spotify DJ, press again to switch it up
- liked songs, playlists, recently played, search
- now-playing panel with big cover art and **time-synced lyrics** (click a line to jump to it)
- queue, shuffle, repeat (all / one), seek, volume, add to liked songs
- custom banner: click ✎ on the banner (or the cat in the sidebar) to set your own picture and title
- frameless pastel window, keyboard shortcuts, and previous / play / next on the window's preview in the taskbar
- **three languages**: English, Russian and Hebrew, changed with the globe in the top bar (in Hebrew the whole
  window is mirrored, the way its readers expect; names of songs and playlists are never translated)
- light on your computer: the cute animations run at 15-30 frames a second instead of the
  screen's refresh rate (idle CPU went from ~60 % of a core to under 10 %), and the hidden
  player runs in its own low-memory WebView without the graphics card (~860 MB with music playing)
- themes: light and dark (or follow Windows), and **Spotify (for normies)**: Spotify's own black and
  green look with its own Spotify-style icons (drawn for this app) and no ears, the custom banner still yours.
  The moon / sun button in the top bar
- bonus: a terminal version (`femboy-spotify-tui`) for terminal lovers

### Femboy Workspace ♡

The settings page (the little one with the pencil in the sidebar; "Customize" in the Spotify look).
Everything on it is a switch: what is off costs nothing.

- **themes**: pastel palettes (Skobeloff repaints the drawn icons too), a colour editor, `color.ini` palettes in and out, the accent colour
  can follow the cover that plays
- **snippets and your own CSS** (checked before it is used: nothing in it can load from the internet),
  **backup, restore and reset**, a safe mode (`Ctrl+Shift+U`) if a tweak breaks the look
- **layout**: which buttons the sidebar has and in which order, pinned playlists, what the home page shows.
  The line between the buttons and the playlists is a slider: drag it up for more playlists
- **keyboard**: every shortcut can be changed (`?` shows them all), a command palette (`Ctrl+K`),
  hint keys (`F`) to click anything without the mouse
- **playback extras**: skip explicit songs or podcast episodes, a trash bin for songs and artists you never
  want to hear, Shuffle+, an A-B loop, bookmarks (pages, songs, moments in a song), shy mode
  (nothing is remembered), a now-playing file for OBS, a sleep timer, a Discord status ("Listening to Femboy Spotify"
  with the song and its cover), global hotkeys that work while a game
  or another program is in front (`Ctrl+Alt+Space` or `Ctrl+Alt+P`, `Ctrl+Alt+←` / `→`, `Ctrl+Alt+↑` / `↓`, `Ctrl+Alt+L`; yours to change on the Shortcuts tab)
- **Lyrics Plus**: letter size, centred lines, a delay per song, copy, lyrics from LRCLIB when Spotify has none,
  pretty lyrics, Latin letters under Korean and Japanese lines
- **big views**: a full view of what plays (`F11`), the window as a mini player (`Ctrl+M`) or as a strip of lyrics
  that stays on top
- **playlist and queue tools**: copy a playlist, save any page as a playlist, remove duplicates, play next,
  take songs out of the queue, select several songs at once, sort by popularity, year, your plays or your rating
- **stats** counted on your computer (top songs and artists, when you listen), **song info**, **heart ratings**,
  a **New releases** page from the artists you follow, optional scrobbling to ListenBrainz
- the headphones buddy dances while music plays, talks while DJ X is on air, blinks, yawns and falls asleep;
  an optional cursor pet

## Requirements

- **Spotify Premium** account
- [Rust](https://rustup.rs) 1.85+ to build from source
- Windows 10/11 (uses WebView2, already installed on Windows 11)
- Linux: `sudo apt install libwebkit2gtk-4.1-dev libasound2-dev pkg-config build-essential`

## Install & run

**Windows:** download **Femboy.Spotify_x.y.z_x64-setup.exe** from the
[latest release](https://github.com/ScaraKazuha/femboy-spotify/releases/latest) and run it.
The app updates itself after that (watch the bell in the top bar).

From source:

```sh
git clone https://github.com/ScaraKazuha/femboy-spotify
cd femboy-spotify
rustup target add wasm32-unknown-unknown   # the interface is Rust compiled to WebAssembly
cargo install trunk tauri-cli --locked
cargo tauri dev        # or: cargo tauri build (makes the installer)
```

On first launch, click **sign in with Spotify**. A Spotify sign-in window opens inside the app.
After that, your login is saved (in your OS cache dir, `femboy-spotify/`), so next time the app starts right away.
To log out, click the ribbon 🎀 at the bottom of the sidebar.

### How does it play music?

Spotify currently refuses to give audio decryption keys to [librespot](https://github.com/librespot-org/librespot)
(the open-source library every third-party client uses, see
[librespot#1649](https://github.com/librespot-org/librespot/issues/1649)).
So the app carries Spotify's own web player in a hidden window (WebView2 has Edge's DRM built in).
It shows up as a Spotify Connect device, and the app controls it, or any of your other devices,
like the official "devices" menu does. One sign-in covers both the app and the player.
The terminal version still tries local playback with librespot and is affected by that issue.

No developer account or Client ID is needed: your profile, playlists, liked songs,
search and lyrics come from the same internal Spotify services the official app uses
(through librespot), not from the rate-limited public Web API.
"Recently played" is the history of what you played in femboy spotify.

Terminal version:

```sh
cargo run --release --bin femboy-spotify-tui
```

## Keys

| key | action |
|---|---|
| `space` | play / pause |
| `←` / `→` | seek 10 s |
| `↑` / `↓` | volume |
| `n` / `p` | next / previous |
| `/` or `ctrl+L` | search |
| `alt+←` / `alt+→` | back / forward |
| `F11` | full view (what plays, over the whole window) |
| `ctrl+M` | mini player (a small strip that stays on top) |

## Hacking on the UI

The interface is written in Rust too: [`ui/`](ui) is a small crate compiled to WebAssembly
(wasm-bindgen + web-sys) that runs in the app's WebView, with `index.html` and `style.css` around it.
Run `trunk serve` in `ui/` and open http://127.0.0.1:8080 to get **demo mode** with fake data,
no Spotify login needed (`?shot` starts a song, `?theme=dark`, `?update`, `?noplayer`, `?songs=2000` for a long library).

- `ui/src/app.rs` what the interface does (pages, playback, devices, playlists, lyrics...)
- `ui/src/views.rs` the HTML of each page, `ui/src/menu.rs` the pop-up menus, `ui/src/events.rs` the buttons
- `ui/src/lang.rs` the languages: the pages are written in English, and this shows them in Russian or Hebrew from the
  tables in `ui/src/words/` (one row per text: English, Russian, Hebrew). A new text gets its row there; a spot that
  shows a song's or a playlist's name is listed in `SKIP` so it is never translated. `ui/rtl.css` is what Hebrew's
  mirrored layout needs on top of `style.css`. In demo mode `?lang=ru` / `?lang=he` picks the language and `?collect`
  gathers the texts that have no translation yet (`[...window.__missing]` in the console)
- `ui/src/customize.rs` the settings page ("Femboy Workspace", or "Customize" in the Spotify look), `ui/src/ext.rs` the built-in extensions (switches on that page) and the moments the app calls them, `ui/src/prefs.rs` where settings are kept
- `ui/src/keys.rs` the keyboard shortcuts (a row in `ACTIONS` per thing a key can do; keys are known by their place on the keyboard, so they work on every layout), the Shortcuts tab and the cheat sheet, `ui/src/palette.rs` the command palette (Ctrl+K), `ui/src/hints.rs` the hint keys (F)
- `ui/src/trash.rs` the trash bin (songs and artists that are skipped, and its page), `ui/src/bookmarks.rs` the bookmarks (pages, songs and moments in a song, and their page); the other playback extensions (Shuffle+, the A-B loop, shy mode, the now-playing file) are in `ext.rs`
- `ui/src/pages.rs` the pages parts of the app can add (a row in `PAGES` and an arm in `html`) and which buttons the sidebar shows, in which order
- `ui/src/theme.rs` the looks and the palettes (eight colours each; every colour variable of `style.css` is worked out of them, and color.ini files are read and written), `ui/src/color.rs` the colour sums
- `ui/src/snippets.rs` the snippets (small CSS tweaks behind switches) and custom CSS, `ui/src/css_safe.rs` the sieve every CSS the user writes goes through (nothing that could load from the internet gets past it), `ui/src/backup.rs` backup, restore and reset
- `ui/src/lyrics.rs` what the lyrics page adds: its settings (size, alignment, the song's colours), a delay per song, its row of tools, and Latin letters under Korean and Japanese lines; the page itself is in `views.rs`, and what moves on it with "pretty lyrics" in `motion.rs`
- `ui/src/fad.rs` the full view (what plays over the whole window, with a blurred cover behind it: an overlay of `index.html`, moved by `motion.rs` while it is open); the mini player and the pop-up lyrics strip are the same window made small (`set_window_mode` in `app.rs`, `[data-mode]` in `style.css`, `window_mode` in `src/main.rs`)
- `ui/src/stats.rs` what is counted on this computer: the play log (a file that only grows, read when the Stats page, "Song info" or the "Your plays" order asks for it), the Stats page, the "Song info" card, the heart ratings, and what is sent to ListenBrainz while that extension is on; `ui/src/releases.rs` the New releases page and the dot on its sidebar button
- `ui/src/motion.rs` everything that moves by itself (the buddy, the cat ears, the banner's stars; no animation loops in CSS), `ui/src/pet.rs` the cursor pet, `ui/src/icons.rs` the icons and the drop-in pictures: a PNG put into `ui/art/icons` under a name the code asks for is used from the next build on (`pause-big.png`, `pet.png`, or the frames of a little animation: `eq-1.png` to `eq-4.png`, `heart-pop-1.png` to `heart-pop-6.png`, `buddy-blink-1.png` to `buddy-blink-3.png`, and the buddy dancing, talking while DJ X is on air, yawning and sleeping: `buddy-dance-`, `buddy-talk-`, `buddy-yawn-`, `buddy-sleep-`)
- `ui/src/demo.rs` the pretend backend for demo mode

`cargo test` in `ui/` runs the tests of the parts that need no browser (the colour sums, the palettes, color.ini, the CSS sieve, reading a backup, the shortcut table, what the command palette finds, romanized lyrics, reading and adding up the play log).

The app's side lives in `src/`: `auth.rs` (login), `api.rs` (Spotify's internal services + lyrics),
`lyrics_extra.rs` (lyrics from LRCLIB, asked only while that extension is on), `scrobble.rs` (finished songs sent to
ListenBrainz, only while that extension is on and a token is saved), `remote.rs` (Spotify Connect),
`main.rs` (Tauri commands, the built-in player window).

## По-русски

Милый пастельно-розовый клиент Spotify на Rust: обложки, тексты песен, очередь, свой баннер.
Нужен Spotify Premium. Скачайте установщик из релизов (или соберите: `cargo tauri build`). При первом запуске нажмите
«sign in with Spotify», внутри приложения откроется вход в Spotify. Интерфейс тоже на Rust (WebAssembly).
Русский язык включается кнопкой-глобусом в верхней панели (там же иврит и английский).

## Disclaimer

This is an unofficial hobby project, not affiliated with or endorsed by Spotify.
It uses librespot, an open-source reverse-engineered client library; using third-party
clients may be against Spotify's Terms of Service. Use at your own risk.

## License

MIT
