# ex/cloud — lightweight SoundCloud player

A native desktop SoundCloud client for Windows written in Rust. No Electron, no embedded
browser: a single ~12.8 MB executable, GPU-rendered UI, HLS streaming, a live frequency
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
| Distribution | one 12.8 MB exe | browser + account session |

\* Measured on the same machine (20 logical cores, Windows 11). The browser always needed
DNS workarounds on this network to reach SoundCloud at all, while ex/cloud resolves through
DNS-over-HTTPS itself. Details in [Performance](#performance).

## Screenshots

| Sign-in | Search & playback |
|---|---|
| ![Connect screen](docs/login.png) | ![Search results with a track playing](docs/search-playing.png) |

Live 72-band spectrum driven by the audio engine:

![Frequency spectrum](docs/spectrum.png)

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
- Onest variable font (full Cyrillic), Russian interface.
- Portable installer: one command puts the exe, config, cache and logs into a single
  dated folder and creates a Desktop shortcut.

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

Binary size: 12,839,424 bytes (12.8 MB), including the font, icons and the full audio stack.

## Install

Download the release archive and unpack it anywhere:

1. Run `Install.cmd` (or `excloud.exe --install`).
2. The app copies itself to `%LOCALAPPDATA%\excloud\<YYYY-MM-DD>\` with `data`, `config`
   and `cache` subfolders, drops a `portable.flag` marker so all paths stay inside that
   folder, and creates a Desktop shortcut named **excloud — SoundCloud player**.
3. Launch from the shortcut. Configuration, caches and logs live next to the exe; delete
   the dated folder to remove all traces.

You can also run `excloud.exe` directly without installing (standard per-user AppData
paths are used in that case).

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
