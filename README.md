# Tasks in Rust

A local web and desktop task manager that reproduces the Tasks.org frontend
from [`tasks/tasks`](https://github.com/tasks/tasks). The interface follows the
Compose Multiplatform app: a navigation drawer with filters, tags, places and
lists, a task list with due date groups, and a card based task editor with a
floating action bar. The visual style uses the Tasks default blue seed,
Material 3 colors, Material Symbols icons and Roboto.

The application is built with Rust: Axum serves the routes, Maud renders the
HTML, and rusqlite stores tasks in SQLite. A small amount of vanilla JavaScript
handles navigation swaps, dialogs and editor state. With the `desktop` feature,
the same server and interface open in a native Tauri window.

## Screenshots

![Tasks web UI in light theme](docs/screenshots/tasks-rs-light.png)

| Dark theme | Settings |
| --- | --- |
| ![Tasks web UI in dark theme](docs/screenshots/tasks-rs-dark.png) | ![Look and feel settings dialog](docs/screenshots/tasks-rs-settings.png) |

![Mobile layout](docs/screenshots/tasks-rs-mobile.png)

## Run the web app

```bash
cargo run
```

Open <http://localhost:3000>. Run `cargo run -- --help` for the command line
options; `--port` and `--db` override `PORT` and `TASKS_DB`.

Environment variables:

- `PORT` sets the listening port (default `3000`).
- `TASKS_DB` sets the SQLite file path (default `tasks.db`).
- `CALDAV_SYNC_INTERVAL_SECS` sets the default pull refresh interval for new
  CalDAV accounts (default `30`).
- `CALDAV_AUTO_SYNC_DEBOUNCE_MS` sets the delay before pushing local changes
  (default `400`).

The first run seeds sample lists, tags, places and tasks that match the
screenshots in the upstream repository. Delete the database file to start over
with the sample data.

## Run the desktop app

```bash
cargo run --features desktop
```

The desktop build embeds a Tauri 2 webview. It starts the local server on
`127.0.0.1:38473` and loads that address in a native window, so the web UI,
API, CalDAV sync and SQLite database are the same as the web build. The fixed
port keeps the webview origin stable between launches, so preferences stored
in `localStorage` persist. Pass `--web` to a desktop build to run it as a
server-only web app. Set `TASKS_DESKTOP_PORT` to change the desktop port; if
that port is already in use, the window uses an ephemeral port for that launch
and preferences are not kept for it.

Prebuilt binaries for Linux, macOS, and Windows are attached to
[Releases](https://github.com/TomzxCode/tasks-rs/releases). Each one is a single
binary built with the `desktop` feature: run it with no arguments to open the
desktop window, or with `--web` to run it as a local web server.

On Debian and Ubuntu, the binary needs `libwebkit2gtk-4.1-0` and `libgtk-3-0`
at runtime, and building from source needs:

```bash
sudo apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev patchelf
```

## Features

- Filters for Today, Upcoming, All Tasks and Completed.
- Lists, tags and places in the drawer, with creation, rename, color and icon
  editing, and deletion. Deleting a local list moves its tasks to another list.
- Task list with collapsible groups matching the mobile app headers
  (Overdue, Due today, Due tomorrow, weekday names, full dates, No due date,
  Start ... and priority labels) and nested subtasks, plus a sort drawer
  with grouping (due date, start date, importance, modified, created, list),
  sorting (due date, start date, importance, alphabetical, modified, auto,
  created, my order), subtask and completed sorting, ordering toggles, and
  switches for unstarted, completed, completed subtasks and completed at
  bottom.
- Task rows with priority colored checkboxes (a repeat icon for recurring
  tasks), due labels, notes preview with Show more, subtask counts, place
  chips and tag chips.
- Editor pane for title, list, start date, due date, reminders, repeat rule,
  tags, priority, description and editable subtasks. Changes auto-save as they
  are made and update the task list live; the back arrow still saves and closes.
  Subtask additions, edits, completion toggles and removals preview in the main
  list immediately.
- Custom recurrence dialog modeled on the mobile app: repeat interval and
  frequency (minutes through years), weekday selection for weekly rules,
  monthly day/nth-weekday/last-day selection, and end conditions (never, on a
  date, or after a number of occurrences). Rules are stored and synced as
  iCalendar RRULEs alongside the simple daily/weekly/monthly/yearly shortcuts,
  and the editor shows a human-readable summary such as "Repeats every 2 weeks
  on Mon, Wed, occurs 5 times".
- Start date and due date bottom sheets modeled on the mobile app: calendar
  month navigation, date shortcuts (Today, Tomorrow, Next weekday, Due date,
  Due time, Day before due, Week before due, No date), time shortcuts (Morning,
  Afternoon, Evening, Night, Pick time, No time), a clock dial and keyboard
  time picker dialog, and calendar/date input mode toggle. Relative start dates
  resolve against the due date and stay linked when the due date changes.
- Bottom floating toolbar with drawer, sort, search and add actions, plus a
  completion snackbar with Undo.
- Search across all tasks and a drawer filter for lists, tags and places.
- Light, dark and system themes, plus the 40 preset theme colors from the
  upstream color picker, stored in `localStorage`.
- Responsive layout: three panes on wide screens, an off-canvas drawer and a
  full screen editor on narrow screens.
- Installable PWA with a web app manifest, icons, theme color and a service
  worker that caches the app shell and shows an offline page when the server
  cannot be reached. Install it from the browser address bar or app menu on
  localhost or HTTPS.
- Native desktop window with Tauri 2 (`--features desktop`) that shares the
  server, database, assets and CalDAV sync with the web app, so the app can be
  used without a browser.
- App settings screen with Look and feel, Task defaults, Task list options,
  Task edit screen, Date and time, Navigation drawer, Synchronization,
  Backups, Advanced and About.
- CalDAV sync: connect an account from Settings > Synchronization, discover
  VTODO calendars as task lists, and sync them with the drawer or account sync
  buttons. Account settings (name, server URL, username, password and
  self-signed certificate permission) can be edited later from each account
  row.

## CalDAV sync

Enter the CalDAV server URL, username and password in the Add CalDAV account
dialog. Common URLs are `https://cloud.example.com/remote.php/dav/` for
Nextcloud, `https://dav.example.com/dav.php/` for Baikal and
`https://host/radicale/username/` for Radicale. Servers that publish
`/.well-known/caldav` are also supported. HTTP Basic and Digest authentication
are supported, including MD5, SHA-256 and `-sess` variants, so servers
configured for Digest-only access such as Baikal work without extra setup. Use
the self-signed certificate option when the server certificate is not trusted
by the system.

On connect, the app discovers calendars with VTODO support and creates a list
for each one. Sync runs automatically in a background worker:

- Local creates, edits, completions and deletions mark the task as changed and
  queue the affected list. After a short debounce (400 ms by default), the
  worker pushes the change without blocking the request.
- Each account has its own pull refresh interval, set in the Add CalDAV account
  dialog or changed later from the account row in Settings > Synchronization.
  Options range from Manual only to 1 day, with 30 seconds as
  the default for new accounts.
- The worker pulls each account when its interval elapses, starting with
  accounts that have a non-manual interval. Manual-only accounts still receive
  push on local changes and run on the manual Sync button. Open pages check
  `/api/caldav/status` every 5 seconds and refresh the visible list when a pull
  changes local data and the user is not editing or in a dialog.
- Deletions are queued as tombstones until the remote delete succeeds.
- Pulls remote VTODOs and maps title, description, dates, priority, status,
  repeat rule, categories (as tags), location (as places) and parent links
  (as subtasks).
- Uses ETags with `If-Match` and `If-None-Match`. When the server changed a
  task since the last sync, the server version wins and the list shows a sync
  error icon until the next clean sync.
- Stores account passwords in the local SQLite file. The API never returns
  stored passwords.

Reminders and collapsed subtask state stay local. Deleting a CalDAV list in
the app or removing an account removes the local copy only, not remote tasks.

## App settings

Open Settings with the gear icon in the sidebar. On wide screens the settings
list and detail pane sit side by side; on narrow screens selecting a category
opens its detail page with a back arrow.

- Look and feel: System default, Light, Dark and Black themes, the 40 preset
  theme colors, and Open last viewed list.
- Task defaults: default list, priority, due date and repeat rule for new
  tasks.
- Task list options: show or hide notes, tag chips and place chips.
- Task edit screen: show or hide reminders, repeat, tags, priority,
  description and subtasks.
- Date and time: 12-hour or 24-hour clock.
- Navigation drawer: show or hide each filter, and the Tags, Places and Lists
  sections.
- Synchronization: CalDAV accounts, per-account pull intervals, sync now and
  add account.
- Backups: export lists, tags, places and tasks as JSON.
- Advanced: clear completed tasks and reset local preferences.
- About: version and links to tasks.org and tasks/tasks.

Interface preferences are stored in `localStorage` for the current browser.
Sort settings, CalDAV accounts and tasks live in SQLite.

## Layout

- `src/main.rs` parses command line options and starts the web server or the
  desktop shell.
- `src/lib.rs` builds the Axum router and serves embedded CSS, JavaScript and
  font files.
- `src/desktop.rs` opens the Tauri window around the local server (behind the
  `desktop` feature). `tauri.conf.json` configures the app identity, window
  bundle and icons under `static/icons/tauri`.
- `src/render.rs` renders the page, drawer, task list, editor and dialogs with
  Maud.
- `src/view.rs` contains views, counts, sorting, grouping and date formatting.
- `src/api.rs` exposes JSON endpoints for tasks, lists, tags, places and
  CalDAV accounts.
- `src/db.rs` creates the SQLite schema, seeds sample data, runs migrations and
  executes queries.
- `src/caldav.rs` handles discovery, REPORT, PUT and DELETE requests and merges
  remote changes with local tasks.
- `src/ical.rs` parses and writes VTODO iCalendar data.
- `static/app.css` and `static/app.js` are the styles and browser behavior.
- `tests/api.rs` covers page rendering, CRUD, filtering, escaping and error
  responses. `tests/caldav.rs` runs sync round trips against a local mock
  CalDAV server.

## Test

```bash
cargo test
```

## Scope

This is a local single user app. CalDAV is the only sync backend. Reminders and
repeat rules are stored, synced when present and displayed, but the browser
app does not schedule notifications or create next occurrences for recurring
tasks. Notes are shown as plain text.

## License

This project is licensed under the GNU General Public License v3.0. See
[`LICENSE`](LICENSE).

It is a derivative work of [Tasks.org](https://github.com/tasks/tasks), which is
also licensed under GPL-3.0. Bundled font licenses are listed in
[`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
