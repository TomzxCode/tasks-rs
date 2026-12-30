# Tasks web UI in Rust

A local web UI that reproduces the Tasks.org frontend from
[`tasks/tasks`](https://github.com/tasks/tasks). The interface follows the Compose
Multiplatform app: a navigation drawer with filters, tags, places and lists, a
task list with due date groups, and a card based task editor with a floating
action bar. The visual style uses the Tasks default blue seed, Material 3
colors, Material Symbols icons and Roboto.

The application is built with Rust: Axum serves the routes, Maud renders the
HTML, and rusqlite stores tasks in SQLite. A small amount of vanilla JavaScript
handles navigation swaps, dialogs and editor state.

## Run

```bash
cargo run
```

Open <http://localhost:3000>.

Environment variables:

- `PORT` sets the listening port (default `3000`).
- `TASKS_DB` sets the SQLite file path (default `tasks.db`).

The first run seeds sample lists, tags, places and tasks that match the
screenshots in the upstream repository. Delete the database file to start over
with the sample data.

## Features

- Filters for Today, Upcoming, All Tasks and Completed.
- Lists, tags and places in the drawer, with creation, rename, color and icon
  editing, and deletion. Deleting a list moves its tasks to another list.
- Task list grouped by Overdue, Today, Tomorrow, Upcoming, Later, No date and
  Completed, with collapsible sections and nested subtasks.
- Task rows with priority colored checkboxes, due labels, notes preview with
  Show more, subtask counts, place chips and tag chips.
- Editor pane for title, list, start date, due date, reminders, repeat rule,
  tags, priority, description and editable subtasks.
- Bottom floating toolbar with drawer, sort, search and add actions, plus a
  completion snackbar with Undo.
- Search across all tasks and a drawer filter for lists, tags and places.
- Light, dark and system themes, plus the 40 preset theme colors from the
  upstream color picker, stored in `localStorage`.
- Responsive layout: three panes on wide screens, an off-canvas drawer and a
  full screen editor on narrow screens.

## Layout

- `src/main.rs` starts the server and reads `PORT` and `TASKS_DB`.
- `src/lib.rs` builds the Axum router and serves embedded CSS, JavaScript and
  font files.
- `src/render.rs` renders the page, drawer, task list, editor and dialogs with
  Maud.
- `src/view.rs` contains views, counts, sorting, grouping and date formatting.
- `src/api.rs` exposes JSON endpoints for tasks, lists, tags and places.
- `src/db.rs` creates the SQLite schema, seeds sample data and runs queries.
- `static/app.css` and `static/app.js` are the styles and browser behavior.
- `tests/api.rs` covers page rendering, CRUD, filtering, escaping and error
  responses.

## Test

```bash
cargo test
```

## Scope

This is a local single user app without account sync. Reminders and repeat rules
are stored and displayed, but the browser app does not schedule notifications or
create next occurrences for recurring tasks. Notes are shown as plain text.
