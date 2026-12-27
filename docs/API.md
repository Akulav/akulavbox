# API reference

Every HTTP route of the AkulavBox server, checked against the routers in `server/src/account/mod.rs`, `server/src/trove/routes/mod.rs`, `server/src/backup/mod.rs`, `server/src/connector/routes.rs`, `server/src/tasks/mod.rs` and the fallback in `server/src/main.rs`. Each entry gives the method and path, who may call it, its input, its answer, its errors, and what it does, how it works and why it exists.

Contents: [Conventions](#conventions) · [Pages and static files](#pages-and-static-files) · [Server and sign-in](#server-and-sign-in) · [Native apps: devices](#native-apps-device-sign-in) · [Browser session](#browser-session-and-the-shared-cookie) · [Account](#account) · [Admin](#admin) · [Backups](#backups-admins) · [Trove: folders and files](#trove-folders-and-files) · [Uploads](#trove-uploads) · [Viewing and thumbnails](#trove-viewing-sharing-and-thumbnails) · [Sync](#trove-sync-for-native-apps) · [Trash](#trove-trash) · [Library](#trove-library) · [Video and book collections](#trove-video-and-book-collections) · [Photo collections and albums](#trove-photo-collections-and-albums) · [Music](#trove-music) · [Link downloads](#trove-link-downloads) · [Zips](#trove-zips) · [Tick](#tick-tasks) · [AI connector](#ai-connector) · [OAuth](#oauth-21-for-ai-apps)

## Conventions

**Base URL.** The server answers at its own origin (`PUBLIC_URL` when set, else the request's host, or `X-Forwarded-Host`/`X-Forwarded-Proto` from a trusted proxy). Everything is JSON (`application/json; charset=utf-8`) unless an entry says otherwise. JSON answers over 4 KB are gzipped when the client accepts it.

**Who may call (the "Auth" line).**

| Auth | Means | How it is sent |
| --- | --- | --- |
| Public | Anyone | — |
| Signed in | Any account | `Authorization: Bearer <token>`, or `?token=<token>` (for URLs used as `<img>`/`<video>` sources). The token is a browser JWT (from `/api/login`) or a device access token (`akbm_…`, from `/api/auth/token`) |
| Admin | An account with the `admin` role | As above |
| Form token | Signed in, through a form post | A `token` field in a `application/x-www-form-urlencoded` body, so a browser can stream a download straight to disk |
| Cookie | The `akb_session` cookie | HttpOnly, SameSite=Lax. Only Tick and the four `/api/session…`/`/api/logout` routes read it. **The rest of `/api` never reads the cookie**, so other sites can't make it act for you |
| Tick | Cookie, plus `X-Requested-With: tasks` on every change | See [Tick](#tick-tasks) |
| Connector | `Authorization: Bearer akb_…` | A connector token from `/connect` or OAuth. Only `/mcp` and `/api/connector/tools…` take them |

A token is checked once per request (`http::context`), against the account's `token_version`: a password change, "sign out everywhere" or an admin's sign-out ends older tokens at once. Browser JWTs last `TOKEN_TTL` (default 7 days) and slide: an API call (header, not `?token=`) with a token more than a day old gets a fresh one in the `X-Refresh-Token` response header, which the page stores. Device tokens never slide; native apps refresh them themselves.

**Errors.** `{ "error": "<a sentence to show the person>" }` with a 4xx or 5xx status; a few add fields (`code`, `size`). `400` bad input, `401` sign in again (or wrong password on sign-in), `403` not allowed (admins only, a section turned off, a cross-site request), `404` not found or not yours (never "exists but isn't yours"), `409` conflict (out-of-order chunk, a job already running), `413` too large, `429` rate limited, `507` the server's disk is full, `500` a bug (logged with details on the server; the answer says only "Something went wrong on our side").

**Ids.** Accounts, files, folders, albums, playlists, collections, devices and download jobs have UUID-like string ids. Tick's ids are integers. Times are ISO 8601 strings (`2026-12-20T10:00:00.000Z`) or SQLite's `YYYY-MM-DD HH:MM:SS` (UTC) where the column is SQLite-made; device token expiries are seconds.

**Limits.** JSON bodies: 1 MB by default. Upload chunks: up to 50 GB per request (`UPLOAD_MAX`). Thumbnails uploaded by the browser: 3 MB. Backup chunks: 32 MB. Strings are trimmed and capped at the route.

**Security headers** on every answer: a strict `Content-Security-Policy` on pages (inline scripts allowed by hash only), `X-Content-Type-Options: nosniff`, `Referrer-Policy: same-origin` (so `?token=` URLs never leak), `X-Frame-Options: SAMEORIGIN` and `Cross-Origin-Opener-Policy: same-origin` (except on `/shared/`), a `Permissions-Policy` that turns off camera, microphone, location, payment and USB, and HSTS over HTTPS. CORS: only the origins in `CORS_ORIGINS`, except the connector routes, which answer any origin since they take bearer tokens only.

## Pages and static files

The web pages. They are HTML (Trove's and Tick's are Vue apps), versioned by `assets.rs`: every script, stylesheet and module import carries `?v=<revision>` and is cached for a year; the page itself is revalidated with an `ETag`. Each page has its own CSP.

| Method | Path | Auth | Answer |
| --- | --- | --- | --- |
| GET | `/` | Public (the page signs in) | The launcher: the account's apps and storage |
| GET | `/login` | Public | The sign-in page. `?next=/path` comes back there after signing in; `?out=1` after signing out |
| GET | `/admin` | Public (admins only inside) | The Admin console |
| GET | `/settings`, `/profile` | Public (signed in inside) | Account settings and profile |
| GET | `/connect` | Public (signed in inside) | AI connectors: make and revoke connector tokens |
| GET | `/oauth/authorize` | Public (signed in inside) | The OAuth approval page (see [OAuth](#oauth-21-for-ai-apps)) |
| GET | `/box`, `/index.html` | Public | 301 to `/box/` (old links) |
| GET | `/box/` | Public (signed in inside) | Trove's page |
| GET | `/box/manifest.webmanifest` | Public | Trove's install manifest (its icons stay at the site root) |
| GET | `/favicon.ico`, `/favicon.svg`, `/favicon-32x32.png`, `/favicon-96x96.png`, `/icon-192.png`, `/icon-512.png`, `/apple-touch-icon.png`, `/apple-touch-icon-precomposed.png`, `/manifest.webmanifest` | Public | AkulavBox's icons and install manifest, from `hub/brand/` (cached a day) |
| GET | `/hub/vendor/{file}` | Public | `vue.js` without a revision, for pages and scripts from before 5.2: gzipped once, with an ETag, revalidated daily. Other names: 404 |
| GET | `/tasks`, `/tasks/`, `/tasks/{*rest}` | Cookie | Tick's page (`/tasks` redirects to `/tasks/`). Its page paths (`/tasks/today`, `/tasks/list/3`, …) answer the page too, so links and reloads work; files under `/tasks/` (scripts, styles) are served versioned. Signed out: redirect to `/login?next=…` |
| GET | anything else | Public | The fallback (`hub::static_or_404`): files under `/hub/` (fonts cached a month), then Trove's files at the root (icons, fonts, a day), else the 404 page. Paths are joined safely (`safe_join`), so `..` can't leave those folders |

**Why the pages are served this way.** One binary serves everything with no build step for scripts; the revision on every import means a new version is picked up on the next load, while unchanged files are never downloaded again. Versioned assets that are already in memory are answered on the request's own worker; only a file not yet read goes to the blocking pool.

## Server and sign-in

### GET `/api/health`
- **Auth:** Public. **Answer:** `{ ok: true, name, version, author }`.
- A liveness check for service managers and the sign-in page. It touches nothing.

### GET `/api/server` · GET `/.well-known/akulavbox`
- **Auth:** Public.
- **Answer:**
  ```json
  { "name": "AkulavBox", "version": "11.1.0", "author": "Akulav", "api": 1,
    "instance": "<24 hex>", "url": "https://box.example.com", "https": true,
    "apps": [{ "id": "box", "name": "Trove", "path": "/box/", "color": "#…" }, …],
    "auth": { "password": true, "device_tokens": true, "token_endpoint": "/api/auth/token",
              "refresh_endpoint": "/api/auth/refresh", "revoke_endpoint": "/api/auth/revoke",
              "access_ttl": 3600, "refresh_ttl": 7776000 },
    "capabilities": { "devices": true, "sync": true, "status_wait": 30, "thumbnails": [240, 480, 960],
                      "range_download": true, "resumable_upload": true, "raw_upload": true,
                      "upload_chunk_max": 53687091200, "downloads": true, "tasks": true,
                      "connector": true, "push": false } }
  ```
- **What:** discovery for native apps. An app given only a server address calls this to check that it is an AkulavBox, which API version it speaks (`api`, raised only for breaking changes) and what it can do.
- **How:** `instance` is an HMAC of the server's `JWT_SECRET`, so it is stable across restarts and upgrades and tells two servers at the same address apart (an app can drop its cache when it changes) without revealing the secret. `downloads` is whether yt-dlp is ready. `push: false`: there is no push service; apps use `/api/sync/status?wait=` instead.
- **Why the `.well-known` path:** an app can find the server at a site's root by convention.

### POST `/api/login`
- **Auth:** Public. **Body:** `{ username, password }`.
- **Answer:** `{ token, role, id, username, weak_password }`, and sets the `akb_session` cookie (the same JWT, 7 days). `weak_password` is true when the password is shorter than the minimum (accounts from before the rule), so the page can ask for a new one.
- **Errors:** 400 `Username and password are required`; 401 `Invalid credentials`; 429 `Too many failed sign-ins. Try again in N minutes.`
- **How:** 10 failures from one address, or for one name, block that address or name for 15 minutes. A name that doesn't exist takes the same time as a wrong password (a dummy bcrypt hash is checked), so names can't be probed. Every attempt is in the activity log (`auth.login`, `auth.login_failed`, `auth.locked`) with the browser in `detail`.

## Native apps: device sign-in

Browser sessions are stateless JWTs, which can't be listed or revoked one by one. Native apps get **device sessions** instead (table `device_sessions`, migration 18): one row per signed-in device, with an access token (`akbm_…`, 1 hour) and a refresh token (`akbd_…`, 90 days). Both are random; only their SHA-256 is stored. An access token works everywhere a JWT does (`Authorization: Bearer akbm_…`). A refresh replaces both tokens, and **presenting a refresh token that was already replaced signs the device out** (it must have been copied), logged as `auth.device_token_reused`. A device stays valid only while the account's `token_version` is the one it signed in with. At most 50 devices per account: signing in a 51st removes the one unused longest. Expired rows are swept hourly. Token answers carry `Cache-Control: no-store`.

### POST `/api/auth/token`
- **Auth:** Public. **Body:** `{ username, password, device_name?, platform?, app_version? }` (`device_name` ≤ 80 characters, default "Device"; the others ≤ 40).
- **Answer:** `{ access_token, token_type: "Bearer", expires_in: 3600, refresh_token, refresh_expires_in: 7776000, device: { id, name, platform, app_version, created_at, last_used_at, last_ip, current }, user: { id, username, role, … } }`.
- **Errors:** the same as `/api/login` (400, 401, 429), with the same rate limits, since both go through `login::sign_in`.
- Logged as a sign-in with `Device "name" (platform)` as the detail, so it shows in the account's recent sign-ins.

### POST `/api/auth/refresh`
- **Auth:** Public (the refresh token is the credential). **Body:** `{ refresh_token }`.
- **Answer:** the same as `/api/auth/token`, with new tokens; the old ones stop working at once.
- **Errors:** 401 `{ error: "This device was signed out. Sign in again.", code: "invalid_grant" }` when the token is unknown, expired, reused, or the account signed out everywhere. The app should then forget its tokens and show sign-in.

### POST `/api/auth/revoke`
- **Auth:** Public. **Body:** `{ refresh_token? }`; the access token in `Authorization`, if any, is used too.
- **Answer:** `{ success: true }`, whether or not the token existed (so it can't be used to test tokens).
- Signs this device out. It works with an expired access token, so "sign out" always succeeds on the phone.

### GET `/api/devices`
- **Auth:** Signed in. **Answer:** `{ devices: [{ id, name, platform, app_version, created_at, last_used_at, last_ip, current }] }`, most recently used first; `current` marks the device asking.
- `last_used_at` and `last_ip` are written at most once a minute per device, so a busy app doesn't write on every request.

### PATCH `/api/devices/{id}`
- **Auth:** Signed in. **Body:** `{ name }` (≤ 80). **Answer:** `{ success: true }`.
- **Errors:** 400 `Give the device a name.`; 404 `Device not found` (also another account's).

### DELETE `/api/devices/{id}`
- **Auth:** Signed in. **Answer:** `{ success: true }`. **Errors:** 404 `Device not found`.
- Signs that device out (a lost phone); it takes effect on its next request. Logged as `account.device_signed_out`.

## Browser session and the shared cookie

Trove's page and the launcher keep the JWT in local storage and send it as a bearer token. Tick has no token of its own: it reads the same JWT from the `akb_session` cookie. These routes keep the two in step.

| Method | Path | Auth | Input | Answer | Errors |
| --- | --- | --- | --- | --- | --- |
| POST | `/api/session` | Signed in | — | `{ success: true }` and sets `akb_session` to this token (a device token gets a JWT for the cookie instead, so an app's web view can open Tick) | 401 |
| POST | `/api/session/resume` | Cookie, same origin | — | `{ token, id, username, role }`: the cookie's token, for a page that lost its stored one | 403 `Cross-site request refused.`, 401 `Not signed in` |
| GET | `/api/session/me` | Cookie | — | `{ id, username, role, avatar, apps: [{ id, name, path, color }] }` for the shared account menu (`hub/account.js`); `avatar` is `/api/session/avatar?v=<version>` or null | 401 |
| GET | `/api/session/avatar` | Cookie | `?v=` | The profile picture (PNG, JPEG, WebP or GIF), cached until `v` changes | 401, 404 `No profile picture` |
| POST | `/api/logout` | Cookie, same origin | — | `{ success: true }`, clears the cookie | 403 |
| GET | `/api/apps` | Signed in | — | `{ user, name, version, apps: [{ id, name, path, color, tagline, summary, bytes, … }], space }`: the launcher's apps with what each one stores, and the account's storage | 401 |
| GET | `/api/apps/catalog` | Public | — | `{ name, version, apps: [{ id, name, path, tagline, short, color }] }`: names and colours only, for the signed-out sign-in page | — |

**Why same-origin checks:** `resume` and `logout` act on the cookie, so they compare `Origin`/`Sec-Fetch-Site` with the server and refuse other sites, on top of SameSite=Lax.

## Account

All signed in; every query is scoped to the caller's own account.

### GET `/api/user/profile`
- **Answer:** `{ id, username, role, quota_bytes, used_bytes, trove_bytes, trash_bytes, profile_image, created_at, show_xxx, space }`. `used_bytes` is the whole account's storage (every app); `trove_bytes` is Trove's part; `space` describes the storage (`used_bytes`, `quota_bytes`, per app).

### PATCH `/api/user/profile`
- **Body:** `{ profile_image: "data:image/…;base64,…" | null }` (PNG, JPEG, WebP or GIF). **Answer:** `{ success: true }`. **Errors:** 400 `Invalid image`.
- The image's real type is checked from its bytes, not the data URL's label.

### PATCH `/api/user/settings`
- **Body:** `{ show_xxx: boolean }`. **Answer:** `{ success: true, show_xxx }`. **Errors:** 400 `Nothing to change`.
- Settings that follow the account to every device. `show_xxx` turns the XXX section on or off; while off, its folders, files and library answer 403 or are left out of lists, search and sync.

### PATCH `/api/user/username`
- **Body:** `{ username, password }`. **Answer:** `{ success: true, username, token }`.
- **Errors:** 400 `The password is incorrect.`, 429 after 10 wrong passwords in 15 minutes, a bad or taken name (1–32 letters, numbers, spaces, dots, dashes or underscores, unique in any case).
- Sessions stay signed in (tokens name the account's id, not its name); this one gets a fresh token carrying the new name.

### PATCH `/api/user/password`
- **Body:** `{ currentPassword, newPassword }` (8+ characters). **Answer:** `{ success: true, token }`.
- **Errors:** 400 `Current password is incorrect`, too short; 429 after 10 wrong passwords in 15 minutes (counted together with the username change).
- Raises `token_version`, which signs out every other browser and device; the caller gets a fresh token. When the caller is a device, that device is kept signed in.

### POST `/api/user/signout-others`
- **Answer:** `{ success: true, token }`. Signs out every other browser and device (a lost phone, a shared computer) the same way; the calling browser or device stays signed in.

### GET `/api/user/activity`
- **Answer:** `[{ at, action, detail, ip }]`: my 25 latest sign-in events (`auth.login`, `auth.login_failed`, `auth.locked`, device sign-ins), newest first, so a stranger's attempt stands out.

## Admin

All **Admin**; others get 403 `Admins only`. Every change is in the activity log.

| Method | Path | Body | Answer | Errors |
| --- | --- | --- | --- | --- |
| GET | `/api/admin/console` | — | `{ apps: [{ id, name, path, color, tagline, core, quota, status, … }], disk, storage_dir, version, … }`: the console's first screen | — |
| GET | `/api/admin/users` | — | Accounts with role, quota, usage (every app), Trove's files and trash, last sign-in | — |
| POST | `/api/admin/users` | `{ username, password, quota, role }` (`quota` in bytes, the account's storage shared by every app; `role`: `user` or `admin`) | `{ success, id, username }` | 400 `Username and password are required`, bad or taken name, short password |
| DELETE | `/api/admin/users/{id}` | — | `{ success: true }` | 400 `You cannot delete your own account.`, 404 |
| PATCH | `/api/admin/users/{id}/username` | `{ username }` | `{ success, username }` | 400, 404 |
| PATCH | `/api/admin/users/{id}/password` | `{ newPassword }` | `{ success: true }` | 400, 404 |
| PATCH | `/api/admin/users/{id}/quota` | `{ quota }` | `{ success: true }` | 400 `Invalid quota`, 404 |
| PATCH | `/api/admin/users/{id}/role` | `{ role }` | `{ success: true }` | 400 `There must be at least one admin.`, `You can’t remove your own admin rights.` |
| POST | `/api/admin/users/{id}/signout` | — | `{ success: true }` | 404 |
| GET | `/api/admin/system` | `?fresh=1` re-measures and looks at the download tools again | `{ disk: { total, free, used }, storage_dir, app_bytes, parts, totals, overcommit, version, schema, runtime, platform, uptime, memory: { rss }, cpu_ms, work: { jobs: { <status>: n }, processes: [{ name, pid, rss }], encode_threads } }` | — |
| GET | `/api/admin/storage-check` | — | `{ orphans, missing, usage, … }` with byte totals: files on disk with no row, rows with no data, drifted storage counters | — |
| POST | `/api/admin/storage-check/clean` | `{ orphans?, missing?, usage? }` (all on by default) | `{ success, deleted, freed_bytes, recovered, repaired, removed_rows, usage_fixed }` | — |
| GET | `/api/admin/activity` | `?kind=&user=&q=&before=&limit=` | `{ items: [{ id, at, user_id, username, action, target, detail, ip, via }], next, keep_days }`, newest first | — |

- **Deleting an account** removes everything it keeps in every app: Trove's files (through `purge_file`), folders, albums, playlists, library details, download jobs and cookies, its sync log, Tick's tasks, connector tokens and grants, and device sessions.
- **Password reset and sign-out** raise the account's `token_version`, so its browsers, devices and the cookie are signed out at once. A rename keeps sessions (tokens name the id).
- **Activity `kind`:** `signin`, `failed`, `account`, `share`, `backup`, `server`, `change` (every change in the apps and every AI tool call), `ai` (what AI connectors did; `via` names the connector). `before=<next>` pages to older rows. Rows are kept `keep_days`.
- **Storage check** compares the disk and the database; `clean` deletes orphans, drops rows whose data is gone (or recovers a file whose copy is under the other name, `.enc`/`.plain`), and recounts drifted counters.

## Backups (admins)

A full backup is one encrypted `.akbx` file of every account and app (format frozen since the Node server; old ones restore). Export streams it; import uploads it in resumable chunks, checks the passphrase at once, unpacks and verifies in the background, and the restore is swapped in at the next start.

| Method | Path | Auth | Input | Answer | Errors |
| --- | --- | --- | --- | --- | --- |
| GET | `/api/admin/backup` | Admin | — | `{ estimate, import: { running, step, done, total, error, staging, pending }, restored, schedule: { enabled, every, hour, weekday, keep, dir, default_dir, has_passphrase, passphrase_from_env, passphrase_unreadable, next_at, last, last_ok, running, done, total, timezone } }` | — |
| PUT | `/api/admin/backup/schedule` | Admin | `{ enabled, every: daily\|weekly, hour, weekday, keep, dir, passphrase? }` | The schedule status (never the passphrase, which is sealed with `MASTER_KEY`) | 400 |
| POST | `/api/admin/backup/schedule/run` | Admin | — | `{ success, started }`: a scheduled backup now, in the background | 409 `A scheduled backup is already running.` |
| POST | `/api/admin/backup/export` | Form token (admin) | form `token, passphrase` (8+) | A streamed `.akbx` file (`Content-Disposition: attachment`) | 403 `Admins only`, 400 short passphrase |
| GET | `/api/admin/backup/upload` | Admin | `?id=` | `{ size }`: how much of that upload arrived, to resume it | 400 `Bad upload id` |
| PUT | `/api/admin/backup/upload` | Admin | `?id=&offset=`, raw `application/octet-stream` body ≤ 32 MB | `{ success, size }` | 400 `Bad upload id or offset`, 409 `{ error: "Upload chunk out of order", size }` |
| POST | `/api/admin/backup/import` | Admin | `{ id \| server_path, passphrase }` | `{ success, started }` | 400 wrong passphrase or not a backup, 409 `An import is already running.` |
| DELETE | `/api/admin/backup/import` | Admin | — | `{ success: true }`: drops a staged restore | 409 `The import is still running.` |
| POST | `/api/admin/restart` | Admin | — | `{ success: true }`, then the server stops cleanly so the service manager restarts it (applying a staged restore) | — |

**How a restore works:** the backup is unpacked into a staging folder and verified file by file (entry names are checked against fixed patterns, so nothing is written outside it). At the next start the current data is moved aside and the staged copy swapped in; if that fails, the old data stays and `pending.failed` says why. Trove's tables, folded into the `akulavbox.db` snapshot by the backup, are moved back into `box/trove.db`. The sync log is not in backups (it is derived), so devices get `reset: true` on their next sync.

## Trove: folders and files

All **Signed in**, scoped to the caller's own files. Lists and lookups leave out trashed items. Library folders (photos, music, …) are **locked**: they can't be renamed, moved or deleted, and accept only their kind of file. The XXX folders are hidden while the section is off.

### GET `/api/directory` · `/api/directory/` · `/api/directory/{folder}`
- **Answer:** `{ folders: [{ id, name, parent_id, created_at, system_key, size_bytes, item_count, is_system, section?, accepts?, role? }], files: [{ id, filename, size_bytes, mime_type, created_at, is_encrypted, public_hash, folder_id, width, height, … }], currentPath: [{ id, name, system_key }] }`. Without an id: the top level.
- **Errors:** 404 `Folder not found`.
- `currentPath` is the breadcrumb from the top. `size_bytes`/`item_count` count a folder's whole subtree.

### GET `/api/search`
- **Query:** `q` (2+ characters). **Answer:** `{ files, folders }`: names that match, across every folder (up to 200 files and 50 folders). Under 2 characters: empty lists.

### GET `/api/folders/all`
- **Answer:** every folder of mine (`id, name, parent_id, system_key`), for move pickers.

### POST `/api/folders`
- **Body:** `{ name, parent_id? }`. **Answer:** `{ success, id }`. **Errors:** 400 `Folder name is required`; 404 `Parent folder not found`.

### POST `/api/folders/path`
- **Body:** `{ parent_id?, path: "Trip/Day 1" }`. **Answer:** `{ id }` of the deepest folder. **Errors:** 404 `Parent folder not found`.
- Finds or creates each folder of the path: folder uploads call it once per directory instead of one request per level.

### PATCH `/api/folders/{id}/name`
- **Body:** `{ name }`. **Answer:** `{ success: true }`. **Errors:** 400 `Folder name is required`, `Locked library folders can’t be renamed.`; 404.

### PATCH `/api/folders/{id}/move`
- **Body:** `{ folder_id }` (null: the top level). **Answer:** `{ success: true }`. **Errors:** 400 (into itself or one of its own folders, a locked folder), 404.

### DELETE `/api/folders/{id}`
- **Answer:** `{ success: true, trashed: true }`. **Errors:** 400 `Locked library folders can’t be deleted.`; 404.
- Moves the folder and everything in it to the trash (restorable for `TRASH_DAYS`).

### GET `/api/files/{id}`
- **Answer:** `{ file: { …the directory's file fields } }`. **Errors:** 404 `File not found` (also an XXX file while the section is off).
- One file with its details: a deep link, or a file the sync feed named.

### PATCH `/api/files/{id}/name` · `/api/files/{id}/move`
- **Body:** `{ name }` · `{ folder_id }`. **Answer:** `{ success: true }`. **Errors:** 400 `File name is required`, a locked folder that doesn't take this kind of file; 404.

### PATCH `/api/files/{id}/share`
- **Body:** `{ is_shared: boolean }`. **Answer:** `{ success, public_hash }` (`null` when unshared). **Errors:** 404.
- A shared file is readable by anyone at `/shared/<public_hash>`. Private files are stored encrypted (`.enc`, AES-256-CTR with `MASTER_KEY`); sharing writes a plain copy (`.plain`) first, then switches the database, then removes the old copy, so a viewer streaming the file at that moment never hits a missing file. Logged as a share.

### PUT `/api/files/{id}/content`
- **Body:** `{ content, base_size }`. **Answer:** `{ success, size_bytes, public_hash }`.
- **Errors:** 400 `Missing file content`, `Storage quota exceeded`; 404; 409 `This file was changed somewhere else since you opened it…` (its size isn't `base_size`); 413 over 5 MB.
- Saves a text file in place; it keeps its id, name, folder, album and playlist links and its public link.

### DELETE `/api/files/{id}`
- **Query:** `permanent=1` to delete for good. **Answer:** `{ success, trashed }`. **Errors:** 404.

### POST `/api/items/move`
- **Body:** `{ files: [], folders: [], folder_id }`. **Answer:** `{ success, moved, errors: [{ id, error }] }`: every item that can move does; `success` is false when any couldn't.

### POST `/api/items/trash`
- **Body:** `{ files: [], folders: [] }`. **Answer:** `{ success, trashed }`.

### POST `/api/files/dims`
- **Body:** `{ items: [{ id, w, h }] }`. **Answer:** `{ success, saved }`.
- Natural image sizes measured in the browser, so galleries lay out before images load.

## Trove: uploads

All **Signed in**. A file is sent in chunks into one `.part` file under `temp/`; each chunk is encrypted as it arrives and written at its byte offset (AES-CTR can start anywhere), so the last chunk only has to rename the file into place. Room is asked for before anything is stored (`Storage quota exceeded`), and the storage counter is updated when the file is filed. A retried chunk overwrites its own bytes. **If the connection drops mid-chunk, what arrived is kept**, so the client asks how much arrived and goes on from there. Unfinished uploads are swept after a day.

### POST `/api/files/upload`
- **Body:** multipart: `upload_id` (8–64 letters, digits, `-`, `_`), `chunk_index`, `total_chunks`, `offset`, `total_size`, `folder_id?`, then `file` (last). Trove's page sends 16 MB chunks.
- **Answer:** a middle chunk `{ success, chunk }`; the last `{ success, fileId }`.
- **Errors:** 400 `No file uploaded`, `Missing or invalid upload id`, `Storage quota exceeded` (`code: "QUOTA"` when it ran out mid-chunk), a locked folder that doesn't take this kind of file; 404 `Destination folder not found`; 409 `Upload chunk out of order, restart the upload`, `Upload expired, restart the upload`; 500 `Upload incomplete (… of … bytes arrived), try again`; 507 the disk is full.
- A refused upload's remaining bytes are read (up to a few chunks) before answering, so a browser shows the reason and not a network error.

### GET `/api/files/upload/{upload}`
- **Answer:** `{ upload_id, received }`: how many bytes of that upload the server has (0: start over). **Errors:** 400 `Missing or invalid upload id`.
- For resuming: after a dropped connection, send the rest from `received`.

### PUT `/api/files/upload/{upload}`
- **Query:** `offset` (default 0), `total_size?`, `name` (required on the last piece), `folder_id?`, `type?` (MIME), `last` (`1` on the last piece; when `offset` is absent the body is the whole file and `last` defaults to true). **Body:** the raw bytes (`application/octet-stream`).
- **Answer / errors:** as `POST /api/files/upload`, plus 400 `Bad offset`, `Give the file a name (?name=).`.
- **Why:** native apps upload in the background (iOS `URLSession` upload tasks), which send a file or a range of it as the raw body, not multipart. One `PUT` with no `offset` uploads a whole file; a large file goes in pieces, and a cut-off piece resumes from `GET`'s `received`.

## Trove: viewing, sharing and thumbnails

### GET `/api/files/{id}/view`
- **Auth:** Signed in (`?token=` works, for `<img>`, `<video>`, `<audio>`). **Query:** `download=1` for `Content-Disposition: attachment`.
- **Answer:** the file's bytes, decrypted on the fly, with its type, `Accept-Ranges: bytes` and `206 Partial Content` for `Range: bytes=…` (one range), an `ETag`, and a sandbox CSP so an uploaded file (HTML, SVG) can never run script on this origin.
- **Errors:** 404 `File not found`, `Missing on disk`; 416 for an unsatisfiable range.
- **How:** AES-CTR seeks, so a range starts decrypting at its own offset: scrubbing a video or resuming a download costs only the bytes sent.

### GET `/shared/{hash}`
- **Auth:** Public. **Answer:** a shared file, with ranges, `download=1`, and the same sandbox CSP. **Errors:** 404 (unshared, trashed, or unknown).

### GET `/api/files/{id}/thumb`
- **Auth:** Signed in (`?token=` works). **Query:** `w` (rounded up to 240, 480 or 960), `cached=1` to answer only from the cache.
- **Answer:** a JPEG, cached a year (the URL changes when the file does).
- **Errors:** 404 `No preview` (not an image or video), `Missing on disk`, `Not generated yet` (with `cached=1`: the browser then makes one and `PUT`s it).
- **How:** images are decoded (orientation applied), resized with SIMD (`fast_image_resize`) and encoded with `jpeg-encoder`, on the blocking pool, then cached under `thumbs/`. Video posters come from ffmpeg when it is installed, otherwise from the browser.

### PUT `/api/files/{id}/thumb`
- **Auth:** Signed in. **Query:** `w`, `ow`, `oh` (the original's size). **Body:** a JPEG or WebP ≤ 3 MB. **Answer:** `{ success: true }`.
- **Errors:** 400 `Empty thumbnail`; 404 `Image not found`.
- The browser stores a thumbnail it made (formats the server can't decode, video frames), so it is made once.

### GET `/api/thumbs/status`
- **Auth:** Public. **Answer:** `{ server: true }`: the server makes thumbnails itself (pages from older versions ask).

## Trove: sync for native apps

A phone keeps a copy of the file tree and asks only for what changed. **How:** `trove.sync_log` has one row per file and folder, its latest change, with a sequence number that only grows. SQLite triggers on `files` and `folders` fill it, so every path that writes them (uploads, moves, trash, downloads, edits, purges, deleting an account) is covered with no code of its own. A deletion leaves a tombstone, kept 90 days. **Why it isn't backed up:** it is derived from the tables; a restore or a rebuilt `trove.db` starts a new log with a new epoch, and cursors from before answer `reset: true`.

### GET `/api/sync/changes`
- **Auth:** Signed in. **Query:** `cursor?` (from the last answer; none: everything), `limit?` (1–1000, default 500).
- **Answer:**
  ```json
  { "cursor": "<epoch>.<seq>.<xxx>", "reset": false, "more": false,
    "folders": [{ "id": "…", "name": "…", "parent_id": null, "system_key": null, "created_at": "…" }],
    "files":   [{ "id": "…", "folder_id": "…", "filename": "…", "size_bytes": 1234, "mime_type": "image/jpeg",
                  "created_at": "…", "shared_url": null, "version": "<12 hex>", "width": 4000, "height": 3000,
                  "duration": null, "title": null }],
    "deleted": { "folders": ["…"], "files": ["…"] } }
  ```
- **Using it:** store `cursor` and call again with it. `more: true` means call again at once. `reset: true` means the cursor no longer applies (another epoch, the XXX section turned on or off, or older than the tombstones): drop the local copy and use this answer (and its pages) as the full list. `folders` and `files` are created or changed items with their current details; trashed items are in `deleted` (they come back as changes when restored). `version` changes whenever the file's contents do (its IV), for cache keys.
- Hidden items (the XXX section while it is off) are never listed.

### GET `/api/sync/status`
- **Auth:** Signed in. **Query:** `state?` (from an earlier answer), `wait?` (seconds, ≤ 30).
- **Answer:** `{ files_seq, storage: { used_bytes, quota_bytes }, downloads: { active, done, failed }, tasks: { open }, state, changed, version }`.
- **What:** a small summary for a badge or widget, and a **long poll**: with `state` and `wait`, the call answers as soon as anything in it changes (a file, a download finishing, a task), or when the time is up with `changed: false`. An app in the foreground stays current without asking every few seconds, and without a push service.
- **How:** an SQLite update hook rings a bell when Trove's files, folders or downloads, or Tick's tables, change; waiting calls wake and compare a fingerprint (`state`) of the summary.

## Trove: trash

All **Signed in**. Trashed items are deleted for good after `TRASH_DAYS` (default 30) by the hourly sweep, which goes through `purge_file`.

| Method | Path | Body | Answer |
| --- | --- | --- | --- |
| GET | `/api/trash` | — | `{ files, folders, total_bytes, total_files, days }`: the top trashed items (a trashed folder's contents come with it) |
| POST | `/api/trash/restore` | `{ files: [], folders: [] }` | `{ success, restored }`. An item whose folder is gone comes back at the top level |
| POST | `/api/trash/delete` | `{ files: [], folders: [] }` | `{ success, deleted }`: deleted for good, freeing storage |
| DELETE | `/api/trash` | — | `{ success, deleted }`: empties the trash |

## Trove: library

The library sections (photos, videos, music, books, XXX) are views of locked folders, with details stored per file (`media_meta`). All **Signed in**; the XXX ones answer 403 `The XXX section is turned off…` while the section is off.

| Method | Path | Input | Answer | Errors |
| --- | --- | --- | --- | --- |
| GET | `/api/library/folder/{key}` | `key`: `gallery`, `music`, `music_art`, `videos`, `video_covers`, `books`, `book_covers`, `xxx`, `xxx_covers` | `{ id }`, the folder (made on first use) | 404 `Unknown folder`, 403 |
| GET | `/api/library/{section}` | `section`: `photos`, `videos`, `books`, `music`, `xxx` | `{ folderId, items: [{ …file, title, participants, tags, details, date, series, rating, duration, thumb_file_id, progress, width, height, source_url, creator_url }] }` | 404 `Unknown section`, 403 |
| PATCH | `/api/library/meta/{file}` | Any of `title, participants, tags, details, date, series, rating, duration, thumb_file_id, progress, width, height` | The stored details | 404 `File not found` |
| POST | `/api/library/creator/{file}` | — | `{ creator_url }`: the page of a download’s creator on its site, looked up with yt-dlp (up to a minute) when it isn’t known yet; `""` when the site names none, `null` when it couldn’t be looked up now | 404 `File not found`, 400 `This file wasn’t downloaded from a link.` |
| POST | `/api/library/meta/bulk` | `{ file_ids, add_participants, remove_participants, add_tags, remove_tags, set: { … } }` | `{ success, updated }` | 400 `No files selected` |

`progress` is where playback or reading stopped, so it carries across devices. `source_url` is the link an item was downloaded from. `creator_url` is as above, with `null` also for downloads from before 11.3 that haven’t been looked up yet (the server does that slowly in the background).

## Trove: video and book collections

Ordered groups of videos (or XXX videos, or books). Deleting a collection keeps its items. All **Signed in**.

| Method | Path | Input | Answer | Errors |
| --- | --- | --- | --- | --- |
| GET | `/api/media-collections` | `?kind=videos\|xxx\|books` | `[{ id, kind, title, notes, favorite, cover_file_id, item_count, total_duration, display_cover_id, … }]` | 400 `Unknown kind`, 403 (XXX off) |
| POST | `/api/media-collections` | `{ kind, title, file_ids? }` | `{ success, id, added }` | 400 `Title is required`, `Unknown kind` |
| PATCH | `/api/media-collections/{id}` | `{ title?, notes?, cover_file_id? }` | `{ success: true }` | 400, 404 |
| DELETE | `/api/media-collections/{id}` | — | `{ success: true }` | 404 |
| PATCH | `/api/media-collections/{id}/favorite` | — (toggles) | `{ success: true }` | 404 `Collection not found` |
| GET | `/api/media-collections/{id}/items` | — | The items in order, with library details | 404 |
| POST | `/api/media-collections/{id}/items` | `{ file_ids }` | `{ success, added }` (ones already in it are skipped) | 404 |
| POST | `/api/media-collections/{id}/items/remove` | `{ file_ids }` | `{ success: true }` | 404 |
| PUT | `/api/media-collections/{id}/order` | `{ file_ids }` in the new order | `{ success: true }` | 404 |

## Trove: photo collections and albums

Photos are grouped as **collections** (top) holding **albums**. Removing an image from an album keeps the image. All **Signed in**.

| Method | Path | Input | Answer | Errors |
| --- | --- | --- | --- | --- |
| GET | `/api/collections` | — | Collections with album and image counts and a cover | — |
| POST | `/api/collections` | `{ title }` | `{ success, id }` | 400 `Title is required` |
| DELETE | `/api/collections/{id}` | — | `{ success: true }` (its albums go too; images stay) | 404 `Collection not found` |
| PATCH | `/api/collections/{id}/title` | `{ title }` | `{ success: true }` | 400 `Title is required`, 404 |
| PATCH | `/api/collections/{id}/notes` | `{ notes }` | `{ success: true }` | 404 |
| PATCH | `/api/collections/{id}/favorite` | — (toggles) | `{ success: true }` | 404 |
| PATCH | `/api/collections/{id}/cover` | `{ file_id }` | `{ success: true }` | 404 `Collection not found`, `Image not found` |
| GET | `/api/collections/{id}/images` | — | Every image in the collection's albums | 404 |
| GET | `/api/collections/{id}/albums` | — | Its albums with counts and covers | 404 |
| POST | `/api/collections/{id}/albums` | `{ title }` | `{ success, id }` | 400, 404 `Collection not found` |
| GET | `/api/collections/{id}/download` | — | A zip of the collection (see [Zips](#trove-zips)) | 404 |
| DELETE | `/api/albums/{id}` | — | `{ success: true }` | 404 `Album not found` |
| PATCH | `/api/albums/{id}/title` · `/notes` · `/favorite` | as for collections | `{ success: true }` | 400, 404 |
| PATCH | `/api/albums/{id}/cover` | `{ file_id }` | `{ success: true }` | 404 `Album not found`, `Image not found` |
| GET | `/api/albums/{id}/images` | — | The album's images in order | 404 |
| POST | `/api/albums/{id}/images` | `{ file_id }` | `{ success: true }` | 404 `Album not found`, `File not found` |
| POST | `/api/albums/{id}/images/bulk` | `{ file_ids }` | `{ success, added }` | 404 |
| POST | `/api/albums/{id}/images/remove` | `{ file_ids }` | `{ success: true }` | 404 |
| DELETE | `/api/albums/{id}/images/{file}` | — | `{ success: true }` | 404 |
| GET | `/api/albums/{id}/download` | — | A zip of the album | 404 |

## Trove: music

Songs are the audio files in the music folder. Playlists are ordered; removing a song from one keeps the song. All **Signed in**.

| Method | Path | Input | Answer | Errors |
| --- | --- | --- | --- | --- |
| GET | `/api/music/songs` | — | `{ songs: [{ …file, title, participants (artists), duration, thumb_file_id, … }], folderId }` | — |
| POST | `/api/music/songs/{id}/cover` | `{ cover_file_id }` (an image; null clears) | `{ success: true }` | 404 `File not found`, `Image not found` |
| GET | `/api/music/playlists` | — | `[{ id, title, favorite, cover_file_id, song_count, total_duration, total_bytes, display_cover_id }]` | — |
| POST | `/api/music/playlists` | `{ title }` | `{ success, id }` | 400 `Title is required` |
| DELETE | `/api/music/playlists/{id}` | — | `{ success: true }` | 404 |
| PATCH | `/api/music/playlists/{id}/title` | `{ title }` | `{ success: true }` | 400, 404 |
| PATCH | `/api/music/playlists/{id}/favorite` | — (toggles) | `{ success: true }` | 404 |
| PATCH | `/api/music/playlists/{id}/cover` | `{ cover_file_id }` | `{ success: true }` | 404 `Image not found` |
| GET | `/api/music/playlists/{id}/songs` | — | The songs in play order | 404 |
| POST | `/api/music/playlists/{id}/songs` | `{ file_id }` | `{ success, added }` (false when already in it) | 404 |
| POST | `/api/music/playlists/{id}/songs/bulk` | `{ file_ids }` | `{ success, added }` | 404 |
| POST | `/api/music/playlists/{id}/songs/remove` | `{ file_ids }` | `{ success, removed }` | 404 |
| DELETE | `/api/music/playlists/{id}/songs/{file}` | — | `{ success: true }` | 404 |
| PUT | `/api/music/playlists/{id}/order` | `{ file_ids }` in play order | `{ success: true }` | 404 |

## Trove: link downloads

Paste a link; the server downloads it with yt-dlp (and ffmpeg) into the library. Jobs are rows in `downloads`, run one at a time per kind of work, and survive restarts: a queued job's work folder (`temp/dl-<id>`) is kept, and yt-dlp resumes from its `.part` files (`--continue`), so a restart or a network drop doesn't start a large download over. Network failures are retried. Links are checked before anything is fetched: only `http`/`https`, and never a private, loopback, link-local or otherwise internal address (IPv4 and IPv6, including IPv4 hidden in IPv6 forms such as `::ffff:`, `::a.b.c.d`, NAT64 `64:ff9b::/96` and 6to4 `2002::/16`). yt-dlp and ffmpeg are run with argument lists (no shell), with `--` before the link. All **Signed in** unless noted.

### GET `/api/downloads/status`
- **Answer:** `{ enabled, available, ytdlp, ffmpeg, av1, encode_av1, convert, installing, step, error }`. Tools are installed into `data/tools/` on first use (`AUTO_INSTALL_TOOLS`).

### GET `/api/downloads`
- **Query:** `kind?` (`video`, `audio`, `xxx`). **Answer:** my unfinished jobs plus the 60 latest finished: `[{ id, url, kind, status, title, progress, speed, eta, error, file_id, created_at, … }]`. `status`: `queued`, `probing`, `downloading`, `encode_wait` (waiting for the AV1 encoder), `converting`, `processing`, `done`, `error`, `cancelled`, or `expanded` (a playlist that became one job per entry). `progress` and `speed` of running jobs come from memory, not the database.

### POST `/api/downloads`
- **Body:** `{ url, kind }` (`video`, `audio`, or `xxx`: a video saved to the XXX section). Several links can be separated by spaces or lines. `akulavbox:video/<fileId>` re-queues a video-to-song conversion (`?trash=1` at the end when its video goes to the trash afterwards).
- **Answer:** `{ success, ids }`.
- **Errors:** 400 `Paste a link first.`, a link that isn't allowed; 403 `Link downloads are turned off on this server.`, `The XXX section is turned off…`; 404 `That video is no longer in your library.`

### POST `/api/downloads/trim`
- **Body:** `{ file_id, start, end, exact?, copy? }` (seconds; `end` must be finite and after `start`). **Answer:** `{ success, id }`.
- Keeps `start..end` of my video or song. `exact` re-encodes for a frame-accurate cut (otherwise it cuts at keyframes, fast); `copy` saves a new file instead of replacing. Queued as an internal job (`akulavbox:trim/<id>?…`).

### POST `/api/downloads/av1`
- **Body:** `{ file_ids }`. **Answer:** `{ success, ids, skipped }`. Re-encodes my videos to AV1 in place; ones already AV1 or already queued are skipped, and the original is kept when AV1 isn't smaller. Needs `status.encode_av1`.

### POST `/api/downloads/from-videos`
- **Body:** `{ file_ids, delete_videos? }` (up to 5,000 ids; one listed twice counts once). **Answer:** `{ success, ids, skipped }`: the jobs, and how many videos already had one waiting.
- **Errors:** 400 `Pick one or more videos from your library.`, more than 5,000, or every video already queued (`Those videos are already being saved as songs.`).
- Saves my videos' sound as songs (same title, creator, tags and artwork), one job per video in the audio queue. Needs ffmpeg.
- With `delete_videos: true` each video moves to the trash **after** its song is stored, in the same database transaction, and only when the song is as long as the video; otherwise the video stays. The finished job's `error` field carries the note (`The video is in the trash`, `Already in your music. The video is in the trash`, `The song is shorter than the video, so the video was kept`).

### GET · PUT · DELETE `/api/downloads/cookies`
- **GET answer:** `{ saved, sites, updated_at }` (never the values). **PUT body:** `{ text }`: a Netscape `cookies.txt` or a JSON export. **DELETE answer:** `{ success }`.
- My sign-in cookies for age-restricted or members-only videos, sealed with `MASTER_KEY` and passed to yt-dlp as a temporary file for my own jobs only.

### DELETE `/api/downloads/{id}`
- **Answer:** `{ success: true }`. **Errors:** 404 `Download not found`. Cancels a running job (its process is stopped), or removes a finished one from the list.

### POST `/api/downloads/clear`
- **Answer:** `{ success, removed }`: removes my finished jobs from the list.

### POST `/api/downloads/tools`
- **Auth:** Admin. **Body:** `{ action: "install" | "update" }`. **Answer:** `{ success, started }`. Reinstalls the tools, or updates yt-dlp, in the background; poll `/status`.

## Trove: zips

Zips are streamed as they are made (media and archives stored as they are, since they don't shrink; other files deflated), so a large download starts at once and uses little memory. Names inside are made unique and safe.

| Method | Path | Auth | Input | Answer | Errors |
| --- | --- | --- | --- | --- | --- |
| GET | `/api/folders/{id}/download` | Signed in (`?token=`) | — | A zip of the folder and its subfolders | 404 `Folder not found` |
| GET | `/api/collections/{id}/download` | Signed in | — | A zip of a photo collection, one folder per album | 404 `Collection not found` |
| GET | `/api/albums/{id}/download` | Signed in | — | A zip of an album | 404 `Album not found` |
| POST | `/api/zip` | Form token | form `token, files, folders` (comma-separated ids), `name` | A zip of the selection | 404 `Nothing to download` |

`/api/zip` is a form post (not `fetch`) so the browser streams the file straight to disk instead of holding it in memory.

## Tick (tasks)

**Auth: Tick.** Tick signs in with the `akb_session` cookie (the same JWT as the rest of AkulavBox, set by `/api/login` and `/api/session`). Every request that changes something (`POST`, `PATCH`, `PUT`, `DELETE`) must carry `X-Requested-With: tasks`, which a cross-site form can't send: 403 `Missing CSRF header` otherwise. Signed out: 401 `Not signed in`. Every path is under `/tasks/api`. Ids are integers, dates `YYYY-MM-DD`, times `HH:MM`. Tick's data is its own SQLite file (`data/tasks/`). Unknown paths answer 404 JSON; a 5xx never reveals details.

**A task:** `{ id, title, notes, listId, dueDate, dueTime, priority (0–3), flagged, tags: [], checklist: [{ text, done }], repeat: { every, unit: day|week|month|year, weekdays? } | null, status: todo|done, position, createdAt, updatedAt, completedAt }` (checklist items also have an `id`).

| Method | Path | Input | Answer | Errors |
| --- | --- | --- | --- | --- |
| GET | `/health` | — (no sign-in) | `{ ok: true, version }` | — |
| GET | `/bootstrap` | — | `{ user, prefs, lists, groups, tasks }`: everything the page needs at once | 401 |
| GET | `/tasks` | — | `{ tasks }`: every open task | 401 |
| POST | `/tasks` | Task fields (`title` required) | 201 `{ task }` | 400 (no title, `That list doesn’t exist any more.`, bad date or repeat) |
| GET | `/tasks/done` | `?offset=&limit=&listId=&groupId=&from=&to=` | `{ total, items }`, newest first | 400 |
| GET | `/tasks/{id}` | — | `{ task }` | 404 `That task doesn’t exist any more.` |
| PATCH | `/tasks/{id}` | Any task fields, `today?`, `undoNext?` | `{ task, next }`: `next` is a repeating task's new copy when it is ticked off; `undoNext` takes it back. `today` (`YYYY-MM-DD`, in the body or query) is the person's own date, from which the next repeat is counted | 400, 404 |
| DELETE | `/tasks/{id}` | — | `{ success: true }` | 404 |
| POST | `/tasks/reorder` | `{ ids }` in the new order | `{ success: true }` | 400 `Send the ids in their new order.` |
| POST | `/tasks/clear-done` | `{ listId? }` | `{ removed }`: deletes done tasks | — |
| GET | `/lists` | — | `{ lists: [{ id, name, color, icon, position, groupId, open, done }], groups: [{ id, name, position }] }` | — |
| POST | `/lists` | `{ name, color, icon, groupId? }` | 201 `{ list }` | 400 (no name, `You can have at most 200 lists.`, `That group doesn’t exist any more.`) |
| PATCH | `/lists/{id}` | `{ name?, color?, icon?, groupId? }` (`groupId: null` takes it out of its group) | `{ list }` | 400 `That group doesn’t exist any more.`; 404 `That list doesn’t exist any more.` |
| DELETE | `/lists/{id}` | `?tasks=delete` deletes its tasks too (else they go to the Inbox) | `{ success: true }` | 404 |
| POST | `/lists/reorder` | `{ ids }` | `{ success: true }` | 400 |
| POST | `/groups` | `{ name, listIds? }`: a group of lists, and the lists that move into it | 201 `{ group, lists }` (every list) | 400 (no name, a list that isn't there, `You can have at most 100 groups.`) |
| PATCH | `/groups/{id}` | `{ name?, listIds? }` (`listIds` replaces the lists it has) | `{ group, lists }` | 400; 404 `That group doesn’t exist any more.` |
| DELETE | `/groups/{id}` | — (its lists stay, in no group) | `{ success: true }` | 404 |
| POST | `/groups/reorder` | `{ ids }` | `{ success: true }` | 400 |
| GET | `/tags` | — | `{ tags: [{ name, count, open }] }`: tags in use | — |
| PATCH | `/tags/{tag}` | `{ name }` | `{ changed }`: renamed on every task | 400 `The new name can’t be empty.` |
| DELETE | `/tags/{tag}` | — | `{ changed }`: removed from every task | — |
| GET | `/prefs` | — | `{ prefs: { weekStart, startView, sort } }` | — |
| PATCH | `/prefs` | `{ weekStart? (0 Sunday, 1 Monday), startView? (inbox, today, upcoming, all), sort? }` | `{ prefs }` | 400 `The week starts on Sunday (0) or Monday (1).`, `Start in Inbox, Today, Upcoming or All.`, `Unknown sort order.` |

**Why a cookie:** Tick was a separate app; it keeps cookie sign-in so it never stores a token in the page, and the CSRF header guards it. Native apps reach Tick by calling `POST /api/session` with their device token, which sets a cookie for their web view, or through the connector's `tick_*` tools.

## AI connector

Lets an AI app read, and when allowed change, every app of an account. **Auth: Connector** (`Authorization: Bearer akb_…`): a token made at `/connect`, or one an AI app got through OAuth. A token's scopes say per app (`box`, `tasks`) `read` or `write`; it sees only the tools of apps it may use, and tools that change something only with `write`. 240 calls a minute per token (then 429). These routes answer any origin (CORS), since they take bearer tokens only, never cookies. Every tool call is in the activity log with the connector's name.

### POST `/mcp`
- **Body:** a JSON-RPC message, or a batch, of the [Model Context Protocol](https://modelcontextprotocol.io) (Streamable HTTP, stateless, JSON answers): `initialize`, `ping`, `tools/list`, `tools/call`, `resources/list` and `prompts/list` (empty). Notifications → 202.
- **Answer:** JSON-RPC results. Tool results are MCP content (text, `structuredContent` for objects, images for `trove_read_file`); a failed tool is `isError: true` with the sentence.
- **Errors:** 401 with `WWW-Authenticate: Bearer resource_metadata="…/.well-known/oauth-protected-resource"` without a valid token, so MCP clients start OAuth; 429.

### GET `/mcp` · DELETE `/mcp`
- **Answer:** 405 with `Allow: POST` (`Use POST: this server answers every message directly, without a stream.` / `There are no sessions to end.`). There is no server-sent stream and no session state.

### GET `/api/connector/tools`
- **Answer:** `{ account, connector, tools: [{ name, title, description, inputSchema, annotations }] }`: the same tools for plain HTTP clients.

### POST `/api/connector/tools/{name}`
- **Body:** the tool's arguments. **Answer:** `{ result }`. **Errors:** 400/403/404 `{ error }` as the tool's route answered; 429.

**The tools.** Always: `akulavbox_account` (the account and its storage), `akulavbox_changes` (the account's change log for the apps the token may read), `akulavbox_devices` (signed-in devices). Trove (`box`): `trove_list_folder`, `trove_search`, `trove_library`, `trove_read_file` (text and images), and with write `trove_create_folder`, `trove_write_text_file`, `trove_update_text_file`, `trove_rename`, `trove_move`, `trove_trash` (destructive), `trove_videos_to_songs` (destructive: it can move the videos to the trash, when asked). Tick (`tasks`): `tick_lists`, `tick_list_tasks`, and with write `tick_add_task`, `tick_update_task`, `tick_complete_task`, `tick_delete_task` (destructive), `tick_create_list`, `tick_create_group`, `tick_move_list`. **How:** each tool calls the app's own route in the process (`ctx.call`), as the account, so it gets exactly the same checks as the page.

### The account's connector tokens

**Auth: Signed in** (the browser's token, as for the rest of `/api`).

| Method | Path | Input | Answer | Errors |
| --- | --- | --- | --- | --- |
| GET | `/api/connector/tokens` | — | `{ tokens: [{ id, name, kind: token\|oauth, prefix, scopes, created_at, last_used_at, expires_at }], apps: [{ id, name, color, tagline, enabled, tools: [{ name, title, write, destructive }] }], mcp_url, base_url }` | — |
| POST | `/api/connector/tokens` | `{ name, scopes: { box?: read\|write, tasks?: read\|write }, days }` (`days`: 1–3650, or null for until revoked) | `{ token, connector }`: the token is shown this once (only its hash is kept) | 400 `Pick how long it lasts: 1 to 3650 days, or never.`, no scopes |
| PATCH | `/api/connector/tokens/{id}` | `{ name?, scopes? }` | `{ connector }` | 404 `Connector not found` |
| DELETE | `/api/connector/tokens/{id}` | — | `{ success: true }`: revoked (an OAuth grant's refresh tokens too) | 404 |

## OAuth 2.1 for AI apps

So an AI app (Claude, an MCP inspector) can connect by the server's address alone: authorization code with PKCE (S256 only), public clients, dynamic registration, rotating refresh tokens. The person approves on `/oauth/authorize` and picks the scopes there.

| Method | Path | Auth | Input | Answer | Errors |
| --- | --- | --- | --- | --- | --- |
| GET | `/.well-known/oauth-protected-resource`, `/.well-known/oauth-protected-resource/mcp` | Public | — | RFC 9728 metadata: `{ resource: "<base>/mcp", authorization_servers, scopes_supported, bearer_methods_supported }` | — |
| GET | `/.well-known/oauth-authorization-server`, `/.well-known/oauth-authorization-server/mcp`, `/.well-known/openid-configuration` | Public | — | RFC 8414 metadata: endpoints, `code_challenge_methods_supported: ["S256"]`, grant types, scopes. The `/mcp` and OpenID paths exist because clients look in different places | — |
| POST | `/oauth/register` | Public | `{ client_name, redirect_uris }` (RFC 7591) | 201 `{ client_id, client_name, redirect_uris, token_endpoint_auth_method: "none", … }` | 400 `invalid_redirect_uri` (must be https, http on localhost, or an app's own scheme), `invalid_client_metadata` |
| GET | `/oauth/authorize` | Public page | `response_type=code&client_id&redirect_uri&code_challenge&code_challenge_method=S256&state&scope` (`scope`: `box:read tasks:write …`) | The approval page (signs in first if needed) | — |
| GET | `/api/oauth/request` | Public | The same query as `/oauth/authorize` | `{ client: { name, goes_to }, scopes }`: the page checks the request and shows who is asking and where it will be sent | 400 (unknown client, redirect not registered, no PKCE) |
| GET | `/api/oauth/apps` | Signed in | — | `{ apps }`: the apps and tools the person can grant | 401 |
| POST | `/api/oauth/approve` | Signed in | The request's fields, `scopes: { app: read\|write }`, `deny?` | `{ redirect }`: where the page sends the browser, with `code`, `state` and `iss` (or `error=access_denied`) | 400 `Give the app access to at least one app, or decline.` |
| POST | `/oauth/token` | Public (form or JSON) | `grant_type=authorization_code` (`code, redirect_uri, client_id, code_verifier`) or `refresh_token` (`refresh_token, client_id`) | `{ access_token, token_type: "Bearer", expires_in, refresh_token, scope }`. Access tokens last a day, refresh tokens 90 days and change on every use; codes last 10 minutes and work once | 400 `{ error: invalid_grant \| invalid_request \| unsupported_grant_type, error_description }` |
| POST | `/oauth/revoke` | Public | `token=` (access or refresh; RFC 7009) | `{}` whether or not it existed | — |

Approving is logged as `account.connector_authorized`; the grant appears among the account's connectors (`kind: oauth`) and can be revoked there.
