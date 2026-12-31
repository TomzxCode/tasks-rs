use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::{Duration, Local, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::models::{
    EntityInput, Place, SubtaskInput, Tag, Task, TaskInput, TaskList,
};

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS app_settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS caldav_accounts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    server_url TEXT NOT NULL,
    username TEXT NOT NULL,
    password TEXT NOT NULL,
    allow_insecure INTEGER NOT NULL DEFAULT 0,
    sync_interval_secs INTEGER NOT NULL DEFAULT 30,
    created_at TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS lists (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    color TEXT NOT NULL DEFAULT '#2196F3',
    icon TEXT NOT NULL DEFAULT 'list',
    caldav_account_id INTEGER REFERENCES caldav_accounts(id) ON DELETE CASCADE,
    caldav_url TEXT,
    caldav_last_error TEXT,
    last_synced_at TEXT
);

CREATE TABLE IF NOT EXISTS tags (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    color TEXT NOT NULL DEFAULT '#2196F3',
    icon TEXT NOT NULL DEFAULT 'label'
);

CREATE TABLE IF NOT EXISTS places (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    color TEXT NOT NULL DEFAULT '#9E9E9E',
    icon TEXT NOT NULL DEFAULT 'location_on'
);

CREATE TABLE IF NOT EXISTS tasks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    list_id INTEGER NOT NULL REFERENCES lists(id) ON DELETE CASCADE,
    parent_id INTEGER REFERENCES tasks(id) ON DELETE CASCADE,
    title TEXT NOT NULL DEFAULT '',
    notes TEXT NOT NULL DEFAULT '',
    due_date TEXT,
    due_time TEXT,
    start_date TEXT,
    start_time TEXT,
    start_relative TEXT,
    priority INTEGER NOT NULL DEFAULT 0,
    completed INTEGER NOT NULL DEFAULT 0,
    recurrence TEXT,
    place_id INTEGER REFERENCES places(id) ON DELETE SET NULL,
    reminders TEXT NOT NULL DEFAULT '[]',
    collapsed INTEGER NOT NULL DEFAULT 0,
    position INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL DEFAULT '',
    caldav_uid TEXT,
    caldav_href TEXT,
    caldav_etag TEXT,
    deleted INTEGER NOT NULL DEFAULT 0,
    sync_dirty INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS task_tags (
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (task_id, tag_id)
);

CREATE INDEX IF NOT EXISTS idx_tasks_list ON tasks(list_id);
CREATE INDEX IF NOT EXISTS idx_tasks_parent ON tasks(parent_id);
CREATE INDEX IF NOT EXISTS idx_tasks_due ON tasks(due_date);
"#;

pub fn open(path: impl AsRef<Path>) -> rusqlite::Result<Connection> {
    let path = path.as_ref();
    let conn = if path == Path::new(":memory:") {
        Connection::open_in_memory()?
    } else {
        Connection::open(path)?
    };
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    conn.execute_batch(SCHEMA)?;
    migrate(&conn)?;
    let empty: i64 = conn.query_row("SELECT COUNT(*) FROM lists", [], |row| row.get(0))?;
    if empty == 0 {
        seed(&conn)?;
    }
    Ok(conn)
}

fn ensure_column(conn: &Connection, table: &str, column: &str, definition: &str) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let exists = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?
        .iter()
        .any(|name| name == column);
    if !exists {
        conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {definition};"))?;
    }
    Ok(())
}

fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    ensure_column(conn, "caldav_accounts", "sync_interval_secs", "INTEGER NOT NULL DEFAULT 30")?;
    ensure_column(conn, "lists", "caldav_account_id", "INTEGER REFERENCES caldav_accounts(id) ON DELETE CASCADE")?;
    ensure_column(conn, "lists", "caldav_url", "TEXT")?;
    ensure_column(conn, "lists", "caldav_last_error", "TEXT")?;
    ensure_column(conn, "lists", "last_synced_at", "TEXT")?;
    ensure_column(conn, "tasks", "caldav_uid", "TEXT")?;
    ensure_column(conn, "tasks", "caldav_href", "TEXT")?;
    ensure_column(conn, "tasks", "caldav_etag", "TEXT")?;
    ensure_column(conn, "tasks", "deleted", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(conn, "tasks", "sync_dirty", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(conn, "tasks", "start_time", "TEXT")?;
    ensure_column(conn, "tasks", "start_relative", "TEXT")?;
    Ok(())
}

fn now_string() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

fn date_offset(today: NaiveDate, days: i64) -> String {
    (today + Duration::days(days)).format("%Y-%m-%d").to_string()
}

/// Inserts the sample content shown by the Tasks.org screenshots.
fn seed(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    let today = Local::now().date_naive();

    tx.execute(
        "INSERT INTO lists (name, color, icon) VALUES (?1, ?2, ?3)",
        params!["My Tasks", "#2196F3", "list"],
    )?;
    let my_tasks = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO lists (name, color, icon) VALUES (?1, ?2, ?3)",
        params!["Work", "#4285F4", "work"],
    )?;
    let work_list = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO lists (name, color, icon) VALUES (?1, ?2, ?3)",
        params!["Home", "#F09300", "home"],
    )?;
    let home_list = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO lists (name, color, icon) VALUES (?1, ?2, ?3)",
        params!["Errands", "#0B8043", "shopping_cart"],
    )?;
    let errands_list = tx.last_insert_rowid();

    let tag_rows = [
        ("Work", "#4285F4", "work"),
        ("Home", "#F09300", "home"),
        ("Calls", "#D50000", "call"),
        ("Ideas", "#F6BF26", "lightbulb"),
        ("Errands", "#0B8043", "shopping_cart"),
    ];
    for (name, color, icon) in tag_rows {
        tx.execute(
            "INSERT INTO tags (name, color, icon) VALUES (?1, ?2, ?3)",
            params![name, color, icon],
        )?;
    }
    let tag_id = |name: &str| -> i64 {
        match name {
            "Work" => 1,
            "Home" => 2,
            "Calls" => 3,
            "Ideas" => 4,
            "Errands" => 5,
            _ => 1,
        }
    };

    let place_rows = [
        ("Home", "#F09300", "home"),
        ("Work", "#4285F4", "work"),
        ("The Home Depot", "#9E9E9E", "location_on"),
        ("Whole Foods Market", "#9E9E9E", "location_on"),
    ];
    for (name, color, icon) in place_rows {
        tx.execute(
            "INSERT INTO places (name, color, icon) VALUES (?1, ?2, ?3)",
            params![name, color, icon],
        )?;
    }

    let make = |task: SeedTask| -> rusqlite::Result<i64> {
        let created = date_offset(today, 0);
        tx.execute(
            "INSERT INTO tasks (list_id, parent_id, title, notes, due_date, due_time, start_date, priority, completed, recurrence, place_id, reminders, position, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                task.list_id,
                task.parent_id,
                task.title,
                task.notes,
                task.due_date,
                task.due_time,
                task.start_date,
                task.priority,
                if task.completed { 1 } else { 0 },
                task.recurrence,
                task.place_id,
                "[]",
                task.position,
                created,
                created,
            ],
        )?;
        let id = tx.last_insert_rowid();
        for tag in task.tags {
            tx.execute(
                "INSERT OR IGNORE INTO task_tags (task_id, tag_id) VALUES (?1, ?2)",
                params![id, tag],
            )?;
        }
        Ok(id)
    };

    // 1. Buy groceries with four subtasks.
    let groceries = make(SeedTask {
        list_id: my_tasks,
        parent_id: None,
        title: "Buy groceries",
        notes: "",
        due_date: Some(date_offset(today, 0)),
        due_time: None,
        start_date: None,
        priority: 0,
        completed: false,
        recurrence: None,
        place_id: Some(4),
        tags: vec![tag_id("Errands")],
        position: 0,
    })?;
    for (index, title) in ["Apples", "Eggs", "Flour", "Milk"].iter().enumerate() {
        make(SeedTask {
            list_id: my_tasks,
            parent_id: Some(groceries),
            title,
            notes: "",
            due_date: None,
            due_time: None,
            start_date: None,
            priority: 0,
            completed: false,
            recurrence: None,
            place_id: None,
            tags: vec![],
            position: index as i64,
        })?;
    }

    // 2. TPS Reports.
    make(SeedTask {
        list_id: work_list,
        parent_id: None,
        title: "TPS Reports",
        notes: "Remember to include the new cover sheet.",
        due_date: Some(date_offset(today, 1)),
        due_time: None,
        start_date: None,
        priority: 0,
        completed: false,
        recurrence: Some("weekly".into()),
        place_id: None,
        tags: vec![tag_id("Work")],
        position: 1,
    })?;

    // 3. Bathroom remodel with two subtasks.
    let remodel = make(SeedTask {
        list_id: home_list,
        parent_id: None,
        title: "Bathroom remodel",
        notes: "Get quotes from two contractors.",
        due_date: Some(date_offset(today, 5)),
        due_time: None,
        start_date: None,
        priority: 0,
        completed: false,
        recurrence: None,
        place_id: None,
        tags: vec![tag_id("Home")],
        position: 2,
    })?;
    make(SeedTask {
        list_id: home_list,
        parent_id: Some(remodel),
        title: "Call Joe's Plumbing",
        notes: "",
        due_date: Some(date_offset(today, 3)),
        due_time: None,
        start_date: None,
        priority: 0,
        completed: false,
        recurrence: None,
        place_id: Some(3),
        tags: vec![tag_id("Calls")],
        position: 0,
    })?;
    make(SeedTask {
        list_id: home_list,
        parent_id: Some(remodel),
        title: "Pick out faucet",
        notes: "",
        due_date: Some(date_offset(today, 4)),
        due_time: None,
        start_date: None,
        priority: 0,
        completed: false,
        recurrence: None,
        place_id: Some(3),
        tags: vec![],
        position: 1,
    })?;

    // 4. Clean out garage with five subtasks, two done.
    let garage = make(SeedTask {
        list_id: home_list,
        parent_id: None,
        title: "Clean out garage",
        notes: "",
        due_date: Some(date_offset(today, 3)),
        due_time: None,
        start_date: None,
        priority: 1,
        completed: false,
        recurrence: None,
        place_id: None,
        tags: vec![tag_id("Home")],
        position: 3,
    })?;
    for (index, (title, done)) in [
        ("Sort tools", true),
        ("Donate old clothes", false),
        ("Sweep floor", false),
        ("Label boxes", false),
        ("Book dumpster", false),
    ]
    .iter()
    .enumerate()
    {
        make(SeedTask {
            list_id: home_list,
            parent_id: Some(garage),
            title,
            notes: "",
            due_date: None,
            due_time: None,
            start_date: None,
            priority: 0,
            completed: *done,
            recurrence: None,
            place_id: None,
            tags: vec![],
            position: index as i64,
        })?;
    }

    // 5. Pick up dry cleaning.
    make(SeedTask {
        list_id: errands_list,
        parent_id: None,
        title: "Pick up dry cleaning",
        notes: "",
        due_date: Some(date_offset(today, 2)),
        due_time: None,
        start_date: None,
        priority: 0,
        completed: false,
        recurrence: None,
        place_id: None,
        tags: vec![tag_id("Errands")],
        position: 4,
    })?;

    // 6. Overdue high-priority bill.
    make(SeedTask {
        list_id: my_tasks,
        parent_id: None,
        title: "Pay electricity bill",
        notes: "Account #4821",
        due_date: Some(date_offset(today, -1)),
        due_time: None,
        start_date: None,
        priority: 3,
        completed: false,
        recurrence: Some("monthly".into()),
        place_id: None,
        tags: vec![],
        position: 5,
    })?;

    // 7. Task with long notes to exercise Show more.
    make(SeedTask {
        list_id: my_tasks,
        parent_id: None,
        title: "Plan weekend trip",
        notes: "Compare cabins\nCheck train times\nBook before Friday",
        due_date: Some(date_offset(today, 8)),
        due_time: None,
        start_date: None,
        priority: 2,
        completed: false,
        recurrence: None,
        place_id: None,
        tags: vec![tag_id("Ideas")],
        position: 6,
    })?;

    // 8. Task with a due time.
    make(SeedTask {
        list_id: my_tasks,
        parent_id: None,
        title: "Call dentist",
        notes: "",
        due_date: Some(date_offset(today, 0)),
        due_time: Some("10:00".into()),
        start_date: None,
        priority: 1,
        completed: false,
        recurrence: None,
        place_id: None,
        tags: vec![tag_id("Calls")],
        position: 7,
    })?;

    // 9. Completed task for the Completed view.
    make(SeedTask {
        list_id: home_list,
        parent_id: None,
        title: "Water the plants",
        notes: "",
        due_date: Some(date_offset(today, 0)),
        due_time: None,
        start_date: None,
        priority: 0,
        completed: true,
        recurrence: Some("weekly".into()),
        place_id: None,
        tags: vec![tag_id("Home")],
        position: 8,
    })?;

    // 10. Future errand.
    make(SeedTask {
        list_id: errands_list,
        parent_id: None,
        title: "Buy birthday gift",
        notes: "Something for Mom's birthday.",
        due_date: Some(date_offset(today, 14)),
        due_time: None,
        start_date: None,
        priority: 0,
        completed: false,
        recurrence: None,
        place_id: Some(4),
        tags: vec![tag_id("Ideas")],
        position: 9,
    })?;

    tx.commit()
}

struct SeedTask<'a> {
    list_id: i64,
    parent_id: Option<i64>,
    title: &'a str,
    notes: &'a str,
    due_date: Option<String>,
    due_time: Option<String>,
    start_date: Option<String>,
    priority: i64,
    completed: bool,
    recurrence: Option<String>,
    place_id: Option<i64>,
    tags: Vec<i64>,
    position: i64,
}

fn row_to_list(row: &Row<'_>) -> rusqlite::Result<TaskList> {
    Ok(TaskList {
        id: row.get("id")?,
        name: row.get("name")?,
        color: row.get("color")?,
        icon: row.get("icon")?,
        caldav_account_id: row.get("caldav_account_id")?,
        caldav_url: row.get("caldav_url")?,
        caldav_last_error: row.get("caldav_last_error")?,
        last_synced_at: row.get("last_synced_at")?,
    })
}

pub fn all_lists(conn: &Connection) -> rusqlite::Result<Vec<TaskList>> {
    let mut stmt = conn.prepare("SELECT * FROM lists ORDER BY id")?;
    let rows = stmt.query_map([], row_to_list)?;
    rows.collect()
}

pub fn get_list(conn: &Connection, id: i64) -> rusqlite::Result<Option<TaskList>> {
    conn.query_row("SELECT * FROM lists WHERE id = ?1", [id], row_to_list)
        .optional()
}

pub fn all_tags(conn: &Connection) -> rusqlite::Result<Vec<Tag>> {
    let mut stmt = conn.prepare("SELECT id, name, color, icon FROM tags ORDER BY id")?;
    let rows = stmt.query_map([], |row| {
        Ok(Tag {
            id: row.get(0)?,
            name: row.get(1)?,
            color: row.get(2)?,
            icon: row.get(3)?,
        })
    })?;
    rows.collect()
}

pub fn all_places(conn: &Connection) -> rusqlite::Result<Vec<Place>> {
    let mut stmt = conn.prepare("SELECT id, name, color, icon FROM places ORDER BY id")?;
    let rows = stmt.query_map([], |row| {
        Ok(Place {
            id: row.get(0)?,
            name: row.get(1)?,
            color: row.get(2)?,
            icon: row.get(3)?,
        })
    })?;
    rows.collect()
}

fn row_to_task(row: &Row<'_>) -> rusqlite::Result<Task> {
    let reminders_raw: String = row.get("reminders")?;
    let reminders: Vec<String> = serde_json::from_str(&reminders_raw).unwrap_or_default();
    Ok(Task {
        id: row.get("id")?,
        list_id: row.get("list_id")?,
        parent_id: row.get("parent_id")?,
        title: row.get("title")?,
        notes: row.get("notes")?,
        due_date: row.get("due_date")?,
        due_time: row.get("due_time")?,
        start_date: row.get("start_date")?,
        start_time: row.get("start_time")?,
        start_relative: row.get("start_relative")?,
        priority: row.get("priority")?,
        completed: row.get::<_, i64>("completed")? != 0,
        recurrence: row.get("recurrence")?,
        place_id: row.get("place_id")?,
        reminders,
        tags: Vec::new(),
        collapsed: row.get::<_, i64>("collapsed")? != 0,
        position: row.get("position")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
        caldav_uid: row.get("caldav_uid")?,
        caldav_href: row.get("caldav_href")?,
        caldav_etag: row.get("caldav_etag")?,
        deleted: row.get::<_, i64>("deleted")? != 0,
        sync_dirty: row.get::<_, i64>("sync_dirty")? != 0,
    })
}

pub fn all_tasks(conn: &Connection) -> rusqlite::Result<Vec<Task>> {
    let mut stmt = conn.prepare("SELECT * FROM tasks WHERE deleted = 0 ORDER BY position, id")?;
    let mut tasks: Vec<Task> = stmt.query_map([], row_to_task)?.collect::<Result<_, _>>()?;
    let mut tag_stmt = conn.prepare("SELECT task_id, tag_id FROM task_tags ORDER BY task_id, tag_id")?;
    let tag_rows = tag_stmt.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))?;
    let mut tag_map: HashMap<i64, Vec<i64>> = HashMap::new();
    for pair in tag_rows {
        let (task_id, tag_id) = pair?;
        tag_map.entry(task_id).or_default().push(tag_id);
    }
    for task in &mut tasks {
        if let Some(tags) = tag_map.remove(&task.id) {
            task.tags = tags;
        }
    }
    Ok(tasks)
}

pub fn get_task(conn: &Connection, id: i64) -> rusqlite::Result<Option<Task>> {
    let task = conn
        .query_row("SELECT * FROM tasks WHERE id = ?1 AND deleted = 0", [id], row_to_task)
        .optional()?;
    let Some(mut task) = task else {
        return Ok(None);
    };
    let mut stmt = conn.prepare("SELECT tag_id FROM task_tags WHERE task_id = ?1 ORDER BY tag_id")?;
    task.tags = stmt
        .query_map([id], |row| row.get(0))?
        .collect::<Result<Vec<i64>, _>>()?;
    Ok(Some(task))
}

fn default_list_id(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT id FROM lists ORDER BY id LIMIT 1", [], |row| row.get(0))
}

fn list_exists(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM lists WHERE id = ?1)",
        [id],
        |row| row.get(0),
    )
}

fn next_position(conn: &Connection, parent_id: Option<i64>) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT COALESCE(MAX(position), -1) + 1 FROM tasks WHERE parent_id IS ?1",
        [parent_id],
        |row| row.get(0),
    )
}

fn set_tags(conn: &Connection, task_id: i64, tags: &[i64]) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM task_tags WHERE task_id = ?1", [task_id])?;
    for tag_id in tags {
        conn.execute(
            "INSERT OR IGNORE INTO task_tags (task_id, tag_id)
             SELECT ?1, id FROM tags WHERE id = ?2",
            params![task_id, tag_id],
        )?;
    }
    Ok(())
}

fn clean_optional(value: Option<String>) -> Option<String> {
    value.and_then(|v| if v.trim().is_empty() { None } else { Some(v) })
}

fn insert_child(
    conn: &Connection,
    parent_id: i64,
    list_id: i64,
    sub: &SubtaskInput,
    position: i64,
) -> rusqlite::Result<i64> {
    let now = now_string();
    let title = sub.title.clone().unwrap_or_default();
    let completed = if sub.completed.unwrap_or(false) { 1 } else { 0 };
    conn.execute(
        "INSERT INTO tasks (list_id, parent_id, title, notes, priority, completed, reminders, position, created_at, updated_at, sync_dirty)
         VALUES (?1, ?2, ?3, '', 0, ?4, '[]', ?5, ?6, ?6, 1)",
        params![list_id, parent_id, title, completed, position, now],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn create_task(conn: &Connection, input: &TaskInput) -> rusqlite::Result<Task> {
    let requested_list = input.list_id.filter(|id| list_exists(conn, *id).unwrap_or(false));
    let list_id = match requested_list {
        Some(id) => id,
        None => default_list_id(conn)?,
    };
    let parent_id = input.parent_id;
    let position = next_position(conn, parent_id)?;
    let now = now_string();
    let due_date = clean_optional(input.due_date.clone());
    let due_time = clean_optional(input.due_time.clone());
    let start_relative =
        crate::view::normalize_start_relative(input.start_relative.as_deref());
    let (start_date, start_time) = match start_relative {
        Some(relative) => crate::view::resolve_start_values(
            relative,
            due_date.as_deref(),
            due_time.as_deref(),
            input.start_time.as_deref(),
        ),
        None => (
            clean_optional(input.start_date.clone()),
            clean_optional(input.start_time.clone()),
        ),
    };
    let start_relative = start_relative.map(str::to_string);
    let recurrence = clean_optional(input.recurrence.clone());
    let priority = input.priority.unwrap_or(0).clamp(0, 3);
    let completed = if input.completed.unwrap_or(false) { 1 } else { 0 };
    let reminders = input.reminders.clone().unwrap_or_default();
    let reminders_json = serde_json::to_string(&reminders).unwrap_or_else(|_| "[]".into());

    conn.execute(
        "INSERT INTO tasks (list_id, parent_id, title, notes, due_date, due_time, start_date, start_time, start_relative, priority, completed, recurrence, place_id, reminders, position, created_at, updated_at, sync_dirty)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?16, 1)",
        params![
            list_id,
            parent_id,
            input.title.clone().unwrap_or_default(),
            input.notes.clone().unwrap_or_default(),
            due_date,
            due_time,
            start_date,
            start_time,
            start_relative,
            priority,
            completed,
            recurrence,
            input.place_id,
            reminders_json,
            position,
            now,
        ],
    )?;
    let id = conn.last_insert_rowid();

    if let Some(tags) = &input.tags {
        set_tags(conn, id, tags)?;
    }
    if let Some(subtasks) = &input.subtasks {
        for (index, sub) in subtasks.iter().enumerate() {
            insert_child(conn, id, list_id, sub, index as i64)?;
        }
    }
    Ok(get_task(conn, id)?.expect("freshly inserted task"))
}

pub fn update_task(conn: &Connection, id: i64, input: &TaskInput) -> rusqlite::Result<Option<Task>> {
    let Some(existing) = get_task(conn, id)? else {
        return Ok(None);
    };
    let list_id = match input.list_id {
        Some(requested) if list_exists(conn, requested)? => requested,
        _ => existing.list_id,
    };
    let title = input.title.clone().unwrap_or(existing.title.clone());
    let notes = input.notes.clone().unwrap_or(existing.notes.clone());
    let due_date = clean_optional(input.due_date.clone());
    let due_time = clean_optional(input.due_time.clone());
    let start_relative =
        crate::view::normalize_start_relative(input.start_relative.as_deref());
    let (start_date, start_time) = match start_relative {
        Some(relative) => crate::view::resolve_start_values(
            relative,
            due_date.as_deref(),
            due_time.as_deref(),
            input.start_time.as_deref(),
        ),
        None => (
            clean_optional(input.start_date.clone()),
            clean_optional(input.start_time.clone()),
        ),
    };
    let start_relative = start_relative.map(str::to_string);
    let recurrence = clean_optional(input.recurrence.clone());
    let priority = input.priority.unwrap_or(existing.priority).clamp(0, 3);
    let completed = input.completed.unwrap_or(existing.completed);
    let place_id = input.place_id;
    let reminders = input.reminders.clone().unwrap_or(existing.reminders.clone());
    let reminders_json = serde_json::to_string(&reminders).unwrap_or_else(|_| "[]".into());
    let now = now_string();

    conn.execute(
        "UPDATE tasks SET list_id = ?1, title = ?2, notes = ?3, due_date = ?4, due_time = ?5,
            start_date = ?6, start_time = ?7, start_relative = ?8, priority = ?9, completed = ?10,
            recurrence = ?11, place_id = ?12, reminders = ?13, updated_at = ?14, sync_dirty = 1
         WHERE id = ?15",
        params![
            list_id,
            title,
            notes,
            due_date,
            due_time,
            start_date,
            start_time,
            start_relative,
            priority,
            if completed { 1 } else { 0 },
            recurrence,
            place_id,
            reminders_json,
            now,
            id,
        ],
    )?;

    if list_id != existing.list_id {
        conn.execute(
            "UPDATE tasks SET list_id = ?1 WHERE parent_id = ?2",
            params![list_id, id],
        )?;
    }

    if let Some(tags) = &input.tags {
        set_tags(conn, id, tags)?;
    }

    if let Some(subtasks) = &input.subtasks {
        let mut existing_children: HashSet<i64> = HashSet::new();
        {
            let mut stmt = conn.prepare("SELECT id FROM tasks WHERE parent_id = ?1 AND deleted = 0")?;
            let rows = stmt.query_map([id], |row| row.get::<_, i64>(0))?;
            for row in rows {
                existing_children.insert(row?);
            }
        }
        let mut kept: HashSet<i64> = HashSet::new();
        for (index, sub) in subtasks.iter().enumerate() {
            if let Some(sub_id) = sub.id {
                if existing_children.contains(&sub_id) && !kept.contains(&sub_id) {
                    let sub_title = sub.title.clone().unwrap_or_default();
                    let sub_completed = if sub.completed.unwrap_or(false) { 1 } else { 0 };
                    conn.execute(
                        "UPDATE tasks SET title = ?1, completed = ?2, list_id = ?3, position = ?4, updated_at = ?5, parent_id = ?6, sync_dirty = 1 WHERE id = ?7",
                        params![sub_title, sub_completed, list_id, index as i64, now, id, sub_id],
                    )?;
                    kept.insert(sub_id);
                    continue;
                }
            }
            insert_child(conn, id, list_id, sub, index as i64)?;
        }
        for child_id in existing_children {
            if !kept.contains(&child_id) {
                delete_or_tombstone_task(conn, child_id, &now)?;
            }
        }
    }

    get_task(conn, id)
}

pub fn set_completed(conn: &Connection, id: i64, completed: bool) -> rusqlite::Result<Option<Task>> {
    let now = now_string();
    conn.execute(
        "UPDATE tasks SET completed = ?1, updated_at = ?2, sync_dirty = 1 WHERE id = ?3",
        params![if completed { 1 } else { 0 }, now, id],
    )?;
    get_task(conn, id)
}

pub fn toggle_completed(conn: &Connection, id: i64) -> rusqlite::Result<Option<Task>> {
    let Some(existing) = get_task(conn, id)? else {
        return Ok(None);
    };
    set_completed(conn, id, !existing.completed)
}

pub fn toggle_collapsed(conn: &Connection, id: i64) -> rusqlite::Result<Option<bool>> {
    let Some(existing) = get_task(conn, id)? else {
        return Ok(None);
    };
    let collapsed = !existing.collapsed;
    conn.execute(
        "UPDATE tasks SET collapsed = ?1 WHERE id = ?2",
        params![if collapsed { 1 } else { 0 }, id],
    )?;
    Ok(Some(collapsed))
}

fn list_is_caldav(conn: &Connection, list_id: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM lists WHERE id = ?1 AND caldav_url IS NOT NULL)",
        [list_id],
        |row| row.get(0),
    )
}

pub fn soft_delete_subtree(conn: &Connection, id: i64, now: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE tasks SET deleted = 1, updated_at = ?1, sync_dirty = 1 WHERE id = ?2",
        params![now, id],
    )?;
    let child_ids: Vec<i64> = {
        let mut stmt = conn.prepare("SELECT id FROM tasks WHERE parent_id = ?1 AND deleted = 0")?;
        let rows = stmt
            .query_map([id], |row| row.get(0))?
            .collect::<Result<Vec<i64>, _>>()?;
        rows
    };
    for child_id in child_ids {
        soft_delete_subtree(conn, child_id, now)?;
    }
    Ok(())
}

pub fn hard_delete_task_row(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE tasks SET parent_id = NULL WHERE parent_id = ?1",
        [id],
    )?;
    conn.execute("DELETE FROM tasks WHERE id = ?1", [id])?;
    Ok(())
}

fn delete_or_tombstone_task(conn: &Connection, id: i64, now: &str) -> rusqlite::Result<()> {
    let list_id: Option<i64> = conn
        .query_row(
            "SELECT list_id FROM tasks WHERE id = ?1 AND deleted = 0",
            [id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(list_id) = list_id else {
        return Ok(());
    };
    if list_is_caldav(conn, list_id)? {
        soft_delete_subtree(conn, id, now)
    } else {
        conn.execute("DELETE FROM tasks WHERE id = ?1", [id])?;
        Ok(())
    }
}

pub fn delete_task(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    let Some(task) = get_task(conn, id)? else {
        return Ok(false);
    };
    delete_or_tombstone_task(conn, task.id, &now_string())?;
    Ok(true)
}

pub fn create_list(conn: &Connection, input: &EntityInput) -> rusqlite::Result<TaskList> {
    let name = input.name.clone().unwrap_or_else(|| "New list".into());
    let color = input.color.clone().unwrap_or_else(|| "#2196F3".into());
    let icon = input.icon.clone().unwrap_or_else(|| "list".into());
    conn.execute(
        "INSERT INTO lists (name, color, icon) VALUES (?1, ?2, ?3)",
        params![name, color, icon],
    )?;
    Ok(TaskList {
        id: conn.last_insert_rowid(),
        name,
        color,
        icon,
        caldav_account_id: None,
        caldav_url: None,
        caldav_last_error: None,
        last_synced_at: None,
    })
}

pub fn update_list(
    conn: &Connection,
    id: i64,
    input: &EntityInput,
) -> rusqlite::Result<Option<TaskList>> {
    let Some(existing) = get_list(conn, id)? else {
        return Ok(None);
    };
    let updated = TaskList {
        name: input.name.clone().unwrap_or(existing.name),
        color: input.color.clone().unwrap_or(existing.color),
        icon: input.icon.clone().unwrap_or(existing.icon),
        ..existing
    };
    conn.execute(
        "UPDATE lists SET name = ?1, color = ?2, icon = ?3 WHERE id = ?4",
        params![updated.name, updated.color, updated.icon, id],
    )?;
    Ok(Some(updated))
}

pub fn delete_list(conn: &Connection, id: i64) -> rusqlite::Result<Option<i64>> {
    let other: Option<i64> = conn
        .query_row(
            "SELECT id FROM lists WHERE id != ?1 ORDER BY id LIMIT 1",
            [id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(other) = other else {
        return Ok(None);
    };
    let is_caldav = list_is_caldav(conn, id)?;
    if is_caldav {
        // A CalDAV list is a remote calendar. Deleting it removes the local copy only.
        conn.execute("DELETE FROM tasks WHERE list_id = ?1", [id])?;
    } else {
        conn.execute(
            "UPDATE tasks SET list_id = ?1 WHERE list_id = ?2",
            params![other, id],
        )?;
    }
    conn.execute("DELETE FROM lists WHERE id = ?1", [id])?;
    Ok(Some(other))
}

pub fn create_tag(conn: &Connection, input: &EntityInput) -> rusqlite::Result<Tag> {
    conn.execute(
        "INSERT INTO tags (name, color, icon) VALUES (?1, ?2, ?3)",
        params![
            input.name.clone().unwrap_or_else(|| "New tag".into()),
            input.color.clone().unwrap_or_else(|| "#2196F3".into()),
            input.icon.clone().unwrap_or_else(|| "label".into()),
        ],
    )?;
    Ok(Tag {
        id: conn.last_insert_rowid(),
        name: input.name.clone().unwrap_or_else(|| "New tag".into()),
        color: input.color.clone().unwrap_or_else(|| "#2196F3".into()),
        icon: input.icon.clone().unwrap_or_else(|| "label".into()),
    })
}

pub fn update_tag(conn: &Connection, id: i64, input: &EntityInput) -> rusqlite::Result<Option<Tag>> {
    let existing = conn
        .query_row(
            "SELECT id, name, color, icon FROM tags WHERE id = ?1",
            [id],
            |row| {
                Ok(Tag {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    color: row.get(2)?,
                    icon: row.get(3)?,
                })
            },
        )
        .optional()?;
    let Some(existing) = existing else {
        return Ok(None);
    };
    let updated = Tag {
        name: input.name.clone().unwrap_or(existing.name),
        color: input.color.clone().unwrap_or(existing.color),
        icon: input.icon.clone().unwrap_or(existing.icon),
        ..existing
    };
    conn.execute(
        "UPDATE tags SET name = ?1, color = ?2, icon = ?3 WHERE id = ?4",
        params![updated.name, updated.color, updated.icon, id],
    )?;
    Ok(Some(updated))
}

pub fn delete_tag(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    let changed = conn.execute("DELETE FROM tags WHERE id = ?1", [id])?;
    Ok(changed > 0)
}

pub fn create_place(conn: &Connection, input: &EntityInput) -> rusqlite::Result<Place> {
    conn.execute(
        "INSERT INTO places (name, color, icon) VALUES (?1, ?2, ?3)",
        params![
            input.name.clone().unwrap_or_else(|| "New place".into()),
            input.color.clone().unwrap_or_else(|| "#9E9E9E".into()),
            input.icon.clone().unwrap_or_else(|| "location_on".into()),
        ],
    )?;
    Ok(Place {
        id: conn.last_insert_rowid(),
        name: input.name.clone().unwrap_or_else(|| "New place".into()),
        color: input.color.clone().unwrap_or_else(|| "#9E9E9E".into()),
        icon: input.icon.clone().unwrap_or_else(|| "location_on".into()),
    })
}

pub fn update_place(
    conn: &Connection,
    id: i64,
    input: &EntityInput,
) -> rusqlite::Result<Option<Place>> {
    let existing = conn
        .query_row(
            "SELECT id, name, color, icon FROM places WHERE id = ?1",
            [id],
            |row| {
                Ok(Place {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    color: row.get(2)?,
                    icon: row.get(3)?,
                })
            },
        )
        .optional()?;
    let Some(existing) = existing else {
        return Ok(None);
    };
    let updated = Place {
        name: input.name.clone().unwrap_or(existing.name),
        color: input.color.clone().unwrap_or(existing.color),
        icon: input.icon.clone().unwrap_or(existing.icon),
        ..existing
    };
    conn.execute(
        "UPDATE places SET name = ?1, color = ?2, icon = ?3 WHERE id = ?4",
        params![updated.name, updated.color, updated.icon, id],
    )?;
    Ok(Some(updated))
}

pub fn delete_place(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    let changed = conn.execute("DELETE FROM places WHERE id = ?1", [id])?;
    Ok(changed > 0)
}

/* ---------- CalDAV accounts, lists and sync helpers ---------- */

use crate::models::{CalDavAccount, CalDavAccountSecret, RemoteTodo};

fn row_to_account(row: &Row<'_>) -> rusqlite::Result<CalDavAccount> {
    Ok(CalDavAccount {
        id: row.get("id")?,
        name: row.get("name")?,
        server_url: row.get("server_url")?,
        username: row.get("username")?,
        allow_insecure: row.get::<_, i64>("allow_insecure")? != 0,
        sync_interval_secs: row.get::<_, i64>("sync_interval_secs")?.max(0) as u64,
    })
}

pub fn all_accounts(conn: &Connection) -> rusqlite::Result<Vec<CalDavAccount>> {
    let mut stmt = conn.prepare("SELECT * FROM caldav_accounts ORDER BY id")?;
    let rows = stmt.query_map([], row_to_account)?;
    rows.collect()
}

pub fn get_account_secret(
    conn: &Connection,
    id: i64,
) -> rusqlite::Result<Option<CalDavAccountSecret>> {
    let row = conn
        .query_row(
            "SELECT id, name, server_url, username, allow_insecure, sync_interval_secs, password FROM caldav_accounts WHERE id = ?1",
            [id],
            |row| {
                Ok(CalDavAccountSecret {
                    account: CalDavAccount {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        server_url: row.get(2)?,
                        username: row.get(3)?,
                        allow_insecure: row.get::<_, i64>(4)? != 0,
                        sync_interval_secs: row.get::<_, i64>(5)?.max(0) as u64,
                    },
                    password: row.get(6)?,
                })
            },
        )
        .optional()?;
    Ok(row)
}

pub fn create_account(
    conn: &Connection,
    name: &str,
    server_url: &str,
    username: &str,
    password: &str,
    allow_insecure: bool,
    sync_interval_secs: u64,
) -> rusqlite::Result<CalDavAccount> {
    let now = now_string();
    conn.execute(
        "INSERT INTO caldav_accounts (name, server_url, username, password, allow_insecure, sync_interval_secs, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            name,
            server_url,
            username,
            password,
            if allow_insecure { 1 } else { 0 },
            sync_interval_secs as i64,
            now
        ],
    )?;
    Ok(CalDavAccount {
        id: conn.last_insert_rowid(),
        name: name.to_string(),
        server_url: server_url.to_string(),
        username: username.to_string(),
        allow_insecure,
        sync_interval_secs,
    })
}

pub fn get_account(conn: &Connection, id: i64) -> rusqlite::Result<Option<CalDavAccount>> {
    conn.query_row(
        "SELECT * FROM caldav_accounts WHERE id = ?1",
        [id],
        row_to_account,
    )
    .optional()
}

pub fn update_account(
    conn: &Connection,
    id: i64,
    name: &str,
    server_url: &str,
    username: &str,
    password: &str,
    allow_insecure: bool,
    sync_interval_secs: u64,
) -> rusqlite::Result<Option<CalDavAccount>> {
    let changed = conn.execute(
        "UPDATE caldav_accounts
         SET name = ?1, server_url = ?2, username = ?3, password = ?4,
             allow_insecure = ?5, sync_interval_secs = ?6
         WHERE id = ?7",
        params![
            name,
            server_url,
            username,
            password,
            if allow_insecure { 1 } else { 0 },
            sync_interval_secs as i64,
            id
        ],
    )?;
    if changed == 0 {
        return Ok(None);
    }
    get_account(conn, id)
}

pub fn delete_account(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM caldav_accounts WHERE id = ?1)",
        [id],
        |row| row.get(0),
    )?;
    if !exists {
        return Ok(false);
    }
    conn.execute(
        "DELETE FROM tasks WHERE list_id IN (SELECT id FROM lists WHERE caldav_account_id = ?1)",
        [id],
    )?;
    conn.execute("DELETE FROM lists WHERE caldav_account_id = ?1", [id])?;
    conn.execute("DELETE FROM caldav_accounts WHERE id = ?1", [id])?;
    Ok(true)
}

pub fn create_caldav_list(
    conn: &Connection,
    account_id: i64,
    name: &str,
    color: &str,
    icon: &str,
    url: &str,
) -> rusqlite::Result<TaskList> {
    conn.execute(
        "INSERT INTO lists (name, color, icon, caldav_account_id, caldav_url)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![name, color, icon, account_id, url],
    )?;
    get_list(conn, conn.last_insert_rowid())?
        .ok_or(rusqlite::Error::QueryReturnedNoRows)
}

pub fn set_list_sync_error(
    conn: &Connection,
    list_id: i64,
    error: Option<&str>,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE lists SET caldav_last_error = ?1 WHERE id = ?2",
        params![error, list_id],
    )?;
    Ok(())
}

pub fn update_caldav_list_url(
    conn: &Connection,
    list_id: i64,
    url: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE lists SET caldav_url = ?1 WHERE id = ?2",
        params![url, list_id],
    )?;
    Ok(())
}

pub fn set_list_synced(conn: &Connection, list_id: i64, now: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE lists SET last_synced_at = ?1, caldav_last_error = NULL WHERE id = ?2",
        params![now, list_id],
    )?;
    Ok(())
}

pub fn tasks_for_list_including_deleted(
    conn: &Connection,
    list_id: i64,
) -> rusqlite::Result<Vec<Task>> {
    let mut stmt = conn.prepare("SELECT * FROM tasks WHERE list_id = ?1 ORDER BY position, id")?;
    let mut tasks: Vec<Task> = stmt
        .query_map([list_id], row_to_task)?
        .collect::<Result<_, _>>()?;
    let mut tag_stmt =
        conn.prepare("SELECT task_id, tag_id FROM task_tags ORDER BY task_id, tag_id")?;
    let mut tag_map: HashMap<i64, Vec<i64>> = HashMap::new();
    let tag_rows = tag_stmt.query_map([], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
    })?;
    for pair in tag_rows {
        let (task_id, tag_id) = pair?;
        tag_map.entry(task_id).or_default().push(tag_id);
    }
    for task in &mut tasks {
        if let Some(tags) = tag_map.remove(&task.id) {
            task.tags = tags;
        }
    }
    Ok(tasks)
}

pub fn update_task_caldav_meta(
    conn: &Connection,
    task_id: i64,
    uid: Option<&str>,
    href: Option<&str>,
    etag: Option<&str>,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE tasks SET caldav_uid = COALESCE(?1, caldav_uid),
            caldav_href = COALESCE(?2, caldav_href),
            caldav_etag = ?3, sync_dirty = 0
         WHERE id = ?4",
        params![uid, href, etag, task_id],
    )?;
    Ok(())
}

pub fn clear_task_remote_link(conn: &Connection, task_id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE tasks SET caldav_href = NULL, caldav_etag = NULL WHERE id = ?1",
        [task_id],
    )?;
    Ok(())
}

pub fn purge_remote_deleted_tombstones(conn: &Connection, list_id: i64) -> rusqlite::Result<()> {
    let ids: Vec<i64> = {
        let mut stmt = conn.prepare(
            "SELECT id FROM tasks WHERE list_id = ?1 AND deleted = 1 AND caldav_href IS NULL ORDER BY id DESC",
        )?;
        let rows = stmt
            .query_map([list_id], |row| row.get(0))?
            .collect::<Result<Vec<i64>, _>>()?;
        rows
    };
    for id in ids {
        hard_delete_task_row(conn, id)?;
    }
    Ok(())
}

pub fn find_task_by_href(
    conn: &Connection,
    list_id: i64,
    href: &str,
) -> rusqlite::Result<Option<Task>> {
    let id = conn
        .query_row(
            "SELECT id FROM tasks WHERE list_id = ?1 AND caldav_href = ?2 ORDER BY deleted, id LIMIT 1",
            params![list_id, href],
            |row| row.get::<_, i64>(0),
        )
        .optional()?;
    match id {
        Some(id) => {
            let task = conn
                .query_row("SELECT * FROM tasks WHERE id = ?1", [id], row_to_task)
                .optional()?;
            Ok(task)
        }
        None => Ok(None),
    }
}

pub fn find_task_id_by_uid(
    conn: &Connection,
    list_id: i64,
    uid: &str,
) -> rusqlite::Result<Option<i64>> {
    conn.query_row(
        "SELECT id FROM tasks WHERE list_id = ?1 AND caldav_uid = ?2 AND deleted = 0 ORDER BY id LIMIT 1",
        params![list_id, uid],
        |row| row.get(0),
    )
    .optional()
}

pub fn resolve_tag_by_name(conn: &Connection, name: &str) -> rusqlite::Result<i64> {
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM tags WHERE lower(name) = lower(?1) ORDER BY id LIMIT 1",
            [name],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    conn.execute(
        "INSERT INTO tags (name, color, icon) VALUES (?1, '#2196F3', 'label')",
        [name],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn resolve_place_by_name(conn: &Connection, name: &str) -> rusqlite::Result<i64> {
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM places WHERE lower(name) = lower(?1) ORDER BY id LIMIT 1",
            [name],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    conn.execute(
        "INSERT INTO places (name, color, icon) VALUES (?1, '#9E9E9E', 'location_on')",
        [name],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn apply_remote_todo(
    conn: &Connection,
    list_id: i64,
    remote: &RemoteTodo,
) -> rusqlite::Result<i64> {
    let now = now_string();
    let place_id = match remote.place.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        Some(name) => Some(resolve_place_by_name(conn, name)?),
        None => None,
    };
    let mut tag_ids = Vec::new();
    for name in &remote.tags {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            tag_ids.push(resolve_tag_by_name(conn, trimmed)?);
        }
    }
    tag_ids.sort_unstable();
    tag_ids.dedup();

    let existing_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM tasks WHERE list_id = ?1 AND caldav_href = ?2 AND deleted = 0 ORDER BY id LIMIT 1",
            params![list_id, remote.href],
            |row| row.get(0),
        )
        .optional()?;

    let id = if let Some(id) = existing_id {
        conn.execute(
            "UPDATE tasks SET title = ?1, notes = ?2, due_date = ?3, due_time = ?4,
                start_date = ?5, start_time = ?6, start_relative = NULL, priority = ?7,
                completed = ?8, recurrence = ?9, place_id = ?10, caldav_uid = ?11,
                caldav_etag = ?12, caldav_href = ?13, parent_id = NULL, updated_at = ?14,
                sync_dirty = 0
             WHERE id = ?15",
            params![
                remote.title,
                remote.notes,
                remote.due_date,
                remote.due_time,
                remote.start_date,
                remote.start_time,
                remote.priority.clamp(0, 3),
                if remote.completed { 1 } else { 0 },
                remote.recurrence,
                place_id,
                remote.uid,
                remote.etag,
                remote.href,
                now,
                id,
            ],
        )?;
        id
    } else {
        let position = next_position(conn, None)?;
        conn.execute(
            "INSERT INTO tasks (list_id, parent_id, title, notes, due_date, due_time, start_date,
                start_time, start_relative, priority, completed, recurrence, place_id, reminders,
                collapsed, position, created_at, updated_at, caldav_uid, caldav_href, caldav_etag,
                deleted, sync_dirty)
             VALUES (?1, NULL, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, ?9, ?10, ?11, '[]', 0, ?12, ?13, ?13, ?14, ?15, ?16, 0, 0)",
            params![
                list_id,
                remote.title,
                remote.notes,
                remote.due_date,
                remote.due_time,
                remote.start_date,
                remote.start_time,
                remote.priority.clamp(0, 3),
                if remote.completed { 1 } else { 0 },
                remote.recurrence,
                place_id,
                position,
                now,
                remote.uid,
                remote.href,
                remote.etag,
            ],
        )?;
        conn.last_insert_rowid()
    };
    set_tags(conn, id, &tag_ids)?;
    Ok(id)
}

pub fn set_task_parent(conn: &Connection, task_id: i64, parent_id: Option<i64>) -> rusqlite::Result<()> {
    if parent_id == Some(task_id) {
        return Ok(());
    }
    conn.execute(
        "UPDATE tasks SET parent_id = ?1 WHERE id = ?2",
        params![parent_id, task_id],
    )?;
    Ok(())
}

pub fn clear_completed_tasks(conn: &Connection) -> rusqlite::Result<(usize, Vec<i64>)> {
    let ids: Vec<i64> = {
        let mut stmt = conn.prepare(
            "SELECT id FROM tasks WHERE deleted = 0 AND completed = 1 ORDER BY id DESC",
        )?;
        let rows = stmt
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<i64>, _>>()?;
        rows
    };
    let mut deleted = 0usize;
    let mut list_ids = Vec::new();
    for id in ids {
        let Some(task) = get_task(conn, id)? else {
            continue;
        };
        if delete_task(conn, id)? {
            deleted += 1;
            if !list_ids.contains(&task.list_id) {
                list_ids.push(task.list_id);
            }
        }
    }
    Ok((deleted, list_ids))
}


pub fn all_settings(conn: &Connection) -> rusqlite::Result<HashMap<String, String>> {
    let mut stmt = conn.prepare("SELECT key, value FROM app_settings")?;
    let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
    let mut map = HashMap::new();
    for row in rows {
        let (key, value) = row?;
        map.insert(key, value);
    }
    Ok(map)
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}
