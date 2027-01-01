# Architecture

AkulavBox is the account and the server around its apps, the way a Google account holds its apps: **Trove** (files, the core, at `/box/`) and **Tick** (to-dos, `/tasks`). It is a single Rust process (`server/`, [axum](https://github.com/tokio-rs/axum) on tokio) that serves the account API and Trove's single-page app, the pages around them (sign-in, launcher, Admin console, AI connectors) and Tick. Accounts live in one SQLite database; every app keeps its own data in its own folder of the data folder. The app ids and paths never change (data folders, backups and links depend on them); their names live in `server/src/apps.rs`. A removed app's id is never reused (`RETIRED_APP_IDS`: `manga`, Koma Shelf, removed in 6.0; the games `ironveil` and `wickwright`, removed in 7.0; `documents`, e-Management, and `budget`, Purse, removed in 11.0). Older backups restore with a removed app's part skipped.

```
                          ┌─ /login / /admin /connect  hub/ (plain JS) ─┐
browser ──HTTP──▶ server  ┼─ /box/ + /api/…  trove/ (page: Vue 3)       ┼──▶ data/akulavbox.db (accounts, connectors, settings, activity)
          (axum, tokio)   │                                             │    data/box/trove.db (Trove's tables and storage counter)
                          │                                             │    data/box/users/<owner>/<id>.enc (AES-256-CTR)
                          ├─ /tasks/…  tasks/ (page: Vue 3)             ├──▶ data/tasks/tasks.db
AI app ──MCP/OAuth──▶      └─ /mcp, /oauth/…  connector/                ─┘   (calls the apps above as the account)
```

## The server (`server/`)

- **One crate, one binary** (`akulavbox`), edition 2024. `unsafe_code = "forbid"` applies to the whole crate (`[lints.rust]` in `Cargo.toml`); dependencies may use `unsafe` (SQLite itself is C, bundled by `rusqlite`). CI runs Clippy with warnings as errors, and `cargo fmt` follows `rustfmt.toml`.
- **Modules, one area each** (paths below are under `server/src/` unless they start with `apps/` or `hub/`):

| Module | What |
| --- | --- |
| `main.rs` | Start-up, the router and its middleware, the `backup` subcommand |
| `config.rs`, `layout.rs`, `instance.rs` | `.env` and the data folder, moving old layouts into place, the pid file |
| `db/` | The connection (`Db`: one `Mutex<Connection>`; `call` runs a closure on the blocking pool, `tx` in a transaction), `migrations.rs`, `trove.rs` (attaching and moving Trove's tables) |
| `auth.rs`, `session.rs` | JWTs, bcrypt, the `User` and `Admin` extractors; the `akb_session` cookie for the apps |
| `http.rs`, `error.rs` | Request context (address, HTTPS, token), JSON bodies and queries; `AppError` (an HTTP status and a user-facing sentence) |
| `assets.rs`, `statics.rs`, `js.rs` | Versioned page assets, pages and their CSP; static files; JavaScript-style value coercion where the API must answer exactly as before |
| `settings.rs`, `activity.rs`, `changes.rs`, `idle.rs`, `limits.rs`, `disk.rs` | Server settings (sealed secrets), the activity and change log, releasing memory when quiet, rate limits, free space |
| `apps.rs`, `state.rs` | The app list, storage space per account, removed apps; the shared state (`AppState`) |
| `account/` | Sign-in, the launcher and `/api/apps`, the profile, the Admin console and Server settings; `devices.rs` (native apps' device sign-ins) and `server.rs` (discovery, `/api/server`) |
| `trove/` | Trove: `storage.rs`, `crypto.rs`, `serve.rs` (ranges), `thumbs.rs`, `trash.rs`, `library.rs`, `collections.rs`, `maintenance.rs`, `zip.rs`, `cookies.rs`, `tools.rs` and `hwenc.rs` (yt-dlp, ffmpeg, encoders), `sync.rs` (the changes feed and status long poll), `downloader/`, `routes/`, `connector.rs` |
| `tasks/` | Tick: its database, validation, repeats, routes, `connector.rs` |
| `backup/` | The `.akbx` format, export, staged restore, schedule, the command-line tool |
| `connector/` | The AI connector: MCP, OAuth, tokens, the tool list |
| `bin/build-css.rs` | The Tailwind build (`npm run build-css`) |

- **Errors** are `AppResult<T>` = `Result<T, AppError>`; an `AppError` answers `{ "error": "…" }` with its status. Internal errors (SQLite, I/O) are logged and answer 500 with a generic sentence; `?` converts library errors.
- **SQLite is synchronous**: handlers run their queries with `state.db.call(move |c| …)` on tokio's blocking pool, so the async workers never wait on the disk; `Db::tx` wraps several statements in one transaction. Statements are cached (`prepare_cached`).
- **Middleware**, outermost first: the connector's open CORS, CORS (`CORS_ORIGIN`), page assets, the request context (`http::context`: the real address behind `TRUST_PROXY`, HTTPS, HSTS, the refreshed token), the change log, then gzip for JSON over 4 KB.

## One account for every app

- **Accounts** are AkulavBox's `users` table. Tick's rows carry the account id directly. Roles always come from AkulavBox.
- **Sign-in** is `POST /api/login` on the shared page `/login` (`hub/login.js`). It returns the JWT, which the page stores (`akulavToken`), and sets the same JWT in the HttpOnly cookie `akb_session` (`session.rs`, `SameSite=Lax`, `Secure` on HTTPS, lifetime = the token's).
- **AkulavBox's API reads only the `Authorization` header** (it has no CSRF tokens). Tick reads only the cookie and requires an `X-Requested-With` header on every change (its CSRF defence).
- The cookie is checked like the header: signature, the account still exists, `token_version`. "Sign out everywhere", a password change and deleting the account end it in every app. Tokens older than a day are renewed in the cookie too.
- The launcher and Trove's page call `POST /api/session` with the header token on load, which (re)sets the cookie. `POST /api/session/resume` (same origin only) does the opposite for a page that lost its stored token. Signing out (`POST /api/logout`, same origin only) clears the cookie; `/login?out=1` also forgets the stored token.
- **Access** (`apps.rs`): every account can use every app. Per-account app access and per-app limits were removed in 8.0.
- **One storage space per account**: `users.quota_bytes` is its size, and what Trove stores (its `usage` table in `trove.db`) counts towards it. Tick keeps no files. Every place that stores files asks for room first: uploads, link downloads and edits.

## One look for every app

- **The same neutrals and fonts.** The ink/paper colours (blue-grey neutrals; status colours good/warn/bad), Geist for text and Bricolage Grotesque for headings come from AkulavBox (`apps/trove/public/index.html`, `hub/hub.css`). The fonts are served by the server itself (`/hub/fonts/fonts.css`, OFL licenses beside them), so no page reaches Google Fonts or any other site. Trove's viewer libraries (PDF.js, SheetJS, mammoth, …) ship in `hub/lib/`, versioned at `/hub/lib/~<revision>/` and checked by Subresource Integrity (`apps/trove/public/lib/cdn.js`, `hub/lib/README.md`). AkulavBox's own pages use its mark; each app keeps its own accent and mark: Trove brass and Tick violet.
- **One backdrop.** `hub/theme.js` puts a fixed layer behind every page (`.akb-backdrop`): a soft wash of the app's accent at the top and of teal at the bottom, and a dot grid that fades out down the page. It is painted once and stays still. Only things that show work in progress (upload and download bars, loading placeholders, the playing song) animate on their own.
- **The account in the same corner.** Every top bar runs the full width with the same gutter (24px, 16px on phones) and height (60px).
- **One theme: dark.** `hub/theme.js` sets `<html data-theme="dark">` and the `dark` class before the page paints. The e-book reader's page colour (light, sepia, dark) is a reading setting of its own.
- **One account menu.** `<akb-account>` (`hub/account.js`, a custom element with its own shadow DOM) is in the launcher, the Admin console and Tick: an app switcher (from `GET /api/session/me`), the profile picture, the app's own links (its children), then All apps, Profile & password, AI connectors, Admin console and Server settings (admins), and Sign out. Trove has its own menu in `app.js`, with the same picture and links.

## The apps

- **Trove** (`trove/`, page in `apps/trove/public/`, the core): routes at `/api/…` (`routes/`: files, media, trash, albums, music, library, collections, downloads, zips); the page at `/box/`, its files at the site's root paths.
  - **Its database is `box/trove.db`**, ATTACHed to the server's connection as the schema `trove` before migrations run, so queries name its tables without a schema and one transaction covers both files. Its storage counter is the table `usage` (until 5.1, `users.used_bytes`).
  - **Moving the tables there** (`db/trove.rs`, on start, for databases from before 5.1) is safe to interrupt: while `akulavbox.db` still has them they are the real copy; they are copied into `trove.db` in one transaction (after a snapshot in `backups/`), and dropped from `akulavbox.db` in a second one.
  - **Full backups keep their format**: the export puts Trove's tables back into the `akulavbox.db` snapshot, so old and new backups restore the same way; the tables move out again on the next start.
- **Tick** (`tasks/`, page in `apps/tasks/public/`, `/tasks`): to-dos with lists (which can be in groups, `groups.rs`), tags, checklists, due dates and repeats (`repeat.rs`), shown as a board. A task is to do or done (the API still reads `doing` as `todo`); done tasks stay in sight in the board's Done column. One database, `tasks/tasks.db`, with its own migration steps (`tasks/db.rs`). Its page is sent for every page path after the sign-in check, so deep links and reloads work; its `/api` answers JSON errors and needs the CSRF header. Its CSP allows the import map by hash, computed at start.
- **e-Management and Purse** were removed in 11.0. On the first start of 11.0 their folders (`data/documents/`, `data/budget/`) are deleted (`apps::retire_deleted`), migration 17 drops their activity rows, and connector tokens lose their scopes for them. Backups from before 11.0 restore with those parts skipped.

## How the apps talk to each other

- **On the server**, through plain function calls in the one process: storing or removing files updates the account's storage counter, deleting an account removes its data from every app and its connector tokens, and the AI connector calls the apps' own routes in the process.
- **In the browser: one BroadcastChannel**, `akulavbox`, shared by every open page of every app (`window.akbBus` from `hub/account.js`; Trove's `bus` in `lib/api.js`). `signed-out`: every other page goes to the sign-in page. `storage`: the launcher's storage card and Trove's meter read it again. `account`: the account menus repaint (a new profile picture). No polling, no connection kept open.

## Page assets (`assets.rs`)

- Every app's scripts and styles are served at `<prefix>~<revision>/<path>` (`/hub/~r/`, `/tasks/~r/`, Trove's under `/box/~r/`, Vue at `/hub/vendor/~r/`), cached for a year (`immutable`) and gzipped once in memory. One revision for the whole server: a hash of every asset file's path, size and date. The page folders are re-checked at most every 2 seconds when a page is sent, so an edit shows at once.
- **Vue** is a file in the repository (`hub/vendor/vue.js`, Vue 3's ES module browser build; see `hub/vendor/README.md`), served with an ETag.
- **Tailwind's stylesheets** (Trove, Tick) are built ahead of time and committed: `npm run build-css` (`bin/build-css.rs`) runs the standalone Tailwind CLI on each page's `<style type="text/tailwindcss">` theme and the classes found in its files, and writes `tailwind.css` beside the page. The server links it in place of that block. Run it after changing classes (lint checks the files are there). A class built at run time from pieces (`'bg-' + x`) is never compiled: write class names whole.
- Pages are sent with their asset URLs rewritten to the revision (attributes and the import map), and so are the absolute imports inside the scripts; relative imports stay under the same revision. So a reload asks the server for data only, and a browser never mixes an old cached module with a new page. A URL with an older revision gets the current file, uncached. Tick's CSP hash follows the rewritten import map. Unversioned URLs still work (revalidated on every use).
- **No disk on the hot path.** The asset layer answers a versioned file that is already in memory on the request's own worker; only a file not read yet goes to the blocking pool. Pages (`Assets::page_async`) come from memory while fresh and are rebuilt on the blocking pool otherwise, and Tick's CSP is cached per page version, so an async worker never waits on the disk.
- **A quiet server gives memory back** (`idle.rs`). Requests in flight are counted; two minutes after the last one (`IDLE_RELEASE_SECONDS`), every SQLite connection runs `PRAGMA shrink_memory`. The timer is armed by requests, so an unused server wakes up for nothing. Likewise the backup schedule sleeps until its next run is due.

## The AI connector (`connector/`)

- **What it is.** An MCP server at `/mcp` (Streamable HTTP, stateless: every message gets its answer on its own POST, no SSE and no sessions), the same tools over plain HTTP at `/api/connector/tools`, and OAuth 2.1 so an AI app such as Claude connects with only the address. People manage it at `/connect`.
- **Tokens** (`tokens.rs`, table `connector_tokens`): `akb_` + 32 random bytes; only the SHA-256 is stored, with the scopes as JSON (`{ box: 'read' | 'write', tasks }`; a removed app's scope is dropped when read). Made by hand (`kind 'token'`, an expiry or none) or by OAuth (`kind 'oauth'`: access tokens last a day, refresh tokens `akbr_…` 90 days and are replaced on every use). `last_used_at` is written at most once a minute. They go with delete-user; expired ones are swept hourly.
- **Tools** (`tools.rs`): a static list of `Tool { name, app, write, destructive, input, run }`. The account's own are in `tools.rs`, Trove's in `trove/connector.rs`, Tick's in `tasks/connector.rs`. A token sees a tool when it has the app's scope (`write` for tools that change things); `tools/list` and every call check it again.
- **Calls go through the apps' own routes.** `Ctx::call(app, method, url, …)` sends a request through the server's own router in the process (`tower::ServiceExt::oneshot`), as the account, with a two-minute JWT (`auth::sign_short`) in both the `Authorization` header and the `akb_session` cookie, a same-origin `Origin`, and Tick's CSRF header. So ownership, validation and quotas stay where they are, and the tools can't do anything the account couldn't.
- **OAuth**: discovery at `/.well-known/oauth-protected-resource` and `/.well-known/oauth-authorization-server`; clients register themselves (`/oauth/register`, `oauth_clients`; unused ones go after 30 days); `/oauth/authorize` is a page (`hub/authorize.html`) where the signed-in person picks the scopes, and `POST /api/oauth/approve` stores a one-time code (`oauth_codes`, hashed, 10 minutes) bound to the client, the redirect address and the PKCE challenge. `/oauth/token` checks all three and issues the token pair.
- The connector's endpoints answer any origin (CORS `*`): they take bearer tokens only, never the cookie. Each token is limited to 240 calls a minute; registrations to 20 an hour per address.

## Startup order

1. `config.rs` loads `.env`, resolves the data folder (`STORAGE_DIR` / `DATA_DIR`, else `data/` in the install folder, else an older `storage/` that already holds a database), and has `layout.rs` move Trove's folders of a data folder from before 4.0 (`users/`, `thumbs/`, `private/`) into `box/` (a rename; a folder that can't be moved, or a second server on the same folder, keeps the old place and logs why; the command-line tool never moves anything), then creates its sub-folders. It exits with a readable message if `MASTER_KEY` or `JWT_SECRET` is wrong.
2. `akulavbox backup …` runs the command-line tool instead of the server (see "Full backups").
3. `apps::retire_deleted` removes the folders of apps removed with their data (e-Management, Purse).
4. A restore staged in Server settings is swapped in (`backup::restore::apply_pending`) before anything opens the database.
5. `db::open` opens SQLite, attaches `trove.db`, and runs **`db/migrations.rs`**. Pending steps run in order inside transactions, and an existing database is first snapshotted with `VACUUM INTO` to `data/backups/`. Then the pragmas are set (WAL, `synchronous=NORMAL`, busy timeout) and the default admin is created on an empty database. Tick's database opens the same way.
6. Locked library folders made by older versions are adopted (idempotent), the router is built, and the background work starts (the trash sweep, the downloader, the backup schedule).

## Schema versioning

The schema version is `PRAGMA user_version`. Each step in `db/migrations.rs` is one version, run in its own transaction, after a `VACUUM INTO` snapshot of an existing database. Steps must be **idempotent** (`CREATE … IF NOT EXISTS`, `add_column` only adds missing columns), because 1.x databases already contain most tables at version 0. Append new steps at the end and never edit a released one. Steps 1–16 are the ones the Node server ran, unchanged, so any older database upgrades.

| # | What |
| --- | --- |
| 1 | Baseline: every table and column 1.x ever created |
| 2 | Indexes for hot lookups |
| 3 | `users.token_version`, `created_at`, `last_login_at` |
| 4 | Trash columns `trashed_at`, `trash_root` on files and folders |
| 5 | `album_images.added_at`, `playlist_songs.position` |
| 6 | `chat_reads` (persistent unread counts) |
| 7 | `media_collections`, `media_collection_items`, `downloads`, `media_meta.source_url` / `source_id` |
| 8 | `users.show_xxx` (opt-in XXX section) |
| 9 | `settings`, `activity` |
| 10 | Drops `messages`, `friends`, `chat_reads` (chat removed in 3.0) and gives chat-file quota back |
| 11 | `downloads(status)` index |
| 12 | `media_meta.video_codec` |
| 13 | `user_apps` (per-account access and quota for the other apps) |
| 14 | `connector_tokens`, `oauth_clients`, `oauth_codes` (the AI connector) |
| 15 | `activity.via` (who acted for the account) |
| 16 | Drops `user_apps` (every account may use every app) |
| 17 | Drops the activity rows of e-Management and Purse (removed in 11.0) |
| 18 | `device_sessions` (native apps' device sign-ins, rotating refresh tokens) |
| 19 | `media_meta.creator_url` (the creator's page of a download) |

Tick has its own database and steps (`tasks/db.rs`), run the same way.

## Authentication

- JWTs (HS256 only) carry `{ id, username, role, tv, iat, exp }`. `tv` must equal `users.token_version`. Bumping it (password change, admin reset, "sign out everywhere") revokes every older token. Tokens and bcrypt hashes from the Node server stay valid.
- The `User` and `Admin` extractors (`auth.rs`) verify the signature **and** load the user, so deleted users and changed roles take effect immediately. Every query is scoped with `owner_id = <the account>`.
- **Usernames can change** (`PATCH /api/user/username` with the password, or an admin's `PATCH /api/admin/users/:id/username`). Tokens are tied to the account id and the name is read from the database on every request, so nobody is signed out; the renamer's page gets a fresh token carrying the new name.
- Tokens older than a day get a fresh one in the `X-Refresh-Token` response header (sliding sessions). `apps/trove/public/lib/api.js` stores it.
- **Device tokens** (`account/devices.rs`, table `device_sessions`) are for native apps, which need sign-ins that can be listed and revoked one by one, which JWTs can't. `POST /api/auth/token` (username and password, through the same rate-limited `login::sign_in`) makes a device row with an access token (`akbm_…`, an hour) and a refresh token (`akbd_…`, 90 days); only their SHA-256 is stored. `http::context` accepts an access token wherever a JWT is accepted, so every private route works with it, and marks the request with the device (`DeviceId`). `POST /api/auth/refresh` replaces both tokens; a refresh token that was already replaced (`prev_refresh_hash`) means it was copied, so the device is deleted and `auth.device_token_reused` logged. A device row carries the account's `token_version`, so "sign out everywhere", a password change or an admin's sign-out end it too; the calling device is restamped (`devices::keep`) so it stays signed in. `last_used_at` is written at most once a minute. Expired rows are swept hourly; at most 50 devices per account. Device rows go with delete-user, and live in `akulavbox.db`, so a full backup carries them like connector tokens.
- Media URLs (`<img>`, `<video>`) pass the token as `?token=`. It is kept out of logs, and `Referrer-Policy: same-origin` keeps it from leaking. Every user file served from the origin (except PDFs) gets a `sandbox` CSP (`trove/mime.rs`), so no uploaded file can run script next to the token.
- **Every page has a strict CSP** (`assets.rs`): `default-src 'self'`, scripts only from this server plus the page's own inline scripts by SHA-256 hash (the theme bootstrap, the import map), `'unsafe-eval'` for Vue's template compiler, `blob:`/`data:` for media and previews. No page may use inline event handlers (`onclick=`); attach listeners from script. `npm run check` verifies the hashes. Over HTTPS (directly, or behind a trusted proxy: `TRUST_PROXY`) every response carries `Strict-Transport-Security`.
- CORS is off unless `CORS_ORIGIN` lists origins. New passwords need 8 characters.
- Login: rate limited per address and per username (10 failures / 15 min), a dummy bcrypt comparison runs for unknown usernames, and usernames are matched case-insensitively.

## Files and encryption (`trove/storage.rs`, `trove/crypto.rs`)

- Encrypted files: `data/box/users/<owner>/<fileId>.enc`, AES-256-CTR with the per-file IV in `files.iv_hex` and the key `MASTER_KEY`.
- Shared files are stored decrypted as `.plain` while they have a `public_hash`, so `/shared/<hash>` can stream them. Un-sharing re-encrypts them with a fresh IV.
- `ctr_at(iv, offset)` positions the CTR keystream at any byte. It is used for range requests (video seeking) and for encrypting upload chunks in place.
- **Uploads:** the client sends 16 MB chunks with `upload_id`, `offset`, `total_size`, and `chunk_index` / `total_chunks`. Each chunk is encrypted and written at its offset in `data/temp/<user>-<upload>.part` (asynchronously, so a slow disk never holds up the workers that answer requests); for a file in more than one chunk the IV is kept in a `.json` sidecar for the later chunks. The last chunk checks the size and quota, then renames the file into place. Quota and free disk space (`DISK_RESERVE_MB`) are checked on every chunk; a free-space reading is reused for 2 seconds while the disk is more than 1 GB above the limit (`disk.rs`), since asking the system costs milliseconds on Windows. A refused chunk (no room, a session that ended, a bad folder) is read to the end, up to 64 MB, before the answer, so the browser shows the reason instead of a network error. **A chunk cut off by a dropped connection keeps what arrived** (and its IV sidecar), so `GET /api/files/upload/<id>` tells the client where to go on from. Native apps can send chunks as raw bodies (`PUT /api/files/upload/<id>?offset=&name=…`), the way background upload tasks send files; both go through `receive_chunk`.
- Thumbnails (`trove/thumbs.rs`): made on the server in three widths (decoded by the `image` crate, shrunk by `fast_image_resize` with SIMD, encoded by `jpeg-encoder`: about 1.8× faster than `image` alone and 40% smaller files) and cached encrypted under `data/box/thumbs/`. A photo is decoded once, shrunk to the largest width, and the smaller widths are made from those pixels; two photos at a time, and photos over 16384×16384 pixels are refused rather than decoded. The browser can still upload its own (`PUT /api/files/:id/thumb`), for formats the server can't read.
- The downloader's tools (yt-dlp, ffmpeg, ffprobe, the installer) run below normal priority, and the CPU AV1 encoder is capped at `ENCODE_THREADS` (default half the cores). Server settings → Dashboard lists them (`downloader::work`), with their memory on Linux.

## Storing files (`trove/storage.rs`)

- **One writer per file.** `FileLocks` holds an async lock per file id. Sharing, saving an edited text, trims and AV1 conversions take it before they rewrite a file's data, then read the row again: two writers at once could otherwise leave data encrypted with one IV under a row that names another. `replace_file()` gives up when the file was deleted or changed meanwhile.
- **Few, large writes.** Uploads gather 256 KiB before they encrypt and write. Temporary plain copies for ffmpeg are never synced to the disk; stored files are.
- **Zips** (`trove/zip.rs`) are streamed. Compressed formats (videos, music, photos) are stored as they are, the rest is deflated. When something fails halfway, the connection is broken off so the browser reports a failed download, and files whose data is missing are named in `_missing files.txt` inside the zip.

## Trash (`trove/trash.rs`)

- Deleting sets `trashed_at`. Trashing a folder marks its whole subtree, with `trash_root = <folder id>` on everything inside, so the tree restores and purges as a unit.
- Every listing query filters `trashed_at IS NULL`. **Remember this when adding a query over `files` or `folders`.**
- `purge_file()` (one file) and `purge_files()` (many: emptying the trash, the hourly sweep) in `trove/storage.rs` are the only permanent deletes. They clean every reference (albums, playlists, covers, media metadata, thumbnails, storage counter) and remove the data. `purge_files()` removes all the rows in one transaction and then the data, off the database lock, so emptying a big trash writes little and holds nobody up.
- Items older than `TRASH_DAYS` are purged hourly.

## Locked library folders

Photos, Music (+ Artwork), Videos (+ Covers), and Books (+ Covers) are system folders (`folders.system_key`), defined in `trove/library.rs`. They can't be renamed, moved, deleted, or given sub-folders, and they only accept their media type. The Photos, Music, Videos, and Books pages are views over them, with per-file details in `media_meta`.

The cover and artwork sub-folders (`library::HIDDEN`) are hidden from Files listings, search and the Move picker. Their sizes still count towards the parent folder.

**XXX** (+ Covers) is an opt-in video section (`optIn` in `SYSTEM`, `users.show_xxx`, toggled with `PATCH /api/user/settings`). While it is off, `library::hidden_keys` adds both folders to the hidden set, the folder can't be opened, and its library, folder id and `kind: 'xxx'` downloads answer 403. It is never adopted by name (`noAdopt`), so a user's own "XXX" folder stays theirs. Download and trim jobs of kind `xxx` are videos stored in it (`downloader::KINDS`); "save as song" isn't offered there.

## Collections and link downloads

- `media_collections` and `media_collection_items` group library items, the way `playlists` and `playlist_songs` group songs (`trove/collections.rs`). Only videos use them in the UI today, but `kind` allows books.
- `trove/tools.rs` installs **yt-dlp** and a static **ffmpeg** into `data/tools/` on first start. It picks the right build for Windows or Linux on x64 or ARM, downloads it from the official GitHub releases, checks the published SHA-256, and unpacks it with `tar`. yt-dlp runs `-U` once a day. Explicit `YTDLP_PATH` / `FFMPEG_PATH` and copies on PATH win. The start looks at both in the background (the version and feature checks at once), so the server answers meanwhile; until they are known the downloads status says they are not available, and queued jobs begin once they are.
- `trove/downloader/` keeps jobs in the `downloads` table (they resume after a restart) and runs `DOWNLOAD_PARALLEL` at once:
  1. `yt-dlp -J --flat-playlist`: a playlist becomes one job per entry, except entries whose `<ie_key>:<id>` is already a `media_meta.source_id` in the target folder, or whose URL is already queued. A single link with a matching `source_id` is linked instead of downloaded.
  - Slots: `DOWNLOAD_PARALLEL` jobs hold a slot. A job waiting for the one-at-a-time AV1 encoder (`encode_wait`) gives its slot back (up to `ENCODE_BACKLOG` such jobs). yt-dlp runs with `--socket-timeout 30` and a watchdog that kills it after `DOWNLOAD_STALL_SECONDS` without output; network failures are retried twice inside the job.
  2. Download to `data/temp/dl-<job>/`. With ffmpeg, an AV1 stream ≤ 1080p is preferred. yt-dlp runs with `--continue`: on start, the work folders of queued link jobs are kept (others are deleted), and a network retry keeps the partial files (`.part`, `.ytdl`, `.part-Frag*`), so an interrupted download resumes where it stopped instead of starting over. Internal jobs (trim, AV1, video → song) always start from a clean folder.
     A site yt-dlp has no extractor for gives one format of unknown height (the page's `<video>` tag). When its file name carries the height (`clip_720p.mp4`), `downloader/quality.rs` looks in the page (fetched by yt-dlp, `--dump-pages`) for the same address at other heights, and the download runs from those details (`--load-info-json`). If that fails, the link is downloaded the usual way, in the quality yt-dlp found.
  3. If the video isn't AV1 and ffmpeg has an AV1 encoder, it is re-encoded one at a time (`converting`). The result is kept only if smaller. The encoder is a GPU's when one works (`trove/hwenc.rs`: `av1_nvenc`, `av1_qsv`, `av1_amf`, `av1_vaapi` on Linux with a render node, in that order; each listed one is tried on five frames of a test picture at start, since ffmpeg lists encoders it was built with whether or not the hardware is there), else `libsvtav1`, else `libaom-av1`. `VIDEO_ENCODER` overrides the choice; the Admin panel shows which one is in use.
  4. `store_file()` encrypts the media (and its thumbnail as a cover) into the Videos/Music folders. `media_meta` gets the title, creator, date, length, description and source.
  5. Filing: none. Collections and playlists are the user's own; Videos → Creators and Music → Artists group downloads by `participants`.
- Links must be public http(s). Private, loopback, link-local, shared (100.64/10) and multicast addresses are refused, literal or after a DNS lookup (`downloader/links.rs`), in IPv6 too: unique-local, site-local `fec0::/10`, and IPv4 addresses inside IPv6 (`::ffff:a.b.c.d`, `::a.b.c.d`, NAT64 `64:ff9b::/96`, 6to4 `2002::/16`) are judged by the IPv4 address they carry, as are `localhost`, `.local`, `.internal` and `.lan` names. Redirects the site makes later aren't checked; `DOWNLOAD_PROXY` isolates yt-dlp completely. yt-dlp is spawned with an argument array and `--` before the URL.
- The creator's page on the site (`media_meta.creator_url`) comes from the same details (`meta::creator_page`). Downloads from before 11.3 don't have it: `downloader/creator.rs` asks yt-dlp about `source_url` and keeps the answer, for every item of the account with that link. It does so when the button is clicked, and in the background (`fill_in`): one every `CREATOR_LOOKUP_SECONDS`, only while nothing downloads, without the account's cookies, and slower (up to an hour) after each lookup that finds nothing. What was tried is kept in memory; those without an answer get another try a day after the last one, or after a restart.
- The duplicate check (`media_meta.source_id`) only looks in the folder being saved to, so a link can be kept both as a video and as a song.
- **Sign-in cookies** (`trove/cookies.rs`): per user in `data/box/private/cookies/<id>.enc` (16-byte IV, then AES-256-CTR with `MASTER_KEY`). A plain copy is written into the job's work folder only while yt-dlp runs and is removed with it. Errors that ask for sign-in get a hint pointing to Trove settings → Link downloads.
- **Video → song** jobs have the url `akulavbox:video/<fileId>` (`?trash=1` when the video goes to the trash afterwards) and go through the same queue: decrypt to the work folder, ffprobe the audio codec, copy it when browsers play it (AAC → m4a, MP3, Opus, FLAC, Vorbis) or encode to AAC, store it in Music with the video's details, and copy the cover (or grab a frame) into Artwork. Without yt-dlp, only conversions run. `add_conversions` queues a whole selection in one transaction and skips videos that already have a job. With `?trash=1` the video is trashed in the same transaction that stores the song's details, and only when the song is complete (at least 90% of the video's length, less 2 seconds): a crash or a cut song never costs the video. In the page, `lib/songs.js` follows the jobs and takes the trashed videos off the screen.
- yt-dlp gets `--js-runtimes node` when it supports it and Node is installed (YouTube needs a JS runtime for its full format list), and a download that hits "Requested format is not available" is retried with `bv*+ba/b`, then with yt-dlp's default choice.
- Video width and height live in `media_meta.width/height`: ffprobed for downloads and trims, read by the browser (header only) for uploads.
- The video codec lives in `media_meta.video_codec` (shown as the format badge on video cards). Downloads, trims and AV1 conversions record it with ffprobe. Other videos in Videos/XXX (uploads, moves, older libraries) are probed in the background (a few seconds after an upload and every 30 minutes): `decrypt_ends` writes a sparse temporary copy with only the first and last 16 MiB, where containers keep their headers, and the whole video is decrypted only when that isn't enough. Unreadable files get `''` and aren't retried.
- **Progress is kept in memory** (`downloader::Live`): a running job's `progress` and `speed` change several times a second and are merged into `GET /api/downloads`. The database gets a write only when a job's status changes.
- **ffmpeg opens media only** (`SAFE_INPUT` in `downloader/jobs.rs`, before every `-i`): local files and pipes, and a list of real media formats. An uploaded "video" that is really a playlist or a concat script could otherwise make ffmpeg read other files on the server or call addresses on the network.
- **Convert to AV1** jobs (`akulavbox:av1/<fileId>`, kind `video` or `xxx`) decrypt the video, wait for the one-at-a-time encoder like downloads do, and swap the result in with `storage::replace_file()` (same id, details, cover, collections; the name becomes `.mp4`) only when it is smaller. They need an AV1 encoder (`status.encode_av1`), even when `VIDEO_AV1=off`.
- **Trim** jobs (`akulavbox:trim/<fileId>?s=&e=&exact=&copy=`, videos and songs; songs re-encode to AAC for an exact cut) decrypt the media, cut it with ffmpeg (`-ss` before `-i` with stream copy for a fast keyframe cut, or a re-encode to AV1/H.264 for an exact one), and either store a copy (same details and collections) or swap the contents in place with `storage::replace_file()`, which keeps the file id, writes a fresh IV and adjusts the storage counter.

## Native apps (`account/server.rs`, `account/devices.rs`, `trove/sync.rs`)

What an iPhone (or any native) app needs, built on the same routes as the web pages:

- **Discovery:** `GET /api/server` (also `/.well-known/akulavbox`) says it is an AkulavBox, its API version (`API_VERSION`, raised only for breaking changes), a stable `instance` id (an HMAC of `JWT_SECRET`, so it survives restarts but tells two servers apart without revealing anything), the apps, the sign-in endpoints and the capabilities (thumbnail widths, upload limits, long-poll length, `push: false`).
- **Sign-in:** device tokens (see "Authentication"); `GET /api/devices` lists them, `DELETE /api/devices/:id` signs one out, and the connector tool `akulavbox_devices` reads them. Tick, which reads the cookie, opens in an app's web view after `POST /api/session` with the device token (the cookie gets a JWT).
- **The changes feed** (`GET /api/sync/changes?cursor=`): `trove.sync_log` has one row per file and folder (its latest change, with a sequence number that only grows). SQLite triggers on `files` and `folders` keep it, so every code path that writes them (uploads, moves, trash, downloads, edits, `purge_file`, delete-user) is covered without code of its own. A deletion leaves a tombstone for 90 days. The cursor is `<epoch>.<seq>.<xxx>`: the epoch is a random id of the log, so a restore or a rebuilt `trove.db` (which start a new log) answer `reset: true`, as do a change of the XXX setting and a cursor older than the oldest tombstone. **The log is derived state:** it is not in full backups (`merge_for_backup` leaves it out, like `usage`), `move_in` resets it, and `sync::ensure` rebuilds it from the tables at start. That is why it is made at start and not in a migration.
- **The status long poll** (`GET /api/sync/status?state=&wait=`): a small summary (the newest change, storage, link downloads, open tasks) with a fingerprint. With an earlier fingerprint and `wait` (≤ 30 s) it answers as soon as anything changes. An SQLite update hook on the main connection (Trove's files, folders, downloads) and on Tick's rings a `tokio::sync::Notify` (`sync::Bell`); waiting calls wake and compare. So an app in the foreground hears of changes at once without polling every few seconds, and the server needs no push service.
- **Files:** `GET /api/files/:id` (one file), ranges on `/view`, thumbnails at 240/480/960, and resumable raw uploads (see "Files and encryption").

## Storage check (`trove/maintenance.rs`)

Compares `data/box/users/` with `files` (AkulavBox only). Files written in the last hour are skipped (an upload may be finishing).
- **Orphans** (no row): unreadable `.enc` files are deleted; readable `.plain` files of an existing owner are adopted into a "Recovered files" folder with a type sniffed from their first bytes. Folders of deleted accounts go too.
- **Missing** (row, no data): if the other variant (`.enc`/`.plain`) exists the row is pointed at it, otherwise it is removed through `purge_file()`.
- **Usage**: the storage counter (`trove.usage`) is reset to the sum of the user's file rows (trash included).

## Full backups (`backup/`)

- `.akbx` = `"AKBX" 0x01`, a plain JSON header (scrypt salt and cost, AES IV, a passphrase check value), the AES-256-CTR encrypted body, and an HMAC-SHA256 over header and ciphertext. Keys come from `scrypt(passphrase)`.
- Body: entries of `type | name | gzip flag | u64 length | bytes`: `manifest.json` (counts, schema, version, the `MASTER_KEY`, and `apps`: the apps whose folders it carries), `akulavbox.db` (a `VACUUM INTO` snapshot, gzip level 9), Tick's database as `apps/tasks/<path>` (snapshots, gzipped), then every `users/<id>/<file>` as stored (already encrypted, so not compressed), saved cookies, and every other file of the apps' folders as `apps/<app>/<path>`. Thumbnails, tools, temp files, `tmp/` and interrupted imports are left out. Entry names in the backup stay `users/…` and `private/…`, wherever those folders are on disk.
- Code: `format.rs` (the format and what goes in), `export.rs`, `restore.rs` (staging and the swap), `schedule.rs`, `cli.rs` (`akulavbox backup export|import|check`). Backups made by the Node server (10.x and older) restore here; backups made now carry schema 18, which 10.x refuses.
- Import stages into `data/import-staging/`, refuses backups with a newer schema, re-keys `.enc` files when the backup's key differs (same IV, old keystream off, new keystream on), and verifies the HMAC before writing `ready.json`. Nothing live changes until the next start: `apply_pending()` runs before the database opens, moves the current database, `users/`, cookies and the folder of every app the backup carries to `data/backups/pre-import-<time>/`, moves the staged data in, and clears the thumbnail cache. Migrations then bring an older backup up to date.
- The swap is journaled in `import-staging/swap.json`. Renames that fail with `EBUSY`/`EPERM`/`EACCES` (Windows: a file held open) are retried for 30 s, `EXDEV` falls back to copy and delete; a step that still fails puts everything back and writes `failed.json`, which the Admin page shows. A crash mid-swap resumes from the journal; if putting things back also fails, the server refuses to start rather than open an empty database. `data/akulavbox.pid` (`instance.rs`) stops a second server on the same folder from swapping, and the command-line tool never swaps.
- **Scheduled backups** (`backup/schedule.rs`): the settings live in the `settings` table under `backup.schedule` (`settings.rs`; secrets in it are sealed with AES-256-GCM under a key derived from `MASTER_KEY`, so after a restore onto another key they read as missing). It sleeps until the next slot, then exports into `<dir>/akulavbox-auto-<local time>.akbx` (written as `.part`, then renamed) when the next slot after the later of the last run and the last schedule change has passed, so a missed slot runs once at start. The newest `keep` files matching that name are kept; nothing else in the folder is touched. `BACKUP_PASSPHRASE` overrides the stored passphrase.

## Activity log (`activity.rs`)

- `activity::log` adds a row to `activity` (who, from the signed-in account or the name tried for a failed sign-in, and the address). It never throws. Rows go after `ACTIVITY_DAYS` (default 180) and beyond 50,000.
- Actions: `auth.*` (sign-in, failed, locked), `account.*`, `admin.user_*`, `share.*`, `backup.*`, `admin.storage_cleaned`, `admin.server_restart`. The Admin filter groups them by prefix. Delete-user removes the account's own rows; the admin's "deleted account" row stays.
- A restore applied (or refused) at startup is logged once the server listens, since the swap runs before the database opens.
- **Password guesses** (`limits.rs`): 10 failures in 15 minutes lock an address, an account name, or the "current password" of an account (changing the password or the username). An attempt is counted before the password is checked, so many at once can't slip past.
- **The change log** (`changes.rs`): a middleware records every successful non-GET request to an app (Trove's `/api/…` minus the account's own routes, and `/tasks/`) as `change.<app>`, with a readable target ("Tick: Added tasks “Call the bank”") and the method and path as detail. New routes are covered without logging them by hand. The account comes from the token or the session cookie.
- **What an AI connector did**: the `via` column names who acted for the account ("AI connector “Claude”"). Requests the connector makes in the process (`connector/tools.rs` `Ctx::call`) carry a one-time id in `x-akb-via` that only the server knows, so a request from outside can't claim it. A write tool's call is also logged as `connector.<app>` (tool name, arguments cut short). The tool `akulavbox_changes` reads the account's own entries, only for the apps the token may read; Server settings → Activity filters them as "Changes in apps" and "AI connectors".

## The launcher, sign-in and the Admin console (`hub/`, `account/`)

- Plain HTML and ES modules with no framework and no build step, styled with the same tokens as AkulavBox (`hub/hub.css`); `hub/common.js` holds the session, `api()`, toasts, dialogs and icons. AkulavBox's own icons and install manifest are in `hub/brand/` and served at the site's root (`/favicon.ico`, `/apple-touch-icon.png`, …).
- **Versioned files** for every app's page: see "Page assets". The launcher also shows a Reload button when its script fails or the server doesn't answer within 15 seconds.
- `/` (`index.html`, `home.js`): the apps of the signed-in account (`GET /api/apps`) with what each stores, and the account's storage split by app. Links from before 4.0 (`/#/files/…`) are forwarded to `/box/`.
- `/login` (`login.html`, `login.js`): signs in, then goes to `?next=` (a path on this server only). It lists the apps from `GET /api/apps/catalog` (the one list in `apps.rs`).
- `/connect` (`connect.html`, `connect.js`): the account's AI connectors. `/oauth/authorize` (`authorize.html`, `authorize.js`): an AI app asks to connect.
- `/admin` (`admin.html`, `console.js`): accounts with their one storage space (`GET /api/admin/console`), the apps' status, and the account actions of `account/admin.rs`. Its header links to Server settings.
- `/profile` (`profile.html`, `profile.js`): the signed-in account for every app: picture (cropped with Cropper from `hub/lib/`, loaded on demand), username, password, recent sign-ins (`GET /api/user/activity`), sign out other devices and the storage space. Each app's own settings (Trove settings: link download cookies, the XXX section, the background) stay in the app.
- `/settings` (`settings.html`, `settings.js`, admins only, also in the account menu): **Server settings**, AkulavBox's and not one app's. Tabs in the hash: `#dashboard` (the server, the link downloader, a link to the Admin console), `#storage` (the disk and the storage check), `#backups` (download, schedule and restore a full backup, restart) and `#activity` (the log). Trove's old `#/admin/<tab>` links forward here, and `#/profile` to `/profile`.

## Frontend (`apps/trove/public/`)

- Trove's page. No build step: `index.html` defines an import map (Vue from `/hub/vendor/vue.js`, the server's copy), the Tailwind theme (a `<style type="text/tailwindcss">` that `npm run build-css` compiles into `tailwind.css`), the design tokens (CSS variables per theme), and `modulepreload` hints for every module.
- Served at `/box/` (its files stay at the root paths, so `index.html` is unchanged). Signing in and out goes through `/login`.
- `app.js` holds the shell: hash routing (`#/files/<folder>`, `#/albums/<col>/<album>`, …), the top navigation bar (bottom bar on phones), account menu, banners, and shortcuts.
- Its own settings are `pages/Settings.js` (`#/settings`): link download cookies, the XXX section, the background animation. The account and the server are AkulavBox's (`/profile`, `/settings`).
- `lib/` holds shared state and services: `api.js` (fetch wrapper, session, version check, `sleep`, `waitOnline`), `upload.js` (parallel chunked uploads, cancel and retry, folder drops), `trash.js` (move to trash + Undo), `player.js` (one global `<audio>`), `library.js` (thumbnails, covers, filters, sorting), `songs.js` (video-to-song conversions in progress), `lists.js` (long lists), `ui.js` (toasts and dialogs).
- **Long lists** (`lib/lists.js`): `useRenderLimit` renders a chunk of a list and adds the next one when a marker after it nears the viewport; the rendered list is always a prefix, so indexes match the full list. `useSelection` keeps selected ids in an array with a Set for lookups. Use both for any list that can reach thousands of items.
- **Artwork** (`Art` in `components/Library.js`): music uses the 16:9 frame of video covers everywhere. A wide picture fills it; a square album cover is shown whole over a blurred copy of itself.
- JSON answers over 4 KB are gzip-compressed when the browser accepts it.
- `pages/` has one component per section. `components/` holds the shared UI: Shell (toasts, upload tray, player), FileViewer, Library (thumbnails, artwork, editors), Brand, and Icon.
- Motion lives in CSS (`.stagger`, `.rise`, `.lift`, `.page-*` transitions, `.app-bg`). It is turned off by `prefers-reduced-motion` or `html[data-motion="off"]` (Trove settings).
