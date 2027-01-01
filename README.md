# SingAlong

[![Build](https://github.com/Alexandre-Menigault/SingAlong/actions/workflows/release.yml/badge.svg?event=push)](https://github.com/Alexandre-Menigault/SingAlong/actions/workflows/release.yml)

A desktop audio player for Linux, written in Rust with [Slint](https://slint.dev).

Library cached in SQLite, gapless playback, playlists, synchronised lyrics (view, tap-sync editor, embedded in the file), cover art, media keys and KDE integration (MPRIS), English and French interface.

## Features

- **Library**: artist → album → track, cached with file paths so nothing is rediscovered at launch. Incremental rescan on startup; missing files are greyed out (never deleted) and come back when the file reappears.
- **Formats**: MP3, FLAC, Ogg Vorbis, AAC, ALAC, WAV and AIFF (see [Audio formats](#audio-formats)).
- **Playback**: gapless, seek, volume (mouse wheel, click the icon to mute), shuffle, repeat (off / one / all), play queue you can reorder by drag and drop.
- **Playlists**: create, rename, delete, add tracks, reorder by drag and drop. Double-click an album, artist or playlist to replace the queue with it.
- **Browsing**: sort by title, artist, album, track number or year; search tracks, albums and artists (case and accent insensitive); artist view as a cover grid, newest first.
- **Cover art**: embedded art or an image in the album folder (see [Folders and covers](#folders-and-covers)); thumbnails are cached.
- **Lyrics**: embedded lyrics (`USLT`, `LYRICS`, `©lyr`), line-synced when in LRC format; click a line to seek; detachable, full-screen window. Write and synchronise lyrics with the keyboard (tap-sync) and save them into the file, keeping other tags.
- **Online lyrics**: “Find online” searches [LRCLIB](https://lrclib.net), preferring synced lyrics of the right duration; preview, then save into the file. Nothing is sent until you press Search, and only the title and artist you see in the form.
- **Publish lyrics**: when LRCLIB has none for a track, publish the lyrics embedded in the file. Needs title, artist and album tags; you see what will be sent and confirm first. LRCLIB asks for a proof of work, computed in the background.
- **Search in lyrics**: the search field also finds a phrase (3 characters or more) in embedded lyrics and shows the matching line under the title.
- **Resume**: the queue, its order and the position in the track are saved while you listen; the next launch picks up there, paused.
- **Keyboard**: everything can be done without a mouse (see below).
- **Queue and selection**: select several tracks (Ctrl/Shift + click, Shift + ↑↓, Ctrl + A), then right-click to add them to the queue or to a playlist.
- **Favorites and history**: mark tracks with the heart (or `F`); sidebar lists for favorites, most played and recently played. A track counts as played once half of it (or 4 minutes) has been heard. Both are tied to the file path: a moved or renamed file loses them.
- **Folder watching**: source folders are watched while the app runs; added, changed or removed files are picked up a couple of seconds after the activity stops.
- **Volume normalization**: optional, per track or per album, from the ReplayGain tags already in your files (limited by the stored peak to avoid clipping). Files without tags play unchanged.
- **ReplayGain analysis**: from the settings (or `singalong-cli replaygain`), measures the tracks whose tags are missing or empty (ReplayGain 2.0, EBU R128, -18 LUFS, album gain included) and writes only the missing values into the files. Runs only when you ask, and can be stopped.
- **Colours from the cover**: the accent colour follows the artwork of the playing track; without a cover (or with a black-and-white one) it stays purple.
- **Mini player**: `Ctrl+M` swaps the window for a small player (`Esc` to come back). It asks to stay on top, which some Wayland compositors ignore.
- **Single instance**: launching SingAlong again brings the running window forward.
- **Desktop integration**: global media keys and KDE taskbar tooltip (cover + previous / pause / next) through MPRIS; works with `playerctl`.
- **Settings**: language (Automatic / English / Français), stored in the preferences file.

Not supported yet: editing other tags, `SYLT` lyrics in MP3, sidecar `.lrc` files, word-by-word LRC.

## Install

### Prebuilt (GitHub Releases)

Download `SingAlong-<version>-x86_64.AppImage` (or the `singalong-ui-linux-x86_64` binary) from the [Releases](../../releases) page:

    chmod +x SingAlong-*-x86_64.AppImage && ./SingAlong-*-x86_64.AppImage
    packaging/integrate-appimage.sh SingAlong-*-x86_64.AppImage    # optional: menu entry and icon

The AppImage uses the system's glibc, audio (ALSA/PipeWire), fonts and graphics drivers. It needs FUSE 2 (`sudo pacman -S fuse2`), or run it with `--appimage-extract-and-run`.

### From source

Requires Rust ≥ 1.92 and a Vulkan driver (software rendering is used automatically if Vulkan is unavailable).

    # Arch / CachyOS
    sudo pacman -S --needed base-devel rustup alsa-lib pipewire-alsa fontconfig libxkbcommon wayland libx11 mesa vulkan-icd-loader
    rustup default stable

    cargo run -p singalong-ui --release     # run
    packaging/install.sh                  # install binary, .desktop file and icon

    # Debian / Ubuntu build dependencies
    sudo apt install pkg-config libasound2-dev libfontconfig1-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev

Build an AppImage yourself with `packaging/build-appimage.sh` (output in `dist/`).

## Usage

Add your music in **Source folders** (sidebar); it is scanned now and at every launch.

| | |
|---|---|
| Click an artist / album / playlist | Show it |
| Double-click one | Replace the queue and play |
| **Play** / **Shuffle** buttons | Play in order / start on a random track |
| Middle-click the duration | Toggle elapsed / remaining time |
| Right panel | Track info and play queue (drag ⋮⋮ to reorder) |

### Audio formats

| Format | Extensions |
|---|---|
| MP3 | `.mp3` |
| FLAC | `.flac` |
| Ogg Vorbis | `.ogg`, `.oga` |
| AAC (LC) | `.m4a`, `.aac` |
| Apple Lossless (ALAC) | `.m4a` |
| WAV | `.wav` |
| AIFF | `.aif`, `.aiff` |

Files with other extensions are ignored by the scan. Opus is not supported, including in an `.ogg` file.

### Folders and covers

No particular directory layout is required. Source folders are scanned recursively, and artists, albums and titles come from the **tags**, not from folder or file names:

- the artist grouping uses the album artist tag, else the artist tag;
- the album uses the album tag;
- a track without a title tag shows its file name.

One folder per album is still recommended, because that is where cover images are looked up:

    Music/
    └── Artist/
        └── Album/
            ├── cover.jpg
            ├── 01 First song.flac
            └── 02 Second song.flac

A cover image is a file named `cover`, `folder`, `front`, `albumart` or `album` (in that order of priority), with a `.jpg`, `.jpeg` or `.png` extension, in any letter case. It must sit in the same folder as the audio files: parent folders are not searched.

| | First choice | Otherwise |
|---|---|---|
| **Album** (album grid, album header) | Image in the folder of the album's first track | Art embedded in one of its first 3 tracks |
| **Track** (now playing, mini player, lyrics background, colours, MPRIS) | Art embedded in the file (front cover if there is one, else the first picture) | Image in the track's folder |

“First” follows disc number, then track number. For an album split into `CD1/`, `CD2/` subfolders, put the image in each of them: the album uses the one next to its first track, and each track without embedded art uses the one in its own folder.

### Keyboard

Press **F1** (or `?`) in the app for this list.

| Key | Action |
|---|---|
| Space · ← / → | Play / pause · seek 5 s |
| Ctrl + ← / → · Ctrl + ↑ / ↓ | Previous / next track · volume |
| M · S · R | Mute · shuffle · repeat |
| Ctrl + F or `/` | Search |
| Ctrl + L / I / O / , | Lyrics / right panel / source folders / settings |
| Ctrl + N · F5 · Ctrl + Q | New playlist · rescan · quit |
| Tab / Shift + Tab | Next / previous control |
| F6 | Library → track list → queue |
| Arrows · Enter · Shift + Enter | Move in a list or grid · open or play · play an artist, album or playlist |
| Alt + ↑ / ↓ | Reorder (playlist, queue) |
| + · Delete · F2 | Add to a playlist · remove · rename the playlist |

While typing in a field, keys keep their usual text meaning.

### Lyrics tap-sync

Open **Lyrics** → *Add* / *Edit*, paste the text (one line per sung line), then *Synchronise →*:

| Key | Action |
|---|---|
| ↓ | Place a marker on the current line, go to the next |
| ↑ | Remove the previous marker and go back to it |
| ← / → | Seek −3 s / +3 s |
| Space | Play / pause |

A tap offset (default −150 ms) compensates for reaction time. Lyrics are saved as LRC in the file's standard lyrics field once every line has a marker.

**Block tags** (as on Musixmatch) go on their own line: `#INTRO`, `#VERSE`, `#PRE-CHORUS`, `#CHORUS`, `#HOOK`, `#BRIDGE`, `#INSTRUMENTAL`, `#OUTRO`. Buttons in the text editor insert them above the cursor's line. The reader shows them as labels. Only `#INSTRUMENTAL` takes a time marker; the others are saved as untimed lines. Tags are left out of lyrics search and of what is published to LRCLIB (a timed `#INSTRUMENTAL` is sent as an empty timed line).

### Options

- `singalong-ui --db <file>`: use another library database.
- `SINGALONG_RENDERER=software`: force software rendering (default: Skia on Vulkan).

## Data

| | |
|---|---|
| Library and playlists | `~/.local/share/singalong/library.db` |
| Preferences (volume, shuffle, repeat, last album, folders, language…) | `~/.config/singalong/preferences.json` |
| Saved queue and position | `~/.config/singalong/queue.json`, `position.json` |
| Cover cache (safe to delete) | `~/.cache/singalong/covers` |

Data from versions released under the previous name is moved to these folders at first launch.

## Language

The language is chosen in **Settings**: *Automatic* follows `LANGUAGE` / `LC_ALL` / `LC_MESSAGES` / `LANG` (French or English, English for anything else), or pick one explicitly.

Source strings are English (`tr("…")` in Rust, `@tr("…")` in Slint). The French catalogue is `crates/core/i18n/fr/LC_MESSAGES/singalong-ui.po`; to add a language, add a catalogue and a `Lang` variant in `crates/core/src/i18n.rs`. A test fails if a string has no French translation.

## Development

    crates/core    tags (lofty), SQLite library, playlists, preferences, queue, audio engine (rodio / Symphonia), i18n
    crates/ui      Slint interface (one file per widget / panel / view in crates/ui/ui/), MPRIS
    crates/cli     test command-line tool (not documented)
    packaging/     .desktop file, icons, install and AppImage scripts

    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace

`.github/workflows/release.yml` builds, tests and produces the AppImage and the `linux-x86_64` binary on Ubuntu 22.04. Push a tag `vX.Y.Z` to publish a GitHub Release, or run it manually from the *Actions* tab to get the files as artifacts.

## License

MIT (see `Cargo.toml`).
