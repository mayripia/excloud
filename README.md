# ex/cloud — lightweight SoundCloud player

A native desktop SoundCloud client for Windows written in Rust. No Electron, no embedded
browser: a single ~13 MB executable, GPU-rendered UI, HLS streaming, a live frequency
spectrum and a quiet footprint.

![ex/cloud home screen with the live spectrum](docs/home.png)

## Why another client?

ex/cloud is a native window built on [egui](https://github.com/emilk/egui) + OpenGL.
There is no Electron and no embedded browser: a single executable contains the whole
application, decoder and UI, and stays around 180 MB while playing. The UI follows an
Apple-like light style — rounded shell, hairline borders, soft shadows, blue accent — and
scales cleanly on high-DPI screens.

## Screenshots

<table>
<tr>
<th align="center">Sign-in</th>
<th align="center">Search &amp; playback</th>
</tr>
<tr>
<td><img src="docs/login.png" width="470" alt="Connect screen"></td>
<td><img src="docs/search-playing.png" width="470" alt="Search results with a track playing"></td>
</tr>
</table>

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
- Session is token-based: paste the SoundCloud cookies, the DevTools JSON export or just the
  `oauth_token` / `oauth_refresh_token` values — the app extracts both tokens from whatever
  you paste, in either field. `oauth_refresh_token` is optional: without it, sign-in keeps
  working until `oauth_token` expires. The password is never handled by the app.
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
- Uninstaller in the app folder and in Windows Settings → Installed apps. It removes the
  executable, cache and shortcuts; `config` and `data` stay, so settings and the session
  survive a reinstall.

## Performance

Method: release build (`lto = "fat"`, `opt-level = 3`, stripped), Windows 11, 20 logical
cores. CPU sampled from process counters over 20-second windows; memory is the working set;
startup is time from process launch to a responsive window (warm page cache).

| Scenario | CPU (share of all cores) | Working set |
|---|---|---|
| ex/cloud, paused | 0.11 % | 183.7 MB |
| ex/cloud, playing + live spectrum | 1.32 % (peak 1.56 %) | 183.5 MB |
| ex/cloud, warm start | — | ~164 MB at launch |

Warm start takes ~293 ms from launch to a responsive window. Binary size: 12.96 MB,
including the font, icons and the full audio stack.

## Install

Download **excloud-setup.exe** from the [latest release](https://github.com/mayripia/excloud/releases/latest)
and run it. No archive to unpack, no command prompt:

1. A small native setup window shows where the app will live and offers **Install**.
2. The app copies itself to `%LOCALAPPDATA%\excloud\<YYYY-MM-DD>\` with `data`, `config`
   and `cache` subfolders, drops a `portable.flag` marker so all paths stay inside that
   folder, and creates a Desktop shortcut named simply **excloud** with the app icon.
3. **Open excloud** launches the installed copy right away; **Close** finishes setup.

The dated folder contains `uninstall.exe` (a hard link to the app, so it costs no extra
space) and the app is listed in Windows Settings → Installed apps as **ex/cloud**.
Uninstalling from there or from the folder removes the executable, the cache, the logs
and the shortcuts, but keeps `config` and `data`; delete the dated folder by hand if you
also want the settings gone.

The same executable can also be run directly without installing (standard per-user
AppData paths are used in that case), `excloud.exe --install` performs the same portable
install from a terminal, and `uninstall.exe --yes` runs the uninstaller without showing
a window.

## System requirements

- **Windows 10 or Windows 11, 64-bit (x64).** Regular consumer and business editions —
  Home, Pro, Enterprise, Education — are all supported; no special build, Insider
  channel, extra runtime (WebView2, .NET, Visual C++ redistributable) or administrator
  rights are needed. Install, settings and uninstall all stay per-user.
- The download is a single x64 executable. There is no 32-bit or native ARM64 build;
  Windows 10 on ARM is not supported, while Windows 11 on ARM can run the x64 build
  through Microsoft's x64 emulation.
- The UI is GPU-rendered through OpenGL 3.3, so it needs a current graphics driver.
  Every GPU that has Windows 10/11 drivers — Intel HD/UHD, AMD, NVIDIA — qualifies.
  Windows 7 and 8.1 are not supported: the Rust 2024 toolchain and egui that the app is
  built on require Windows 10 or newer, and no Windows 11-only API is used.
- Tested on Windows 11 (build 10.0.26300), which is what the performance numbers above
  were measured on.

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

- Windows only: Windows 10/11 x64, see [System requirements](#system-requirements).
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
