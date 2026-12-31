use std::collections::HashMap;

use chrono::NaiveDate;
use maud::{html, Html, DOCTYPE};
use rusqlite::Connection;
use serde::Deserialize;

use crate::models::{CalDavAccount, Place, Tag, Task, TaskList};
use crate::view::{
    build_url, compute_counts, content_color, due_display, format_time_12, group_bucket,
    is_recurring, normalize_start_relative, parse_date, recurrence_display, reminder_display, row_due_label,
    sort_tasks_by, start_display, today, url_encode, Counts, SortSettings, View,
};

#[derive(Clone, Debug, Default, Deserialize)]
pub struct PageQuery {
    #[serde(default)]
    pub view: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub task: Option<String>,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub settings: Option<String>,
}

pub struct PageData {
    pub lists: Vec<TaskList>,
    pub tags: Vec<Tag>,
    pub places: Vec<Place>,
    pub accounts: Vec<CalDavAccount>,
    pub tasks: Vec<Task>,
    pub today: NaiveDate,
    pub view: View,
    pub query: PageQuery,
    pub sort: String,
    pub counts: Counts,
    pub revision: u64,
    pub sort_settings: SortSettings,
    pub list_names: HashMap<i64, String>,
}

pub const PRESET_COLORS: &[(&str, &str)] = &[
    ("Tomato", "#D50000"),
    ("Red", "#F44336"),
    ("Deep orange", "#FF5722"),
    ("Tangerine", "#F4511E"),
    ("Pumpkin", "#EF6C00"),
    ("Orange", "#FF9800"),
    ("Mango", "#F09300"),
    ("Banana", "#F6BF26"),
    ("Amber", "#FFC107"),
    ("Citron", "#E4C441"),
    ("Yellow", "#FFEB3B"),
    ("Lime", "#CDDC39"),
    ("Avocado", "#C0CA33"),
    ("Light green", "#8BC34A"),
    ("Pistachio", "#7CB342"),
    ("Green", "#4CAF50"),
    ("Basil", "#0B8043"),
    ("Teal", "#009688"),
    ("Sage", "#33B679"),
    ("Cyan", "#00BCD4"),
    ("Light blue", "#03A9F4"),
    ("Peacock", "#039BE5"),
    ("Blue", "#2196F3"),
    ("Cobalt", "#4285F4"),
    ("Indigo", "#3F51B5"),
    ("Lavender", "#7986CB"),
    ("Wisteria", "#B39DDB"),
    ("Amethyst", "#9E69AF"),
    ("Deep purple", "#673AB7"),
    ("Grape", "#8E24AA"),
    ("Purple", "#9C27B0"),
    ("Radicchio", "#AD1457"),
    ("Pink", "#E91E63"),
    ("Cherry blossom", "#D81B60"),
    ("Flamingo", "#E67C73"),
    ("Brown", "#795548"),
    ("Graphite", "#616161"),
    ("Birch", "#A79B8E"),
    ("Grey", "#9E9E9E"),
    ("Blue grey", "#607D8B"),
];

const ENTITY_ICONS: &[&str] = &[
    "list",
    "inbox",
    "work",
    "home",
    "shopping_cart",
    "star",
    "favorite",
    "flag",
    "label",
    "location_on",
    "school",
    "fitness_center",
    "restaurant",
    "flight",
    "pets",
    "book",
    "lightbulb",
    "call",
];

const INTERVAL_OPTIONS: &[(u64, &str)] = &[
    (0, "Manual only"),
    (15, "15 seconds"),
    (30, "30 seconds"),
    (60, "1 minute"),
    (300, "5 minutes"),
    (900, "15 minutes"),
    (3600, "1 hour"),
    (21600, "6 hours"),
    (86400, "1 day"),
];

pub fn sym(name: &str, filled: bool) -> Html {
    let class = if filled {
        "material-symbols-outlined filled"
    } else {
        "material-symbols-outlined"
    };
    html! { span class=(class) aria-hidden="true" { (name) } }
}

pub fn render_page(
    conn: &Connection,
    query: &PageQuery,
    revision: u64,
) -> rusqlite::Result<String> {
    let lists = crate::db::all_lists(conn)?;
    let tags = crate::db::all_tags(conn)?;
    let places = crate::db::all_places(conn)?;
    let accounts = crate::db::all_accounts(conn)?;
    let tasks = crate::db::all_tasks(conn)?;
    let today = today();
    let view = View::parse(query.view.as_deref(), &lists, &tags, &places);
    let sort_settings = SortSettings::load(conn)?;
    let sort = sort_settings.sort.clone();
    let list_names: HashMap<i64, String> = lists
        .iter()
        .map(|list| (list.id, list.name.clone()))
        .collect();
    let counts = compute_counts(&tasks, today);
    let data = PageData {
        lists,
        tags,
        places,
        accounts,
        tasks,
        today,
        view,
        query: query.clone(),
        sort,
        counts,
        revision,
        sort_settings,
        list_names,
    };
    Ok(render_app(&data).into_string())
}

fn view_url(view: &View, sort: &str) -> String {
    build_url(&view.raw(), None, None, Some(sort))
}

fn current_q<'a>(data: &'a PageData) -> Option<&'a str> {
    if data.view == View::Search {
        data.query.q.as_deref()
    } else {
        None
    }
}

fn task_url(data: &PageData, id: i64) -> String {
    build_url(
        &data.view.raw(),
        current_q(data),
        Some(&id.to_string()),
        Some(&data.sort),
    )
}

fn new_task_url(data: &PageData) -> String {
    build_url(
        &data.view.raw(),
        current_q(data),
        Some("new"),
        Some(&data.sort),
    )
}

fn settings_url(data: &PageData, section: &str) -> String {
    let base = build_url(
        &data.view.raw(),
        current_q(data),
        data.query.task.as_deref(),
        Some(&data.sort),
    );
    format!("{base}&settings={}", url_encode(section))
}

fn back_from_settings_url(data: &PageData) -> String {
    build_url(
        &data.view.raw(),
        current_q(data),
        data.query.task.as_deref(),
        Some(&data.sort),
    )
}

fn normalize_settings_section(raw: &str) -> String {
    match raw {
        "look" | "defaults" | "task-list" | "task-edit" | "date-time" | "navigation"
        | "sync" | "backups" | "advanced" | "about" => raw.to_string(),
        _ => "home".to_string(),
    }
}

fn find_list<'a>(data: &'a PageData, id: i64) -> Option<&'a TaskList> {
    data.lists.iter().find(|item| item.id == id)
}

fn find_tag<'a>(data: &'a PageData, id: i64) -> Option<&'a Tag> {
    data.tags.iter().find(|item| item.id == id)
}

fn find_place<'a>(data: &'a PageData, id: i64) -> Option<&'a Place> {
    data.places.iter().find(|item| item.id == id)
}

fn render_app(data: &PageData) -> Html {
    let bootstrap = serde_json::json!({
        "lists": data.lists,
        "tags": data.tags,
        "places": data.places,
        "accounts": data.accounts,
        "today": data.today.format("%Y-%m-%d").to_string(),
        "revision": data.revision,
    })
    .to_string()
    .replace("</", "<\\/");

    let settings_section = data
        .query
        .settings
        .as_deref()
        .map(normalize_settings_section);

    let (app_class, app_body) = if let Some(section) = settings_section {
        let body = html! {
            div class="settings-screen" data-section=(section) {
                (render_settings_nav(data, &section))
                (render_settings_detail(data, &section))
            }
        };
        ("app settings-app".to_string(), body)
    } else {
        let editor_task = match data.query.task.as_deref() {
            Some("new") => Some(None),
            Some(id) => id
                .parse::<i64>()
                .ok()
                .and_then(|id| data.tasks.iter().find(|task| task.id == id))
                .map(Some),
            None => None,
        };
        let has_editor = editor_task.is_some();
        let mut app_class = String::from("app");
        if has_editor {
            app_class.push_str(" editor-open");
        }
        if data.view == View::Search {
            app_class.push_str(" search-view");
        }
        let body = html! {
            div class="scrim" data-action="close-drawer" {}
            (render_sidebar(data))
            main class="main" {
                (render_list_pane(data))
                (render_editor_pane(data, editor_task))
            }
        };
        (app_class, body)
    };

    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover";
                meta name="color-scheme" content="light dark";
                meta name="theme-color" content="#0061a4";
                meta name="description" content="A local web UI port of the Tasks.org frontend";
                meta name="application-name" content="Tasks";
                meta name="apple-mobile-web-app-capable" content="yes";
                meta name="apple-mobile-web-app-title" content="Tasks";
                meta name="apple-mobile-web-app-status-bar-style" content="default";
                title { "Tasks" }
                link rel="manifest" href="/manifest.webmanifest";
                link rel="icon" type="image/svg+xml" href="/static/icons/icon.svg";
                link rel="icon" type="image/png" sizes="192x192" href="/static/icons/icon-192.png";
                link rel="apple-touch-icon" sizes="180x180" href="/static/icons/apple-touch-icon.png";
                script { (Html::from_already_escaped_const(THEME_BOOT_SCRIPT)) }
                link rel="stylesheet" href="/static/app.css";
            }
            body {
                div id="app" class=(app_class) data-view=(data.view.raw()) data-sort=(data.sort) {
                    (app_body)
                    div id="snackbar" class="snackbar" hidden {
                        span id="snackbar-text" {}
                        button type="button" class="snackbar-action" id="snackbar-action" data-action="snackbar-action" { "Undo" }
                    }
                    script id="app-data" type="application/json" { (Html::from_already_escaped(bootstrap)) }
                    (render_modals(data))
                }
                script src="/static/app.js" {}
            }
        }
    }
}

const THEME_BOOT_SCRIPT: &str = r#"
(function () {
  try {
    var settings = JSON.parse(localStorage.getItem('tasks-rs-settings') || '{}');
    var theme = settings.theme || 'system';
    if (theme === 'light' || theme === 'dark' || theme === 'black') {
      document.documentElement.dataset.theme = theme;
    }
  } catch (error) {}
})();
"#;

fn render_sidebar(data: &PageData) -> Html {
    let sort = data.sort.as_str();
    let mut filter_rows: Vec<Html> = Vec::new();
    let filters = [
        ("Today", "today", View::Today, data.counts.today),
        ("Upcoming", "schedule", View::Upcoming, data.counts.upcoming),
        ("All Tasks", "all_inbox", View::All, data.counts.all),
        ("Completed", "history", View::Completed, data.counts.completed),
    ];
    for (label, icon, view, count) in filters {
        filter_rows.push(render_drawer_link(
            &view_url(&view, sort),
            icon,
            label,
            None,
            count,
            data.view == view,
            None,
        ));
    }

    let mut tag_rows: Vec<Html> = Vec::new();
    let mut tags_sorted: Vec<&Tag> = data.tags.iter().collect();
    tags_sorted.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    for tag in tags_sorted {
        let view = View::Tag(tag.id);
        let count = *data.counts.tags.get(&tag.id).unwrap_or(&0);
        tag_rows.push(render_drawer_link(
            &view_url(&view, sort),
            &tag.icon,
            &tag.name,
            Some(&tag.color),
            count,
            data.view == view,
            None,
        ));
    }

    let mut place_rows: Vec<Html> = Vec::new();
    let mut places_sorted: Vec<&Place> = data.places.iter().collect();
    places_sorted.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    for place in places_sorted {
        let view = View::Place(place.id);
        let count = *data.counts.places.get(&place.id).unwrap_or(&0);
        place_rows.push(render_drawer_link(
            &view_url(&view, sort),
            &place.icon,
            &place.name,
            Some(&place.color),
            count,
            data.view == view,
            None,
        ));
    }

    let mut list_rows: Vec<Html> = Vec::new();
    for list in &data.lists {
        let view = View::List(list.id);
        let count = *data.counts.lists.get(&list.id).unwrap_or(&0);
        list_rows.push(render_drawer_link(
            &view_url(&view, sort),
            &list.icon,
            &list.name,
            Some(&list.color),
            count,
            data.view == view,
            list.caldav_last_error.as_deref(),
        ));
    }

    html! {
        aside class="sidebar" id="sidebar" {
            div class="sidebar-header" {
                button type="button" class="icon-btn" id="sidebar-menu-btn" data-action="toggle-sidebar" title="Collapse sidebar" aria-label="Toggle sidebar" {
                    (sym("menu", false))
                }
                div class="sidebar-header-actions" {
                    @if !data.accounts.is_empty() {
                        button type="button" class="icon-btn" id="sync-all-btn" data-action="sync-all" title="Sync CalDAV" aria-label="Sync CalDAV" {
                            (sym("sync", false))
                        }
                    }
                    button type="button" class="icon-btn" data-action="open-settings" title="Settings" aria-label="Settings" {
                        (sym("settings", false))
                    }
                }
            }
            div class="drawer-scroll" id="drawer-scroll" {
                (render_drawer_group("filters", "Filters", None, &filter_rows))
                (render_drawer_group("tags", "Tags", Some(("tag", "New tag")), &tag_rows))
                (render_drawer_group("places", "Places", Some(("place", "New place")), &place_rows))
                (render_drawer_group("lists", "Lists", Some(("list", "New list")), &list_rows))
            }
            div class="sidebar-search" id="sidebar-search" {
                div class="sidebar-search-field" id="sidebar-search-field" {
                    (sym("search", false))
                    input id="drawer-search-input" type="text" placeholder="Search" autocomplete="off" aria-label="Search lists and tags" {}
                    button type="button" class="icon-btn icon-btn-sm" data-action="close-sidebar-search" aria-label="Close search" {
                        (sym("close", false))
                    }
                }
                button type="button" class="search-fab" data-action="expand-sidebar-search" title="Search" aria-label="Search" {
                    (sym("search", false))
                }
            }
        }
    }
}

fn render_drawer_group(
    group: &str,
    title: &str,
    add: Option<(&str, &str)>,
    rows: &[Html],
) -> Html {
    html! {
        div class="drawer-group" data-group=(group) {
            div class="drawer-row drawer-header" {
                button type="button" class="drawer-header-toggle" data-action="toggle-drawer-group" aria-expanded="true" {
                    span class="drawer-header-title" { (title) }
                    span class="material-symbols-outlined drawer-chevron" aria-hidden="true" { "expand_more" }
                }
                @if let Some((entity, label)) = add {
                    button type="button" class="icon-btn icon-btn-sm drawer-add" data-action="open-new-entity" data-entity=(entity) title=(label) aria-label=(label) {
                        (sym("add", false))
                    }
                }
            }
            div class="drawer-group-items" {
                @for row in rows { (row) }
            }
        }
    }
}

fn render_drawer_link(
    href: &str,
    icon: &str,
    label: &str,
    color: Option<&str>,
    count: i64,
    selected: bool,
    sync_error: Option<&str>,
) -> Html {
    let class = if selected {
        "drawer-row drawer-filter-item selected"
    } else {
        "drawer-row drawer-filter-item"
    };
    let style = color
        .map(|value| format!("--item-color: {value};"))
        .unwrap_or_default();
    html! {
        a class=(class) href=(href) data-name=(label.to_lowercase()) title=(label) style=(style) {
            (sym(icon, false))
            span class="drawer-label" { (label) }
            @if let Some(error) = sync_error {
                span class="material-symbols-outlined drawer-sync-error" title=(format!("Sync error: {error}")) aria-label="Sync error" { "sync_problem" }
            }
            @if count > 0 {
                span class="drawer-count" { (count) }
            }
        }
    }
}

fn render_list_pane(data: &PageData) -> Html {
    let title = data.view.title(&data.lists, &data.tags, &data.places);
    let search_query = data.query.q.clone().unwrap_or_default();

    html! {
        section class="list-pane" aria-label="Task list" {
            header class="topbar" {
                @if data.view == View::Search {
                    button type="button" class="icon-btn" data-action="search-close" title="Back" aria-label="Back" {
                        (sym("arrow_back", false))
                    }
                    form id="search-form" class="search-form" role="search" {
                        (sym("search", false))
                        input id="search-input" class="search-input" type="search" name="q" value=(search_query) placeholder="Search" autocomplete="off" aria-label="Search tasks";
                    }
                } @else {
                    h1 class="topbar-title" { (title) }
                }
                div class="topbar-actions" {
                    @if let Some((entity, id)) = data.view.entity() {
                        button type="button" class="icon-btn" data-action="open-entity-edit" data-entity=(entity) data-id=(id) title=(format!("{entity} settings")) aria-label=(format!("{entity} settings")) {
                            (sym("more_vert", false))
                        }
                    }
                }
            }
            div class="list-scroll" id="list-scroll" {
                @if data.view == View::Search && search_query.trim().is_empty() {
                    (render_search_hint())
                } @else {
                    (render_task_content(data, &search_query))
                }
            }
            div class="floating-toolbar" role="toolbar" aria-label="Task list actions" {
                button type="button" class="icon-btn toolbar-btn" data-action="toggle-sidebar" title="Navigation drawer" aria-label="Navigation drawer" {
                    (sym("menu", false))
                }
                button type="button" class="icon-btn toolbar-btn" data-action="open-sort" title="Sort mode" aria-label="Sort mode" {
                    (sym("swap_vert", false))
                }
                button type="button" class="icon-btn toolbar-btn" data-action="open-search" title="Search" aria-label="Search" {
                    (sym("search", false))
                }
                button type="button" class="fab" data-nav data-href=(new_task_url(data)) title="New task" aria-label="New task" {
                    (sym("add", false))
                }
            }
        }
    }
}

fn render_search_hint() -> Html {
    html! {
        div class="empty-state" {
            span class="material-symbols-outlined empty-icon" aria-hidden="true" { "search" }
            div class="empty-title" { "Search tasks" }
            div class="empty-subtitle" { "Type to search across all lists." }
        }
    }
}

fn render_empty_state(view: &View, q: &str) -> Html {
    let (icon, title, subtitle) = if *view == View::Search {
        (
            "search_off",
            "No results",
            format!("Nothing matched \"{}\".", q.trim()),
        )
    } else {
        ("checklist", "No tasks", "Tap + to add a task.".to_string())
    };
    html! {
        div class="empty-state" {
            span class="material-symbols-outlined empty-icon" aria-hidden="true" { (icon) }
            div class="empty-title" { (title) }
            div class="empty-subtitle" { (subtitle) }
        }
    }
}

fn is_hidden_by_start(task: &Task, today: NaiveDate) -> bool {
    task.start_date
        .as_deref()
        .and_then(parse_date)
        .is_some_and(|start| start > today)
}

fn build_children(
    tasks: &[Task],
    settings: &SortSettings,
    list_names: &HashMap<i64, String>,
    today: NaiveDate,
) -> HashMap<i64, Vec<Task>> {
    let mut children: HashMap<i64, Vec<Task>> = HashMap::new();
    for task in tasks {
        if let Some(parent_id) = task.parent_id {
            if task.completed && !settings.show_completed_subtasks {
                continue;
            }
            if !settings.show_unstarted && is_hidden_by_start(task, today) {
                continue;
            }
            children.entry(parent_id).or_default().push(task.clone());
        }
    }
    for list in children.values_mut() {
        sort_tasks_by(
            list,
            &settings.subtask_sort,
            settings.subtask_asc,
            list_names,
        );
    }
    children
}

fn descendants_count(task_id: i64, children: &HashMap<i64, Vec<Task>>) -> usize {
    let Some(kids) = children.get(&task_id) else {
        return 0;
    };
    kids.iter()
        .map(|child| 1 + descendants_count(child.id, children))
        .sum()
}

fn matches_view_with_settings(
    task: &Task,
    view: &View,
    query: &str,
    today: NaiveDate,
    settings: &SortSettings,
) -> bool {
    if !settings.show_unstarted && is_hidden_by_start(task, today) {
        return false;
    }
    match view {
        View::Completed => task.completed,
        View::Search => {
            let needle = query.trim().to_lowercase();
            if needle.is_empty() {
                return false;
            }
            let matches_text = task.title.to_lowercase().contains(&needle)
                || task.notes.to_lowercase().contains(&needle);
            if !matches_text {
                return false;
            }
            settings.show_completed || !task.completed
        }
        _ => {
            if task.completed && !settings.show_completed {
                return false;
            }
            match view {
                View::Today => task
                    .due_date
                    .as_deref()
                    .and_then(parse_date)
                    .is_some_and(|due| due <= today),
                View::Upcoming => task
                    .due_date
                    .as_deref()
                    .and_then(parse_date)
                    .is_some_and(|due| due > today),
                View::All => true,
                View::List(id) => task.list_id == *id,
                View::Tag(id) => task.tags.contains(id),
                View::Place(id) => task.place_id == Some(*id),
                _ => false,
            }
        }
    }
}

fn matches_deep(
    task_id: i64,
    children: &HashMap<i64, Vec<Task>>,
    view: &View,
    query: &str,
    today: NaiveDate,
    settings: &SortSettings,
) -> bool {
    let Some(kids) = children.get(&task_id) else {
        return false;
    };
    kids.iter().any(|child| {
        matches_view_with_settings(child, view, query, today, settings)
            || matches_deep(child.id, children, view, query, today, settings)
    })
}

fn matches_with_ancestors(
    task: &Task,
    by_id: &HashMap<i64, &Task>,
    view: &View,
    q: &str,
    today: NaiveDate,
    settings: &SortSettings,
) -> bool {
    if matches_view_with_settings(task, view, q, today, settings) {
        return true;
    }
    let mut cursor = task.parent_id;
    while let Some(parent_id) = cursor {
        let Some(parent) = by_id.get(&parent_id) else {
            break;
        };
        if matches_view_with_settings(parent, view, q, today, settings) {
            return true;
        }
        cursor = parent.parent_id;
    }
    false
}

fn has_matching_ancestor(
    task: &Task,
    by_id: &HashMap<i64, &Task>,
    view: &View,
    q: &str,
    today: NaiveDate,
    settings: &SortSettings,
) -> bool {
    let mut cursor = task.parent_id;
    while let Some(parent_id) = cursor {
        let Some(parent) = by_id.get(&parent_id) else {
            break;
        };
        if matches_view_with_settings(parent, view, q, today, settings) {
            return true;
        }
        cursor = parent.parent_id;
    }
    false
}

fn top_level_matches(data: &PageData, children: &HashMap<i64, Vec<Task>>, q: &str) -> Vec<Task> {
    let settings = &data.sort_settings;
    let by_id: HashMap<i64, &Task> = data.tasks.iter().map(|task| (task.id, task)).collect();
    let mut result: Vec<Task> = Vec::new();
    let nested_views = matches!(data.view, View::Search | View::Tag(_) | View::Place(_));
    for task in &data.tasks {
        let is_top = task.parent_id.is_none();
        if is_top {
            let direct = matches_view_with_settings(task, &data.view, q, data.today, settings);
            let deep = nested_views
                && matches_deep(task.id, children, &data.view, q, data.today, settings);
            if direct || deep {
                result.push(task.clone());
            }
        } else if nested_views {
            let matches_self = matches_view_with_settings(task, &data.view, q, data.today, settings)
                || matches_deep(task.id, children, &data.view, q, data.today, settings);
            if matches_self
                && !has_matching_ancestor(task, &by_id, &data.view, q, data.today, settings)
                && matches_with_ancestors(task, &by_id, &data.view, q, data.today, settings)
            {
                result.push(task.clone());
            }
        }
    }
    result
}

fn render_section(label: &str, key: &str, rows: &[Html], overdue_style: bool) -> Html {
    let header_class = if overdue_style {
        "section-header overdue"
    } else {
        "section-header"
    };
    html! {
        section class="task-section" data-section=(label) {
            button type="button" class=(header_class) data-action="toggle-section" data-section-key=(key) aria-expanded="true" {
                span class="section-label" { (label) }
                span class="material-symbols-outlined section-chevron" aria-hidden="true" { "keyboard_arrow_down" }
            }
            div class="section-body" {
                @for row in rows { (row) }
            }
        }
    }
}

fn render_grouped_tasks(
    data: &PageData,
    tasks: &mut Vec<Task>,
    children: &HashMap<i64, Vec<Task>>,
    group_mode: &str,
    group_asc: bool,
    sort_mode: &str,
    sort_asc: bool,
) -> Html {
    if tasks.is_empty() {
        return html! {};
    }
    sort_tasks_by(tasks, sort_mode, sort_asc, &data.list_names);
    if group_mode == "none" {
        let rows: Vec<Html> = tasks
            .iter()
            .map(|task| render_task_tree(task, 0, children, data))
            .collect();
        return html! {
            div class="task-section flat" {
                @for row in rows { (row) }
            }
        };
    }
    let mut buckets: Vec<(String, String, Vec<Task>)> = Vec::new();
    for task in tasks.iter() {
        let (key, label) = group_bucket(task, group_mode, data.today, &data.list_names);
        if let Some(existing) = buckets.iter_mut().find(|(bucket_key, _, _)| *bucket_key == key) {
            existing.2.push(task.clone());
        } else {
            buckets.push((key, label, vec![task.clone()]));
        }
    }
    buckets.sort_by(|a, b| {
        if group_asc {
            a.0.cmp(&b.0)
        } else {
            b.0.cmp(&a.0)
        }
    });
    let mut sections = Vec::new();
    for (bucket_key, label, mut bucket_tasks) in buckets {
        sort_tasks_by(&mut bucket_tasks, sort_mode, sort_asc, &data.list_names);
        let rows: Vec<Html> = bucket_tasks
            .iter()
            .map(|task| render_task_tree(task, 0, children, data))
            .collect();
        let key = format!("{}:{}:{}", data.view.raw(), group_mode, label);
        let overdue_style = group_mode == "start"
            && parse_date(&bucket_key).is_some_and(|start| start < data.today);
        sections.push(render_section(&label, &key, &rows, overdue_style));
    }
    html! {
        @for section in sections { (section) }
    }
}

fn render_task_content(data: &PageData, query: &str) -> Html {
    let settings = &data.sort_settings;
    let children = build_children(&data.tasks, settings, &data.list_names, data.today);
    let top = top_level_matches(data, &children, query);
    if top.is_empty() {
        return render_empty_state(&data.view, query);
    }
    let completed_bottom = settings.show_completed
        && settings.completed_at_bottom
        && data.view != View::Completed;

    if completed_bottom {
        let (mut active, mut completed): (Vec<Task>, Vec<Task>) =
            top.into_iter().partition(|task| !task.completed);
        let mut parts: Vec<Html> = Vec::new();
        if !active.is_empty() {
            parts.push(render_grouped_tasks(
                data,
                &mut active,
                &children,
                &settings.group,
                settings.group_asc,
                &settings.sort,
                settings.sort_asc,
            ));
        }
        if !completed.is_empty() {
            sort_tasks_by(
                &mut completed,
                &settings.completed_sort,
                settings.completed_asc,
                &data.list_names,
            );
            let rows: Vec<Html> = completed
                .iter()
                .map(|task| render_task_tree(task, 0, &children, data))
                .collect();
            let key = format!("{}:completed-bottom", data.view.raw());
            parts.push(render_section("Completed", &key, &rows, false));
        }
        html! { @for part in parts { (part) } }
    } else {
        let mut top = top;
        let (sort_mode, sort_asc) = if data.view == View::Completed {
            (
                settings.completed_sort.as_str(),
                settings.completed_asc,
            )
        } else {
            (settings.sort.as_str(), settings.sort_asc)
        };
        render_grouped_tasks(
            data,
            &mut top,
            &children,
            &settings.group,
            settings.group_asc,
            sort_mode,
            sort_asc,
        )
    }
}

fn render_task_tree(
    task: &Task,
    indent: usize,
    children: &HashMap<i64, Vec<Task>>,
    data: &PageData,
) -> Html {
    let total = descendants_count(task.id, children);
    let rows = html! {
        (render_task_row(task, indent, total, data))
        @if !task.collapsed {
            @if let Some(kids) = children.get(&task.id) {
                @for child in kids {
                    (render_task_tree(child, indent + 1, children, data))
                }
            }
        }
    };
    rows
}

fn render_task_row(task: &Task, indent: usize, total_descendants: usize, data: &PageData) -> Html {
    let href = task_url(data, task.id);
    let mut classes = String::from("task-row");
    if task.completed {
        classes.push_str(" completed");
    }
    if indent > 0 {
        classes.push_str(" nested");
    }
    let style = format!("--indent: {indent};");
    let due_label = row_due_label(
        task,
        data.today,
        data.sort_settings.group == "due",
    );
    let due_time_raw = task.due_time.as_deref().filter(|time| {
        due_label
            .as_ref()
            .map(|(label, _)| label == &format_time_12(time))
            .unwrap_or(false)
    });

    let mut chips: Vec<Html> = Vec::new();
    if total_descendants > 0 {
        let icon = if task.collapsed {
            "keyboard_arrow_down"
        } else {
            "keyboard_arrow_up"
        };
        chips.push(html! {
            button type="button" class="chip chip-neutral subtask-chip" data-action="toggle-subtasks" data-id=(task.id) title="Toggle subtasks" {
                (sym(icon, false))
                span { (total_descendants) }
            }
        });
    }
    if let Some(place_id) = task.place_id {
        if data.view != View::Place(place_id) {
            if let Some(place) = find_place(data, place_id) {
                let chip_style = format!(
                    "--chip-bg: {}; --chip-fg: {};",
                    place.color,
                    content_color(&place.color)
                );
                chips.push(html! {
                    a class="chip chip-colored chip-place" href=(view_url(&View::Place(place_id), &data.sort)) style=(chip_style) title=(place.name) {
                        (sym(&place.icon, false))
                        span { (place.name) }
                    }
                });
            }
        }
    }
    let mut task_tags: Vec<&Tag> = task
        .tags
        .iter()
        .filter_map(|id| find_tag(data, *id))
        .filter(|tag| data.view != View::Tag(tag.id))
        .collect();
    task_tags.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    for tag in task_tags {
        let chip_style = format!(
            "--chip-bg: {}; --chip-fg: {};",
            tag.color,
            content_color(&tag.color)
        );
        chips.push(html! {
            a class="chip chip-colored chip-tag" href=(view_url(&View::Tag(tag.id), &data.sort)) style=(chip_style) title=(tag.name) {
                (sym(&tag.icon, false))
                span { (tag.name) }
            }
        });
    }

    let notes = task.notes.trim();
    let note_lines = notes.lines().count();
    let has_more_notes = note_lines > 2;

    let recurring = is_recurring(task);
    let check_class = if task.completed {
        "material-symbols-outlined filled check-icon"
    } else {
        "material-symbols-outlined check-icon"
    };
    let check_icon = if task.completed {
        "check_circle"
    } else if recurring {
        "repeat"
    } else {
        "radio_button_unchecked"
    };
    let check_label = if task.completed {
        "Mark incomplete"
    } else if recurring {
        "Complete recurring task"
    } else {
        "Mark completed"
    };

    html! {
        div class=(classes) data-nav data-href=(href) data-task-id=(task.id) data-recurring=(if recurring { "true" } else { "false" }) style=(style) tabindex="0" role="link" aria-label=(task.title.clone()) {
            button type="button" class="check-btn" data-action="toggle-task" data-id=(task.id) data-completed=(if task.completed { "true" } else { "false" }) aria-label=(check_label) {
                span class=(format!("{check_class} priority-{}", task.priority)) aria-hidden="true" { (check_icon) }
            }
            div class="task-row-body" {
                div class="task-title-line" {
                    span class="task-title" { (task.title) }
                    @if let Some((label, overdue)) = due_label {
                        @if let Some(time) = due_time_raw {
                            span class=(if overdue { "task-due overdue" } else { "task-due" }) data-format-time=(time) { (label) }
                        } @else {
                            span class=(if overdue { "task-due overdue" } else { "task-due" }) { (label) }
                        }
                    }
                }
                @if !notes.is_empty() {
                    div class="task-notes" data-notes {
                        span class="notes-text" { (notes) }
                        @if has_more_notes {
                            button type="button" class="notes-toggle" data-action="toggle-notes" { "Show more" }
                        }
                    }
                }
                @if !chips.is_empty() {
                    div class="chips" {
                        @for chip in chips { (chip) }
                    }
                }
            }
        }
    }
}

fn render_editor_pane(data: &PageData, editor: Option<Option<&Task>>) -> Html {
    match editor {
        None => html! {
            section class="editor-pane" aria-label="Task details" {
                div class="no-task" { "No task selected" }
            }
        },
        Some(task) => html! {
            section class="editor-pane" aria-label="Task details" {
                (render_editor(data, task))
            }
        },
    }
}

fn render_editor(data: &PageData, task: Option<&Task>) -> Html {
    let is_new = task.is_none();
    let default_list_id = data
        .lists
        .first()
        .map(|list| list.id)
        .unwrap_or(1);
    let list_id = task
        .map(|task| task.list_id)
        .unwrap_or(match &data.view {
            View::List(id) => *id,
            _ => default_list_id,
        });
    let list = find_list(data, list_id).or_else(|| data.lists.first());
    let list_name = list.map(|item| item.name.clone()).unwrap_or_default();
    let list_color = list.map(|item| item.color.clone()).unwrap_or_default();
    let list_icon = list.map(|item| item.icon.clone()).unwrap_or_else(|| "list".into());
    let title = task.map(|task| task.title.clone()).unwrap_or_default();
    let notes = task.map(|task| task.notes.clone()).unwrap_or_default();
    let current_list_id = list.map(|item| item.id).unwrap_or(list_id);
    let default_due = if is_new && data.view == View::Today {
        Some(data.today.format("%Y-%m-%d").to_string())
    } else {
        None
    };
    let due_date = task
        .and_then(|task| task.due_date.clone())
        .or(default_due);
    let due_time = task.and_then(|task| task.due_time.clone());
    let start_date = task.and_then(|task| task.start_date.clone());
    let start_time = task.and_then(|task| task.start_time.clone());
    let start_relative = task.and_then(|task| task.start_relative.clone());
    let priority = task.map(|task| task.priority).unwrap_or(0);
    let completed = task.map(|task| task.completed).unwrap_or(false);
    let recurrence = task.and_then(|task| task.recurrence.clone());
    let place_id = task.and_then(|task| task.place_id);
    let reminders = task.map(|task| task.reminders.clone()).unwrap_or_default();
    let tags_csv = task
        .map(|task| {
            task.tags
                .iter()
                .map(|id| id.to_string())
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_default();
    let reminders_json = serde_json::to_string(&reminders).unwrap_or_else(|_| "[]".into());
    let task_id_attr = task.map(|task| task.id.to_string()).unwrap_or_default();

    let mut task_tags: Vec<&Tag> = task
        .map(|task| {
            task.tags
                .iter()
                .filter_map(|id| find_tag(data, *id))
                .collect()
        })
        .unwrap_or_default();
    task_tags.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    let mut subtasks: Vec<&Task> = task
        .map(|task| {
            data.tasks
                .iter()
                .filter(|child| child.parent_id == Some(task.id))
                .collect()
        })
        .unwrap_or_default();
    subtasks.sort_by(|a, b| a.position.cmp(&b.position).then_with(|| a.id.cmp(&b.id)));

    let due_value = due_display(due_date.as_deref(), due_time.as_deref(), data.today);
    let start_value = start_display(
        start_date.as_deref(),
        start_time.as_deref(),
        start_relative.as_deref(),
        due_date.as_deref(),
        due_time.as_deref(),
        data.today,
    );
    let start_missing_due = normalize_start_relative(start_relative.as_deref()).is_some()
        && due_date.is_none();
    let start_overdue = start_missing_due
        || start_date
            .as_deref()
            .and_then(parse_date)
            .is_some_and(|date| date < data.today);
    let due_overdue = !completed
        && due_date
            .as_deref()
            .and_then(parse_date)
            .is_some_and(|date| date < data.today);
    let repeat_value = recurrence_display(recurrence.as_deref());
    let has_due = due_date.is_some();
    let has_start = start_date.is_some()
        || normalize_start_relative(start_relative.as_deref()).is_some();
    let has_recurrence = recurrence.as_deref().is_some_and(|v| !v.is_empty());

    let mut tag_chips: Vec<Html> = Vec::new();
    for tag in &task_tags {
        let style = format!(
            "--chip-bg: {}; --chip-fg: {};",
            tag.color,
            content_color(&tag.color)
        );
        tag_chips.push(html! {
            span class="chip chip-colored" style=(style) {
                (sym(&tag.icon, false))
                span { (tag.name) }
                button type="button" class="chip-clear" data-action="remove-tag" data-id=(tag.id) aria-label=(format!("Remove {}", tag.name)) {
                    (sym("close", false))
                }
            }
        });
    }

    let mut reminder_rows: Vec<Html> = Vec::new();
    for (index, reminder) in reminders.iter().enumerate() {
        reminder_rows.push(html! {
            div class="reminder-row" {
                (sym("notifications", false))
                span class="reminder-text" { (reminder_display(reminder, data.today)) }
                button type="button" class="icon-btn icon-btn-sm" data-action="remove-reminder" data-index=(index) aria-label="Remove reminder" {
                    (sym("close", false))
                }
            }
        });
    }

    html! {
        div class="editor-topbar" {
            button type="button" class="icon-btn" data-action="save-close" title="Save and close" aria-label="Back" {
                (sym("arrow_back", false))
            }
        }
        form id="editor-form" class="editor-form" data-new=(if is_new { "true" } else { "false" }) data-id=(task_id_attr) data-current-completed=(if completed { "true" } else { "false" }) data-parent-id=(task.and_then(|task| task.parent_id).map(|id| id.to_string()).unwrap_or_default()) {
            input type="hidden" name="list_id" id="editor-list-id" value=(current_list_id);
            input type="hidden" name="place_id" id="editor-place-id" value=(place_id.map(|id| id.to_string()).unwrap_or_default());
            input type="hidden" name="priority" id="editor-priority" value=(priority);
            input type="hidden" name="due_date" id="editor-due-date" value=(due_date.clone().unwrap_or_default());
            input type="hidden" name="due_time" id="editor-due-time" value=(due_time.clone().unwrap_or_default());
            input type="hidden" name="start_date" id="editor-start-date" value=(start_date.clone().unwrap_or_default());
            input type="hidden" name="start_time" id="editor-start-time" value=(start_time.clone().unwrap_or_default());
            input type="hidden" name="start_relative" id="editor-start-relative" value=(start_relative.clone().unwrap_or_default());
            input type="hidden" name="recurrence" id="editor-recurrence" value=(recurrence.clone().unwrap_or_default());
            input type="hidden" name="completed" id="editor-completed" value=(if completed { "true" } else { "false" });
            input type="hidden" name="tags" id="editor-tags" value=(tags_csv);
            input type="hidden" name="reminders" id="editor-reminders" value=(reminders_json);
            div class="editor-scroll" id="editor-scroll" {
                div class="editor-content" {
                    textarea id="editor-title" name="title" class="title-input" placeholder="Task title" rows="1" autocomplete="off" { (title) }

                    button type="button" class="edit-card edit-row" data-action="open-list-picker" {
                        span class="icon-chip" id="editor-list-icon" style=(format!("--row-tint: {};", list_color)) {
                            span class="material-symbols-outlined" id="editor-list-icon-glyph" aria-hidden="true" { (list_icon) }
                        }
                        span class="edit-text" {
                            span class="edit-label" { "List" }
                            span class="edit-value" id="editor-list-name" { (list_name) }
                        }
                    }

                    button type="button" class=(if start_overdue { "edit-card edit-row error" } else { "edit-card edit-row" }) data-action="open-date-picker" data-target="start" id="editor-start-row" {
                        span class="icon-chip" {
                            (sym("event", false))
                        }
                        span class="edit-text" {
                            span class="edit-label" { "Start date" }
                            span class=(if start_overdue { "edit-value error-text" } else if has_start { "edit-value" } else { "edit-value muted" }) id="editor-start-value" { (start_value) }
                        }
                    }

                    button type="button" class=(if due_overdue { "edit-card edit-row error" } else { "edit-card edit-row" }) data-action="open-date-picker" data-target="due" id="editor-due-row" {
                        span class="icon-chip" {
                            (sym("schedule", false))
                        }
                        span class="edit-text" {
                            span class="edit-label" { "Due date" }
                            span class=(if due_overdue { "edit-value error-text" } else if has_due { "edit-value" } else { "edit-value muted" }) id="editor-due-value" { (due_value) }
                        }
                    }

                    div class="edit-card edit-card-padded editor-section-reminders" id="reminders-card" {
                        div class="edit-label" { "Reminders" }
                        div id="reminders-list" class="reminders-list" {
                            @for row in reminder_rows { (row) }
                        }
                        button type="button" class="edit-inline-row" data-action="open-date-picker" data-target="reminder" {
                            span class="icon-chip icon-chip-sm" {
                                (sym("add_alarm", false))
                            }
                            span class="edit-value muted" { "Add reminder" }
                        }
                    }

                    button type="button" class="edit-card edit-row editor-section-repeat" data-action="open-recurrence" {
                        span class="icon-chip" {
                            (sym("repeat", false))
                        }
                        span class="edit-text" {
                            span class="edit-label" { "Repeat" }
                            span class=(if has_recurrence { "edit-value" } else { "edit-value muted" }) id="editor-recurrence-value" { (repeat_value) }
                        }
                    }

                    div class="edit-card edit-card-padded editor-section-tags" {
                        div class="edit-label" { "Tags" }
                        div class="chips edit-tags-chips" id="editor-tags-chips" {
                            @for chip in tag_chips { (chip) }
                            button type="button" class="chip chip-add-tag" data-action="open-tag-picker" {
                                (sym("add", false))
                                span { "Add tag" }
                            }
                        }
                    }

                    div class="edit-card edit-card-padded editor-section-priority" {
                        div class="edit-label" { "Priority" }
                        div class="priority-grid" {
                            @for (value, label) in [(0, "None"), (1, "Low"), (2, "Medium"), (3, "High")] {
                                (render_priority_button(value, label, priority))
                            }
                        }
                    }

                    div class="edit-card edit-card-padded editor-section-description" {
                        label class="edit-label" for="editor-notes" { "Description" }
                        textarea id="editor-notes" name="notes" class="notes-input" placeholder="Add description" rows="3" { (notes) }
                    }

                    button type="button" class="edit-card edit-row editor-section-subtasks" data-action="add-subtask" id="add-subtask-btn" {
                        span class="icon-chip" {
                            (sym("subdirectory_arrow_right", false))
                        }
                        span class="edit-text" {
                            span class="edit-label" { "Subtasks" }
                            span class="edit-value muted" { "Add subtask" }
                        }
                    }

                    div class="edit-card subtask-card editor-section-subtasks" id="subtasks-card" hidden[subtasks.is_empty()] {
                        div id="subtasks-list" {
                            @for sub in &subtasks { (render_subtask_row(sub)) }
                        }
                    }
                }
            }
        }
        div class="editor-action-bar" {
            div class="action-bar" {
                button type="button" class="action-text-btn" data-action="toggle-complete-editor" id="editor-complete-btn" {
                    span class="material-symbols-outlined" id="editor-complete-icon" aria-hidden="true" { (if completed { "radio_button_unchecked" } else if has_recurrence { "repeat" } else { "check_circle" }) }
                    span id="editor-complete-label" { (if completed { "Mark incomplete" } else { "Mark completed" }) }
                }
                div class="menu-anchor" {
                    button type="button" class="icon-btn action-more" data-action="toggle-editor-menu" aria-label="More options" aria-haspopup="menu" {
                        (sym("more_vert", false))
                    }
                    div class="dropdown-menu" id="editor-menu" role="menu" hidden {
                        button type="button" class="dropdown-item" data-action="discard-changes" role="menuitem" { "Discard changes" }
                        button type="button" class="dropdown-item" data-action="delete-task" role="menuitem" { "Delete task" }
                    }
                }
            }
        }
    }
}

fn render_modals(data: &PageData) -> Html {
    html! {
        div class="modal-backdrop" id="modal-backdrop" hidden {
            div class="modal-card date-sheet" id="modal-date" hidden {
                div class="sort-grabber" aria-hidden="true" {}
                div class="date-sheet-scroll" {
                    div class="date-shortcuts-row" {
                        div class="date-shortcuts-col" id="date-shortcuts" {}
                        div class="time-shortcuts-col" id="time-shortcuts" {}
                    }
                    div class="date-picker-area" id="date-picker-area" {
                        div class="date-picker-header" {
                            button type="button" class="icon-btn" data-action="date-cal-prev" aria-label="Previous month" {
                                (sym("chevron_left", false))
                            }
                            div class="date-picker-month" id="date-picker-month" {}
                            button type="button" class="icon-btn" data-action="date-cal-next" aria-label="Next month" {
                                (sym("chevron_right", false))
                            }
                        }
                        div class="date-weekdays" {
                            @for weekday in ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"] {
                                span { (weekday) }
                            }
                        }
                        div class="date-grid" id="date-grid" {}
                    }
                    div class="date-input-area" id="date-input-area" hidden {
                        label class="field-label" for="date-modal-date" { "Date" }
                        input type="date" id="date-modal-date" class="text-input";
                    }
                }
                div class="date-sheet-footer" {
                    button type="button" class="icon-btn" id="date-input-toggle" data-action="date-toggle-input" aria-label="Switch input mode" {
                        (sym("keyboard", false))
                    }
                    div class="date-footer-spacer" {}
                    button type="button" class="btn-text" data-action="date-cancel" { "Cancel" }
                    button type="button" class="btn-text" data-action="date-apply" { "OK" }
                }
            }

            div class="modal-card time-dialog" id="modal-time" hidden {
                div class="modal-header" {
                    h2 { "Select time" }
                }
                div class="modal-body time-body" {
                    div class="time-display" {
                        button type="button" class="time-display-part" id="time-hour-display" data-action="time-select-hour" {}
                        span class="time-colon" { ":" }
                        button type="button" class="time-display-part" id="time-minute-display" data-action="time-select-minute" {}
                        div class="time-ampm" id="time-ampm" hidden {
                            button type="button" class="time-ampm-btn" data-action="time-ampm" data-ampm="am" { "AM" }
                            button type="button" class="time-ampm-btn" data-action="time-ampm" data-ampm="pm" { "PM" }
                        }
                    }
                    div class="time-dial-wrap" id="time-dial-wrap" {
                        div class="time-dial" id="time-dial" {
                            div class="time-dial-numbers" id="time-dial-numbers" {}
                            div class="time-dial-hand" id="time-dial-hand" {}
                            div class="time-dial-center" {}
                        }
                    }
                    div class="time-input-area" id="time-input-area" hidden {
                        input type="time" id="time-picker-input" class="text-input";
                    }
                }
                div class="modal-footer time-footer" {
                    button type="button" class="icon-btn" id="time-input-toggle" data-action="time-toggle-input" aria-label="Switch input mode" {
                        (sym("keyboard", false))
                    }
                    div class="date-footer-spacer" {}
                    button type="button" class="btn-text" data-action="time-cancel" { "Cancel" }
                    button type="button" class="btn-text" data-action="time-apply" { "OK" }
                }
            }

            div class="modal-card" id="modal-list-picker" hidden {
                div class="modal-header" {
                    h2 { "List" }
                    button type="button" class="icon-btn" data-close-modal aria-label="Close" { (sym("close", false)) }
                }
                div class="modal-body" {
                    input type="text" id="list-picker-search" class="text-input picker-search" placeholder="Search lists" autocomplete="off" aria-label="Search lists";
                    div class="picker-rows" id="list-picker-rows" {}
                }
                div class="modal-footer" {
                    button type="button" class="btn-text" data-close-modal { "Cancel" }
                }
            }

            div class="modal-card" id="modal-tag-picker" hidden {
                div class="modal-header" {
                    h2 { "Tags" }
                    button type="button" class="icon-btn" data-close-modal aria-label="Close" { (sym("close", false)) }
                }
                div class="modal-body" {
                    div class="picker-rows" id="tag-picker-rows" {}
                }
                div class="modal-footer" {
                    button type="button" class="btn-filled" data-close-modal { "Done" }
                }
            }

            div class="modal-card recurrence-sheet" id="modal-recurrence" hidden {
                div class="modal-header" {
                    h2 { "Repeat" }
                    button type="button" class="icon-btn" data-close-modal aria-label="Close" { (sym("close", false)) }
                }
                div class="modal-body" {
                    div class="option-list" id="recurrence-options" {
                        button type="button" class="option-row" id="recurrence-custom-option" data-action="keep-recurrence" hidden {
                            (sym("repeat", false))
                            span class="option-label" id="recurrence-custom-label" {}
                            span class="material-symbols-outlined option-check" aria-hidden="true" { "check" }
                        }
                        @for (value, label) in [("", "Does not repeat"), ("daily", "Every day"), ("weekly", "Every week"), ("monthly", "Every month"), ("yearly", "Every year")] {
                            button type="button" class="option-row" data-action="set-recurrence" data-value=(value) {
                                (sym("repeat", false))
                                span class="option-label" { (label) }
                                span class="material-symbols-outlined option-check" aria-hidden="true" { "check" }
                            }
                        }
                        button type="button" class="option-row" id="recurrence-custom-open" data-action="open-custom-recurrence" {
                            (sym("repeat", false))
                            span class="option-label" { "Custom…" }
                            span class="material-symbols-outlined option-check" aria-hidden="true" { "check" }
                        }
                    }
                }
            }

            div class="modal-card recurrence-custom-card" id="modal-recurrence-custom" hidden {
                div class="modal-header recurrence-custom-header" {
                    button type="button" class="icon-btn" data-action="close-custom-recurrence" aria-label="Back" {
                        (sym("arrow_back", false))
                    }
                    h2 { "Custom recurrence" }
                }
                div class="modal-body recurrence-custom-body" {
                    div class="repeat-section-label" { "Repeats every" }
                    div class="repeat-interval-row" {
                        input type="number" id="recurrence-interval" class="text-input recurrence-interval-input" min="1" value="1" inputmode="numeric" aria-label="Repeat interval";
                        select id="recurrence-frequency" class="text-input recurrence-frequency-select" aria-label="Repeat frequency" {
                            option value="MINUTELY" { "minutes" }
                            option value="HOURLY" { "hours" }
                            option value="DAILY" { "days" }
                            option value="WEEKLY" selected { "weeks" }
                            option value="MONTHLY" { "months" }
                            option value="YEARLY" { "years" }
                        }
                    }
                    div id="recurrence-weekly-section" hidden {
                        div class="repeat-divider" {}
                        div class="repeat-section-label" { "Repeats on" }
                        div class="recurrence-weekdays" id="recurrence-weekdays" {
                            @for (code, narrow, name) in [
                                ("SU", "S", "Sunday"),
                                ("MO", "M", "Monday"),
                                ("TU", "T", "Tuesday"),
                                ("WE", "W", "Wednesday"),
                                ("TH", "T", "Thursday"),
                                ("FR", "F", "Friday"),
                                ("SA", "S", "Saturday")
                            ] {
                                button type="button" class="recurrence-weekday" data-action="recurrence-toggle-day" data-day=(code) aria-label=(name) title=(name) { (narrow) }
                            }
                        }
                    }
                    div id="recurrence-monthly-section" hidden {
                        div class="repeat-divider" {}
                        select id="recurrence-monthly-option" class="text-input recurrence-monthly-select" aria-label="Monthly repeat" {}
                    }
                    div class="repeat-divider" {}
                    div class="repeat-section-label" { "Ends" }
                    div class="recurrence-ends" {
                        div class="recurrence-radio-row" data-end-row="0" {
                            button type="button" class="recurrence-radio-button" data-action="recurrence-end-type" data-end="0" {
                                span class="sort-radio" aria-hidden="true" {}
                                span { "Never" }
                            }
                        }
                        div class="repeat-radio-divider" {}
                        div class="recurrence-radio-row" data-end-row="1" {
                            button type="button" class="recurrence-radio-button" data-action="recurrence-end-type" data-end="1" {
                                span class="sort-radio" aria-hidden="true" {}
                                span { "On" }
                            }
                            button type="button" class="recurrence-date-button" id="recurrence-end-date" data-action="open-recurrence-end-picker" {}
                        }
                        div class="repeat-radio-divider" {}
                        div class="recurrence-radio-row" data-end-row="2" {
                            button type="button" class="recurrence-radio-button" data-action="recurrence-end-type" data-end="2" {
                                span class="sort-radio" aria-hidden="true" {}
                                span { "After" }
                            }
                            input type="number" id="recurrence-count" class="text-input recurrence-count-input" min="1" value="1" inputmode="numeric" aria-label="Number of occurrences";
                            span class="recurrence-occurrence-label" id="recurrence-occurrence-label" { "occurrence" }
                        }
                    }
                }
                div class="modal-footer recurrence-custom-footer" {
                    button type="button" class="btn-text" data-action="close-custom-recurrence" { "Cancel" }
                    button type="button" class="btn-text" data-action="save-custom-recurrence" { "OK" }
                }
            }

            div class="modal-card" id="modal-confirm" hidden {
                div class="modal-header" { h2 id="confirm-title" { "Delete task?" } }
                div class="modal-body" {
                    p id="confirm-text" class="confirm-text" { "" }
                }
                div class="modal-footer" {
                    button type="button" class="btn-text" data-close-modal { "Cancel" }
                    button type="button" class="btn-filled btn-danger" id="confirm-accept" data-action="confirm-accept" { "Delete" }
                }
            }

            (render_sort_drawer(data))

            div class="modal-card" id="modal-caldav" hidden {
                div class="modal-header" {
                    h2 id="caldav-modal-title" { "Add CalDAV account" }
                    button type="button" class="icon-btn" data-close-modal aria-label="Close" { (sym("close", false)) }
                }
                div class="modal-body" {
                    label class="field-label" for="caldav-name" { "Account name" }
                    input type="text" id="caldav-name" class="text-input" placeholder="e.g. Nextcloud" autocomplete="off";
                    label class="field-label" for="caldav-server" { "Server URL" }
                    input type="url" id="caldav-server" class="text-input" placeholder="https://example.com/remote.php/dav/" autocomplete="off" spellcheck="false";
                    div class="field-hint" { "Enter the CalDAV URL for your server." }
                    label class="field-label" for="caldav-username" { "Username" }
                    input type="text" id="caldav-username" class="text-input" autocomplete="username" spellcheck="false";
                    label class="field-label" for="caldav-password" { "Password" }
                    input type="password" id="caldav-password" class="text-input" autocomplete="current-password";
                    label class="field-label" for="caldav-interval" { "Pull refresh" }
                    select id="caldav-interval" class="text-input interval-select" {
                        @for (value, label) in INTERVAL_OPTIONS {
                            option value=(value) selected[*value == 30] { (label) }
                        }
                    }
                    div class="field-hint" { "How often remote changes are pulled for this account." }
                    label class="checkbox-row" {
                        input type="checkbox" id="caldav-insecure";
                        span { "Allow self-signed certificates" }
                    }
                    div class="form-error" id="caldav-error" hidden {}
                }
                div class="modal-footer" {
                    button type="button" class="btn-text" data-close-modal { "Cancel" }
                    button type="button" class="btn-filled" id="caldav-connect" data-action="connect-caldav" { "Connect" }
                }
            }

            div class="modal-card" id="modal-entity" hidden {
                div class="modal-header" { h2 id="entity-modal-title" { "New list" } }
                div class="modal-body" {
                    label class="field-label" for="entity-name" { "Name" }
                    input type="text" id="entity-name" class="text-input" placeholder="Name" autocomplete="off";
                    div class="field-label" { "Color" }
                    div class="color-grid" id="entity-colors" {
                        @for (name, color) in PRESET_COLORS {
                            button type="button" class="color-swatch" data-action="entity-color" data-color=(color) title=(name) aria-label=(name) style=(format!("--swatch: {color};")) {
                                (sym("check", false))
                            }
                        }
                    }
                    div class="field-label" { "Icon" }
                    div class="icon-grid" id="entity-icons" {
                        @for icon in ENTITY_ICONS {
                            button type="button" class="icon-choice" data-action="entity-icon" data-icon=(icon) title=(icon.replace('_', " ")) aria-label=(icon.replace('_', " ")) {
                                (sym(icon, false))
                            }
                        }
                    }
                }
                div class="modal-footer modal-footer-split" {
                    button type="button" class="btn-text btn-danger-text" id="entity-delete" data-action="entity-delete" hidden { "Delete" }
                    div class="modal-footer-right" {
                        button type="button" class="btn-text" data-close-modal { "Cancel" }
                        button type="button" class="btn-filled" data-action="entity-save" { "Save" }
                    }
                }
            }
        }
    }
}

fn render_priority_button(value: i64, label: &str, priority: i64) -> Html {
    let selected = priority == value;
    let class = if selected {
        format!("priority-btn priority-btn-{value} selected")
    } else {
        format!("priority-btn priority-btn-{value}")
    };
    let flag_class = if value > 0 {
        format!("material-symbols-outlined flag-icon flag-{value} filled")
    } else {
        format!("material-symbols-outlined flag-icon flag-{value}")
    };
    html! {
        button type="button" class=(class) data-action="set-priority" data-value=(value) aria-pressed=(if selected { "true" } else { "false" }) {
            span class=(flag_class) aria-hidden="true" { "flag" }
            span class="priority-label" { (label.to_uppercase()) }
        }
    }
}

fn render_subtask_row(sub: &Task) -> Html {
    let row_class = if sub.completed {
        "subtask-row completed"
    } else {
        "subtask-row"
    };
    let recurring = is_recurring(sub);
    let icon = if sub.completed {
        "check_circle"
    } else if recurring {
        "repeat"
    } else {
        "radio_button_unchecked"
    };
    let icon_class = if sub.completed {
        format!("material-symbols-outlined check-icon priority-{} filled", sub.priority)
    } else {
        format!("material-symbols-outlined check-icon priority-{}", sub.priority)
    };
    html! {
        div class=(row_class) data-id=(sub.id) data-completed=(if sub.completed { "true" } else { "false" }) data-recurring=(if recurring { "true" } else { "false" }) {
            button type="button" class="check-btn subtask-check" data-action="toggle-subtask-row" aria-label="Toggle subtask" {
                span class=(icon_class) aria-hidden="true" { (icon) }
            }
            input class="subtask-input" type="text" value=(sub.title) placeholder="Subtask title" autocomplete="off" aria-label="Subtask title";
            button type="button" class="icon-btn icon-btn-sm subtask-remove" data-action="remove-subtask-row" aria-label="Delete subtask" {
                (sym("close", false))
            }
        }
    }
}

fn render_theme_option(value: &str, label: &str, icon: &str) -> Html {
    html! {
        button type="button" class="option-row theme-option" data-action="set-theme" data-theme-value=(value) {
            (sym(icon, false))
            span class="option-label" { (label) }
            span class="material-symbols-outlined option-check" aria-hidden="true" { "check" }
        }
    }
}

fn render_settings_swatch(name: &str, color: &str, selected: bool) -> Html {
    let class = if selected {
        "color-swatch selected"
    } else {
        "color-swatch"
    };
    html! {
        button type="button" class=(class) data-action="set-color" data-color=(color) title=(name) aria-label=(name) style=(format!("--swatch: {color};")) {
            (sym("check", false))
        }
    }
}

/* ---------- Settings screen ---------- */

fn settings_section_title(section: &str) -> &'static str {
    match section {
        "look" => "Look and feel",
        "defaults" => "Task defaults",
        "task-list" => "Task list options",
        "task-edit" => "Task edit screen",
        "date-time" => "Date and time",
        "navigation" => "Navigation drawer",
        "sync" => "Synchronization",
        "backups" => "Backups",
        "advanced" => "Advanced",
        "about" => "About",
        _ => "Settings",
    }
}

fn render_settings_nav_item(
    data: &PageData,
    current: &str,
    section: &str,
    icon: &str,
    title: &str,
    summary: &str,
) -> Html {
    let class = if current == section {
        "settings-row selected"
    } else {
        "settings-row"
    };
    html! {
        a class=(class) href=(settings_url(data, section)) {
            span class="settings-row-icon" { (sym(icon, false)) }
            span class="settings-row-text" {
                span class="settings-row-title" { (title) }
                span class="settings-row-summary" { (summary) }
            }
            span class="material-symbols-outlined settings-row-chevron" aria-hidden="true" { "chevron_right" }
        }
    }
}

fn render_settings_nav(data: &PageData, section: &str) -> Html {
    let back = back_from_settings_url(data);
    html! {
        aside class="settings-nav" {
            header class="settings-topbar" {
                a class="icon-btn" href=(back) title="Back" aria-label="Back to tasks" {
                    (sym("arrow_back", false))
                }
                h1 class="settings-title" { "Settings" }
            }
            div class="settings-nav-scroll" {
                div class="settings-group" {
                    @for account in &data.accounts {
                        a class="settings-row" href=(settings_url(data, "sync")) {
                            span class="settings-row-icon" { (sym("cloud", false)) }
                            span class="settings-row-text" {
                                span class="settings-row-title" { (account.name) }
                                span class="settings-row-summary" { (account.server_url) }
                            }
                            span class="material-symbols-outlined settings-row-chevron" aria-hidden="true" { "chevron_right" }
                        }
                    }
                    button type="button" class="settings-row settings-row-button" data-action="open-caldav-account" {
                        span class="settings-row-icon" { (sym("add", false)) }
                        span class="settings-row-text" {
                            span class="settings-row-title" { "Add account" }
                            span class="settings-row-summary" { "Connect a CalDAV server" }
                        }
                    }
                }
                div class="settings-group" {
                    (render_settings_nav_item(data, section, "look", "palette", "Look and feel", "Theme, colors and startup"))
                    (render_settings_nav_item(data, section, "task-list", "list", "Task list options", "Notes and chips"))
                    (render_settings_nav_item(data, section, "task-edit", "edit", "Task edit screen", "Fields shown when editing"))
                }
                div class="settings-group" {
                    (render_settings_nav_item(data, section, "defaults", "add_task", "Task defaults", "Values for new tasks"))
                    (render_settings_nav_item(data, section, "date-time", "schedule", "Date and time", "Clock format"))
                    (render_settings_nav_item(data, section, "navigation", "menu", "Navigation drawer", "Sidebar sections"))
                }
                div class="settings-group" {
                    (render_settings_nav_item(data, section, "sync", "sync", "Synchronization", "CalDAV accounts and pull intervals"))
                    (render_settings_nav_item(data, section, "backups", "cloud_download", "Backups", "Export tasks, lists and tags"))
                    (render_settings_nav_item(data, section, "advanced", "build", "Advanced", "Maintenance"))
                }
                div class="settings-group" {
                    (render_settings_nav_item(data, section, "about", "info", "About", "Version and links"))
                }
            }
        }
    }
}

fn setting_switch(
    icon: &str,
    title: &str,
    summary: &str,
    key: &str,
    default_on: bool,
) -> Html {
    html! {
        label class="settings-row settings-switch" {
            span class="settings-row-icon" { (sym(icon, false)) }
            span class="settings-row-text" {
                span class="settings-row-title" { (title) }
                span class="settings-row-summary" { (summary) }
            }
            input type="checkbox" class="switch" data-setting=(key) checked[default_on];
        }
    }
}

fn setting_select(
    icon: &str,
    title: &str,
    summary: &str,
    key: &str,
    options: &[(&str, &str)],
) -> Html {
    html! {
        label class="settings-row settings-select-row" {
            span class="settings-row-icon" { (sym(icon, false)) }
            span class="settings-row-text" {
                span class="settings-row-title" { (title) }
                span class="settings-row-summary" { (summary) }
            }
            select class="settings-select" data-setting=(key) {
                @for (value, label) in options {
                    option value=(value) { (label) }
                }
            }
        }
    }
}

fn render_settings_detail(data: &PageData, section: &str) -> Html {
    let back = if section == "home" {
        back_from_settings_url(data)
    } else {
        settings_url(data, "home")
    };
    let content = match section {
        "look" => html! {
            div class="settings-detail-group" {
                div class="settings-detail-label" { "Theme" }
                div class="settings-card" {
                    div class="option-list" id="theme-options" {
                        (render_theme_option("system", "System default", "brightness_auto"))
                        (render_theme_option("light", "Light", "light_mode"))
                        (render_theme_option("dark", "Dark", "dark_mode"))
                        (render_theme_option("black", "Black", "contrast"))
                    }
                }
            }
            div class="settings-detail-group" {
                div class="settings-detail-label" { "Theme color" }
                div class="settings-card settings-card-padded" {
                    div class="color-grid" id="settings-colors" {
                        @for (name, color) in PRESET_COLORS {
                            (render_settings_swatch(name, color, *color == "#2196F3"))
                        }
                    }
                }
            }
            div class="settings-detail-group" {
                div class="settings-detail-label" { "On launch" }
                div class="settings-group" {
                    (setting_switch("history", "Open last viewed list", "Return to the last list or filter when the app starts.", "openLastViewedList", false))
                }
            }
        },
        "defaults" => html! {
            div class="settings-detail-group" {
                div class="settings-detail-label" { "New task defaults" }
                div class="settings-group" {
                    label class="settings-row settings-select-row" {
                        span class="settings-row-icon" { (sym("list", false)) }
                        span class="settings-row-text" {
                            span class="settings-row-title" { "Default list" }
                            span class="settings-row-summary" { "Used for new tasks outside a list view." }
                        }
                        select class="settings-select" data-setting="defaultListId" {
                            option value="" { "No default" }
                            @for list in &data.lists {
                                option value=(list.id) { (list.name) }
                            }
                        }
                    }
                    (setting_select("flag", "Default priority", "Priority applied to new tasks.", "defaultPriority", &[("0", "None"), ("1", "Low"), ("2", "Medium"), ("3", "High")]))
                    (setting_select("schedule", "Default due date", "Due date applied to new tasks.", "defaultDue", &[("none", "No due date"), ("today", "Today"), ("tomorrow", "Tomorrow"), ("week", "Next week")]))
                    (setting_select("repeat", "Default repeat", "Repeat rule applied to new tasks.", "defaultRecurrence", &[("", "Does not repeat"), ("daily", "Daily"), ("weekly", "Weekly"), ("monthly", "Monthly"), ("yearly", "Yearly")]))
                }
            }
        },
        "task-list" => html! {
            div class="settings-detail-group" {
                div class="settings-detail-label" { "Task list" }
                div class="settings-group" {
                    (setting_switch("description", "Show notes", "Show task notes under the title in the list.", "showNotes", true))
                    (setting_switch("label", "Show tag chips", "Show tags as chips on task rows.", "showTagChips", true))
                    (setting_switch("location_on", "Show place chips", "Show places as chips on task rows.", "showPlaceChips", true))
                }
            }
        },
        "task-edit" => html! {
            div class="settings-detail-group" {
                div class="settings-detail-label" { "Visible fields" }
                div class="settings-group" {
                    (setting_switch("notifications", "Show reminders", "Show the reminders card in the editor.", "showReminders", true))
                    (setting_switch("repeat", "Show repeat", "Show the repeat rule row in the editor.", "showRepeat", true))
                    (setting_switch("label", "Show tags", "Show the tags card in the editor.", "showTags", true))
                    (setting_switch("flag", "Show priority", "Show the priority selector in the editor.", "showPriority", true))
                    (setting_switch("description", "Show description", "Show the description card in the editor.", "showDescription", true))
                    (setting_switch("subdirectory_arrow_right", "Show subtasks", "Show subtasks in the editor.", "showSubtasks", true))
                }
            }
        },
        "date-time" => html! {
            div class="settings-detail-group" {
                div class="settings-detail-label" { "Clock" }
                div class="settings-group" {
                    (setting_switch("schedule", "Use 24-hour time", "Show times as 14:30 instead of 2:30 PM.", "use24Hour", false))
                }
            }
        },
        "navigation" => html! {
            div class="settings-detail-group" {
                div class="settings-detail-label" { "Sidebar sections" }
                div class="settings-group" {
                    (setting_switch("today", "Show Today", "Show the Today filter in the sidebar.", "navToday", true))
                    (setting_switch("schedule", "Show Upcoming", "Show the Upcoming filter in the sidebar.", "navUpcoming", true))
                    (setting_switch("all_inbox", "Show All Tasks", "Show the All Tasks filter in the sidebar.", "navAll", true))
                    (setting_switch("history", "Show Completed", "Show the Completed filter in the sidebar.", "navCompleted", true))
                    (setting_switch("label", "Show Tags", "Show the Tags section in the sidebar.", "navTags", true))
                    (setting_switch("location_on", "Show Places", "Show the Places section in the sidebar.", "navPlaces", true))
                    (setting_switch("list", "Show Lists", "Show the Lists section in the sidebar.", "navLists", true))
                }
            }
        },
        "sync" => html! {
            div class="settings-detail-group" {
                div class="settings-card settings-card-padded settings-sync-header" {
                    div class="settings-sync-text" {
                        div class="settings-action-title" { "Sync now" }
                        div class="settings-action-summary" { "Local changes push automatically. Each account pulls on its own interval." }
                    }
                    button type="button" class="btn-tonal" data-action="sync-all" {
                        (sym("sync", false))
                        span { "Sync all" }
                    }
                }
            }
            div class="settings-detail-group" {
                div class="settings-detail-label" { "CalDAV accounts" }
                div class="account-list" id="caldav-accounts" {
                    @if data.accounts.is_empty() {
                        div class="settings-hint" { "No CalDAV accounts connected." }
                    }
                    @for account in &data.accounts {
                        div class="account-row" {
                            span class="material-symbols-outlined account-icon" aria-hidden="true" { "cloud" }
                            div class="account-info" {
                                div class="account-name" { (account.name) }
                                div class="account-url" { (account.server_url) }
                                label class="account-interval" {
                                    span { "Pull" }
                                    select class="interval-select" data-account-interval data-id=(account.id) aria-label="Pull refresh interval" {
                                        @for (value, label) in INTERVAL_OPTIONS {
                                            option value=(value) selected[account.sync_interval_secs == *value] { (label) }
                                        }
                                        @if !INTERVAL_OPTIONS.iter().any(|(value, _)| *value == account.sync_interval_secs) {
                                            option value=(account.sync_interval_secs) selected { (format!("{} seconds", account.sync_interval_secs)) }
                                        }
                                    }
                                }
                            }
                            button type="button" class="icon-btn icon-btn-sm" data-action="edit-account" data-id=(account.id) title="Edit account" aria-label="Edit account" {
                                (sym("edit", false))
                            }
                            button type="button" class="icon-btn icon-btn-sm" data-action="sync-all" title="Sync now" aria-label="Sync now" {
                                (sym("sync", false))
                            }
                            button type="button" class="icon-btn icon-btn-sm" data-action="remove-account" data-id=(account.id) data-name=(account.name) title="Remove account" aria-label="Remove account" {
                                (sym("delete", false))
                            }
                        }
                    }
                    div class="account-actions" {
                        button type="button" class="btn-tonal" data-action="open-caldav-account" {
                            (sym("add", false))
                            span { "Add CalDAV account" }
                        }
                    }
                }
            }
        },
        "backups" => html! {
            div class="settings-detail-group" {
                div class="settings-detail-label" { "Backups" }
                div class="settings-card settings-card-padded" {
                    div class="settings-action-row" {
                        span class="settings-row-icon" { (sym("cloud_download", false)) }
                        span class="settings-action-text" {
                            span class="settings-action-title" { "Export backup" }
                            span class="settings-action-summary" { "Download lists, tags, places and tasks as a JSON file. Account passwords are not included." }
                        }
                        button type="button" class="btn-tonal" data-action="export-backup" { "Export" }
                    }
                }
            }
        },
        "advanced" => html! {
            div class="settings-detail-group" {
                div class="settings-detail-label" { "Maintenance" }
                div class="settings-group" {
                    div class="settings-row settings-action-row" {
                        span class="settings-row-icon" { (sym("delete_sweep", false)) }
                        span class="settings-row-text" {
                            span class="settings-row-title" { "Clear completed tasks" }
                            span class="settings-row-summary" { "Delete tasks marked completed. CalDAV deletions sync automatically." }
                        }
                        button type="button" class="btn-text" data-action="clear-completed" { "Clear" }
                    }
                    div class="settings-row settings-action-row" {
                        span class="settings-row-icon" { (sym("restart_alt", false)) }
                        span class="settings-row-text" {
                            span class="settings-row-title" { "Reset local preferences" }
                            span class="settings-row-summary" { "Reset theme, defaults and display options in this browser." }
                        }
                        button type="button" class="btn-text" data-action="reset-settings" { "Reset" }
                    }
                }
            }
        },
        "about" => html! {
            div class="settings-detail-group" {
                div class="settings-card settings-card-padded about-card" {
                    div class="about-logo" { (sym("checklist", false)) }
                    div class="about-name" { "Tasks" }
                    div class="about-version" { (format!("Version {}", env!("CARGO_PKG_VERSION"))) }
                    div class="about-description" { "A local web UI in Rust modeled on the Tasks.org frontend." }
                }
            }
            div class="settings-detail-group" {
                div class="settings-group" {
                    a class="settings-row" href="https://tasks.org" target="_blank" rel="noopener" {
                        span class="settings-row-icon" { (sym("public", false)) }
                        span class="settings-row-text" {
                            span class="settings-row-title" { "Tasks.org" }
                            span class="settings-row-summary" { "Documentation and support" }
                        }
                        span class="material-symbols-outlined settings-row-chevron" aria-hidden="true" { "open_in_new" }
                    }
                    a class="settings-row" href="https://github.com/tasks/tasks" target="_blank" rel="noopener" {
                        span class="settings-row-icon" { (sym("code", false)) }
                        span class="settings-row-text" {
                            span class="settings-row-title" { "tasks/tasks on GitHub" }
                            span class="settings-row-summary" { "Original Android, iOS and desktop app" }
                        }
                        span class="material-symbols-outlined settings-row-chevron" aria-hidden="true" { "open_in_new" }
                    }
                }
            }
        },
        _ => html! {},
    };

    html! {
        section class="settings-detail" {
            header class="settings-topbar" {
                a class="icon-btn" href=(back) title="Back" aria-label="Back" {
                    (sym("arrow_back", false))
                }
                h1 class="settings-title" { (if section == "home" { "Settings" } else { settings_section_title(section) }) }
            }
            div class="settings-detail-scroll" {
                @if section == "home" {
                    div class="settings-placeholder" {
                        span class="material-symbols-outlined placeholder-icon" aria-hidden="true" { "settings" }
                        div class="settings-placeholder-title" { "Settings" }
                        div class="settings-placeholder-text" { "Select a setting to configure." }
                    }
                } @else {
                    div class="settings-detail-content" {
                        (content)
                    }
                }
            }
        }
    }
}


/* ---------- Sort drawer ---------- */

const GROUP_OPTIONS: &[(&str, &str)] = &[
    ("none", "None"),
    ("due", "Due date"),
    ("start", "Start date"),
    ("priority", "Importance"),
    ("updated", "Modified"),
    ("created", "Created"),
    ("list", "List"),
];

const SORT_OPTIONS: &[(&str, &str)] = &[
    ("due", "Due date"),
    ("start", "Start date"),
    ("priority", "Importance"),
    ("title", "Alphabetical"),
    ("updated", "Modified"),
    ("auto", "Auto"),
    ("created", "Created"),
    ("manual", "My order"),
];

const SUBTASK_OPTIONS: &[(&str, &str)] = &[
    ("manual", "My order"),
    ("due", "Due date"),
    ("start", "Start date"),
    ("priority", "Importance"),
    ("title", "Alphabetical"),
    ("updated", "Modified"),
    ("auto", "Auto"),
    ("created", "Created"),
];

const COMPLETED_OPTIONS: &[(&str, &str)] = &[
    ("completed", "Completed"),
    ("due", "Due date"),
    ("start", "Start date"),
    ("priority", "Importance"),
    ("title", "Alphabetical"),
    ("updated", "Modified"),
    ("created", "Created"),
];

fn option_label(options: &[(&str, &str)], value: &str) -> String {
    options
        .iter()
        .find(|(key, _)| *key == value)
        .map(|(_, label)| (*label).to_string())
        .unwrap_or_else(|| value.to_string())
}

fn render_sort_row(
    icon: &str,
    title: &str,
    body: &str,
    ordering: Option<(&str, bool, bool)>,
    picker: &str,
) -> Html {
    html! {
        div class="sort-row" data-action="sort-open-picker" data-panel=(picker) role="button" tabindex="0" {
            span class="material-symbols-outlined sort-row-icon" aria-hidden="true" { (icon) }
            div class="sort-row-text" {
                div class="sort-row-title" { (title) }
                div class="sort-row-body" { (body) }
            }
            @if let Some((field, ascending, show)) = ordering {
                @if show {
                    button type="button" class="btn-tonal sort-order-btn" data-action="sort-toggle" data-field=(field) data-current=(if ascending { "true" } else { "false" }) {
                        (sym(if ascending { "arrow_upward" } else { "arrow_downward" }, false))
                        span { (if ascending { "Ascending" } else { "Descending" }) }
                    }
                }
            }
        }
    }
}

fn render_sort_switch(title: &str, field: &str, checked: bool) -> Html {
    html! {
        label class="sort-switch-row" {
            span class="sort-switch-label" { (title) }
            input type="checkbox" class="switch" data-sort-bool=(field) data-current=(if checked { "true" } else { "false" }) checked[checked];
        }
    }
}

fn render_sort_picker_panel(
    panel: &str,
    title: &str,
    options: &[(&str, &str)],
    current: &str,
    field: &str,
) -> Html {
    html! {
        div class="sort-panel" data-sort-panel=(panel) hidden {
            div class="modal-header sort-header" {
                button type="button" class="icon-btn" data-action="sort-picker-back" aria-label="Back" {
                    (sym("arrow_back", false))
                }
                h2 { (title) }
            }
            div class="modal-body sort-options" {
                @for (value, label) in options {
                    button type="button" class=(if *value == current { "sort-option selected" } else { "sort-option" }) data-action="sort-set" data-field=(field) data-value=(value) {
                        span class="sort-radio" aria-hidden="true" {}
                        span class="sort-option-label" { (label) }
                    }
                }
            }
        }
    }
}

fn render_sort_drawer(data: &PageData) -> Html {
    let settings = &data.sort_settings;
    let searching = data.view == View::Search;
    let group_label = option_label(GROUP_OPTIONS, &settings.group);
    let sort_label = option_label(SORT_OPTIONS, &settings.sort);
    let subtask_label = option_label(SUBTASK_OPTIONS, &settings.subtask_sort);
    let completed_label = option_label(COMPLETED_OPTIONS, &settings.completed_sort);
    html! {
        div class="modal-card sort-sheet" id="modal-sort" hidden {
            div class="sort-grabber" aria-hidden="true" {}
            div class="sort-panel" data-sort-panel="main" {
                div class="modal-header sort-header" {
                    h2 { "Sort" }
                    button type="button" class="icon-btn" data-close-modal aria-label="Close" {
                        (sym("close", false))
                    }
                }
                div class="modal-body sort-main-body" {
                    @if !searching {
                        (render_sort_row("expand_circle_down", "Grouping", &group_label, Some(("group_asc", settings.group_asc, settings.group != "none")), "group"))
                    }
                    (render_sort_row("swap_vert", "Sorting", &sort_label, Some(("sort_asc", settings.sort_asc, settings.sort != "manual")), "sort"))
                    @if !searching {
                        @if settings.sort != "manual" {
                            (render_sort_row("subdirectory_arrow_right", "Subtasks", &subtask_label, Some(("subtask_asc", settings.subtask_asc, settings.subtask_sort != "manual")), "subtask"))
                        }
                        @if settings.show_completed && settings.completed_at_bottom {
                            (render_sort_row("check_circle", "Completed", &completed_label, Some(("completed_asc", settings.completed_asc, true)), "completed"))
                        }
                        div class="sort-divider" {}
                        (render_sort_switch("Show unstarted", "show_unstarted", settings.show_unstarted))
                        (render_sort_switch("Show completed", "show_completed", settings.show_completed))
                        @if settings.show_completed {
                            (render_sort_switch("Show completed subtasks", "show_completed_subtasks", settings.show_completed_subtasks))
                            (render_sort_switch("Completed tasks at bottom", "completed_at_bottom", settings.completed_at_bottom))
                        }
                    } @else {
                        div class="sort-divider" {}
                        (render_sort_switch("Show unstarted", "show_unstarted", settings.show_unstarted))
                        (render_sort_switch("Show completed", "show_completed", settings.show_completed))
                        @if settings.show_completed {
                            (render_sort_switch("Completed tasks at bottom", "completed_at_bottom", settings.completed_at_bottom))
                        }
                    }
                }
            }
            @if !searching {
                (render_sort_picker_panel("group", "Grouping", GROUP_OPTIONS, &settings.group, "group"))
            }
            (render_sort_picker_panel("sort", "Sorting", SORT_OPTIONS, &settings.sort, "sort"))
            @if !searching {
                (render_sort_picker_panel("subtask", "Subtasks", SUBTASK_OPTIONS, &settings.subtask_sort, "subtask_sort"))
                (render_sort_picker_panel("completed", "Completed", COMPLETED_OPTIONS, &settings.completed_sort, "completed_sort"))
            }
        }
    }
}
