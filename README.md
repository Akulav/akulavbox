<div align="center">

<img src="hub/brand/favicon.svg" width="128" height="128" alt="AkulavBox logo">

# AkulavBox

**Your own cloud and your own apps, self-hosted, made by Akulav.**

A home for apps that share **one account and one storage space**: Trove (encrypted files, photos, music, videos and books) and Tick (to-dos). One small Rust server, one data folder, everything served from it (no CDNs, no Google Fonts), and an **AI connector** so Claude can work with both.

[![Version](https://img.shields.io/github/package-json/v/Akulav/akulavbox?style=for-the-badge&label=version&color=8b5cf6)](CHANGELOG.md)
[![Commits](https://img.shields.io/github/last-commit/Akulav/akulavbox/main?style=for-the-badge&label=updated)](https://github.com/Akulav/akulavbox/commits/main)
[![Build](https://img.shields.io/github/actions/workflow/status/Akulav/akulavbox/ci.yml?branch=main&style=for-the-badge&label=build)](https://github.com/Akulav/akulavbox/actions/workflows/ci.yml)

![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-5c6270?style=flat-square)
![Rust](https://img.shields.io/badge/Rust-%E2%89%A5%201.89-b7410e?style=flat-square&logo=rust&logoColor=white)
![Vue](https://img.shields.io/badge/Vue-3-4FC08D?style=flat-square&logo=vuedotjs&logoColor=white)
![License](https://img.shields.io/badge/license-source--available-5c6270?style=flat-square)

[The apps](#-the-apps) · [Features](#-features) · [Getting started](#-getting-started) · [Configuration](#%EF%B8%8F-configuration) · [Upgrading](#-upgrading) · [Backups](#-data-and-backups) · [Docs](#-documentation)

### [⬇ Download the latest release](https://github.com/Akulav/akulavbox/releases/latest)

<sub>Every version is a <a href="https://github.com/Akulav/akulavbox/releases">GitHub Release</a> with its source archives (.zip, .tar.gz) and their SHA-256 checksums. Servers can also run straight from <code>main</code>.</sub>

</div>

---

## 📦 The apps

AkulavBox is the account and the server, the way a Google account holds Gmail and Drive: each app has its own name. Signing in at `/login` opens the launcher at `/`, which shows the apps your account may use and how much of your storage each one takes:

| App | Address | What it is |
| --- | --- | --- |
| **Trove** | `/box/` | Files, photos, music, videos and books, encrypted at rest (the core; every account has it) |
| **Tick** | `/tasks/` | Simple to-dos with lists, tags, checklists, due dates and repeats, on a board |

- **One account, one sign-in.** Accounts live in AkulavBox's database. Signing in, out, changing a password, or "sign out everywhere" applies to every app at once.
- **The Admin console** (`/admin`, admins only) manages accounts for all apps: create and delete them, reset passwords, change roles, sign people out, and set the size of each account's storage. Every account can use every app; its storage is the only limit.
- **Your profile** (`/profile`, from the account menu): picture, username, password, recent sign-ins and your storage, for every app.
- **Server settings** (`/settings`, admins, from the account menu): a Dashboard (the server, the link downloader), Storage (the disk and the storage check), Backup & restore, and the Activity log.
- **One storage space per account.** What Trove stores counts towards it, like a Google account's storage.
- **AI connectors** (`/connect`): let Claude (on the web, desktop or phone, through its custom connectors) or Claude Code and any other MCP client read your apps and, if you allow it per app, change them. Tokens or a one-click OAuth sign-in; every app is covered.
- **Each app keeps its data in its own folder** of the data folder, and full backups carry all of them.

## ✨ Features

| | |
| --- | --- |
| **Files** | Folders, drag and drop, chunked uploads up to 50 GB per file (3 files in parallel, cancel or retry each one), **folder uploads**, search, zip downloads of any selection, public share links, and in-browser previews and editing of text, code, Markdown, CSV, JSON, Word, Excel, PDF, and zip files |
| **Trash** | Deleted files and folders go to the trash with **Undo**. Restore whole folder trees. Items are deleted for good after 30 days (configurable) |
| **Encryption at rest** | AES-256-CTR. Each chunk is encrypted as it arrives, and range requests (video seeking) decrypt from any offset |
| **Photos** | Collections and albums, justified "natural shape" grids, slideshow, thumbnails made on the server (the browser makes them for formats the server can't read) |
| **Music** | Library, playlists you can reorder by dragging, an Artists view, tag filters, trimming, favorites, artwork, sorting (by size too), shuffle everywhere, multi-select (shift-click ranges) to play, **download**, file, remove or delete songs, a player that keeps playing while you browse, and media-key support |
| **Download from a link** | Paste a YouTube, Vimeo, SoundCloud or other link (playlists and channels too); an interrupted download picks up where it stopped. Title, creator, date, cover and length are filled in, and video is kept as space-efficient AV1, encoded on the GPU when it can (NVIDIA, Intel, AMD). Age-restricted videos work with your saved sign-in cookies. yt-dlp and ffmpeg install themselves |
| **Videos and books** | Video collections with play-all and shuffle, a Creators view, **convert videos to songs** (one, a selection, a collection or all of them, and choose whether the videos go to the trash afterwards), download a selection as one zip, sort by size, **trim** (fast lossless or frame-exact), covers generated automatically, participants, tags, series, and ratings. The EPUB reader remembers your page |
| **To-dos** (Tick) | Lists (grouped if you like), tags, checklists, priorities, due dates and times, repeats, a quick-add line that understands "call mum tomorrow at 5pm #family !high every week", what you finished kept in sight in the board's Done column |
| **AI connector** | An MCP server at `/mcp` with tools for every app (read, and with permission write), OAuth 2.1 with PKCE so Claude connects with just the address, revocable per-app tokens, and the same tools over plain HTTP |
| **Accounts** | The Admin console: one storage space per account for every app, roles, password resets and "sign out everywhere" |
| **For native apps** | An API ready for a phone app: server discovery (`/api/server`), device sign-ins with rotating refresh tokens that you can list and sign out one by one, a changes feed to keep a copy of your files in step, a status call that waits for changes (no polling), resumable raw uploads, ranges and thumbnails |
| **Backup and upkeep** | **Full backup and restore** of every account, password, file and app in one passphrase-protected file (restores onto a new server, even with a different key), **scheduled backups**, an **activity log**, and a **storage check** |
| **Security** | Revocable sessions, sign-in rate limiting, timing-safe login, tokens kept out of logs and `Referer` headers, a sandbox for uploaded HTML and SVG, a strict Content-Security-Policy on every page (scripts only from the server, inline ones by hash), HSTS over HTTPS, and CSRF protection in every app |
| **Polish** | One dark theme across every app, keyboard shortcuts (press `?` in Trove), installable as an app, offline and update banners |

## 🧰 Requirements

- **To run it:** the `akulavbox` program, built from `server/` with [Rust](https://rustup.rs/) **1.89 or later** (`rustup update` for an older one) (`cargo build --release`; the result is `server/target/release/akulavbox`). Nothing else: SQLite is built in, and thumbnails, zips and encryption are done by the server itself.
- **For link downloads:** yt-dlp and ffmpeg, which install themselves into `data/tools/` (or set `YTDLP_PATH` / `FFMPEG_PATH`). With Node.js installed, yt-dlp uses it for YouTube's full format list.
- **To work on it:** Node.js **22.13 or later** runs the checks and scripts (`npm run check`, `lint`, `bench`); it needs no npm packages.

## 🚀 Getting started

```bash
cp .env.example .env   # then set JWT_SECRET and MASTER_KEY
npm start              # or: cargo run --release --manifest-path server/Cargo.toml
```

Open http://localhost:3000 and sign in. To run it as a service, build once (`npm run build`) and start `server/target/release/akulavbox` from the folder that holds `.env` and `data/` (or set `DATA_DIR`).

On first start, a default admin account is created with **username `admin` and password `admin`**. The app keeps reminding you until you change it (in your profile, from the account menu). Create the other accounts in the Admin console (`/admin`).

To check that everything works, run the test suites. The end-to-end check starts a throwaway server on a random port with temporary storage and never touches your data:

```bash
npm test          # the server's unit tests (cargo test)
npm run build     # the release build the check runs
npm run check     # the end-to-end check, including upgrading a 10.x data folder and backup
```

`npm run lint` is the fast part: every page script parses, Trove's and Tick's `index.html` preload every module, the built stylesheets are there, and the version matches across `server/Cargo.toml`, `package.json`, the lockfile and the changelog. GitHub Actions ([.github/workflows/ci.yml](.github/workflows/ci.yml)) runs the shared version check (`bash .github/scripts/version.sh`), lint, `cargo fmt --check` and `cargo audit`; GitHub never compiles the server, so run Clippy, `npm test` and `npm run check` locally before a release. A pushed `vX.Y.Z` tag publishes a GitHub Release ([docs/RELEASING.md](docs/RELEASING.md)).

The pages need no build step: edit the files and reload. After changing Tailwind classes, run `npm run build-css` (it needs the [standalone Tailwind CLI](https://github.com/tailwindlabs/tailwindcss/releases) on `PATH` or in `tools/`) and commit the new `tailwind.css`.

## ⚙️ Configuration

All settings live in `.env` (see [.env.example](.env.example)).

| Variable | Default | Description |
| --- | --- | --- |
| `JWT_SECRET` | *required* | Secret for signing login tokens (and the sign-in cookie of the other apps). Use a long random string |
| `MASTER_KEY` | *required* | File encryption key, **exactly 32 characters**. Losing or changing it makes stored files unreadable |
| `PORT` / `HOST` | `3000` / `0.0.0.0` | Where the server listens |
| `DATA_DIR` (or `STORAGE_DIR`) | `./data` | Where every app's database and files live. An older install with `./storage` and no `./data` keeps using it |
| `PUBLIC_URL` | | The server's public address, e.g. `https://cloud.example.com`, for the AI connector |
| `TRUST_PROXY` | `loopback` | Which reverse proxies to believe about the visitor's address and HTTPS (`X-Forwarded-For`/`-Proto`/`-Host`). The default trusts a proxy on the same machine, so sign-ins, the activity log and rate limiting see real addresses. A proxy in Docker or on another host: `uniquelocal`, its address or range, or `1` for any; `0` for none |
| `TRASH_DAYS` | `30` | How long deleted items stay in Trove's trash |
| `DISK_RESERVE_MB` | `512` | Uploads are refused when they would leave less free disk than this |
| `TOKEN_TTL` | `7d` | Sign-in lifetime. Active sessions renew themselves daily |
| `SQLITE_WAL` | on | Set to `0` if storage is on a network drive |
| `LOG_LEVEL` | `warn` | Log level (`info`, `debug`; or a filter like `akulavbox=debug`) |
| `DOWNLOADS` | on | `off` turns link downloads off |
| `AUTO_INSTALL_TOOLS` | on | `0` stops Trove installing yt-dlp and ffmpeg into `data/tools/` |
| `YTDLP_PATH` / `FFMPEG_PATH` | auto | Use your own copies instead |
| `VIDEO_AV1` | on | `off` keeps downloaded video in whatever format the site serves |
| `VIDEO_ENCODER` | `auto` | AV1 encoder: `auto` uses a GPU that can encode AV1 (NVIDIA NVENC, Intel Quick Sync, AMD AMF, VA-API on Linux) when one works, else the CPU; `cpu` never uses the GPU; or name one (`av1_nvenc`, `av1_qsv`, `av1_amf`, `av1_vaapi`) |
| `DOWNLOAD_PARALLEL` | `3` | Downloads running at the same time |
| `IDLE_RELEASE_SECONDS` | `120` | After this long with no requests, the server releases SQLite's page caches |
| `ENCODE_THREADS` | half the cores | Threads the CPU AV1 encoder (and its decoder) may use; `0` gives it every core. GPU encoders aren't affected |
| `ENCODE_BACKLOG` | `4` | Downloaded videos that may wait for the AV1 encoder without holding a download slot |
| `DOWNLOAD_STALL_SECONDS` | `180` | A download that receives nothing for this long is stopped and retried |
| `DOWNLOAD_PLAYLIST_MAX` | `200` | Most entries taken from one playlist or channel link |
| `CREATOR_LOOKUP_SECONDS` | `60` | Pause between background lookups of the creators of downloads from before 11.3, so their button opens at once; `0` looks them up only when clicked |
| `DOWNLOAD_PROXY` | | Send link downloads through a proxy (`http://…` or `socks5://…`) |
| `BACKUP_PASSPHRASE` | | Passphrase for scheduled backups. When set, the one in Server settings is ignored and none is stored |
| `ACTIVITY_DAYS` | `180` | How long the activity log keeps entries |
| `CORS_ORIGIN` | | Other websites allowed to call Trove's API from a browser (default: none; the AI connector's endpoints are open to any origin, with a token) |

The server refuses to start if `MASTER_KEY` or `JWT_SECRET` is missing or invalid, and warns you if they are still the example values. Behind a reverse proxy, allow large request bodies (e.g. nginx `client_max_body_size 1g;`).

On Linux, setting `MALLOC_ARENA_MAX=2` in the server's environment (systemd `Environment=`, Docker `-e`, not `.env`: it must be there before the server starts) lets more of the memory freed after bursts of work (photo thumbnails, uploads) go back to the system. Server settings → Dashboard shows the server's memory and CPU time.

## ⬆️ Upgrading

Upgrade in place. Your existing data keeps working:

1. Stop the server, update the code, and build it (`npm run build`).
2. Start it. Pending database migrations run automatically, and **the database is snapshotted to `data/backups/` first**.
3. Encrypted files on disk use the same format as 1.x and are never rewritten.

### Upgrading to 11.0

11.0 replaces the Node.js server with a Rust one, and removes e-Management and Purse.

- **Your data carries over as it is.** The same data folder, `.env`, `MASTER_KEY` and `JWT_SECRET`: accounts, passwords, sessions, Trove's files, share links, playlists, Tick's tasks, AI connector tokens, settings and scheduled backups keep working, and nobody is signed out. Backups made by any earlier version restore. (Backups made by 11.0 have a newer database schema, so 10.x refuses them: keep a 10.x backup until you are sure you stay on 11.0.)
- **e-Management and Purse are deleted with their data.** On the first start, `data/documents/` and `data/budget/` are removed, and so are their entries in the activity log. **Export anything you want to keep first**, on 10.x: e-Management's spaces (Setări → Copie de rezervă) and Purse's transactions (CSV), or a full backup, which still holds them. Older backups restore with those parts skipped. AI connector tokens lose their e-Management and Purse access.
- **Node.js is no longer needed to run it**; build the server with Rust instead (see Requirements). `npm install` is no longer needed either. `node scripts/backup.js` is now `akulavbox backup` (see Data and backups).
- Thumbnails are made by the server itself, with no optional modules. The ones already made stay.

### Upgrading to 8.0

8.0 removes per-account app access: **every account can use every app**, and the only limit is the account's storage. Apps you had turned off for an account are on again, and per-app limits (including `DOCUMENTS_QUOTA_MB` in `.env`, now ignored) are gone. A database step drops the `user_apps` table and the saved app defaults. The site icon check for password managers is removed too.

### Upgrading to 6.0

6.0 removes **Koma Shelf** (`/manga/`). Nothing is deleted: its folder, `data/manga/`, stays on disk untouched, but nothing reads it any more, so it no longer counts in anyone's storage and full backups leave it out. Delete the folder yourself once you've kept what you want from it. Backups made before 6.0 still restore; their Koma Shelf part is skipped. AI connector tokens lose their Koma Shelf access, and `MANGA_QUOTA_MB`, `MANGA_MAX_UPLOAD_MB` and `MANGA_SITE_NAME` in `.env` are ignored.

### Upgrading to 5.1

Trove becomes an app like the others (`apps/trove`) and gets its own database, `box/trove.db`. On the first start its tables move there from `akulavbox.db`, after a snapshot of the database in `backups/`; the move is safe to interrupt (it simply runs again). Backups keep their format: backups from any version restore, and backups made now restore on older versions too. Nothing else changes: addresses, files on disk and sign-ins stay as they are.

### Upgrading to 5.0

5.0 makes AkulavBox the account around its apps and gives the files app its own name, **Trove**, and the to-do app the name **Tick**. Addresses don't change (`/box/`, `/tasks/`), and nothing moves on disk. On the first start:

- **Storage becomes one space per account.** The size set per account (`users.quota_bytes`, what used to be AkulavBox's quota) now holds everything Trove, e-Management and Koma Shelf store. e-Management and Koma Shelf no longer have a quota of their own; a limit you set for an account or in the defaults stays as a limit inside its space. `DOCUMENTS_QUOTA_MB` and `MANGA_QUOTA_MB` now only set such a limit when they are in `.env`. Check the Admin console: an account whose apps already store more than its size can't add files until you raise it.
- **One database step** adds the AI connector's tables (`connector_tokens`, `oauth_clients`, `oauth_codes`).
- **For Claude on the web or desktop**, the server has to be reachable over HTTPS from the internet; set `PUBLIC_URL` to its address.

### Upgrading to 4.0

4.0 puts the other apps next to AkulavBox. On the first start:

- **Trove's folders (then called AkulavBox) move into `box/`**: `users/`, `thumbs/` and `private/` at the top of the data folder become `box/users/`, `box/thumbs/` and `box/private/`. It's a rename on the same drive, so it is instant. If a folder can't be moved (a mounted volume, a file held open on Windows), it is used where it is and the log says so; stop the server and move it by hand to finish.
- **AkulavBox's page is now at `/box/`.** `/` is the launcher; old links (`/#/files/…`) and bookmarks are forwarded, and public share links (`/shared/…`) don't change.
- **Everyone stays signed in.** Open sessions get the shared sign-in cookie the first time they load the launcher or AkulavBox.
- **Every existing account can use all apps**, with the default quotas. Change that in the Admin console.
- Backups made before 4.0 still restore; they leave the other apps' data as it is.

See [CHANGELOG.md](CHANGELOG.md) for what changed in each version.

## 💾 Data and backups

Everything lives in the data folder (`data/` unless `DATA_DIR` says otherwise), one folder per app:

```
data/
  akulavbox.db (+ -wal, -shm)   accounts, app access, storage sizes, AI connectors, settings, activity log
  box/
    trove.db (+ -wal, -shm)     Trove's tables: files, folders, albums, playlists, media details, its storage counter
    users/<id>/<file>.enc       Trove's encrypted files (.plain while shared publicly)
    thumbs/                     encrypted thumbnail cache (safe to delete)
    private/cookies/            saved sign-in cookies for link downloads (encrypted)
  tasks/
    tasks.db                    Tick: lists, tasks, tags
  temp/                         unfinished uploads (cleared after 24 h)
  tools/                        yt-dlp and ffmpeg, installed automatically (safe to delete)
  backups/                      database snapshots taken before upgrades, and data replaced by a restore
```

**Full backups:** Server settings → Backup & restore downloads one `.akbx` file with everything (all accounts and the data of every app), protected by a passphrase you choose. It carries the encryption key inside, so it restores on any AkulavBox server. Restore it from the same panel; it is checked first and swapped in at the next restart. From the command line:

```bash
AKB_PASSPHRASE='your passphrase' akulavbox backup export backup.akbx
AKB_PASSPHRASE='your passphrase' akulavbox backup import backup.akbx   # applied on the next start
akulavbox backup check --fix                                           # the storage check
```

(`akulavbox` is `server/target/release/akulavbox`; run it from the folder with `.env`.)

You can also stop the server and copy the data folder **together with your `MASTER_KEY`**. AkulavBox's files can't be decrypted without the key.

## 🛠️ Tech stack

- **Server:** one Rust program (`server/`): [axum](https://github.com/tokio-rs/axum) on [tokio](https://tokio.rs/), SQLite through [rusqlite](https://github.com/rusqlite/rusqlite), [RustCrypto](https://github.com/RustCrypto) for AES, scrypt and HMAC, and [image](https://github.com/image-rs/image), [fast_image_resize](https://github.com/Cykooz/fast_image_resize) and [jpeg-encoder](https://github.com/vstroebel/jpeg-encoder) for thumbnails. No `unsafe` code of its own (`forbid(unsafe_code)`)
- **Pages:** Trove and Tick are Vue 3 (served locally) with Tailwind built ahead of time, plain ES modules with no build step; the launcher, sign-in page and Admin console are plain JavaScript

## 📚 Documentation

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): how the server, the apps, storage, encryption and the frontends fit together
- [docs/API.md](docs/API.md): the full HTTP API reference, every route with its input, answer and errors, including native-app sign-in and sync, Tick and the AI connector
- [docs/RELEASING.md](docs/RELEASING.md): versions, the changelog, and how a tag becomes a GitHub Release with checksums
- [CLAUDE.md](CLAUDE.md): conventions for working on the code
- [CHANGELOG.md](CHANGELOG.md): release notes

## 🙏 Credits

- [axum](https://github.com/tokio-rs/axum), [tokio](https://tokio.rs/), [rusqlite](https://github.com/rusqlite/rusqlite), [RustCrypto](https://github.com/RustCrypto), [image](https://github.com/image-rs/image), [jsonwebtoken](https://github.com/Keats/jsonwebtoken), [bcrypt](https://github.com/Keats/rust-bcrypt), [zip](https://github.com/zip-rs/zip2) and the other crates in `server/Cargo.toml`; [Vue](https://vuejs.org/) and [Tailwind CSS](https://tailwindcss.com/)
- Fonts, served by the server itself: [Geist and Geist Mono](https://github.com/vercel/geist-font) and [Bricolage Grotesque](https://github.com/ateliertriay/bricolage), under the SIL Open Font License 1.1 (`hub/fonts/`)
- Trove's viewers, shipped in `hub/lib/` with their licenses: [PDF.js](https://mozilla.github.io/pdf.js/), [SheetJS](https://sheetjs.com/), [mammoth](https://github.com/mwilliamson/mammoth.js), [JSZip](https://stuk.github.io/jszip/), [epub.js](https://github.com/futurepress/epub.js), [marked](https://marked.js.org/), [DOMPurify](https://github.com/cure53/DOMPurify), [highlight.js](https://highlightjs.org/) and [Cropper.js](https://github.com/fengyuanchen/cropperjs)
- Link downloads: [yt-dlp](https://github.com/yt-dlp/yt-dlp) and [FFmpeg](https://ffmpeg.org/) (the [yt-dlp FFmpeg builds](https://github.com/yt-dlp/FFmpeg-Builds)), installed on first use and checked against their published SHA-256 sums
- Icons from [Lucide](https://lucide.dev/) (ISC)

---

<div align="center">

**Made with ❤️ by [Akulav](https://github.com/Akulav)**

<sub>© 2026 Akulav. Source-available under the <a href="LICENSE">Akulav Source-Available License</a>.</sub>

</div>
