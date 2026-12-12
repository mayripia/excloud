# ex/cloud — lightweight SoundCloud player

A native desktop SoundCloud client for Windows written in Rust. No Electron, no embedded
browser: a single ~12.9 MB executable, GPU-rendered UI, HLS streaming, a live frequency
spectrum and a quiet footprint.

![ex/cloud home screen with the live spectrum](docs/home.png)

## Why another client?

The SoundCloud web player runs inside a browser tab that easily takes 0.9–1 GB of RAM.
ex/cloud is a native window built on [egui](https://github.com/emilk/egui) + OpenGL:
the whole application, decoder and UI included, stays around 180 MB while playing.
The UI follows an Apple-like light style — rounded shell, hairline borders, soft shadows,
blue accent — and scales cleanly on high-DPI screens.

| | ex/cloud | SoundCloud in Edge |
|---|---|---|
| Memory while listening | ~183 MB | ~962 MB (home page, 18 processes)* |
| CPU while listening | ~1.3 % of 20 logical cores | web player asked for sign-in, not measurable anonymously* |
| CPU idle | ~0.1 % | ~0.8 % (home page) |
| Startup (warm) | ~293 ms | ~1.4 s to first paint (title), full app later |
| Distribution | one 12.9 MB exe | browser + account session |

\* Measured on the same machine (20 logical cores, Windows 11). The browser always needed
DNS workarounds on this network to reach SoundCloud at all, while ex/cloud resolves through
DNS-over-HTTPS itself. Details in [Performance](#performance).

## Screenshots

| Sign-in | Search & playback |
|---|---|
| ![Connect screen](docs/login.png) | ![Search results with a track playing](docs/search-playing.png) |

## Features

### Playback
- SoundCloud HLS streams decoded natively (AAC/MP3) through `cpal` + `symphonia`,
  resampled with `rubato`.
- Segment cache with configurable size (default 1 GB) and buffering that starts after
  the first segments, so playback begins quickly on slow connections.
- Queue with shuffle and repeat, previous/next, seek and volume.
- Resumes the last track and position on the next launch.
- Global hotkeys: `Ctrl+Alt+D` stop, `Ctrl+Alt+S` next (configurable in settings).
- Live 72-band frequency spectrum on the Home screen, computed with Goertzel filters
  from the actual output samples.

### Catalog
- Home feed, search across tracks/artists/playlists, likes and playlists of the account,
  artist pages and profile.
- Works without an account for Home, Search and playback; Feed/Likes/Playlists light up
  after sign-in.
- In-app queue of up to 50 tracks built from any list or search result.

### Account & network
- Session is token-based: paste `oauth_token` and `oauth_refresh_token` copied from the
  SoundCloud web session (DevTools → Application → Cookies). The password is never
  handled by the app.
- Refresh tokens rotate; the rotated pair is persisted immediately in Windows Credential
  Manager (service `SoundCloudLite`) and access tokens are refreshed automatically before
  expiry.
- DNS-over-HTTPS by default (Cloudflare 1.1.1.1), optional system DNS, IPv4 preference
  and SOCKS5 proxy support for networks where SoundCloud is filtered.
- Tokens are never written to logs.

### Desktop integration
- Frameless transparent window with a custom rounded shell and traffic-light buttons.
- Discord Rich Presence: current track and artist.
- Onest variable font (full Cyrillic). Interface in English and Russian, with an **Auto**
  mode that follows the Windows display language and falls back to English for every
  locale outside the Russian-speaking group.
- Single-window setup: copies the app, config, cache and logs into one dated folder and
  creates a Desktop shortcut just called **excloud**.

## Performance

Method: release build (`lto = "fat"`, `opt-level = 3`, stripped), Windows 11, 20 logical
cores. CPU sampled from process counters over 20-second windows; memory is the working set;
startup is time from process launch to a responsive window (warm page cache).

| Scenario | CPU (share of all cores) | Working set |
|---|---|---|
| ex/cloud, paused | 0.11 % | 183.7 MB |
| ex/cloud, playing + live spectrum | 1.32 % (peak 1.56 %) | 183.5 MB |
| ex/cloud, warm start | — | ~164 MB at launch |
| Edge, SoundCloud home page | 0.84 % (18 processes) | 962.4 MB |
| Edge, SoundCloud track page behind sign-in modal | 0.27 % (10 processes) | 796.6 MB |

Browser notes: pressing Play on soundcloud.com opened the "Create an account or sign in"
dialog, so a browser *playback* CPU figure could not be collected without an account.
The machine also cannot resolve `soundcloud.com` correctly through system DNS; Edge had to
be started with explicit host mapping to CloudFront addresses, whereas ex/cloud performs
its own DoH lookups. Treat the table as an order-of-magnitude comparison, not a benchmark
suite.

Binary size: 12,913,664 bytes (12.9 MB), including the font, icons and the full audio stack.

### Against other open-source SoundCloud clients

Where maintainers publish their own numbers, here is how they compare on the same kind of
workload (a track playing). Figures marked *published* come from the linked project's
README, not from this machine — methodologies differ, so read the deltas as orders of
magnitude.

| Client | Stack | Memory while playing | CPU | Download |
|---|---|---|---|---|
| **ex/cloud** (measured above) | Rust + egui/OpenGL | 183.5 MB | 1.32 % | 12.9 MB exe |
| [MotlySCL](https://github.com/motly-suana/MotlySCL) v1.8.3 (published) | Rust, no Electron | 34.9 MB window open; 3.9 MB minimized to tray | ~0 % | 11.1 MiB exe / 5.4 MiB installer |
| WebView2 SoundCloud client (published in the MotlySCL README) | WebView2 | 246+ MB (renderer only) | — | — |
| SoundCloud web player in a browser tab (published in the MotlySCL README) | Chromium | 286 MB | — | — |
| SoundCloud in Edge (measured above) | Chromium, full browser | 962.4 MB, 18 processes | 0.84 % idle | — |
| [Soundnode](https://github.com/Soundnode/soundnode-app) | Electron + Node + Angular | no published figures; ships a full Chromium runtime | — | — |

Percentage comparison, relative to **ex/cloud at 183.5 MB while playing**:

- **−81 % RAM** vs SoundCloud in Edge (962.4 → 183.5 MB) and **−77 %** vs the Edge track
  page (796.6 MB).
- **−36 % RAM** vs the published browser-tab figure of 286 MB, and **−25 %** vs a
  WebView2 renderer alone (246 MB).
- **+426 % (5.3×) more RAM** than MotlySCL's 34.9 MB open window (MotlySCL uses 81 % less
  than ex/cloud). That is the cost of the GPU-rendered artwork, rounded shell and live
  72-band spectrum; on a 16 GB machine both native clients are far below the browser.
- **−87 % idle CPU** vs Edge on the SoundCloud home page (0.11 % vs 0.84 %).
- **−78 % time to first paint** on a warm start (~0.29 s vs ~1.36 s for Edge to show a
  title/first UI).
- **+11 % binary size** vs MotlySCL's 11.1 MiB exe (12.9 MB vs 11.6 MB), and roughly 2.3×
  the size of its 5.4 MiB compressed installer (ex/cloud ships as one uncompressed
  executable).

Both native clients land in the tens-to-low-hundreds of megabytes, while any
browser-based client — including Electron wrappers like Soundnode — pays for a Chromium
process tree before it plays a single sample.

## Install

Download **excloud-setup.exe** from the [latest release](https://github.com/mayripia/excloud/releases/latest)
and run it. No archive to unpack, no command prompt:

1. A small native setup window shows where the app will live and offers **Install**.
2. The app copies itself to `%LOCALAPPDATA%\excloud\<YYYY-MM-DD>\` with `data`, `config`
   and `cache` subfolders, drops a `portable.flag` marker so all paths stay inside that
   folder, and creates a Desktop shortcut named simply **excloud** with the app icon.
3. **Open excloud** launches the installed copy right away; **Close** finishes setup.
4. To remove every trace later, delete the dated folder and the shortcut.

The same executable can also be run directly without installing (standard per-user
AppData paths are used in that case), and `excloud.exe --install` performs the same
portable install from a terminal.

Requirements: Windows 10/11 x64.

## Build from source

```bash
cargo build --release
```

The result is `target/release/scplayer.exe`. To embed the multi-size Windows icon into a
release build:

```powershell
powershell -File scripts/embed-icon.ps1 -Exe target/release/scplayer.exe
```

Run in development with `cargo run`. `--selftest` runs a headless network/playback smoke
test.

## Architecture

```
src/
  main.rs           entry point, window setup, --install handler
  install.rs        portable install + Desktop shortcut
  app.rs            application state, screens
  api/              SoundCloud API client, OAuth session, models, endpoints
  audio/            HLS downloader, segment cache, symphonia decode, cpal output, queue
  net/              DoH resolver, HTTP client with proxy support
  ui/               egui shell, theme (Onest), sidebar, player bar, views
    views/          feed, home, search, likes, playlists, profile, settings, connect
  browser_cookies.rs cookie string parsing helpers
  config.rs         settings, portable/AppData path discovery
  i18n.rs           English/Russian strings, Auto mode by system language
  secrets.rs        Windows Credential Manager storage
  discord.rs        Discord Rich Presence
  win/              frameless window, DWM hairline removal, hotkeys
```

Data flow: UI sends commands to a Tokio runtime; the API client resolves stream URLs
(unauthenticated fallback for anonymous playback), the audio thread downloads HLS
segments, decodes with symphonia and feeds cpal. The spectrum taps the same sample
buffer that goes to the speakers, so the bars match what you hear.

## Limitations

- Windows only.
- Unofficial client; not affiliated with SoundCloud. Use it with your own account and
  respect SoundCloud's terms.
- The web session tokens are short-lived by design; the app refreshes them automatically,
  but if SoundCloud revokes the session you will need to paste fresh tokens.
- Browser-based sign-in flows (Google/Facebook/Apple) are not implemented — the app links
  out to SoundCloud and accepts the resulting token pair.
- The project targets the public SoundCloud API behavior at the time of writing; endpoints
  may change without notice.

## License

MIT — see [LICENSE](LICENSE).
