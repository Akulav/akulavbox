# Changelog

All notable changes to AkulavBox. The format follows [Keep a Changelog](https://keepachangelog.com/) and versions follow [semantic versioning](https://semver.org/) (see [docs/RELEASING.md](docs/RELEASING.md)). The version lives in `package.json` and is shown in the account menu and page footer, on the sign-in page, in Admin, and at `GET /api/health`.

## [11.6.1] - 2027-01-01

Link downloads find the better qualities of more sites.

### Fixed
- **Downloads in a lower quality than the site offers**: on sites yt-dlp doesn’t know by name, Trove got the page’s default quality (often 720p or less) even when the page had a 1080p button. It now looks in the page for the same video’s other qualities and downloads the best one, up to 1080p. To get a better copy of a video you already have, delete it and download it again.

## [11.6.0] - 2026-12-27

Group your lists in Tick.

### Added
- **Groups of lists in Tick**: put lists that belong together in a group, such as Groceries, Repairs and Bills under Home. The folder button beside Lists makes one. In the sidebar a group folds away, shows how much of it is done, and opens to every task in its lists.
- Drag a list onto a group or between its lists to move it in, and onto “Lists” to take it out. On a phone, choose the group in Edit list. Groups can be dragged into another order. Deleting a group keeps its lists and tasks.
- The list menu of a task shows lists under their groups.
- AI connector: `tick_create_group` and `tick_move_list`, groups in `tick_lists`, and `tick_list_tasks` for a whole group.

## [11.5.0] - 2026-12-27

More icons for your lists in Tick.

### Added
- **29 more list icons in Tick**, for drinks, rooms and cleaning, devices and security, backups, health, the car, money and films. Pick one in Edit list.

## [11.4.1] - 2026-12-26

The creator button opens at once for older downloads too.

### Changed
- **Creators of downloads from before 11.3 are looked up in the background**, one a minute while nothing downloads, so the button no longer makes you wait. It slows down when a site stops answering, and doesn't use your saved sign-in cookies. Until a download's turn comes, a click still looks it up right away. `CREATOR_LOOKUP_SECONDS` sets the pause (`0` turns it off).
- One lookup now answers for a video and the song made from it.

### Fixed
- Looking up a creator no longer moves a half-played item to the front of "recently played".

## [11.4.0] - 2026-12-26

The creator button comes to Music.

### Added
- **Creator on YouTube / Pornhub / … in Music**: in a song's ⋯ menu, and above the songs of an artist (one for each site they came from). It works for songs converted from downloaded videos, even when the video is gone from Trove, and for songs downloaded from a link. Older songs are looked up on the first click.

## [11.3.0] - 2026-12-26

A button to a creator's own page on YouTube, Pornhub or wherever the video came from.

### Added
- **Creator on YouTube / Pornhub / …**, a button in the details of a downloaded video, and above the videos of a creator (one for each site they came from). It opens the creator's own page in a new tab. It works in Videos and XXX.
- It works for videos you already have: the first click looks the page up from the original link, which takes a few seconds, and remembers it. When a site doesn't say who the creator is, or the video is gone, it opens the video's page instead.

## [11.2.0] - 2026-12-26

Convert many videos to songs at once, download a selection, music artwork shaped like video covers, sorting by size, and a round of bug, security and speed fixes.

### Added
- **Convert to songs**, a button in Videos: it works on everything shown, on a selection, or on a whole collection. It asks whether to keep the videos or delete them afterwards. A video goes to the trash (so it can be restored) only once its song is saved and complete. A bar shows how far the conversions are, and they go on if you close the page.
- **Download the selection** in Videos, XXX, Books and Music: one file as it is, several as one zip. Collections and playlists have "Download all", and songs have "Download" in their menu.
- **Sort by size**, largest or smallest first, in Videos, XXX, Books and Music, with the size shown on each item. Creators, artists and playlists can be sorted by number of items, name, size or length.
- Videos can be selected inside a collection too, to download, convert, edit or remove several at once. The selection bar shows the total size.
- The AI connector has a `trove_videos_to_songs` tool.

### Changed
- **Music artwork has the shape and size of video covers** in Artists, Playlists, song lists and the player. A wide picture fills the frame; a square album cover is shown whole over a blurred copy of itself.
- **Far fewer disk writes.** The progress of downloads and conversions is kept in memory instead of being saved several times a second. Emptying a trash of 400 files writes 0.2 MB instead of 24 MB and is almost three times as fast. Uploads use a third fewer write calls and add one line to the change log, not one per piece. Temporary copies for conversions are no longer forced to the disk.
- Reading an uploaded video's format decrypts only its start and end (32 MB at most, for nearly every video) instead of all of it.
- New thumbnails are sent straight from memory, and pages ask for a long queue's progress less often.

### Fixed
- **Zip downloads with videos, music, photos or other compressed files stopped at the first such file**, leaving an empty or incomplete zip. They hold everything again.
- A zip or full backup download that fails halfway is now reported as failed by the browser, instead of looking like a finished file.
- Two changes to the same file at once (sharing it while it is saved, trimmed or converted) could leave it unreadable; they now wait for each other.
- The storage counter could drift when a file was deleted while it was being replaced.
- After a dropped connection the server could think it was still busy and never release memory when quiet.
- The tick on a selected video was hard to see on dark covers.

### Security
- **ffmpeg only opens real media files.** An uploaded "video" that was really a script or playlist could make it read other files on the server or contact addresses on your network.
- Changing the password or username limits wrong guesses of the current password (10 in 15 minutes), and many sign-in attempts sent at the same moment can no longer get past the limit.
- The storage check never follows an account or file id from a restored backup outside the storage folder.

## [11.1.1] - 2026-12-21

Documentation and release tooling only: the server and the pages are unchanged.

### Changed

- Releases follow the convention shared by every Akulav web app ([docs/RELEASING.md](docs/RELEASING.md)): pushing `vX.Y.Z` reruns the CI checks, verifies the tag matches the version file, takes the notes from this changelog and publishes GitHub's source archives (.zip, .tar.gz) with `akulavbox-X.Y.Z-SHA256SUMS.txt`. `.github/scripts/version.sh` does the version and notes checks, the same file in every repository.
- CI (`ci.yml`) has the same two jobs everywhere: **Version** (the version file and this changelog agree) and **Checks** (`npm run lint`, `cargo fmt --check` and `cargo audit`).
- This changelog's headings are now `## [X.Y.Z] - YYYY-MM-DD` (Keep a Changelog), as in the other repositories; `npm run lint` reads that form.
- README: the download link goes to the latest release and says what it holds; the documentation list has RELEASING.

## [11.1.0] - 2026-12-20

An API for a native (iPhone) app, faster thumbnails and pages, link downloads that resume, security fixes, and a full API reference.

### Added
- **APIs for native apps.** `GET /api/server` (also `/.well-known/akulavbox`) tells an app it found an AkulavBox, which API version it speaks and what it can do. **Device sign-ins**: `POST /api/auth/token` signs a phone in with the username and password and returns an hour-long access token and a 90-day refresh token; `POST /api/auth/refresh` replaces both (a refresh token used twice signs the device out, since it must have been copied); `POST /api/auth/revoke` signs out. Your devices are listed in `GET /api/devices` and can be renamed or signed out one by one (`PATCH`/`DELETE /api/devices/:id`), and the AI connector has a new `akulavbox_devices` tool. "Sign out everywhere", a password change and an admin's sign-out end device sign-ins too.
- **Sync.** `GET /api/sync/changes?cursor=` lists what changed in your files and folders since the last call (with deletions), so an app keeps a copy without listing every folder again. `GET /api/sync/status?wait=30` answers as soon as something changes (a file, a download finishing, a task), so an app stays current without polling.
- **Resumable raw uploads** for background uploads: `PUT /api/files/upload/:id?offset=&name=` takes a file or a piece of it as the raw body, and `GET /api/files/upload/:id` says how much arrived. `GET /api/files/:id` returns one file's details.
- Every GitHub Release now has a `SHA256SUMS.txt` with the checksums of its source archives.
- `docs/API.md` is now a full reference: every route, with who may call it, its input, answer and errors, and how and why it works.

### Changed
- **Interrupted link downloads resume** where they stopped (after a restart or a network drop) instead of starting over: yt-dlp keeps its partial files.
- **Thumbnails are made about 1.8× faster and are 40% smaller** (77 → 42 ms for a 12-megapixel photo, 193 → 116 KB), with SIMD resizing (`fast_image_resize`) and a faster JPEG encoder (`jpeg-encoder`).
- **The server spends about 40% less CPU serving pages and their files** (about 880 → 520 ms over 100 rounds of `npm run bench`; time and memory unchanged): files already in memory are answered without a trip to the blocking pool, and pages are no longer copied for every request.
- Tick checks for a new day at midnight and when you come back to the tab, instead of once a minute.

### Fixed
- **Security:** link downloads refused private IPv4 addresses, but not some written inside IPv6 (`::a.b.c.d`, NAT64 `64:ff9b::/96`, 6to4 `2002::/16`) or the old site-local `fec0::/10` range; they are refused now.
- An upload whose connection dropped lost what had arrived; it is kept, so the upload goes on from there.
- Tick read its page from disk on the server's request workers, which could hold up other requests on a slow disk.
- A trim with an endless end time was accepted.

## [11.0.4] - 2026-12-17

### Changed
- Every version now has a GitHub Release, with its changelog entry as notes and only the source code (`.tar.gz`, `.zip`): machines that run AkulavBox build it themselves. GitHub no longer compiles or tests the server; it checks the pages, the formatting and the dependency advisories.

## [11.0.3] - 2026-12-17

### Fixed
- Dependencies: the bundled SQLite is updated for CVE-2026-119375 (`rusqlite` 0.44, RUSTSEC-2026-0459), and `zip` 9.9 replaces 4.6 for six advisories about unpacking zips (AkulavBox only writes zips, for folder and album downloads, so those never applied here, but the audit in CI flagged them).
- Building the server now needs **Rust 1.89 or later** (was 1.85), which the new versions require. Run `rustup update` before updating if `rustc --version` is older.

## [11.0.2] - 2026-12-17

### Fixed
- **`npm start` starts the server again.** In 11.0.0 and 11.0.1 it stopped at once with "`cargo run` could not determine which binary to run", because the crate also holds the `build-css` tool; the server is now `cargo run`'s default. The first start after updating compiles the server, which takes a few minutes on a small machine; later starts are quick.

## [11.0.1] - 2026-12-17

### Fixed
- **Uploads take less than half the CPU** (4 ms → 1.7 ms of the server's time for a small file, 7.5 ms → 3.7 ms for 1 MB). The free-disk check on every upload chunk asked the system each time, which is slow on Windows; a reading is now reused for two seconds while the disk is far from full (within 1 GB of `DISK_RESERVE_MB` it still asks every time). A file sent in one piece also skips a temporary file it didn't need.

## [11.0.0] - 2026-12-17

AkulavBox's server is rewritten in Rust, and e-Management and Purse are gone. An existing server upgrades in place: the same data folder, `.env` and keys, and nobody is signed out. See "Upgrading to 11.0" in the README.

### Changed
- **The server is one Rust program** (`server/`: axum, tokio, SQLite built in, no `unsafe` code of its own) instead of Node.js and Fastify. It starts in a fraction of the time, idles in a fraction of the memory and spends less CPU on each request, which matters on small machines. Everything carries over: accounts, passwords and sessions, Trove's encrypted files and share links, playlists and the library, Tick's tasks, AI connector tokens, settings, scheduled backups and the activity log. Backups from every earlier version restore (re-encrypted when the key differs).
- **Running it needs no Node.js and no `npm install`**: build `server/` with Rust 1.85 or later (`npm run build`) and start `server/target/release/akulavbox`, or `npm start`. Node.js now only runs the checks and scripts.
- **Thumbnails are always made on the server**, without the optional `sharp` module. The ones already made stay.
- **Tailwind stylesheets are built ahead of time** (`npm run build-css`) and committed, instead of being compiled when the server starts. Vue ships in `hub/vendor/` instead of `node_modules`.
- Server settings → Dashboard shows the server's memory and the CPU time it has used, instead of Node's heap breakdown.
- Older backups' e-Management and Purse parts are skipped on restore, like Koma Shelf's.

### Removed
- **e-Management and Purse, with their data.** On the first start, `data/documents/` and `data/budget/` are deleted, and so are their entries in the activity log. Export what you want to keep on 10.x first (or keep a 10.x full backup, which still holds them). Backups made before 11.0 restore with those parts skipped. AI connectors lose their e-Management and Purse tools and access.
- `node scripts/backup.js`: it is now `akulavbox backup export|import|check` (the same options and `AKB_PASSPHRASE`).

## [10.0.0] - 2026-12-09

AkulavBox is now feature complete: from here on, small fixes and polish as they come up.

### Changed
- **Florin is now Purse**, with a new icon (a wallet and a coin) and its name everywhere: the launcher, the sign-in page, the account menu, its page and the docs. Its address (`/budget`) and data stay as they were. **AI connectors:** its tools are now `purse_*` (`purse_add_transaction`, `purse_month`, …) instead of `florin_*`; AI apps pick up the new names when they reconnect.
- **One theme: dark.** The light theme and every theme switch are gone (the account menu, Trove's header, the sign-in page, the profile and Purse's settings). The e-book reader keeps its own page colours (light, sepia, dark).
- **Server settings on the launcher** for admins, next to the Admin console.
- **Sign-ins show the visitor's real address behind a reverse proxy.** They all said 127.0.0.1: the server didn't believe the proxy's `X-Forwarded-For`. `TRUST_PROXY` now trusts a proxy on the same machine by default (`loopback`), and takes a list (`uniquelocal` for a proxy in Docker, an address or range, `1` for any, `0` for none). The activity log, the login rate limit, e-Management's journal and HTTPS detection (Secure cookies, HSTS) follow it.

### Fixed
- **A quiet server gives memory back.** After two minutes with no requests, SQLite's page caches are released and e-Management closes the databases it had open for each account; the next request reopens them (`IDLE_RELEASE_SECONDS`). Nothing runs on a timer while nobody uses the server.
- Scheduled backups no longer wake the server every minute to check the time: it sleeps until the next one is due, and not at all while they are off.
- With `AUTO_INSTALL_TOOLS=0`, Trove still downloaded yt-dlp and ffmpeg at start when they were missing.
- An open Trove tab no longer runs a one-second timer for upload estimates when nothing is uploading, and a hidden tab no longer asks for a new version every 10 minutes.
- Security review: a URL like `/api/library/folder/constructor` created a locked, undeletable folder named "Object", and a few similar names (`toString`) made Trove's library, Purse's transaction list and an AI tool fail with a server error. They're refused now.
- Dependencies: `glob` and `minimatch` updated for two advisories (not reachable here: they only see patterns the server sets).

## [9.1.1] - 2026-12-09

### Fixed
- **Opening and closing videos no longer makes the server's memory grow.** When you closed a video (or skipped ahead in it), the browser stopped its download, but the server kept the file open with its read buffers, for good: two or more files per video opened, until the server restarted. They're closed now. The background check that reads each new video's format had the same leak and is fixed with it.

## [9.1.0] - 2026-12-09

### Added
- **Memory and background work** in Server settings → Dashboard: how much memory AkulavBox uses and where it goes (JavaScript, buffers, libraries), the downloads that are open by status, and the tools running for them (yt-dlp, ffmpeg, ffprobe) with their own memory on Linux. `GET /api/admin/system` returns it as `memory` and `work`.
- `ENCODE_THREADS`: how many threads the CPU AV1 encoder may use (default half the cores, `0` for all).

### Fixed
- **Less CPU while nobody is looking.** Downloads, AV1 conversions, video checks and tool updates now run below normal priority, and the CPU AV1 encoder no longer takes every core, so a playlist converting in the background doesn't slow the server or the machine.
- **Much less memory for photo thumbnails.** Each photo is decoded once, straight down to thumbnail size, instead of once per size at full resolution, and two photos are made at a time instead of up to six. Opening a large album for the first time no longer pushes the server to hundreds of MB more.
- Refresh in Server settings no longer freezes the server for a few seconds: it looked at yt-dlp and ffmpeg synchronously, holding every other request (and it did so every 3 seconds while the tools were installing).

## [9.0.0] - 2026-12-03

### Changed
- **Server settings belong to AkulavBox**, not Trove: it's its own page at `/settings`, with four tabs: **Dashboard** (the server, the link downloader, accounts), **Storage** (the disk and the storage check), **Backup & restore** (now a tab of its own: download, schedule and restore a full backup) and **Activity** (the log). Old links to Trove's `#/admin/…` land on it.
- **Your profile belongs to AkulavBox** too: `/profile`, for every app, with your picture, username, password, recent sign-ins, "sign out other devices", your storage and the theme. Trove keeps only what is Trove's in **Trove settings** (`/box/#/settings`): link download cookies, the XXX section and the background animation.
- **The Admin console shows each account's storage as one figure**, not split by app, and the totals at the top as one "Stored" tile.

### Removed
- **Updates from GitHub.** The Updates panel, its routes (`/api/admin/updates`, `/apply`, `/rollback`) and `UPDATES`, `UPDATE_REPO`, `UPDATE_BRANCH` and `GITHUB_TOKEN` in `.env` are gone. Upgrade by updating the code and restarting (see the README). A `data/updates/` folder left by an earlier update can be deleted.

## [8.0.0] - 2026-12-03

### Removed
- **Per-account app access.** Every account can use every app (Trove, e-Management, Florin, Tick); the only limit is the account's storage. The app switches, per-app limits and "defaults for new accounts" are gone from the Admin console, along with their routes (`PATCH /api/admin/users/:id/apps/:app`, `PUT /api/admin/apps/defaults`). Apps you had turned off for an account are on again. `DOCUMENTS_QUOTA_MB` in `.env` is ignored. A database step drops the `user_apps` table.
- **The site icon check for password managers** (Admin console, `GET /api/admin/site-icon`).
- Old code: Trove's "Tidy uploads" button in Albums (`POST /api/albums/migrate`), which moved album photos left at the top of Files by very old versions; the upload path for clients that didn't send chunk offsets; and the account-management code left over in Trove's Admin page since accounts moved to the Admin console.

### Added
- **Server settings**, with tabs: **Dashboard** (the server, the link downloader, updates, accounts), **Storage** (the disk, the storage check, backups) and **Activity** (the log). It replaces Trove's Admin page (same address, `/box/#/admin`, and each tab has its own: `#/admin/storage`, `#/admin/activity`). Admins reach it from the account menu in every app and from the Admin console.

### Security
- **Link downloads can't be steered into the server's own network by a playlist.** Pasted links were checked, but the entries of a playlist or channel come from the site: one listing `http://127.0.0.1/…` or a LAN address was queued and fetched. Every link is now checked again just before it downloads, and such entries are skipped.
- Profile pictures must be real base64 images (only the start of the data URL was checked).

## [7.2.0] - 2026-12-03

### Added
- **A full change log.** Every change made in every app (Trove, e-Management, Florin, Tick: anything added, changed, moved or deleted) is recorded in Admin → Activity, with who made it and when. New filters: "Changes in apps" and "AI connectors".
- **See what an AI did.** Changes made through an AI connector (MCP or the plain HTTP tools) carry a badge naming the connector ("AI connector “Claude”"), and each tool call that changes something is logged with its arguments, failed ones included. Only the server can mark a request as the connector's, so it can't be faked from outside.
- **The change log in the AI connector:** a new tool, `akulavbox_changes`, lets an AI read the account's own log, newest first, by app, by text, or only what AIs did. It only shows the apps the connector may read.
- **Tick: I'm feeling lucky.** A button in each view's header opens a random open task from that view, for when it's hard to pick what to do next.

## [7.1.0] - 2026-11-29

### Added
- **AV1 on the graphics card.** Link downloads, trims and "Convert to AV1" use a GPU that can encode AV1 when the server has one: NVIDIA (NVENC, RTX 40 and newer), Intel (Quick Sync: Arc, Core Ultra), AMD (AMF, RX 7000 and newer) or VA-API on Linux. Each one ffmpeg lists is tried on a few frames at start, and the CPU encoders (SVT-AV1, libaom) stay the fallback, so nothing changes on a server without one. `VIDEO_ENCODER=cpu` keeps encoding on the CPU; the Admin panel shows which encoder is in use.

### Changed
- **One palette with the owner's other projects.** The neutrals of every app (backgrounds, surfaces, lines, text) are now the blue-grey ones shared with auto-node and akulav.github.io instead of a teal-tinted ink, in dark and light; the green, red and blue of status messages come from the same set. AkulavBox's brass and each app's own accent are unchanged. The mark's tile and the PNG/ICO icons follow.

### Security
- **A strict Content-Security-Policy on every page** (the launcher, sign-in, Admin, AI connectors, Trove): scripts only from the server itself, plus each page's own inline scripts by hash, so markup that slipped into a page could never run script. Before, these pages only had `object-src`, `base-uri`, `form-action` and `frame-ancestors`. The launcher's two inline `onclick` buttons became listeners.
- **HSTS** (`Strict-Transport-Security`) on every response served over HTTPS, directly or behind a proxy with `TRUST_PROXY=1` (e-Management already had it).
- **e-Management's backup import can't fill the disk.** The archive was checked against the account's free space by its `Content-Length` only: an upload without one (chunked) or a small archive that unpacks to gigabytes went through. What it unpacks is now counted as it streams and stopped past the account's room.

## [7.0.0] - 2026-11-28

### Removed
- **The games Ironveil and Wickwright are gone.** AkulavBox is now Trove, e-Management, Florin and Tick. Their addresses (`/ironveil/`, `/wickwright/`) answer 404, their AI connector tools and scopes are dropped, and their saves no longer count in your storage. Their data folders (`ironveil/`, `wickwright/` in the data folder) are left untouched; delete them by hand if you don't need the saves. Older backups still restore, with the games' part skipped.

### Added
- **Change your username.** Profile → Username, confirmed with your password; it applies to every app and nobody is signed out. Admins can rename accounts in the Admin console (the pencil button).
- `npm run bench`: measures what the server spends (start time, CPU, memory, file I/O) loading every app, cold and after a restart; `--root` compares with another checkout.

### Changed
- **Much lighter and faster server.** Measured with `npm run bench` against 6.4.0 (medians of 5 runs, every app's page and assets loaded 25 times plus the usual API calls), after a restart: CPU −50%, memory −29% (115 MB instead of 162 MB), file-system calls −88%, bytes read from disk −74%, start-up 45% faster. On a brand-new data folder: CPU −28%, memory −30%, file-system calls −88%, bytes read −76%.
  - Serving a page's scripts and styles no longer touches the disk: which files exist is known in memory, and the page folders are watched for changes instead of being re-listed every few seconds. The revision comes from file sizes and dates, so working it out at start no longer reads 15 MB of files.
  - Only the gzipped copy of each script and style is kept in memory.
  - Tailwind's stylesheets are compiled in a short-lived worker (its memory goes back to the system) and kept in the data folder's new `cache/`, so a restart compiles nothing.
  - `sharp` (thumbnails) and `archiver` (zips) load the first time they are needed instead of at every start; the fallback password library no longer loads beside the native one; a sign-in safeguard no longer hashes a password at every start.
  - yt-dlp and ffmpeg are checked in the background at start, all at once, instead of one after another while the server waits.
  - The account menu (every app, every page load) no longer reads and hashes the whole profile picture.
- **A calmer look.** Every app has the same still backdrop (Trove's own drifting blobs and its second dot grid are gone), with no animation or pointer-following glow running behind the page. The brand mark and the heart in "Made by" move when you point at them, and the storage meter no longer shimmers; progress bars and loading placeholders still move.
- **The launcher** shows the four apps two by two, or in one row on a wide screen, instead of leaving one alone on a second row.
- **Florin** has the theme button in the top bar like every other app (the sidebar switch is gone; Settings keeps the full choice), and one Add button instead of two on the dashboard.
- The sign-in page no longer mentions webtoons.

## [6.4.0] - 2026-11-22

### Added
- **Wickwright, a new game** (`/wickwright/`): a deckbuilding roguelike by candlelight. Lowmere's lamps are going out, and Maren, the last wickwright of the Chandlers' Guild, must descend through the Undercroft and relight the Wick. Pick a path down a branching map of fights, elites, unknown stops, Hearths, the Peddler and caches; fight turn by turn with Flame, a hand of cards, Ward, Embers and statuses (Scorch, Blaze, Brittle, Dimmed), always seeing what each foe means to do; win cards, trinkets and tinctures, temper cards at Hearths, and beat three bosses across three acts. 41 cards, 21 kinds of foe, 25 trinkets, 9 tinctures and 13 events.
- **A story told across descents.** Each descent opens a little more of what happened to Tamsin's first apprentice, in six chapters and sixteen memories kept in the Journal, with your record of past descents. Relighting the Wick opens five levels of Gloom for harder descents.
- **Drawn entirely in code.** The scenery of each act, every creature, every card picture, the sparks, embers, smoke and Ward shards are drawn by the game itself (canvas and SVG); there are no images to download. Cards fly, foes lunge, hits flash and burst, the dead dissolve into cinders. With motion turned off (in AkulavBox or the system), nothing moves on its own and the game plays the same.
- **Saved to your account.** The descent in progress, even in the middle of a fight, and the story so far are saved on the server after every step, so you can carry on from another device. A tab that fell behind can't overwrite a newer game. The saves count in your storage, go with your account if it is deleted, and are in full backups.
- Plays with a mouse (drag a card onto a foe, or click it and then the foe), with the keyboard (1–9, arrows, Enter, E), and by touch, on desktops and phones.
- The AI connector can read your progress (`wickwright_progress`), and the launcher shows it.
## [6.3.0] - 2026-11-21

### Changed
- **Tick 1.2: one simple board.** Every view is now a board with **To do** and **Done** side by side (one above the other on phones); the List and Calendar layouts, the layout switch and "Group by" are gone. Your to-dos, lists, due dates and repeats are untouched.
- **One place to add a to-do.** The "Add a card" box at the bottom of the To do column is gone; the add box at the top of the page does it.
- An empty list or view says so inside its To do column.

## [6.2.0] - 2026-11-21

### Changed
- **Tick fits the window on a computer.** The page itself no longer scrolls: the title and the add box stay put and only the tasks scroll beneath them. The board's two columns each scroll by themselves, and the calendar fits the whole month in the window, with each day showing as many tasks as it has room for and "+n more" for the rest. Phones scroll the page as before.
- **Tick shows how far along each list is.** The sidebar shows done / total beside each list (green once everything is done), and a list's page has the same progress ring as Today.
- **Ticking a to-do is easier to hit.** The check is a little bigger, and a click just around it counts too.
- **Big lists in Tick stay quick and tidy.** A list draws its first 150 to-dos and the rest as you scroll, a long board column shows 100 cards at a time, and the group headers (days, due dates, priorities, lists) fold away with a click, remembered per view on this device.

## [6.1.0] - 2026-11-21

### Changed
- **Tick 1.1: what you finished stays in sight.** Done to-dos are no longer hidden: they sit in a **Completed** part under the open ones of every list view, newest first, quieter, with when they were done. A to-do you tick slides out of the list and lands at the top of Completed with a short green glow. Today shows what you finished today. Fold Completed away if you like (remembered on this device); the "Show done tasks" setting is gone.
- **Tick has no "In progress" any more.** A to-do is to do or done: the status switch, the In progress badge, the board's middle column and grouping by status are gone. To-dos that were in progress become to do. The details panel has a **Mark done** button instead.
- **Every font and library comes from your own server.** Geist, Geist Mono and Bricolage Grotesque are served from `hub/fonts/` (OFL), and Trove's viewers (PDF.js, SheetJS, mammoth, JSZip, epub.js, marked, DOMPurify, highlight.js, Cropper.js) from `hub/lib/`, the same files as before, still checked by their hashes. No page talks to Google Fonts or a CDN, so everything works offline, and the pages' Content-Security-Policy no longer allows Google's servers.
- The README follows the house style of Akulav's projects, with credits for what AkulavBox ships.

### Fixed
- **Tick's details panel opens where you are.** On a wide screen it stayed at the top of the page, so opening a to-do lower down a long list showed nothing until you scrolled back up; it now stays in view as you scroll.
- **PDF covers are made with PDF.js's font evaluation off**, closing CVE-2024-4367 (a crafted PDF could run script while Trove drew its cover).

### Removed
- Code nobody used: `src/core/authMiddleware.js`, the clean-up of the `chat_temp/` folder chat left behind before 3.0, the updater's handling of `frontend/` (Trove's page before 5.1), and the storage bar's fallback for servers before 5.0.

## [6.0.1] - 2026-11-21

### Fixed
- **Quit in Ironveil (0.4.1) takes you back to your apps.** It auto-saves, waits until the save reaches your account, then opens the launcher; before, it did nothing in the browser.

## [6.0.0] - 2026-11-21

### Removed
- **Koma Shelf is gone** (`/manga/`), with all its code, its AI connector tools and its settings (`MANGA_QUOTA_MB`, `MANGA_MAX_UPLOAD_MB`, `MANGA_SITE_NAME`). Nothing is deleted from disk: `data/manga/` stays as it was, but it no longer counts in anyone's storage and full backups leave it out. Delete it yourself when you no longer need it. Backups made before 6.0 still restore, skipping Koma Shelf's part. Connector tokens lose their Koma Shelf access.

### Changed
- **The launcher fits on one screen, no scrolling:** your apps side by side in one row, then storage next to your account links. On a phone each app is one slim row, and the account links are three small tiles.
- **Your profile picture is in the same corner in every app.** Trove, e-Management, Florin, Tick, the launcher and the Admin pages all run their top bar the full width, so the picture sits the same distance from the edge everywhere (Ironveil still keeps it on the left).
- **A light, living backdrop on every page:**
  - a slow aurora in the app's own colour
  - a faint dot grid
  - a soft glow that follows your mouse

  It's cheap to draw, and it stands still when motion is off (Trove → Profile) or your device asks for reduced motion.

## [5.6.0] - 2026-11-21

### Added
- **Ironveil 0.4.0: a save manager and auto-save.** Press L (or Saves, or Load Game on the main menu) to see the auto-save, the quick save and six slots, each with its wave, time played and when it was saved; save into a slot, load one or delete one. The game auto-saves every 2 minutes (1, 2, 5 or off) and as each wave starts. Every slot is saved to your account like before.

### Fixed
- Ironveil no longer freezes when you click a building placed while paused, or go to the main menu from the pause menu. Its main menu also opens faster.

## [5.5.1] - 2026-11-21

### Fixed
- **Ironveil 0.3.1:** a dragged conveyor line turns wherever you turn the mouse, as many times as you like (it made a single corner of its own choosing). The Matter Depot is in the build bar from the very start and needs no research or power: put one next to a drill and the ore goes straight to the Core.

## [5.5.0] - 2026-11-21

### Changed
- **Ironveil 0.3.0: an easier start, clearer goals, better conveyors and more spectacle.**
  - A goal card always says what to do next and why, with a small reward for each. Your first runs are guided: the build bar grows one mechanic at a time, and the first wave waits until your turrets are up ("Show all buildings" skips this).
  - Ore never runs out. Every deposit is Impure, Normal or Pure, and pure ones mine twice as fast.
  - Conveyors connect better:
    - Drag shows the whole line and places it when you let go.
    - Crossing a belt puts down a Junction so both lines keep flowing.
    - Machines hand items straight to a building they touch.
    - Routers feed the machines beside them, so one belt can supply several machines.
    - A belt that's stuck is marked in red.
  - Turrets near the Core take ammo from its storage by themselves. Drills need no power. New enemies are announced with what they do.
  - Bigger explosions, chain blasts for hives and bosses, shell casings, forked lightning, wave banners, kill streaks, fireflies at night and more detail on the ground.
  - Saves from before keep working: the quick save and your profile load as they are.

## [5.4.2] - 2026-11-21

### Fixed
- Trove's link downloads line up: a download's status ("Added", "Failed", the progress) sits centred beside its Open, Try again and remove buttons instead of up on the title line, and every status ends in the same place whatever buttons its row has.

## [5.4.1] - 2026-11-21

### Fixed
- Florin and Tick have the account menu (your profile picture, the app switcher) at the top right on wide screens too, like Trove, e-Management and Koma Shelf, instead of at the bottom of the sidebar. Ironveil keeps it on the left, out of the game's way.

## [5.4.0] - 2026-11-20

### Added
- **Ironveil, a game, is an AkulavBox app** at `/ironveil/`: Akulav's automation and tower-defense game (mine, build supply lines and factories, hold off the swarm) in its browser build, with the same sign-in as every app. **Your progress is saved to your account**, so it follows you to any browser: the profile (Legacy shards, achievements, lifetime stats) and the quick save (F5) are written to the server in the background a moment after the game saves them, and a save that can't reach the server waits in the browser and goes out on the next visit.
  - It's in the launcher (with your best wave), the app switcher of every app, and the Admin console, where it can be turned on or off per account like the others.
  - The saves count in the account's storage, go with full backups, and are removed when the account is deleted.
  - The AI connector can read your progress (`ironveil_progress`).
  - `npm run ironveil` rebuilds the game from `../strategy-game` (Rust, with the `wasm32-unknown-unknown` target) and copies it into `apps/ironveil/public/game/`.
- The shared account menu can open sideways (`<akb-account side>`), for a page that fills the screen.

## [5.3.1] - 2026-11-20

### Changed
- README: the same footer as Akulav's other projects.

## [5.3.0] - 2026-11-20

### Added
- **Phones: every section one tap away.** Florin and Tick get a bottom bar like Trove's (Florin: Home, Transactions, Analytics, Budgets, Settings; Tick: Inbox, Today, Upcoming, Flagged with their counts, and More for lists, tags and search). Their phone headers now show the brand on the left and your account on the right, like every other app.
- Trove understands `#/photos` (and `#/home`, `#/settings`) as the names of its sections, instead of falling back to Files.

### Changed
- **Styles are built on the server.** Trove used to style itself with Tailwind's script from `cdn.tailwindcss.com`, and Florin and Tick with Tailwind's browser build: a script that blocked the page, then rebuilt the styles on every change on the page (each row, each upload's progress). Now the server compiles each app's classes once, with the same Tailwind (no new dependency, no build step), into one versioned stylesheet cached for a year. Pages show up styled at once and use less CPU while you work.
- Trove no longer loads the photo editor (Cropper.js) on every visit, only when you change your profile picture.
- **Phones:**
  - Controls that appeared only when pointing with a mouse now stay visible on touch screens: the ⋯ menu on photos and videos, selecting them, album actions, the play buttons in Music, and the page arrows in the book reader.
  - e-Management lists its categories in a drop-down above the documents instead of a long list that pushed them off the screen.
  - The launcher shows every app in a compact row, so they all fit on one screen.
  - Trove's moving background stays still, which saves battery and keeps scrolling smooth.
  - Trove's tile captions stay on one line.

### Fixed
- **Trove sometimes came up unstyled or half-styled, and Ctrl+F5 only fixed it some of the time.** Its styles came from a script on a CDN, built in the browser after the page had started drawing; when that script was slow, failed, or lost the race with the first render, the page broke. Its styles now come from this server, built in advance (above).

## [5.2.0] - 2026-11-20

### Added
- **The apps keep each other up to date.** Signing out in any app signs out every open tab of every app at once. Storing or deleting files in Trove or e-Management updates the storage shown on the launcher and in Trove straight away, and a new profile picture shows in every open app's menu. It all happens in the browser (one shared channel), with no polling and no extra connection to the server. On the server, the apps announce what happened on a small event bus (storage changed, account deleted, app access changed) instead of calling into each other.
- **Admin console → Site icon in password managers:** checks the server's public address the way Bitwarden's icon service does (DNS, the HTTPS certificate chain, redirects, the icons it would pick) and says which step fails. “Ask Bitwarden” shows what Bitwarden's own icon service answers for the site right now.

### Changed
- **Every app loads its scripts and styles from versioned addresses** (5.1 did it for the launcher only): Trove, e-Management, Florin and Tick, Vue and Tailwind included, and the imports inside the scripts too. They're cached for a year and gzipped once, so **a reload asks the server for data only** (Trove made about 40 file requests per load before), and when anything changes, every address changes with it.
- Florin's browser tab says which page you're on (“Transactions · Florin”), like the other apps. The launcher, Admin console and AI connector pages show the AkulavBox mark while they load, like the apps show theirs.
- The code that moves Trove's tables into `box/trove.db` is split into small steps (snapshot, copy, drop), each in its own transaction, with the foreign-key handling in one place.

### Fixed
- **Pages sometimes came up broken until Ctrl+F5**, and `/box/` sometimes didn't load while `/box/#/files` did: the browser mixed cached scripts from before an update with new ones. The versioned addresses above rule that out.
- **e-Management's space import ignored the storage limit:** an archive larger than the account's free space was imported anyway. It's now refused when it doesn't fit (counting the space it replaces).
- CI's run without the optional native modules (no `sharp`, so no Koma Shelf) failed since 5.0 on a test that expected Koma Shelf's connector tools.

## [5.1.0] - 2026-11-20

### Added
- **Switch apps from any app.** The account menu of every app now starts with your apps (Trove, e-Management, Koma Shelf, Florin, Tick), the current one marked, so you can jump straight from one to another without going back to the launcher.

### Changed
- **Trove is an app like the others** (`apps/trove`, with its page, its API and its library code), and **its data has a database of its own**, `box/trove.db`, next to its files. On the first start its tables (files, folders, albums, playlists, media details, link downloads) and its storage counter move there from `akulavbox.db`, after a snapshot of the database in `backups/`. The move is safe to interrupt: it runs again on the next start.
- AkulavBox's own icons and install manifest live in `hub/brand/`; they're still served at the site's root.
- The launcher, sign-in, Admin console and AI connector pages load their scripts and styles from versioned addresses, cached for a year and replaced the moment they change: fewer requests on every visit.

### Fixed
- **On iPhone the launcher could stay on “Loading your apps…”** after an update: Safari kept an older copy of a script the new page needed. The versioned addresses above make that impossible, and if the launcher still can't start (an error, or no answer for 15 seconds) it now says so and offers Reload and Sign in again.
- “e-Management” no longer breaks in two in the app menus, and the account menu shows your role and “AkulavBox account” on separate lines.

### Upgrading
- Nothing to do. Trove's tables move into `box/trove.db` on the first start (a few seconds for a large library). Full backups keep their format: backups from any version restore, and backups made now restore on 5.0 too.

## [5.0.0] - 2026-11-20

AkulavBox becomes the account and the server around its apps, the way a Google account holds its apps, and each app gets a name of its own: the files app is now **Trove**, and there is a new app, **Tick**.

### Added
- **Tick** at `/tasks/`: to-dos with lists, tags, checklists, priorities, due dates and times, and repeats (every few days, on chosen weekdays, monthly, yearly). A quick-add line understands “call mum tomorrow at 5pm #family !high every week”. Shown as a list, a board or a calendar, with Today, Upcoming and Done views. It's on for every account by default and is covered by full backups and delete-user.
- **AI connectors** at `/connect` (also in every app's account menu and on the launcher). Let Claude, or any other AI app, read your apps and, if you allow it app by app, change things in them: browse, search, read and write text files in Trove; find, add and change documents in e-Management; list and edit your webtoons in Koma Shelf; look up, add and change transactions and see your month in Florin; list, add, change and tick off tasks in Tick (35 tools in all).
  - **Claude on the web, desktop and phone:** add a custom connector with the address `https://<your server>/mcp`. Claude signs in here and you choose what it may do; no token to copy (OAuth 2.1 with PKCE). The server must be reachable over HTTPS (set `PUBLIC_URL`).
  - **Claude Code and other MCP clients:** make a token at `/connect` and add the server with it (the page shows the command). Scripts can call the same tools over plain HTTP (`/api/connector/tools`).
  - Every connector is listed with what it may do and when it was last used; change or revoke it at any time. Tokens can expire after 30 days, 90 days or a year. Making, changing, revoking and connecting apps go to the activity log.
- **One storage space per account.** What Trove, e-Management and Koma Shelf store all counts towards the account's storage, like a Google account's. The launcher shows it split by app, and so do Trove's profile, e-Management's settings and Koma Shelf's account page. Admins set one size per account; an app can still get a limit of its own inside it (“Add limit” in the Admin console).

### Changed
- **New names and marks.** The files app is **Trove** (a brass tile with stacked layers, at the same address, `/box/`); AkulavBox has a new mark of its own (an ink tile with a box in the apps' colours) on the sign-in page, the launcher, the Admin console and the account menu. The account menu says “AkulavBox account”.
- The sign-in page reads the list of apps from the server, so it always matches the launcher.
- The Admin console shows each account's storage as one bar split by app, with its size and the apps' optional limits next to it. The “Apps & defaults” limits can be left empty for none.
- Trove loads Vue from the server, like the other apps, instead of a CDN: it works offline and shares one cached copy with them. That copy (and Tailwind's) is gzipped once at start and sent with an ETag, so a reload costs a 304 instead of 430 KB.
- Lighter on the server: what the other apps store is cached for a minute instead of being added up on every Trove upload chunk, and the app defaults are read from the database only when they change.

### Fixed
- **Password managers (Bitwarden) found no icon for the site.** Since 3.1.3 every `.png` and `.ico` at the site's root answered with an error (the static file server's header hook changed in Fastify 5), so only browsers that use the SVG showed one. The icons are served again, every page now also links PNG and ICO icons (32, 192 px and an Apple touch icon), and `/apple-touch-icon-precomposed.png` exists too.
- Tick has PNG and ICO icons (it had only an SVG one), and an install manifest with them.

### Upgrading
- One database step on the first start (the AI connector's tables). Nothing moves on disk and no address changes.
- **Storage is counted per account now, across apps.** e-Management's and Koma Shelf's separate quotas are gone: what an account already stores there now counts towards its storage size. Check the Admin console; raise the size of any account that is over it (it can't add files until then, and nothing is deleted). Limits you set before, per account or in the defaults, stay as limits inside the space. `DOCUMENTS_QUOTA_MB` and `MANGA_QUOTA_MB` now only set such a limit when they are in `.env`.

## [4.1.0] - 2026-11-20

### Added
- **Your profile picture in every app.** e-Management, Koma Shelf, Florin, the launcher and the Admin console show the picture you set in AkulavBox, in one shared account menu: your name and role, the app's own links, then All apps, Profile & password, Admin console (for admins) and Sign out.
- **Florin: an overall monthly budget.** The total on Categories & budgets can now be edited (the pencil). It sets a limit of its own, and the dashboard's "Budget left" follows it. Leave it empty to go back to the sum of the category budgets.

### Changed
- **One look for every app.** All of them use AkulavBox's colours and fonts now, each with its own accent (e-Management blue, Koma Shelf pink, Florin green), and they share one theme: switch to light or dark in any app and the others follow.
- **e-Management is redesigned**: it has a dark theme, and a lighter top bar like the other apps. On phones the menu scrolls on its own row instead of wrapping.
- Under the hood: AkulavBox and the three apps run their database upgrades with one shared runner (`src/core/sqlite.js`), and moving a data folder from before 4.0 into `box/` has its own module (`src/core/layout.js`). Florin's server code lost leftovers from its old sign-in.

### Upgrading
- Nothing to do. Florin's database gets one upgrade step on the first start. A theme picked in Florin or Koma Shelf before is replaced by the shared one, AkulavBox's.

## [4.0.1] - 2026-11-20

### Changed
- **Florin's page is rewritten in Vue 3**, the same way as the rest of AkulavBox: plain ES modules with string templates and no build step. It looks and works as before; the charts are now drawn by Florin itself (SVG) instead of Recharts. Vue and Tailwind's browser build are served by the server, so the page also works without internet.
- React, Vite, Recharts and the other build tools are gone, and so are `npm run build:budget` and the committed `apps/budget/dist/`.

### Fixed
- Florin's dashboard showed its "Add" button on phones too, next to the one in the top bar.
- Florin's tabs ("Exchange rates") and "Over budget" badges no longer wrap onto two lines.

### Upgrading
- Run `npm install` (or use Admin → Updates, which does it): there is a new dependency, `@tailwindcss/browser`.

## [4.0.0] - 2026-11-19

AkulavBox becomes the home of four apps that share one account: AkulavBox, **e-Management** (documents), **Koma Shelf** (webtoons) and **Florin** (budgets).

### Added
- **One sign-in for every app.** A new sign-in page at `/login` and a launcher at `/` that shows the apps your account may use, with what each one stores. Signing in, out, changing a password or "sign out everywhere" applies to all of them.
- **e-Management** at `/docs/`: personal and work documents with categories, tags, attachments, an activity log and per-space backups (in Romanian). Every account has its own two spaces.
- **Koma Shelf** at `/manga/`: a private library, unlisted links and a public shelf for webtoons made with Koma, with a reader for long strips, moderation for admins and API tokens so Koma can publish directly. Needs `sharp`.
- **Florin** at `/budget/`: expenses and income in 30 currencies, budgets per category, a dashboard, charts and CSV export.
- **The Admin console** at `/admin` (admins only): create and delete accounts, reset passwords, change roles, sign people out, turn each app on or off per account, set the storage quota of AkulavBox, e-Management and Koma Shelf per account, see what every account stores in every app, and choose what new accounts get.
- **Full backups include every app.** Restoring a backup made with 4.0 replaces the apps' data too; older backups leave it as it is.
- Settings: `PUBLIC_URL`, `DOCUMENTS_QUOTA_MB`, `MANGA_QUOTA_MB`, `MANGA_MAX_UPLOAD_MB`, `MANGA_SITE_NAME`.
- `npm test`: unit tests for the sign-in cookie, app access and quotas, and the apps' helpers (CI runs them too).

### Changed
- **AkulavBox moved to `/box/`.** `/` is the launcher; old links (`/#/files/…`) are forwarded, and public share links (`/shared/…`) don't change. The installed app opens the launcher.
- **AkulavBox's folders moved into `box/`** of the data folder (`users/`, `thumbs/`, `private/`), on the first start, so every app has its own folder: `box/`, `documents/`, `manga/`, `budget/`. A folder that can't be moved is used where it is, and the log says so.
- AkulavBox's Admin page links to the Admin console for accounts; it keeps the disk, updates, storage check, backups and the activity log.
- The server is one Fastify app in CommonJS; each other app is a plugin under `apps/`. Bigger modules were split up (`files.js` into files, media, zip and user; `admin.js` into admin, backups and updates; `backup.js` into the format, export and restore).

### Upgrading
- Everyone stays signed in, and every existing account can use every app with the default quotas. Turn apps off or change quotas in the Admin console.
- Run `npm install` (or use Admin → Updates, which does it): there are new dependencies (`vue`, `yauzl`, `@fontsource/dela-gothic-one`).

## [3.2.0] - 2026-11-12

### Added
- **Checklists in Markdown notes.** Lines like `- [ ] milk` and `- [x] bread` show as real checkboxes in the preview, without bullets; ticked items fade and are struck through. Click a box to tick or untick it: the note is saved right away, exactly as if you had edited that one line. Nested, numbered and quoted items work, and examples inside code blocks are left alone. Notes you can't edit (read-only shares, files too large to edit) show the boxes without letting you change them.

## [3.1.4] - 2026-11-12

### Fixed
- **On Node 22, deleting files for good failed** (since 3.1.1): emptying the trash, deleting items from it, the automatic clean-up of old trash, and the storage check's clean-up answered with a server error and left everything in place. The database statements behind it used numbered placeholders, which Node 22's SQLite module can't bind (newer Node versions can). Nothing was lost: the files just stayed in the trash.
- `npm run lint` now refuses numbered SQL placeholders, and the test suite passes on Node 22.13, the oldest supported version.

## [3.1.3] - 2026-11-11

### Security
- **Fastify 5** (5.12.8) replaces Fastify 4, which no longer gets fixes. This closes several high-severity advisories, among them an authentication bypass through malformed URLs reaching not-found handlers, plus header and body validation bypasses. The plugins move with it: `@fastify/static` 10 (closes a route-guard bypass via path traversal), `@fastify/multipart` 10 and `@fastify/cors` 11.
- **sharp 0.35.5**, which makes photo thumbnails on the server, bundles libvips, libheif and librsvg versions with the image-parsing flaws fixed (CVE-2026-33327, CVE-2026-33328, CVE-2026-35590, CVE-2026-35591, CVE-2026-96889 and two libheif advisories). Every uploaded photo goes through it.
- **bcrypt 6** no longer installs through node-pre-gyp, which pulled in a critical `tar` advisory. Password hashes are unchanged.
- `minimatch` under `archiver` is pinned to a fixed version. `npm audit` now finds no advisories in production dependencies, and CI fails on any new high or critical one.

### Changed
- When `CORS_ORIGIN` is set, the listed sites may use every method the API needs (`@fastify/cors` 10+ only allows GET, HEAD and POST by default).
- CI: the lockfile check uses `npm ci --dry-run`, so a lockfile written by a newer npm (which records `libc` for sharp's Linux builds) no longer fails it. The workflow uses `actions/checkout` and `actions/setup-node` v7, which run on Node 24, and the test jobs have readable names.

## [3.1.2] - 2026-11-11

### Added
- **Continuous integration** on GitHub Actions: every push and pull request runs the static checks, then the full end-to-end test on Linux (Node 22.13 and 24, with and without the optional native modules) and on Windows. The lockfile must match `package.json`. A dependency audit runs alongside and reports without failing the build for now.
- `npm run lint`: checks that every file parses, that `index.html` preloads every frontend module below the import map, and that `package.json`, the lockfile and the newest changelog entry have the same version.

### Security
- Dependencies updated within their current versions, fixing the critical `proxy-addr` advisory and advisories in `@fastify/busboy` (uploads), `fast-uri` and `brace-expansion`.

## [3.1.1] - 2026-11-11

### Changed
- The video format badge sits on the same dark pill as the resolution and length, so it can be read on any cover, even a white one.
- The background check that reads a video's format now records its resolution in the same pass, so browsers no longer download the start of every video to measure it.

### Fixed
- Requests with ids that aren't text (an object or a number where an id belongs) in bulk actions such as editing details, removing photos from an album, adding songs to a playlist, or creating a collection no longer cause a server error.
- Broken JSON and requests that are too large get a readable 400 or 413 answer.

### Security
- **File ids and account ids from the database are never used as paths outside `data/users/`** (or the thumbnail cache). A database restored from a crafted backup could otherwise make the server read files elsewhere on the disk.
- **Every library loaded from a CDN is pinned by its hash** (Subresource Integrity): Vue, the photo cropper, and the viewers for code, Markdown, Word, Excel, EPUB and PDF. A changed copy on the CDN is refused instead of running next to your sign-in. Tailwind's CDN can't be pinned this way, since it doesn't send CORS headers.
- **The spreadsheet viewer uses SheetJS 0.20.3** from SheetJS's own CDN. The 0.18.5 build had a prototype-pollution flaw (CVE-2023-30533) that a crafted spreadsheet could trigger.
- Unexpected server errors are logged and answered with a plain sentence, so internal details (SQL, file paths) never reach the browser.

### Performance
- Permanently deleting files (emptying the trash) and the locked-folder lookups behind every listing, upload and move reuse prepared statements.
- The downloads list checks in every 10 seconds instead of every 1.2 while its tab is in the background.

## [3.1.0] - 2026-11-11

### Added
- **The video format is shown on every video card**, next to the small film watermark: AV1 (highlighted), H.264, HEVC, VP9 and so on, and in the viewer's details as **Format**. Downloads, trims and conversions record it. Videos uploaded by hand, moved into Videos, or already in your library are read in the background by ffprobe (without writing a decrypted copy to disk). Until then the card shows the file type, such as WEBM.
- **Convert to AV1** for videos that aren't AV1 yet, from the viewer's details panel, a video's menu, or for a whole selection. The video is re-encoded in the download queue (one at a time, with progress) and replaced in place, keeping its details, cover and collections. It's only replaced if the AV1 version is smaller, and the list shows how much was saved. Works in Videos and XXX, and needs ffmpeg with an AV1 encoder (installed automatically).

## [3.0.0] - 2026-11-11

### Breaking
- **Chat, friends and voice calls are gone.** The Chat section, friend requests, messages, temporary chat files, presence and WebRTC calls are removed, along with Socket.IO and the `TURN_*`, `CF_TURN_*` and `STUN_URLS` settings. Upgrading deletes the stored messages and friend lists, gives back the quota used by chat files, and removes `chat_temp/`.
- **Data now lives in `data/`** in the app folder (or wherever `STORAGE_DIR`, or the new alias `DATA_DIR`, points). An install that still has the old `storage/` folder and no `data/` keeps using it and logs a reminder to move it. Updates from GitHub never touch either folder.

### Added
- **XXX on phones.** When the section is on, it has its own slot in the bottom bar instead of hiding in the account menu.
- **Videos pick up where you stopped.** Videos longer than two minutes reopen at the point you left them (remembered in this browser), with a **Start over** button. Space plays and pauses.
- **Sign-ins in Profile.** See recent sign-ins to your account, failed ones included, with the browser, device and IP, and **sign out other devices** without changing your password.
- The browser tab shows the section you're in ("Videos · AkulavBox").

### Changed
- **New sign-in page.** One balanced card: the brand and features on one half, the form on the other, the same height and padding on both sides, a single card on phones. Fields have icons, errors are clearer (and a server that can't be reached says so), and there's a note on what to do about a forgotten password.
- **Creators and collections in Videos use 16:9 tiles**, so video covers are no longer cropped into squares.

### Fixed
- **Vertical videos overflowed the viewer.** A portrait video (a phone recording) grew past the bottom of the screen outside full screen. Videos of any shape now fit inside the viewer with black bars.
- Moving or trashing many items at once runs in one transaction, and ids that aren't strings are skipped instead of causing a server error.
- Deleting a playlist or an album removes its rows in one transaction.

### Security
- The app page gets a Content-Security-Policy (`object-src 'none'`, `base-uri 'self'`, `form-action 'self'`, `frame-ancestors 'self'`) and a `Permissions-Policy` that turns off camera, microphone and location.
- Responses no longer announce the server version in `X-Powered-By`.
- Very long usernames or passwords on sign-in are refused before any work, and the failed-sign-in tracker has a size cap, so a flood of made-up names can't grow memory without end.
- Profile photos must be PNG, JPEG, WebP or GIF (no SVG).

### Performance
- Folder listings, moves and zip downloads reuse prepared statements instead of preparing one per folder visited. The download queue's status lookups have an index.

## [2.10.0] - 2026-11-09

### Added
- **Scheduled backups.** In Admin → Backup and restore, back up daily or weekly at a set hour into any folder on the server. The newest backups you choose to keep stay, and older ones are deleted. If the server was off at the scheduled time, the backup runs once when it starts. **Back up now** makes one on demand. The page shows the next run, the last backup and any failure. The passphrase can come from `BACKUP_PASSPHRASE` in `.env`, or it's saved from Admin, encrypted with `MASTER_KEY`. A schedule restored onto a server with another key asks for the passphrase again.
- **Activity log** in Admin: sign-ins, failed sign-ins (also for account names that don't exist, with the IP), lock-outs, password changes, account changes by admins, public links created and removed, backups, restores, updates and restarts. Filter by type or account, search by name, file or IP, and load older entries. Entries are kept for 180 days (`ACTIVITY_DAYS`). Deleting an account removes its own entries.

### Changed
- The Backup and restore panel and the activity log are separate components, so the Admin page code is smaller. Restarting and the helpers for waiting and retrying are shared from `lib/api.js` instead of copied.
- Form posts (zip and backup downloads) use one parser and one token check for the whole server, and signing someone out or setting their password goes through one helper.

## [2.9.0] - 2026-11-09

### Added
- **Restoring a backup can't silently fail any more.** If the swap at startup fails, the Admin page now says why, for example a file held open by antivirus, Explorer, OneDrive or a second AkulavBox. Before, the page just kept saying “Ready to restore”. Everything already moved is put back, so the server runs on its old data, and the next restart tries again.
- **Backup uploads resume.** If the connection drops, the page reloads, or the check fails, picking the same file again sends only the missing part. Failed chunks are retried, and the chunks get smaller when a proxy refuses big requests (413, for example nginx's default 1 MB limit).
- **Restart now** waits for AkulavBox to come back, then reloads the page (it used to reload after a fixed 6 seconds).

### Fixed
- **A second server started on the same storage folder could swap a restore in under the running one.** Servers now record themselves in `storage/akulavbox.pid`, and only one at a time applies a restore. `scripts/backup.js` never applies one.
- **On Windows, a rename the swap needed failed at once if a file was briefly held open.** It is retried for up to 30 seconds. Storage folders spread over several drives or mounts work (copy, then delete).
- A crash in the middle of the swap carries on from where it stopped at the next start. Before, AkulavBox could start on an empty database.
- **Restart now** closes the database cleanly instead of exiting on the spot.
- A wrong passphrase on `scripts/backup.js import` deleted a restore that was already staged.
- Restoring onto a server with a different key: leftover `.enc` files that no database row lists are skipped instead of copied in unreadable.
- A damaged backup can no longer make the import read huge amounts into memory.
- **Uploads opened over a LAN address with plain http** (for example `http://192.168.1.10:3000`) failed, because `crypto.randomUUID` only exists on https and localhost.
- An import that died half way no longer leaves its staging folder behind.

### Security
- **Chat attachments are only read and deleted inside `storage/chat_temp/`.** The database held an absolute path, which was used as-is. After a restore onto another server those paths were wrong, and a crafted backup could make the server send or delete any file it can reach.
- **Zip downloads** turn folder names `.` and `..` into `_`, so an archive can't put files outside the folder it is unpacked into.

## [2.8.0] - 2026-11-09

### Added
- **XXX section** for adult videos, off by default. Turn it on in Profile → Sections. It works like Videos (Creators, Collections, All videos, link downloads, trim, covers) but keeps everything in its own locked “XXX” folder, with its own downloads list and collections, and never sends anything to Videos or Music. While it’s off, the tab, the folder and its files are hidden from Files, search and Move. Covers can be blurred until you point at them (per device). On phones it’s in the account menu.

### Security
- **Every file opened from the server is sandboxed** (no scripts on the AkulavBox origin), not only HTML and SVG. The file type a browser claims on upload was trusted before, so a file could be served as an unlisted active type. PDFs are the exception, since browsers won’t show a sandboxed PDF.
- **Upload types are validated**: anything that isn’t a plain `type/subtype` is replaced by the type from the file name.
- **Link downloads check where a name points**: a public-looking name that resolves into the server’s own network is refused, as are IPv4-mapped loopback addresses, shared address space (100.64/10), multicast and `.lan` names.
- **Login tokens must be HS256**, and malformed tokens in `?token=` are rejected cleanly.
- **No cross-site API access by default**: CORS was open to every site; it is now same-origin unless `CORS_ORIGIN` lists others. Pages get `Cross-Origin-Opener-Policy: same-origin`.
- **New passwords need at least 8 characters** (was 4). Existing passwords keep working, and shorter ones are flagged as easy to guess at sign-in.

### Fixed
- A chat socket event with a non-text id could throw inside the event handler.
- An interrupted chat upload left a half-written file until the next restart.
- Permanently deleting a file now updates every reference and the quota in one transaction.
- Trashed files could be renamed, added to playlists or used as song artwork.

## [2.7.6] - 2026-11-08

### Changed
- **Tabs in a consistent order.** Videos: Creators, Collections, All videos. Music: Artists, Playlists, All songs. All songs is now a tab instead of a tile among the playlists.
- **Playlists get artwork automatically.** A playlist without its own artwork shows the artwork of its first song, the way video collections show their first video. Artwork you choose still wins.

## [2.7.5] - 2026-11-08

### Changed
- **Music no longer shows the row of tag chips** above song lists, like Videos. Filtering by tag is still in the “All tags” menu.

## [2.7.4] - 2026-11-08

### Changed
- **Videos no longer shows the row of tag chips** above the list. Filtering by tag is still in the “All tags” menu and on each video’s tags.

### Fixed
- A downloaded tag that already started with “#” showed as “##tag”. New downloads drop the extra “#”.

## [2.7.3] - 2026-11-08

### Changed
- **Videos opens on Creators and Music opens on Artists.** Their tab comes first, and Videos → Creators has the Upload and Shuffle buttons and the link box. The full list of videos is now at All videos (`#/videos/all`). Clicking a creator still shows their videos.

## [2.7.2] - 2026-11-08

### Changed
- **Playlists are yours alone too.** Downloaded songs, and videos saved as songs, are no longer put into a playlist named after their artist: Music → Artists already groups them. Playlists made this way earlier stay until you delete them. Songs still get their artwork.

## [2.7.1] - 2026-11-08

### Changed
- **Collections are yours alone.** Downloaded videos are no longer filed into a collection named after their creator: Videos → Creators already groups them by channel, so Collections only holds the ones you make. Collections made this way earlier stay until you delete them. Downloaded songs still go into their artist’s playlist.

## [2.7.0] - 2026-11-08

### Changed
- **Big libraries are much faster.** Videos, Books, Music, Photos and Files now build the first screenful of cards or rows and add more as you scroll, so a section with thousands of items opens, searches, sorts and filters right away. Measured on 3,000 videos: about 0.1 s to show the grid and well under 0.1 s per search keystroke.
  - **Select all** stays instant on thousands of items, and shift-click ranges are quicker.
  - **Search** prepares each item’s searchable text once instead of on every keystroke.
  - **Creators and Artists** are worked out in one pass over the library.
  - **Less network:** large lists are sent gzip-compressed (a 3,000-video library went from 5.5 MB to 255 KB).
  - **Lighter pages:** thumbnails share one visibility watcher, and only the first cards play the rise-in animation.
- **No duplicate count on tiles.** Video collections, creators and music artists no longer show the item count in the top-left corner too. It stays in the caption at the bottom.

### Fixed
- **Downloads now keep all their tags.** Tags were cut to 8 per video, and only the site’s hidden keyword list was read. Now a download also gets the description’s #hashtags (what YouTube shows above the title) and the site’s categories, up to 60 tags. Pasting the link of a video you already have fills in tags it’s missing.

## [2.6.0] - 2026-11-08

### Changed
- **Re-pasting a playlist only downloads what’s new.** Videos and songs already in your library (or already in the queue) are skipped the moment the playlist is read, instead of each being looked up on the site first. The playlist line says how many were new, for example “60 items, 2 new, 58 already in your library”.
- **Big playlists move faster.**
  - **Three downloads at once** instead of two (`DOWNLOAD_PARALLEL`).
  - **AV1 doesn’t block downloads:** a video waiting for its AV1 shrink no longer holds a download slot, so the next downloads start meanwhile (`ENCODE_BACKLOG`, default 4, caps how many can wait).
  - **Dead connections fail fast:** they give up after 30 seconds instead of minutes. A download that goes silent for 3 minutes is stopped (`DOWNLOAD_STALL_SECONDS`).
  - **Automatic retries:** dropped or stalled connections are retried twice before a download fails.
- **The downloads list shows the whole queue**, running ones first, with each waiting item’s place in line and a summary such as “3 downloading · 1 shrinking to AV1 · 54 waiting”. Long playlists are no longer cut off at 60.

## [2.5.0] - 2026-11-08

### New
- **Music gets the same care as Videos.**
  - **Artists view:** one tile per artist, with their newest artwork, song count and total length, plus play and shuffle buttons. Click a tile to see their songs.
  - **Tag quick-filters:** song lists get the same row of tag chips as Videos.
  - **Trim songs:** from a song’s menu, with the same controls as videos. Fast and lossless, or exact (re-encoded to AAC). Replace the song, or save a copy that keeps the artwork and playlists. The preview plays just the chosen part.
- **Resolution on videos.** Cards show a small watermark and a resolution badge (720p, 1080p, 4K…) next to the length, and the details panel shows the exact size. Downloads and trims record it. Videos you uploaded earlier get it filled in quietly in the background. There’s also a new sort: Highest resolution.

### Fixed
- Some YouTube videos failed with “Requested format is not available”. YouTube now needs a JavaScript runtime to unlock all formats, and AkulavBox gives yt-dlp the Node.js it already runs on. If a video still doesn’t offer the preferred formats, it downloads the best one available instead of failing.

## [2.4.0] - 2026-11-08

### New
- **Trim videos.** In a video’s details panel, Trim lets you set a start and an end (type a time like 1:30, or use the current playback time), preview the cut, and either replace the video or save a trimmed copy.
  - **Fast cut:** instant and lossless, but it may start up to a few seconds early, at the nearest keyframe.
  - **Exact cut:** frame-accurate, re-encoded to AV1 (H.264 when AV1 isn’t available).
  - **Replace:** the video keeps its details, cover, collections and share link; the length and storage used update.
  - **Save as new:** the copy gets the same details and joins the same collections.
  - Trims run on the server like downloads, so you can close the page while they finish.

## [2.3.0] - 2026-11-08

### New
- **Update from GitHub.** Admin → Updates shows the installed version, checks GitHub every few hours (or on “Check now”), and shows what’s new since your version. “Update” downloads and installs it, and it runs after a restart. “Roll back” puts the previous version back. Admins see a banner anywhere in the app when a new version is out.
  - In a git clone it fast-forwards to the GitHub version, and refuses if files were edited by hand. Any other install downloads the code from GitHub, backs the current code up to `storage/updates/`, and copies the new code over.
  - Your data (`storage/`), `.env` and `node_modules` are never touched. `npm install` runs only when dependencies changed, and a failure puts the previous version back.
  - Updates needing a newer Node.js are refused with a clear message.
  - `UPDATES=off` turns this off; `UPDATE_REPO`, `UPDATE_BRANCH` and `GITHUB_TOKEN` (for a private fork) change where it looks.

## [2.2.0] - 2026-11-08

### New
- **Save a video as a song.** From a video’s menu, a selection, or a whole collection. The sound goes to Music with the same title, creator, tags, description and artwork (the video’s cover, or a frame from it), filed into the creator’s playlist. Audio is copied as-is when browsers can play it (no quality loss, smallest file), otherwise it is encoded to AAC.
- **Age-restricted and sign-in videos.** Save your browser’s sign-in cookies under Profile → Link downloads (a cookies.txt or JSON export). They’re stored encrypted, used only for your own downloads, and fix YouTube’s “Sign in to confirm your age” and sites that check your age. When a download fails for this reason, it says so and links straight there.
- **Full backup and restore.** Admin → Backup and restore downloads one passphrase-protected file with every account, password, setting, chat, album, playlist and file. Restoring checks the file’s integrity first, then swaps everything in at the next restart and keeps the replaced data in `storage/backups/`. It restores on a server with a different `MASTER_KEY` too: files are re-encrypted on the way in. Uploads go in chunks, so reverse proxies with size limits don’t get in the way; `node scripts/backup.js` does the same from the command line.
- **Storage check.** Admin → Storage check compares the files on disk with the database. It finds files that belong to nothing (left over from crashes, older versions or deleted accounts), listed files that are missing, and storage counters that drifted, and fixes them in one click. Readable lost files are recovered into a “Recovered files” folder instead of being deleted. Also available as `node scripts/backup.js check [--fix]`.
- **Music selection.** Select songs in any list, including playlists. Shift-click selects a range. The bar can play the selection, edit details, add it to a playlist (or a new one), remove it from the playlist, or move it to the trash.
- **More shuffle.** Shuffle all on the Music home, a shuffle button on every playlist tile and in its menu, Shuffle in All videos (everything shown, with the next video starting automatically) and in each collection’s menu. The shuffle choice is remembered by the player.
- `DOWNLOAD_PROXY` sends link downloads through a proxy, for sites blocked in the server’s country.

### Fixed
- Long or numerous tags pushed video cards and the details panel out of bounds. Cards show one line of tags that shortens long ones, and the details panel shows the first 12 with “+N more”.
- Downloading the audio of a link already saved as a video (or the other way round) was skipped as “Already in your library”. The duplicate check now looks only in the section being saved to.
- Sites that only offer combined video+audio streams (common on adult and news sites) could fall through to a stream above 1080p; they now pick the best one up to 1080p.
- A file recovered as plain data couldn’t get a share link.

### Development
- The downloader runs yt-dlp and ffmpeg through one helper, with shared steps for covers, details and filing. `npm run check` (114 checks) now also covers conversions, cookies, the storage check and a full backup restored into a second server with a different key, using a stand-in for ffmpeg (`scripts/test/fake-ffmpeg.js`). The check no longer installs real tools during the test.

## [2.1.0] - 2026-11-08

### New
- **Download from a link.** Paste a YouTube, Vimeo, SoundCloud or other link (or a whole playlist or channel) in Videos or Music, or paste it anywhere on those pages. AkulavBox downloads it and fills in the title, creator, date, length, description and cover. Progress shows live, and you can cancel or retry. The same link twice isn’t downloaded again.
- **Organized by creator automatically.** Each downloaded video is filed into a collection named after its channel, and each song into a playlist named after its artist.
- **Space-efficient AV1 video.** Downloads use the site’s AV1 stream when there is one (YouTube usually has it). Anything else is re-encoded to AV1, and kept only if it comes out smaller. Turn this off with `VIDEO_AV1=off`.
- **Zero setup.** The server installs yt-dlp and ffmpeg itself, on Windows or Linux (x64 or ARM). Both come from their official GitHub releases and are checked against the published SHA-256 sums. yt-dlp updates itself daily. Admin shows the downloader’s status, with Update and Reinstall buttons.
- **Video collections**, like music playlists: create, rename, favorite, set a cover, add from a video’s menu or a selection, drag to reorder, and Play all or Shuffle with the next video starting automatically.
- **Creators view** in Videos: one tile per creator, with their newest cover, how many videos they have and the total length.
- **Square tiles** in Files: denser, with a large watermark of each item’s type, a type badge, and the name and size on the tile. Photos fill their tile. Photo collections and albums use square tiles too. Tiles are now the default view.

### Changed
- Files shows just Photos, Music, Videos and Books. The Covers and Artwork folders inside them are hidden from Files, search and Move, because their sections manage them.

### Fixed
- Video counts under a minute showed “0 min”.

## [2.0.1] - 2026-11-07

### Fixed
- Profile and Admin pages hugged the left edge on wide screens. They are now centred like the rest of the app.
- The sections in the top bar sat slightly off-centre (they were centred between the logo and the account buttons, which differ in width). They now sit at the exact centre of the page.

### Development
- `npm run commit` commits all changes with a message built from the new CHANGELOG.md lines, refuses to commit without one, and tags `v<version>` when the version changes (`--dry-run` to preview, `--push` to push).

## [2.0.0] - 2026-11-04

### Upgrading from 1.x
Drop-in. On first start the database is migrated (schema 0 → 6) after a snapshot is saved to `storage/backups/`. Files on disk are unchanged. Existing sign-ins stay valid.

### New
- **Trash.** Deleting files or folders moves them to the trash, with **Undo** in the notification. A trash page restores or permanently deletes items. Items are removed after `TRASH_DAYS` (30 by default). Deleting a non-empty folder now takes one step and can be undone.
- **Server disk space in Admin.** Shows free and total space on the drive that holds `storage/`, how much of it AkulavBox uses (files, thumbnails, database, chat, unfinished uploads, backups), and a warning when user quotas promise more than the disk can hold. Uploads stop before the disk fills up (`DISK_RESERVE_MB`).
- **Folder uploads.** Upload a whole folder with its sub-folders, from a button or by dragging and dropping.
- **Better uploads.** Three files upload at once. You can cancel or retry each file, or cancel everything. Speed and time-left estimates cover all running uploads, and uploads resume after the connection drops.
- **Download any selection as one zip.** Folders included, and duplicate names are de-duplicated.
- **New text file / Markdown note** from the Files "New" menu. It opens straight in the editor.
- **Admin:** promote and demote admins (you can't remove the last admin), sign a user out everywhere, account search, last sign-in times, trash usage per user, and a warning before setting a quota below someone's current usage.
- **Playlists:** drag to reorder, and the total length is shown.
- **Chat:** unread counts survive reloads, you can delete your own messages for both people, presence is shared with friends only, and you get a notice when a message can't be delivered.
- **Profile:** light, dark, or system theme, a background-animation toggle, a password strength meter, and an About card.
- **Keyboard shortcuts:** `?` lists them all. Also `G` then a letter to switch sections, `Ctrl+A`, `Delete`, and `F2` in Files.
- **Banners** for being offline, a new server version (with a Reload button), a weak password, and nearly full storage.
- Installable as an app (web manifest), and `npm run check` for an end-to-end self-test.

### Look and feel
- The left sidebar is replaced by a top navigation bar: brand, sections in one centred pill, then Trash, Admin, theme, and an account menu. A ring around the avatar shows how full your storage is. Content is centred on the page.
- New brand mark and icons, a redesigned sign-in page, and "Made by Akulav" credits.
- A soft animated background, page transitions, staggered list entrances, hover lift on cards, glass toolbars, and toasts with countdown bars. All of it respects "reduce motion" and the in-app toggle.

### Fixed
- Sessions stayed valid after a password change, after a user was deleted, or after a role change. Tokens are now tied to a per-user version and checked against the database.
- A single upload could fill the disk past the user's quota (quota was only checked after the last chunk). Quota and free space are now checked on every chunk, and failed uploads leave nothing behind.
- Uploads that were missing chunks were saved as truncated files. They are now rejected.
- Sharing or un-sharing a file while someone was streaming it could briefly 404 (the old copy was deleted before the database switched).
- Login didn't limit failed attempts and leaked whether a username existed (by timing).
- Usernames differing only in case could be created. Sign-in is now case-insensitive.
- Album and collection endpoints crashed on a missing or empty title, and could set another user's file as a cover.
- Deleting a user left their chat files on disk.
- Chat files dropped by the 1,000-message limit were never deleted from disk.
- Typing indicators could be sent to non-friends.
- Admin password resets and quota changes reported success for unknown users.
- Zip downloads contained duplicate names, and compressed photos and videos a second time.
- Mis-set `MASTER_KEY` / `JWT_SECRET` crashed on the first upload or login. The server now refuses to start with a clear message.
- Login tokens in `?token=` URLs were written to request logs and could leak through the `Referer` header.
- The native `bcrypt` binary failing to load (for example, `node_modules` copied from another OS) stopped the server. It now falls back to `bcryptjs`.

### Faster
- Database indexes on every hot lookup (1.x scanned whole tables), WAL mode, and tuned pragmas.
- Folder sizes for a whole directory are computed in one pass, instead of one recursive query per folder.
- Uploads encrypt chunks as they arrive, so finishing a large file is an instant rename instead of a full re-read and re-encrypt.
- Bulk move, trash, add-to-album, and remove-from-album run as one request instead of one per item.
- Music artwork uses thumbnails instead of full-size images.
- All app modules are preloaded in parallel.

## 1.x
Initial releases: files, photos, music, videos, books, chat and calls, and multi-user quotas.
