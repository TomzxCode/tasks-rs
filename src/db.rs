use std::collections::{HashMap, HashSet};

use chrono::{Duration, Local, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::models::{
    EntityInput, Place, SubtaskInput, Tag, Task, TaskInput, TaskList,
};

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS lists (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    color TEXT NOT NULL DEFAULT '#2196F3',
    icon TEXT NOT NULL DEFAULT 'list'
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
    priority INTEGER NOT NULL DEFAULT 0,
    completed INTEGER NOT NULL DEFAULT 0,
    recurrence TEXT,
    place_id INTEGER REFERENCES places(id) ON DELETE SET NULL,
    reminders TEXT NOT NULL DEFAULT '[]',
    collapsed INTEGER NOT NULL DEFAULT 0,
    position INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL DEFAULT ''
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

pub fn open(path: &str) -> rusqlite::Result<Connection> {
    let conn = if path == ":memory:" {
        Connection::open_in_memory()?
    } else {
        Connection::open(path)?
    };
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    conn.execute_batch(SCHEMA)?;
    let empty: i64 = conn.query_row("SELECT COUNT(*) FROM lists", [], |row| row.get(0))?;
    if empty == 0 {
        seed(&conn)?;
    }
    Ok(conn)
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

pub fn all_lists(conn: &Connection) -> rusqlite::Result<Vec<TaskList>> {
    let mut stmt = conn.prepare("SELECT id, name, color, icon FROM lists ORDER BY id")?;
    let rows = stmt.query_map([], |row| {
        Ok(TaskList {
            id: row.get(0)?,
            name: row.get(1)?,
            color: row.get(2)?,
            icon: row.get(3)?,
        })
    })?;
    rows.collect()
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
    })
}

pub fn all_tasks(conn: &Connection) -> rusqlite::Result<Vec<Task>> {
    let mut stmt = conn.prepare("SELECT * FROM tasks ORDER BY position, id")?;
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
        .query_row("SELECT * FROM tasks WHERE id = ?1", [id], row_to_task)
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
        "INSERT INTO tasks (list_id, parent_id, title, notes, priority, completed, reminders, position, created_at, updated_at)
         VALUES (?1, ?2, ?3, '', 0, ?4, '[]', ?5, ?6, ?6)",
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
    let start_date = clean_optional(input.start_date.clone());
    let recurrence = clean_optional(input.recurrence.clone());
    let priority = input.priority.unwrap_or(0).clamp(0, 3);
    let completed = if input.completed.unwrap_or(false) { 1 } else { 0 };
    let reminders = input.reminders.clone().unwrap_or_default();
    let reminders_json = serde_json::to_string(&reminders).unwrap_or_else(|_| "[]".into());

    conn.execute(
        "INSERT INTO tasks (list_id, parent_id, title, notes, due_date, due_time, start_date, priority, completed, recurrence, place_id, reminders, position, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14)",
        params![
            list_id,
            parent_id,
            input.title.clone().unwrap_or_default(),
            input.notes.clone().unwrap_or_default(),
            due_date,
            due_time,
            start_date,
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
    let start_date = clean_optional(input.start_date.clone());
    let recurrence = clean_optional(input.recurrence.clone());
    let priority = input.priority.unwrap_or(existing.priority).clamp(0, 3);
    let completed = input.completed.unwrap_or(existing.completed);
    let place_id = input.place_id;
    let reminders = input.reminders.clone().unwrap_or(existing.reminders.clone());
    let reminders_json = serde_json::to_string(&reminders).unwrap_or_else(|_| "[]".into());
    let now = now_string();

    conn.execute(
        "UPDATE tasks SET list_id = ?1, title = ?2, notes = ?3, due_date = ?4, due_time = ?5,
            start_date = ?6, priority = ?7, completed = ?8, recurrence = ?9, place_id = ?10,
            reminders = ?11, updated_at = ?12
         WHERE id = ?13",
        params![
            list_id,
            title,
            notes,
            due_date,
            due_time,
            start_date,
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
            let mut stmt = conn.prepare("SELECT id FROM tasks WHERE parent_id = ?1")?;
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
                        "UPDATE tasks SET title = ?1, completed = ?2, list_id = ?3, position = ?4, updated_at = ?5, parent_id = ?6 WHERE id = ?7",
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
                conn.execute("DELETE FROM tasks WHERE id = ?1", [child_id])?;
            }
        }
    }

    get_task(conn, id)
}

pub fn set_completed(conn: &Connection, id: i64, completed: bool) -> rusqlite::Result<Option<Task>> {
    let now = now_string();
    conn.execute(
        "UPDATE tasks SET completed = ?1, updated_at = ?2 WHERE id = ?3",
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

pub fn delete_task(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    let changed = conn.execute("DELETE FROM tasks WHERE id = ?1", [id])?;
    Ok(changed > 0)
}

pub fn create_list(conn: &Connection, input: &EntityInput) -> rusqlite::Result<TaskList> {
    conn.execute(
        "INSERT INTO lists (name, color, icon) VALUES (?1, ?2, ?3)",
        params![
            input.name.clone().unwrap_or_else(|| "New list".into()),
            input.color.clone().unwrap_or_else(|| "#2196F3".into()),
            input.icon.clone().unwrap_or_else(|| "list".into()),
        ],
    )?;
    let id = conn.last_insert_rowid();
    Ok(TaskList {
        id,
        name: input.name.clone().unwrap_or_else(|| "New list".into()),
        color: input.color.clone().unwrap_or_else(|| "#2196F3".into()),
        icon: input.icon.clone().unwrap_or_else(|| "list".into()),
    })
}

pub fn update_list(
    conn: &Connection,
    id: i64,
    input: &EntityInput,
) -> rusqlite::Result<Option<TaskList>> {
    let existing = conn
        .query_row(
            "SELECT id, name, color, icon FROM lists WHERE id = ?1",
            [id],
            |row| {
                Ok(TaskList {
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
    conn.execute(
        "UPDATE tasks SET list_id = ?1 WHERE list_id = ?2",
        params![other, id],
    )?;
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
