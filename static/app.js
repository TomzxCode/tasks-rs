(() => {
  'use strict';

  const DEFAULT_SETTINGS = {
    theme: 'system',
    color: '#2196F3',
    openLastViewedList: false,
    lastView: '',
    defaultListId: '',
    defaultPriority: 0,
    defaultDue: 'none',
    defaultRecurrence: '',
    showNotes: true,
    showTagChips: true,
    showPlaceChips: true,
    showReminders: true,
    showRepeat: true,
    showTags: true,
    showPriority: true,
    showDescription: true,
    showSubtasks: true,
    use24Hour: false,
    navToday: true,
    navUpcoming: true,
    navAll: true,
    navCompleted: true,
    navTags: true,
    navPlaces: true,
    navLists: true,
  };
  const SETTINGS_KEY = 'tasks-rs-settings';
  const SIDEBAR_KEY = 'tasks-rs-sidebar-collapsed';
  const SECTIONS_KEY = 'tasks-rs-sections';
  const GROUPS_KEY = 'tasks-rs-drawer-groups';
  const SEARCH_RETURN_KEY = 'tasks-rs-search-return';
  const SYNC_POLL_INTERVAL = 5000;

  let state = { lists: [], tags: [], places: [], accounts: [], today: '', revision: 0 };
  let settings = loadSettings();
  let snackbarTimer = null;
  let snackbarUndo = null;
  let confirmCallback = null;
  let dateModalTarget = 'due';
  let entityModal = { entity: 'list', id: null, color: '#2196F3', icon: 'list' };
  let searchDebounce = null;
  let navSeq = 0;
  let bootstrapped = false;

  function $(selector, root = document) {
    return root.querySelector(selector);
  }

  function $all(selector, root = document) {
    return Array.from(root.querySelectorAll(selector));
  }

  function getApp() {
    return document.getElementById('app');
  }

  function iconSpan(name, extraClass = '') {
    const span = document.createElement('span');
    span.className = 'material-symbols-outlined' + (extraClass ? ' ' + extraClass : '');
    span.setAttribute('aria-hidden', 'true');
    span.textContent = name;
    return span;
  }

  function loadSettings() {
    const base = { ...DEFAULT_SETTINGS };
    try {
      const stored = JSON.parse(localStorage.getItem(SETTINGS_KEY) || '{}');
      if (!stored || typeof stored !== 'object') return base;
      if (['system', 'light', 'dark', 'black'].includes(stored.theme)) base.theme = stored.theme;
      if (typeof stored.color === 'string' && stored.color) base.color = stored.color;
      if (typeof stored.openLastViewedList === 'boolean') base.openLastViewedList = stored.openLastViewedList;
      if (typeof stored.lastView === 'string') base.lastView = stored.lastView;
      if (stored.defaultListId != null) base.defaultListId = String(stored.defaultListId);
      if (stored.defaultPriority != null) base.defaultPriority = Number(stored.defaultPriority) || 0;
      if (['none', 'today', 'tomorrow', 'week'].includes(stored.defaultDue)) base.defaultDue = stored.defaultDue;
      if (['', 'daily', 'weekly', 'monthly', 'yearly'].includes(stored.defaultRecurrence)) {
        base.defaultRecurrence = stored.defaultRecurrence || '';
      }
      const booleans = [
        'showNotes', 'showTagChips', 'showPlaceChips',
        'showReminders', 'showRepeat', 'showTags', 'showPriority', 'showDescription', 'showSubtasks',
        'use24Hour',
        'navToday', 'navUpcoming', 'navAll', 'navCompleted', 'navTags', 'navPlaces', 'navLists',
      ];
      for (const key of booleans) {
        if (typeof stored[key] === 'boolean') base[key] = stored[key];
      }
      return base;
    } catch (error) {
      return base;
    }
  }

  function saveSettings() {
    try {
      localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings));
    } catch (error) {}
  }

  function loadState() {
    const node = document.getElementById('app-data');
    if (!node) return;
    try {
      const parsed = JSON.parse(node.textContent || '{}');
      state = {
        lists: Array.isArray(parsed.lists) ? parsed.lists : [],
        tags: Array.isArray(parsed.tags) ? parsed.tags : [],
        places: Array.isArray(parsed.places) ? parsed.places : [],
        accounts: Array.isArray(parsed.accounts) ? parsed.accounts : [],
        today: parsed.today || '',
        revision: typeof parsed.revision === 'number' ? parsed.revision : 0,
      };
    } catch (error) {
      state = { lists: [], tags: [], places: [], accounts: [], today: '', revision: 0 };
    }
  }

  function itemsFor(entity) {
    if (entity === 'list') return state.lists;
    if (entity === 'tag') return state.tags;
    if (entity === 'place') return state.places;
    return [];
  }

  function findById(list, id) {
    return list.find((item) => item.id === Number(id));
  }

  /* ---------- Theme and accent color ---------- */

  function effectiveDark() {
    if (settings.theme === 'dark' || settings.theme === 'black') return true;
    if (settings.theme === 'light') return false;
    return window.matchMedia('(prefers-color-scheme: dark)').matches;
  }

  function hexToRgb(hex) {
    const value = hex.replace('#', '');
    return [
      parseInt(value.slice(0, 2), 16),
      parseInt(value.slice(2, 4), 16),
      parseInt(value.slice(4, 6), 16),
    ];
  }

  function rgbToHsl(r, g, b) {
    r /= 255;
    g /= 255;
    b /= 255;
    const max = Math.max(r, g, b);
    const min = Math.min(r, g, b);
    let h = 0;
    let s = 0;
    const l = (max + min) / 2;
    if (max !== min) {
      const d = max - min;
      s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
      if (max === r) h = (g - b) / d + (g < b ? 6 : 0);
      else if (max === g) h = (b - r) / d + 2;
      else h = (r - g) / d + 4;
      h /= 6;
    }
    return [h * 360, s * 100, l * 100];
  }

  function hslToHex(h, s, l) {
    h = ((h % 360) + 360) % 360;
    s = Math.max(0, Math.min(100, s)) / 100;
    l = Math.max(0, Math.min(100, l)) / 100;
    const c = (1 - Math.abs(2 * l - 1)) * s;
    const x = c * (1 - Math.abs(((h / 60) % 2) - 1));
    const m = l - c / 2;
    let r = 0;
    let g = 0;
    let b = 0;
    if (h < 60) [r, g, b] = [c, x, 0];
    else if (h < 120) [r, g, b] = [x, c, 0];
    else if (h < 180) [r, g, b] = [0, c, x];
    else if (h < 240) [r, g, b] = [0, x, c];
    else if (h < 300) [r, g, b] = [x, 0, c];
    else [r, g, b] = [c, 0, x];
    const toHex = (v) =>
      Math.round((v + m) * 255)
        .toString(16)
        .padStart(2, '0');
    return '#' + toHex(r) + toHex(g) + toHex(b);
  }

  function contentColorFor(hex) {
    const [r, g, b] = hexToRgb(hex);
    const luminance = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
    return luminance > 0.62 ? '#1A1C1E' : '#FFFFFF';
  }

  function tonalFromHex(hex, mode, tone) {
    const [r, g, b] = hexToRgb(hex);
    const [h, s] = rgbToHsl(r, g, b);
    const sat = s < 6 ? 0 : Math.min(100, Math.max(24, s * (mode === 'dark' ? 0.78 : 0.9)));
    return hslToHex(h, sat, tone);
  }

  function applySettings() {
    const root = document.documentElement;
    if (settings.theme === 'light' || settings.theme === 'dark' || settings.theme === 'black') {
      root.dataset.theme = settings.theme;
    } else {
      delete root.dataset.theme;
    }
    const color = (settings.color || DEFAULT_SETTINGS.color).toUpperCase();
    if (color === DEFAULT_SETTINGS.color.toUpperCase()) {
      root.style.removeProperty('--primary');
      root.style.removeProperty('--on-primary');
      root.style.removeProperty('--primary-container');
      root.style.removeProperty('--on-primary-container');
      root.style.removeProperty('--inverse-primary');
    } else {
      const dark = effectiveDark();
      const mode = dark ? 'dark' : 'light';
      const primary = tonalFromHex(color, mode, dark ? 80 : 40);
      const primaryContainer = tonalFromHex(color, mode, dark ? 30 : 90);
      const inversePrimary = tonalFromHex(color, dark ? 'light' : 'dark', dark ? 40 : 80);
      root.style.setProperty('--primary', primary);
      root.style.setProperty('--on-primary', contentColorFor(primary));
      root.style.setProperty('--primary-container', primaryContainer);
      root.style.setProperty('--on-primary-container', contentColorFor(primaryContainer));
      root.style.setProperty('--inverse-primary', inversePrimary);
    }
    updateSettingsSelection();
  }

  function updateSettingsSelection() {
    $all('#theme-options .theme-option').forEach((option) => {
      option.classList.toggle('selected', option.dataset.themeValue === settings.theme);
    });
    const currentColor = (settings.color || DEFAULT_SETTINGS.color).toUpperCase();
    $all('#settings-colors .color-swatch').forEach((swatch) => {
      swatch.classList.toggle('selected', (swatch.dataset.color || '').toUpperCase() === currentColor);
    });
  }

  function syncSettingsControls() {
    $all('[data-setting]').forEach((control) => {
      const key = control.dataset.setting;
      if (!key) return;
      if (control.type === 'checkbox') {
        control.checked = Boolean(settings[key]);
      } else {
        const value = settings[key] == null ? '' : String(settings[key]);
        control.value = value;
        if (control.tagName === 'SELECT' && control.value !== value) control.value = '';
      }
    });
  }

  function applyNavigationVisibility() {
    const filters = [
      ['navToday', 'view=today'],
      ['navUpcoming', 'view=upcoming'],
      ['navAll', 'view=all'],
      ['navCompleted', 'view=completed'],
    ];
    filters.forEach(([key, needle]) => {
      const hide = !settings[key];
      $all('.drawer-filter-item').forEach((item) => {
        if ((item.getAttribute('href') || '').includes(needle)) {
          item.dataset.navHidden = hide ? '1' : '0';
          item.hidden = hide;
        }
      });
    });
    const groups = [
      ['navTags', 'tags'],
      ['navPlaces', 'places'],
      ['navLists', 'lists'],
    ];
    groups.forEach(([key, groupName]) => {
      const group = $(`.drawer-group[data-group="${groupName}"]`);
      if (group) {
        const hide = !settings[key];
        group.dataset.navHidden = hide ? '1' : '0';
        group.hidden = hide;
      }
    });
  }

  function refreshEditorDueDisplay() {
    const value = $('#editor-due-value');
    if (!value) return;
    const date = $('#editor-due-date')?.value || '';
    const time = $('#editor-due-time')?.value || '';
    const row = $('#editor-due-row');
    value.textContent = date ? dueDisplay(date, time) : 'No due date';
    const overdue = Boolean(date) && dayDiff(date, todayStr()) < 0;
    value.classList.toggle('muted', !date);
    value.classList.toggle('error-text', overdue);
    if (row) {
      row.classList.toggle('error', overdue);
      row.style.setProperty('--row-tint', overdue ? 'var(--error)' : '');
    }
  }

  function refreshEditorRecurrenceDisplay() {
    const value = $('#editor-recurrence-value');
    if (!value) return;
    const recurrence = $('#editor-recurrence')?.value || '';
    value.textContent = RECURRENCE_LABELS[recurrence] || recurrence;
    value.classList.toggle('muted', !recurrence);
  }

  function applyTimeFormat() {
    $all('[data-format-time]').forEach((element) => {
      const raw = element.dataset.formatTime;
      if (raw) element.textContent = formatClockTime(raw);
    });
    if (getForm()) {
      refreshEditorDueDisplay();
      if ($('#reminders-list')) renderReminderRows(getReminders());
    }
  }

  function applyClientSettings() {
    applySettings();
    syncSettingsControls();
    const root = document.documentElement;
    root.classList.toggle('hide-notes', !settings.showNotes);
    root.classList.toggle('hide-tag-chips', !settings.showTagChips);
    root.classList.toggle('hide-place-chips', !settings.showPlaceChips);
    root.classList.toggle('hide-editor-reminders', !settings.showReminders);
    root.classList.toggle('hide-editor-repeat', !settings.showRepeat);
    root.classList.toggle('hide-editor-tags', !settings.showTags);
    root.classList.toggle('hide-editor-priority', !settings.showPriority);
    root.classList.toggle('hide-editor-description', !settings.showDescription);
    root.classList.toggle('hide-editor-subtasks', !settings.showSubtasks);
    applyNavigationVisibility();
    applyTimeFormat();
  }

  function applyNewTaskDefaults() {
    const form = getForm();
    if (!form || form.dataset.new !== 'true') return;
    const app = getApp();
    const view = app ? app.dataset.view : '';
    if (settings.defaultListId && !view.startsWith('list-')) {
      const list = state.lists.find((item) => String(item.id) === String(settings.defaultListId));
      if (list) {
        setEditorValue('#editor-list-id', list.id);
        const name = $('#editor-list-name');
        if (name) name.textContent = list.name;
        const icon = $('#editor-list-icon');
        if (icon) icon.style.setProperty('--row-tint', list.color);
        const glyph = $('#editor-list-icon-glyph');
        if (glyph) glyph.textContent = list.icon;
      }
    }
    const priority = Number(settings.defaultPriority || 0);
    if (priority && Number($('#editor-priority')?.value || 0) === 0) {
      setPriority(String(priority));
    }
    if (settings.defaultDue && settings.defaultDue !== 'none' && !$('#editor-due-date')?.value) {
      const offsets = { today: 0, tomorrow: 1, week: 7 };
      const offset = offsets[settings.defaultDue];
      if (offset !== undefined) {
        setEditorValue('#editor-due-date', addDays(todayStr(), offset));
        setEditorValue('#editor-due-time', '');
        refreshEditorDueDisplay();
      }
    }
    if (settings.defaultRecurrence && !$('#editor-recurrence')?.value) {
      setEditorValue('#editor-recurrence', settings.defaultRecurrence);
      refreshEditorRecurrenceDisplay();
    }
  }

  /* ---------- Local date helpers ---------- */

  function pad2(value) {
    return String(value).padStart(2, '0');
  }

  function ymdLocal(date) {
    return `${date.getFullYear()}-${pad2(date.getMonth() + 1)}-${pad2(date.getDate())}`;
  }

  function todayStr() {
    return state.today || ymdLocal(new Date());
  }

  function splitYmd(value) {
    const [year, month, day] = value.split('-').map(Number);
    return { year, month, day };
  }

  function dayDiff(dateA, dateB) {
    const a = splitYmd(dateA);
    const b = splitYmd(dateB);
    const msA = Date.UTC(a.year, a.month - 1, a.day);
    const msB = Date.UTC(b.year, b.month - 1, b.day);
    return Math.round((msA - msB) / 86400000);
  }

  function addDays(value, days) {
    const parts = splitYmd(value);
    const date = new Date(Date.UTC(parts.year, parts.month - 1, parts.day + days));
    return `${date.getUTCFullYear()}-${pad2(date.getUTCMonth() + 1)}-${pad2(date.getUTCDate())}`;
  }

  const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

  function humanDate(value, base = todayStr()) {
    const diff = dayDiff(value, base);
    if (diff === 0) return 'Today';
    if (diff === 1) return 'Tomorrow';
    if (diff === -1) return 'Yesterday';
    const date = splitYmd(value);
    const baseDate = splitYmd(base);
    const label = `${MONTHS[date.month - 1]} ${date.day}`;
    return date.year === baseDate.year ? label : `${label}, ${date.year}`;
  }

  function formatClockTime(value) {
    if (!value) return '';
    const [hourRaw, minuteRaw] = value.split(':').map(Number);
    const hour = (hourRaw || 0) % 24;
    const minute = minuteRaw || 0;
    if (settings.use24Hour) {
      return `${pad2(hour)}:${pad2(minute)}`;
    }
    const suffix = hour < 12 ? 'AM' : 'PM';
    const displayHour = hour % 12 === 0 ? 12 : hour % 12;
    return `${displayHour}:${pad2(minute)} ${suffix}`;
  }

  function dueDisplay(date, time) {
    if (!date) return 'No due date';
    const base = humanDate(date);
    return time ? `${base} at ${formatClockTime(time)}` : base;
  }

  function reminderDisplay(value) {
    const [date, time] = value.split('T');
    if (!date) return value;
    const base = humanDate(date);
    return time ? `${base} at ${formatClockTime(time)}` : base;
  }

  /* ---------- Sidebar state ---------- */

  function applySidebarState() {
    const app = getApp();
    if (!app) return;
    const wide = window.matchMedia('(min-width: 901px)').matches;
    if (wide) {
      app.classList.toggle('sidebar-collapsed', localStorage.getItem(SIDEBAR_KEY) === '1');
      app.classList.remove('drawer-open');
    } else {
      app.classList.remove('sidebar-collapsed');
    }
  }

  function toggleSidebar() {
    const app = getApp();
    if (!app) return;
    if (window.matchMedia('(min-width: 901px)').matches) {
      const collapsed = app.classList.toggle('sidebar-collapsed');
      localStorage.setItem(SIDEBAR_KEY, collapsed ? '1' : '0');
    } else {
      app.classList.toggle('drawer-open');
    }
  }

  function loadMap(key) {
    try {
      const value = JSON.parse(localStorage.getItem(key) || '{}');
      return value && typeof value === 'object' ? value : {};
    } catch (error) {
      return {};
    }
  }

  function saveMap(key, value) {
    try {
      localStorage.setItem(key, JSON.stringify(value));
    } catch (error) {}
  }

  function applyDrawerGroupState() {
    const collapsed = loadMap(GROUPS_KEY);
    $all('.drawer-group').forEach((group) => {
      const name = group.dataset.group;
      const isCollapsed = Boolean(collapsed[name]);
      group.classList.toggle('collapsed', isCollapsed);
      const toggle = group.querySelector('.drawer-header-toggle');
      if (toggle) toggle.setAttribute('aria-expanded', isCollapsed ? 'false' : 'true');
    });
  }

  function applySectionState() {
    const collapsed = loadMap(SECTIONS_KEY);
    $all('.task-section[data-section]').forEach((section) => {
      const header = section.querySelector('.section-header');
      if (!header) return;
      const key = header.dataset.sectionKey;
      const isCollapsed = Boolean(collapsed[key]);
      section.classList.toggle('collapsed', isCollapsed);
      header.setAttribute('aria-expanded', isCollapsed ? 'false' : 'true');
    });
  }

  function toggleSection(button) {
    const section = button.closest('.task-section');
    if (!section) return;
    const isCollapsed = section.classList.toggle('collapsed');
    button.setAttribute('aria-expanded', isCollapsed ? 'false' : 'true');
    const key = button.dataset.sectionKey;
    const collapsed = loadMap(SECTIONS_KEY);
    if (isCollapsed) collapsed[key] = true;
    else delete collapsed[key];
    saveMap(SECTIONS_KEY, collapsed);
  }

  function toggleDrawerGroup(button) {
    const group = button.closest('.drawer-group');
    if (!group) return;
    const isCollapsed = group.classList.toggle('collapsed');
    button.setAttribute('aria-expanded', isCollapsed ? 'false' : 'true');
    const name = group.dataset.group;
    const collapsed = loadMap(GROUPS_KEY);
    if (isCollapsed) collapsed[name] = true;
    else delete collapsed[name];
    saveMap(GROUPS_KEY, collapsed);
  }

  /* ---------- Snackbar and modals ---------- */

  function showSnackbar(text, undo) {
    const bar = $('#snackbar');
    if (!bar) return;
    $('#snackbar-text').textContent = text;
    const action = $('#snackbar-action');
    if (undo) {
      action.hidden = false;
      snackbarUndo = undo;
    } else {
      action.hidden = true;
      snackbarUndo = null;
    }
    bar.hidden = false;
    clearTimeout(snackbarTimer);
    snackbarTimer = setTimeout(hideSnackbar, 5000);
  }

  function hideSnackbar() {
    const bar = $('#snackbar');
    if (bar) bar.hidden = true;
    snackbarUndo = null;
    clearTimeout(snackbarTimer);
  }

  function openModal(id) {
    const backdrop = $('#modal-backdrop');
    if (!backdrop) return;
    backdrop.hidden = false;
    let target = null;
    $all('.modal-card', backdrop).forEach((card) => {
      card.hidden = card.id !== id;
      if (!card.hidden) target = card;
    });
    backdrop.classList.toggle('sheet-open', Boolean(target && target.classList.contains('sort-sheet')));
  }

  function closeModal() {
    const backdrop = $('#modal-backdrop');
    if (!backdrop) return;
    backdrop.hidden = true;
    backdrop.classList.remove('sheet-open');
    $all('.modal-card', backdrop).forEach((card) => {
      card.hidden = true;
    });
  }

  function modalOpen() {
    const backdrop = $('#modal-backdrop');
    return backdrop && !backdrop.hidden;
  }

  function openConfirm(title, text, acceptLabel, callback) {
    const titleNode = $('#confirm-title');
    const textNode = $('#confirm-text');
    const button = $('#confirm-accept');
    if (!titleNode || !textNode || !button) return;
    titleNode.textContent = title;
    textNode.textContent = text;
    button.textContent = acceptLabel;
    confirmCallback = callback;
    openModal('modal-confirm');
  }

  /* ---------- Navigation ---------- */

  function getForm() {
    return document.getElementById('editor-form');
  }

  function closeEditorUrl() {
    const params = new URLSearchParams(window.location.search);
    params.delete('task');
    return '/?' + params.toString();
  }

  async function navigate(url, mode = 'push', options = {}) {
    const seq = ++navSeq;
    if (!options.skipSave) {
      const form = getForm();
      if (form) {
        try {
          await saveEditor();
        } catch (error) {
          showSnackbar('Could not save task');
          console.error(error);
          return;
        }
      }
    }

    const oldApp = getApp();
    const oldView = oldApp ? oldApp.dataset.view : null;
    const oldListScroll = $('#list-scroll');
    const oldEditorScroll = $('#editor-scroll');
    const oldScrollTop = oldListScroll ? oldListScroll.scrollTop : 0;
    const oldEditorTop = oldEditorScroll ? oldEditorScroll.scrollTop : 0;
    const oldParams = new URLSearchParams(window.location.search);
    const oldTask = oldParams.get('task');

    let response;
    try {
      response = await fetch(url, { headers: { 'X-Requested-With': 'fetch' } });
      if (!response.ok) throw new Error('HTTP ' + response.status);
      const html = await response.text();
      if (seq !== navSeq) return;
      const doc = new DOMParser().parseFromString(html, 'text/html');
      const newApp = doc.getElementById('app');
      if (!newApp) throw new Error('Missing app root');
      const imported = document.importNode(newApp, true);
      if (oldApp) oldApp.replaceWith(imported);
      else document.body.prepend(imported);

      if (mode === 'push') history.pushState({}, '', url);
      else if (mode === 'replace') history.replaceState({}, '', url);

      const app = getApp();
      if (app) app.classList.remove('drawer-open');
      initPage();

      const newListScroll = $('#list-scroll');
      if (newListScroll && app && app.dataset.view === oldView && options.restoreScroll !== false) {
        newListScroll.scrollTop = oldScrollTop;
      }
      const newEditorScroll = $('#editor-scroll');
      const newParams = new URLSearchParams(window.location.search);
      if (newEditorScroll && options.restoreScroll !== false && oldTask && oldTask === newParams.get('task')) {
        newEditorScroll.scrollTop = oldEditorTop;
      }
      closeModal();
      if (options.reopenSort) openSortDrawer('main');
    } catch (error) {
      if (seq !== navSeq) return;
      showSnackbar('Something went wrong');
      console.error(error);
    }
  }

  /* ---------- Editor helpers ---------- */

  function autosize(element) {
    if (!element) return;
    element.style.height = 'auto';
    const minHeight = element.id === 'editor-title' ? 38 : 48;
    element.style.height = Math.max(element.scrollHeight, minHeight) + 'px';
  }

  function setEditorValue(selector, value) {
    const node = $(selector);
    if (node) node.value = value == null ? '' : String(value);
  }

  function setMuted(selector, muted) {
    const node = $(selector);
    if (!node) return;
    node.classList.toggle('muted', muted);
  }

  function getTagIds() {
    const input = $('#editor-tags');
    if (!input) return [];
    return input.value
      .split(',')
      .map((value) => value.trim())
      .filter(Boolean)
      .map(Number)
      .filter((value) => Number.isFinite(value));
  }

  function setTagIds(ids) {
    const input = $('#editor-tags');
    if (input) input.value = ids.join(',');
  }

  function getReminders() {
    const input = $('#editor-reminders');
    if (!input) return [];
    try {
      const parsed = JSON.parse(input.value || '[]');
      return Array.isArray(parsed) ? parsed : [];
    } catch (error) {
      return [];
    }
  }

  function setReminders(reminders) {
    const input = $('#editor-reminders');
    if (input) input.value = JSON.stringify(reminders);
    renderReminderRows(reminders);
  }

  function renderReminderRows(reminders) {
    const list = $('#reminders-list');
    if (!list) return;
    list.textContent = '';
    reminders.forEach((reminder, index) => {
      const row = document.createElement('div');
      row.className = 'reminder-row';
      row.append(iconSpan('notifications'));
      const text = document.createElement('span');
      text.className = 'reminder-text';
      text.textContent = reminderDisplay(reminder);
      row.append(text);
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'icon-btn icon-btn-sm';
      button.dataset.action = 'remove-reminder';
      button.dataset.index = String(index);
      button.setAttribute('aria-label', 'Remove reminder');
      button.append(iconSpan('close'));
      row.append(button);
      list.append(row);
    });
  }

  function renderEditorTags() {
    const container = $('#editor-tags-chips');
    if (!container) return;
    container.textContent = '';
    const ids = getTagIds();
    const tags = ids
      .map((id) => findById(state.tags, id))
      .filter(Boolean)
      .sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
    tags.forEach((tag) => {
      const chip = document.createElement('span');
      chip.className = 'chip chip-colored';
      chip.style.setProperty('--chip-bg', tag.color);
      chip.style.setProperty('--chip-fg', contentColorFor(tag.color));
      chip.append(iconSpan(tag.icon));
      const label = document.createElement('span');
      label.textContent = tag.name;
      chip.append(label);
      const clear = document.createElement('button');
      clear.type = 'button';
      clear.className = 'chip-clear';
      clear.dataset.action = 'remove-tag';
      clear.dataset.id = String(tag.id);
      clear.setAttribute('aria-label', `Remove ${tag.name}`);
      clear.append(iconSpan('close'));
      chip.append(clear);
      container.append(chip);
    });
    const add = document.createElement('button');
    add.type = 'button';
    add.className = 'chip chip-add-tag';
    add.dataset.action = 'open-tag-picker';
    add.append(iconSpan('add'));
    const addLabel = document.createElement('span');
    addLabel.textContent = 'Add tag';
    add.append(addLabel);
    container.append(add);
  }

  function makeSubtaskRow(id, title, completed) {
    const row = document.createElement('div');
    row.className = 'subtask-row' + (completed ? ' completed' : '');
    row.dataset.id = id == null ? '' : String(id);
    row.dataset.completed = completed ? 'true' : 'false';
    row.dataset.recurring = 'false';

    const check = document.createElement('button');
    check.type = 'button';
    check.className = 'check-btn subtask-check';
    check.dataset.action = 'toggle-subtask-row';
    check.setAttribute('aria-label', 'Toggle subtask');
    const icon = iconSpan(completed ? 'check_circle' : 'radio_button_unchecked', 'check-icon priority-0');
    if (completed) icon.classList.add('filled');
    check.append(icon);
    row.append(check);

    const input = document.createElement('input');
    input.className = 'subtask-input';
    input.type = 'text';
    input.value = title || '';
    input.placeholder = 'Subtask title';
    input.autocomplete = 'off';
    input.setAttribute('aria-label', 'Subtask title');
    row.append(input);

    const remove = document.createElement('button');
    remove.type = 'button';
    remove.className = 'icon-btn icon-btn-sm subtask-remove';
    remove.dataset.action = 'remove-subtask-row';
    remove.setAttribute('aria-label', 'Delete subtask');
    remove.append(iconSpan('close'));
    row.append(remove);
    return row;
  }

  function addSubtaskRow() {
    const card = $('#subtasks-card');
    const list = $('#subtasks-list');
    if (!card || !list) return;
    card.hidden = false;
    const row = makeSubtaskRow(null, '', false);
    list.append(row);
    const input = row.querySelector('.subtask-input');
    if (input) input.focus();
    row.scrollIntoView({ block: 'nearest' });
    syncEditorSubtasksToMainView();
  }

  function toggleSubtaskRow(button) {
    const row = button.closest('.subtask-row');
    if (!row) return;
    const completed = row.dataset.completed !== 'true';
    row.dataset.completed = completed ? 'true' : 'false';
    row.classList.toggle('completed', completed);
    const icon = row.querySelector('.check-icon');
    if (icon) {
      icon.classList.toggle('filled', completed);
      const recurring = row.dataset.recurring === 'true';
      icon.textContent = completed ? 'check_circle' : recurring ? 'repeat' : 'radio_button_unchecked';
    }
    syncEditorSubtasksToMainView();
  }

  function removeSubtaskRow(button) {
    const row = button.closest('.subtask-row');
    if (!row) return;
    row.remove();
    const card = $('#subtasks-card');
    const list = $('#subtasks-list');
    if (card && list && list.children.length === 0) card.hidden = true;
    syncEditorSubtasksToMainView();
  }

  function mainRowIndent(row) {
    const value = parseInt(row.style.getPropertyValue('--indent') || '0', 10);
    return Number.isFinite(value) ? value : 0;
  }

  function directChildRows(mainRow, parentIndent) {
    const rows = [];
    let element = mainRow.nextElementSibling;
    while (element) {
      if (element.classList.contains('task-row')) {
        const indent = mainRowIndent(element);
        if (indent <= parentIndent) break;
        if (indent === parentIndent + 1) rows.push(element);
      }
      element = element.nextElementSibling;
    }
    return rows;
  }

  function nestedDescendantCount(row, rowIndent) {
    let count = 0;
    let element = row.nextElementSibling;
    while (element) {
      if (element.classList.contains('task-row')) {
        const indent = mainRowIndent(element);
        if (indent <= rowIndent) break;
        count += 1;
      }
      element = element.nextElementSibling;
    }
    return count;
  }

  function removeRowSubtree(row, rowIndent) {
    const toRemove = [row];
    let element = row.nextElementSibling;
    while (element) {
      if (element.classList.contains('task-row')) {
        const indent = mainRowIndent(element);
        if (indent <= rowIndent) break;
        toRemove.push(element);
      }
      element = element.nextElementSibling;
    }
    toRemove.forEach((item) => item.remove());
  }

  function subtaskDraftFromEditor() {
    return $all('#subtasks-list .subtask-row')
      .map((row) => {
        const input = row.querySelector('.subtask-input');
        return {
          id: row.dataset.id ? Number(row.dataset.id) : null,
          title: input ? input.value : '',
          completed: row.dataset.completed === 'true',
        };
      })
      .filter((subtask) => subtask.id !== null || subtask.title.trim() !== '');
  }

  function applyCheckIconToRow(row, completed) {
    const icon = row.querySelector('.check-icon');
    if (!icon) return;
    const recurring = row.dataset.recurring === 'true';
    icon.classList.toggle('filled', completed);
    icon.textContent = completed
      ? 'check_circle'
      : recurring
        ? 'repeat'
        : 'radio_button_unchecked';
  }

  function makePreviewTaskRow(subtask, indent) {
    const row = document.createElement('div');
    row.className = 'task-row nested' + (subtask.completed ? ' completed' : '');
    row.dataset.preview = 'true';
    row.dataset.recurring = 'false';
    row.style.setProperty('--indent', String(indent));
    const check = document.createElement('span');
    check.className = 'check-btn';
    check.setAttribute('aria-hidden', 'true');
    const icon = iconSpan(
      subtask.completed ? 'check_circle' : 'radio_button_unchecked',
      'check-icon priority-0',
    );
    if (subtask.completed) icon.classList.add('filled');
    check.append(icon);
    row.append(check);
    const body = document.createElement('div');
    body.className = 'task-row-body';
    const titleLine = document.createElement('div');
    titleLine.className = 'task-title-line';
    const title = document.createElement('span');
    title.className = 'task-title';
    title.textContent = subtask.title;
    titleLine.append(title);
    body.append(titleLine);
    row.append(body);
    return row;
  }

  function updateMainSubtaskChip(mainRow, total, collapsed) {
    const body = mainRow.querySelector('.task-row-body');
    if (!body) return;
    let chip = mainRow.querySelector('.subtask-chip');
    if (total <= 0) {
      if (chip) chip.remove();
      const chips = body.querySelector('.chips');
      if (chips && chips.children.length === 0) chips.remove();
      return;
    }
    if (!chip) {
      chip = document.createElement('button');
      chip.type = 'button';
      chip.className = 'chip chip-neutral subtask-chip';
      chip.dataset.action = 'toggle-subtasks';
      chip.dataset.id = mainRow.dataset.taskId || '';
      chip.title = 'Toggle subtasks';
      const icon = iconSpan(collapsed ? 'keyboard_arrow_down' : 'keyboard_arrow_up');
      const count = document.createElement('span');
      chip.append(icon, count);
      let chips = body.querySelector('.chips');
      if (!chips) {
        chips = document.createElement('div');
        chips.className = 'chips';
        body.append(chips);
      }
      chips.prepend(chip);
    }
    const icon = chip.querySelector('.material-symbols-outlined');
    if (icon) icon.textContent = collapsed ? 'keyboard_arrow_down' : 'keyboard_arrow_up';
    let count = chip.querySelector('span:not(.material-symbols-outlined)');
    if (!count) {
      count = document.createElement('span');
      chip.append(count);
    }
    count.textContent = String(total);
  }

  function initializeSubtaskPreviewBaseline() {
    const form = getForm();
    if (!form || form.dataset.new === 'true' || !form.dataset.id) return;
    const mainRow = document.querySelector(
      `.task-row[data-task-id="${form.dataset.id}"]`,
    );
    if (!mainRow || mainRow.dataset.baseSubtaskCount !== undefined) return;
    const chip = mainRow.querySelector('.subtask-chip');
    let chipCount = 0;
    if (chip) {
      const count = chip.querySelector('span:not(.material-symbols-outlined)');
      chipCount = Number((count ? count.textContent : '0').trim()) || 0;
    }
    const existingDraft = $all('#subtasks-list .subtask-row').filter(
      (row) => row.dataset.id,
    ).length;
    mainRow.dataset.baseSubtaskCount = String(chipCount);
    mainRow.dataset.baseSubtaskDraft = String(existingDraft);
  }

  function syncEditorSubtasksToMainView() {
    const form = getForm();
    if (!form || form.dataset.new === 'true' || !form.dataset.id) return;
    const mainRow = document.querySelector(
      `.task-row[data-task-id="${form.dataset.id}"]`,
    );
    if (!mainRow) return;
    initializeSubtaskPreviewBaseline();
    const parentIndent = mainRowIndent(mainRow);
    const draft = subtaskDraftFromEditor();
    const chip = mainRow.querySelector('.subtask-chip');
    const chipIcon = chip ? chip.querySelector('.material-symbols-outlined') : null;
    const collapsed = Boolean(chipIcon && chipIcon.textContent.trim() === 'keyboard_arrow_down');

    const existing = new Map();
    for (const row of directChildRows(mainRow, parentIndent)) {
      if (row.dataset.preview === 'true') {
        removeRowSubtree(row, parentIndent + 1);
      } else if (row.dataset.taskId) {
        existing.set(Number(row.dataset.taskId), row);
      }
    }
    const draftIds = new Set(
      draft.filter((subtask) => subtask.id !== null).map((subtask) => subtask.id),
    );
    for (const [id, row] of Array.from(existing.entries())) {
      if (!draftIds.has(id)) {
        removeRowSubtree(row, parentIndent + 1);
        existing.delete(id);
      }
    }
    for (const subtask of draft) {
      if (subtask.id === null) continue;
      const row = existing.get(subtask.id);
      if (!row) continue;
      row.classList.toggle('completed', subtask.completed);
      const title = row.querySelector('.task-title');
      if (title) title.textContent = subtask.title;
      applyCheckIconToRow(row, subtask.completed);
    }

    let total = draft.length;
    if (collapsed) {
      const baseCount = Number(mainRow.dataset.baseSubtaskCount || '0');
      const baseDraft = Number(mainRow.dataset.baseSubtaskDraft || '0');
      total = Math.max(0, baseCount + (draft.length - baseDraft));
    } else {
      for (const subtask of draft) {
        if (subtask.id === null) continue;
        const row = existing.get(subtask.id);
        if (row) total += nestedDescendantCount(row, parentIndent + 1);
      }
      for (const subtask of draft) {
        if (subtask.id !== null) continue;
        let last = mainRow;
        let element = mainRow.nextElementSibling;
        while (element) {
          if (element.classList.contains('task-row')) {
            const indent = mainRowIndent(element);
            if (indent <= parentIndent) break;
            last = element;
          }
          element = element.nextElementSibling;
        }
        const preview = makePreviewTaskRow(subtask, parentIndent + 1);
        last.insertAdjacentElement('afterend', preview);
      }
    }
    updateMainSubtaskChip(mainRow, total, collapsed);
  }

  function editorPayload() {
    const form = getForm();
    if (!form) return null;
    const field = (id) => {
      const node = form.querySelector(id);
      return node ? node.value : '';
    };
    const tags = getTagIds();
    const reminders = getReminders();
    const subtasks = $all('#subtasks-list .subtask-row').map((row) => {
      const input = row.querySelector('.subtask-input');
      const title = input ? input.value : '';
      return {
        id: row.dataset.id ? Number(row.dataset.id) : null,
        title,
        completed: row.dataset.completed === 'true',
      };
    }).filter((subtask) => subtask.id !== null || subtask.title.trim() !== '');

    return {
      list_id: Number(field('#editor-list-id')),
      place_id: field('#editor-place-id') ? Number(field('#editor-place-id')) : null,
      title: field('#editor-title'),
      notes: field('#editor-notes'),
      due_date: field('#editor-due-date') || null,
      due_time: field('#editor-due-time') || null,
      start_date: field('#editor-start-date') || null,
      priority: Number(field('#editor-priority') || 0),
      completed: field('#editor-completed') === 'true',
      recurrence: field('#editor-recurrence') || null,
      reminders,
      tags,
      subtasks,
    };
  }

  async function saveEditor() {
    const form = getForm();
    if (!form) return null;
    const isNew = form.dataset.new === 'true';
    const payload = editorPayload();
    if (!payload) return null;
    if (isNew && !payload.title.trim() && !payload.notes.trim() && payload.subtasks.length === 0) {
      return { task: null, id: null };
    }
    const url = isNew ? '/api/tasks' : `/api/tasks/${form.dataset.id}`;
    const response = await fetch(url, {
      method: isNew ? 'POST' : 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
    if (!response.ok) {
      throw new Error(await response.text());
    }
    const task = await response.json();
    return { task, id: task.id };
  }

  async function saveAndClose() {
    try {
      await saveEditor();
      navigate(closeEditorUrl(), 'push', { skipSave: true });
    } catch (error) {
      showSnackbar('Could not save task');
      console.error(error);
    }
  }

  async function toggleCompleteEditor() {
    const form = getForm();
    if (!form) return;
    const hidden = form.querySelector('#editor-completed');
    if (!hidden) return;
    const current = hidden.value === 'true';
    const next = !current;
    hidden.value = next ? 'true' : 'false';
    let savedId = null;
    try {
      const result = await saveEditor();
      if (result && result.id) savedId = result.id;
    } catch (error) {
      hidden.value = current ? 'true' : 'false';
      showSnackbar('Could not save task');
      console.error(error);
      return;
    }
    navigate(closeEditorUrl(), 'push', { skipSave: true });
    if (next && savedId) {
      showSnackbar('Task completed', async () => {
        try {
          const response = await fetch(`/api/tasks/${savedId}/toggle`, { method: 'POST' });
          if (response.ok) navigate(window.location.pathname + window.location.search, 'replace');
        } catch (error) {
          showSnackbar('Could not undo');
        }
      });
    }
  }

  /* ---------- Date picker modal ---------- */

  function openDateModal(target) {
    dateModalTarget = target;
    const title = $('#date-modal-title');
    const dateInput = $('#date-modal-date');
    const timeInput = $('#date-modal-time');
    const clearButton = $('#date-modal-clear');
    if (!title || !dateInput || !timeInput || !clearButton) return;
    const timeLabel = timeInput.previousElementSibling;
    if (target === 'due') {
      title.textContent = 'Due date';
      dateInput.value = $('#editor-due-date')?.value || '';
      timeInput.value = $('#editor-due-time')?.value || '';
      if (timeInput) timeInput.hidden = false;
      if (timeLabel) timeLabel.hidden = false;
      clearButton.hidden = false;
    } else if (target === 'start') {
      title.textContent = 'Start date';
      dateInput.value = $('#editor-start-date')?.value || '';
      timeInput.value = '';
      timeInput.hidden = true;
      if (timeLabel) timeLabel.hidden = true;
      clearButton.hidden = false;
    } else {
      title.textContent = 'Add reminder';
      dateInput.value = todayStr();
      timeInput.value = '09:00';
      timeInput.hidden = false;
      if (timeLabel) timeLabel.hidden = false;
      clearButton.hidden = true;
    }
    openModal('modal-date');
  }

  function applyDateValues(date, time, close) {
    if (dateModalTarget === 'due') {
      setEditorValue('#editor-due-date', date || '');
      setEditorValue('#editor-due-time', date ? time || '' : '');
      refreshEditorDueDisplay();
    } else if (dateModalTarget === 'start') {
      setEditorValue('#editor-start-date', date || '');
      const value = $('#editor-start-value');
      if (value) {
        value.textContent = date ? humanDate(date) : 'No start date';
        value.classList.toggle('muted', !date);
      }
    } else if (dateModalTarget === 'reminder') {
      if (!date) return;
      const timestamp = `${date}T${time || '09:00'}`;
      const reminders = getReminders();
      reminders.push(timestamp);
      setReminders(reminders);
    }
    if (close) closeModal();
  }

  function handleDateQuick(button) {
    const dateInput = $('#date-modal-date');
    const timeInput = $('#date-modal-time');
    if (!dateInput || !timeInput) return;
    if (button.dataset.clear === 'true') {
      applyDateValues('', '', true);
      return;
    }
    const offset = Number(button.dataset.offset || 0);
    const date = addDays(todayStr(), offset);
    const time = dateModalTarget === 'reminder' ? timeInput.value || '09:00' : '';
    applyDateValues(date, time, true);
  }

  function applyDateModal() {
    const dateInput = $('#date-modal-date');
    const timeInput = $('#date-modal-time');
    if (!dateInput || !timeInput) return;
    const date = dateInput.value;
    let time = timeInput.value;
    if (dateModalTarget === 'start') time = '';
    if (dateModalTarget === 'reminder' && !date) return;
    applyDateValues(date, time, true);
  }

  /* ---------- List and tag pickers ---------- */

  function renderListPicker(filterText) {
    const rows = $('#list-picker-rows');
    if (!rows) return;
    rows.textContent = '';
    const search = (filterText || '').toLowerCase();
    const current = Number($('#editor-list-id')?.value);
    const lists = state.lists.filter((list) => list.name.toLowerCase().includes(search));
    if (lists.length === 0) {
      const empty = document.createElement('div');
      empty.className = 'picker-empty';
      empty.textContent = 'No lists found';
      rows.append(empty);
      return;
    }
    lists.forEach((list) => {
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'picker-row' + (list.id === current ? ' selected' : '');
      button.dataset.action = 'pick-list';
      button.dataset.id = String(list.id);
      const icon = iconSpan(list.icon, 'picker-icon');
      icon.style.setProperty('--row-tint', list.color);
      button.append(icon);
      const label = document.createElement('span');
      label.className = 'option-label';
      label.textContent = list.name;
      button.append(label);
      button.append(iconSpan('check', 'option-check'));
      rows.append(button);
    });
  }

  function openListPicker() {
    const search = $('#list-picker-search');
    if (search) search.value = '';
    renderListPicker('');
    openModal('modal-list-picker');
    if (search) search.focus();
  }

  function pickList(button) {
    const list = findById(state.lists, button.dataset.id);
    if (!list) return;
    setEditorValue('#editor-list-id', list.id);
    const name = $('#editor-list-name');
    if (name) name.textContent = list.name;
    const icon = $('#editor-list-icon');
    if (icon) icon.style.setProperty('--row-tint', list.color);
    const glyph = $('#editor-list-icon-glyph');
    if (glyph) glyph.textContent = list.icon;
    closeModal();
  }

  function renderTagPicker() {
    const rows = $('#tag-picker-rows');
    if (!rows) return;
    rows.textContent = '';
    const selected = new Set(getTagIds());
    const tags = [...state.tags].sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
    if (tags.length === 0) {
      const empty = document.createElement('div');
      empty.className = 'picker-empty';
      empty.textContent = 'No tags yet';
      rows.append(empty);
      return;
    }
    tags.forEach((tag) => {
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'picker-row' + (selected.has(tag.id) ? ' selected' : '');
      button.dataset.action = 'toggle-pick-tag';
      button.dataset.id = String(tag.id);
      const icon = iconSpan(tag.icon, 'picker-icon');
      icon.style.setProperty('--row-tint', tag.color);
      button.append(icon);
      const label = document.createElement('span');
      label.className = 'option-label';
      label.textContent = tag.name;
      button.append(label);
      button.append(iconSpan('check', 'option-check'));
      rows.append(button);
    });
  }

  function openTagPicker() {
    renderTagPicker();
    openModal('modal-tag-picker');
  }

  /* ---------- Recurrence and priority ---------- */

  const RECURRENCE_LABELS = {
    '': 'Does not repeat',
    daily: 'Daily',
    weekly: 'Weekly',
    monthly: 'Monthly',
    yearly: 'Yearly',
  };

  function openRecurrenceModal() {
    const value = $('#editor-recurrence')?.value || '';
    $all('#recurrence-options .option-row').forEach((row) => {
      row.classList.toggle('selected', (row.dataset.value || '') === value);
    });
    openModal('modal-recurrence');
  }

  function setRecurrence(value) {
    setEditorValue('#editor-recurrence', value || '');
    refreshEditorRecurrenceDisplay();
    closeModal();
  }

  function setPriority(value) {
    setEditorValue('#editor-priority', value);
    $all('.priority-btn').forEach((button) => {
      const selected = Number(button.dataset.value) === Number(value);
      button.classList.toggle('selected', selected);
      button.setAttribute('aria-pressed', selected ? 'true' : 'false');
    });
  }

  /* ---------- Entity modal ---------- */

  function openEntityModal(entity, id) {
    const items = itemsFor(entity);
    const existing = id ? findById(items, id) : null;
    const defaultIcon = entity === 'list' ? 'list' : entity === 'tag' ? 'label' : 'location_on';
    entityModal = {
      entity,
      id: existing ? existing.id : null,
      color: existing ? existing.color : '#2196F3',
      icon: existing ? existing.icon : defaultIcon,
      name: existing ? existing.name : '',
    };
    const label = entity === 'list' ? 'list' : entity === 'tag' ? 'tag' : 'place';
    const title = $('#entity-modal-title');
    if (title) title.textContent = existing ? `Edit ${label}` : `New ${label}`;
    const nameInput = $('#entity-name');
    if (nameInput) nameInput.value = entityModal.name;
    const deleteButton = $('#entity-delete');
    if (deleteButton) deleteButton.hidden = !existing;
    updateEntitySelection();
    openModal('modal-entity');
    if (nameInput) setTimeout(() => nameInput.focus(), 20);
  }

  function updateEntitySelection() {
    $all('#entity-colors .color-swatch').forEach((swatch) => {
      swatch.classList.toggle('selected', swatch.dataset.color.toUpperCase() === entityModal.color.toUpperCase());
    });
    $all('#entity-icons .icon-choice').forEach((choice) => {
      choice.classList.toggle('selected', choice.dataset.icon === entityModal.icon);
    });
  }

  async function saveEntity() {
    const nameInput = $('#entity-name');
    const name = nameInput ? nameInput.value.trim() : '';
    if (!name) {
      if (nameInput) nameInput.focus();
      return;
    }
    const plural = entityModal.entity + 's';
    const url = entityModal.id ? `/api/${plural}/${entityModal.id}` : `/api/${plural}`;
    const response = await fetch(url, {
      method: entityModal.id ? 'PUT' : 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ name, color: entityModal.color, icon: entityModal.icon }),
    });
    if (!response.ok) {
      showSnackbar('Could not save');
      return;
    }
    const data = await response.json();
    closeModal();
    if (entityModal.id) {
      navigate(window.location.pathname + window.location.search, 'replace');
    } else {
      navigate(`/?view=${entityModal.entity}-${data.id}`, 'push');
    }
  }

  function deleteEntity() {
    const entity = entityModal.entity;
    const id = entityModal.id;
    if (!id) return;
    const plural = entity + 's';
    openConfirm(
      `Delete ${entity}?`,
      `This ${entity} will be permanently deleted.`,
      'Delete',
      async () => {
        const response = await fetch(`/api/${plural}/${id}`, { method: 'DELETE' });
        if (!response.ok) {
          showSnackbar('Could not delete');
          return;
        }
        navigate('/', 'push');
      },
    );
  }

  /* ---------- CalDAV sync ---------- */

  function syncSummary(stats) {
    if (!stats) return 'Sync finished';
    if (Array.isArray(stats.errors) && stats.errors.length > 0) {
      return `Sync finished with errors: ${stats.errors[0]}`;
    }
    if (!stats.lists) return 'No CalDAV lists to sync';
    const lists = `${stats.synced}/${stats.lists} list${stats.lists === 1 ? '' : 's'}`;
    return `Synced ${lists} (${stats.created || 0} new, ${stats.updated || 0} updated, ${stats.deleted || 0} deleted)`;
  }

  async function syncAll() {
    const buttons = $all('[data-action="sync-all"]');
    buttons.forEach((button) => button.classList.add('spinning'));
    const form = getForm();
    if (form) {
      try {
        await saveEditor();
      } catch (error) {
        buttons.forEach((button) => button.classList.remove('spinning'));
        showSnackbar('Could not save task');
        return;
      }
    }
    try {
      const response = await fetch('/api/caldav/sync', { method: 'POST' });
      if (!response.ok) throw new Error('sync failed');
      const stats = await response.json();
      await navigate(window.location.pathname + window.location.search, 'replace', { skipSave: true });
      showSnackbar(syncSummary(stats));
    } catch (error) {
      buttons.forEach((button) => button.classList.remove('spinning'));
      showSnackbar('CalDAV sync failed');
      console.error(error);
    }
  }

  function showCaldavError(message) {
    const box = $('#caldav-error');
    if (box) {
      box.textContent = message;
      box.hidden = false;
    }
    const button = $('#caldav-connect');
    if (button) {
      button.disabled = false;
      button.textContent = 'Connect';
    }
  }

  function openCaldavModal() {
    const fields = ['#caldav-name', '#caldav-server', '#caldav-username', '#caldav-password'];
    fields.forEach((selector) => {
      const input = $(selector);
      if (input) input.value = '';
    });
    const insecure = $('#caldav-insecure');
    if (insecure) insecure.checked = false;
    const interval = $('#caldav-interval');
    if (interval) interval.value = '30';
    const error = $('#caldav-error');
    if (error) {
      error.hidden = true;
      error.textContent = '';
    }
    const button = $('#caldav-connect');
    if (button) {
      button.disabled = false;
      button.textContent = 'Connect';
    }
    openModal('modal-caldav');
    const name = $('#caldav-name');
    if (name) setTimeout(() => name.focus(), 20);
  }

  async function connectCaldav() {
    const name = ($('#caldav-name')?.value || '').trim();
    const serverUrl = ($('#caldav-server')?.value || '').trim();
    const username = ($('#caldav-username')?.value || '').trim();
    const password = $('#caldav-password')?.value || '';
    const allowInsecure = Boolean($('#caldav-insecure')?.checked);
    const syncInterval = Number($('#caldav-interval')?.value || '30');
    const error = $('#caldav-error');
    if (error) error.hidden = true;
    if (!serverUrl) {
      showCaldavError('Server URL is required.');
      return;
    }
    if (!username) {
      showCaldavError('Username is required.');
      return;
    }
    const button = $('#caldav-connect');
    if (button) {
      button.disabled = true;
      button.textContent = 'Connecting...';
    }
    try {
      const response = await fetch('/api/caldav/accounts', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          name,
          server_url: serverUrl,
          username,
          password,
          allow_insecure: allowInsecure,
          sync_interval_secs: syncInterval,
        }),
      });
      if (!response.ok) {
        let message = 'Could not connect to the CalDAV server.';
        try {
          const data = await response.json();
          if (data && data.error) message = data.error;
        } catch (error) {}
        showCaldavError(message);
        return;
      }
      const data = await response.json();
      closeModal();
      const firstList = data.lists && data.lists[0];
      const target = firstList ? `/?view=list-${firstList.id}` : '/';
      await navigate(target, 'push');
      const stats = data.sync || {};
      if (Array.isArray(stats.errors) && stats.errors.length > 0) {
        showSnackbar(`Connected, but sync reported: ${stats.errors[0]}`);
      } else {
        const changed = (stats.created || 0) + (stats.updated || 0);
        showSnackbar(`CalDAV account connected (${changed} task${changed === 1 ? '' : 's'} synced)`);
      }
    } catch (error) {
      showCaldavError('Could not connect to the CalDAV server.');
      console.error(error);
    }
  }

  function intervalLabel(seconds) {
    const options = {
      0: 'manual only',
      15: '15 seconds',
      30: '30 seconds',
      60: '1 minute',
      300: '5 minutes',
      900: '15 minutes',
      3600: '1 hour',
      21600: '6 hours',
      86400: '1 day',
    };
    return options[seconds] || `${seconds} seconds`;
  }

  async function updateAccountInterval(select) {
    const id = Number(select.dataset.id);
    const seconds = Number(select.value);
    const account = (state.accounts || []).find((item) => item.id === id);
    const previous = account ? account.sync_interval_secs : null;
    select.disabled = true;
    try {
      const response = await fetch(`/api/caldav/accounts/${id}`, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ sync_interval_secs: seconds }),
      });
      if (!response.ok) throw new Error('update failed');
      const updated = await response.json();
      if (account) account.sync_interval_secs = updated.sync_interval_secs;
      showSnackbar(
        seconds === 0
          ? 'Periodic pull disabled for this account'
          : `Pull refresh set to ${intervalLabel(seconds)}`,
      );
    } catch (error) {
      if (previous !== null) select.value = String(previous);
      showSnackbar('Could not update pull refresh interval');
      console.error(error);
    } finally {
      select.disabled = false;
    }
  }

  async function exportBackup() {
    try {
      const response = await fetch('/api/backup');
      if (!response.ok) throw new Error('export failed');
      const data = await response.json();
      const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const link = document.createElement('a');
      link.href = url;
      link.download = `tasks-backup-${todayStr()}.json`;
      document.body.append(link);
      link.click();
      link.remove();
      URL.revokeObjectURL(url);
      showSnackbar('Backup downloaded');
    } catch (error) {
      showSnackbar('Could not export backup');
      console.error(error);
    }
  }

  function clearCompletedTasks() {
    openConfirm(
      'Clear completed tasks?',
      'Completed tasks will be deleted. CalDAV deletions sync automatically.',
      'Clear',
      async () => {
        try {
          const response = await fetch('/api/tasks/clear-completed', { method: 'POST' });
          if (!response.ok) throw new Error('clear failed');
          const data = await response.json();
          await navigate(window.location.pathname + window.location.search, 'replace', {
            skipSave: true,
          });
          const count = Number(data.deleted || 0);
          showSnackbar(`Cleared ${count} completed task${count === 1 ? '' : 's'}`);
        } catch (error) {
          showSnackbar('Could not clear completed tasks');
          console.error(error);
        }
      },
    );
  }

  function resetSettings() {
    openConfirm(
      'Reset local preferences?',
      'Theme, defaults and display options in this browser will be reset.',
      'Reset',
      () => {
        try {
          localStorage.removeItem(SETTINGS_KEY);
        } catch (error) {}
        settings = loadSettings();
        applyClientSettings();
        showSnackbar('Local preferences reset');
      },
    );
  }

  function removeAccount(button) {
    const id = button.dataset.id;
    const name = button.dataset.name || 'this account';
    openConfirm(
      'Remove CalDAV account?',
      `This removes ${name} and its local lists and tasks. Remote tasks are not deleted.`,
      'Remove',
      async () => {
        try {
          const response = await fetch(`/api/caldav/accounts/${id}`, { method: 'DELETE' });
          if (!response.ok) throw new Error('delete failed');
          await navigate('/', 'replace');
          showSnackbar('CalDAV account removed');
        } catch (error) {
          showSnackbar('Could not remove CalDAV account');
          console.error(error);
        }
      },
    );
  }

  function canRefreshForSync() {
    if (modalOpen()) return false;
    if (getForm()) return false;
    const app = getApp();
    if (app && app.classList.contains('drawer-open')) return false;
    const active = document.activeElement;
    if (
      active &&
      (active.tagName === 'INPUT' || active.tagName === 'TEXTAREA' || active.isContentEditable)
    ) {
      return false;
    }
    return true;
  }

  async function pollSyncStatus() {
    if (!state.accounts || state.accounts.length === 0) return;
    try {
      const response = await fetch('/api/caldav/status', {
        headers: { 'X-Requested-With': 'fetch' },
      });
      if (!response.ok) return;
      const status = await response.json();
      $all('[data-action="sync-all"]').forEach((button) => {
        button.classList.toggle('spinning', Boolean(status.syncing));
      });
      if (typeof status.revision !== 'number' || status.revision === state.revision) return;
      if (!canRefreshForSync()) return;
      state.revision = status.revision;
      await navigate(window.location.pathname + window.location.search, 'replace', {
        skipSave: true,
      });
    } catch (error) {}
  }

  window.setInterval(pollSyncStatus, SYNC_POLL_INTERVAL);

  /* ---------- Task actions ---------- */

  async function toggleTask(button) {
    const id = button.dataset.id;
    if (!id) return;
    button.disabled = true;
    try {
      const response = await fetch(`/api/tasks/${id}/toggle`, { method: 'POST' });
      if (!response.ok) throw new Error('toggle failed');
      const data = await response.json();
      const form = getForm();
      if (form && form.dataset.id === String(id)) {
        const hidden = form.querySelector('#editor-completed');
        if (hidden) hidden.value = data.completed ? 'true' : 'false';
      }
      await navigate(window.location.pathname + window.location.search, 'replace');
      if (data.completed) {
        showSnackbar('Task completed', async () => {
          try {
            const undoResponse = await fetch(`/api/tasks/${id}/toggle`, { method: 'POST' });
            if (undoResponse.ok) {
              navigate(window.location.pathname + window.location.search, 'replace');
            }
          } catch (error) {
            showSnackbar('Could not undo');
          }
        });
      }
    } catch (error) {
      button.disabled = false;
      showSnackbar('Could not update task');
    }
  }

  async function toggleSubtasks(button) {
    const id = button.dataset.id;
    if (!id) return;
    try {
      const response = await fetch(`/api/tasks/${id}/toggle-subtasks`, { method: 'POST' });
      if (!response.ok) throw new Error('toggle failed');
      navigate(window.location.pathname + window.location.search, 'replace');
    } catch (error) {
      showSnackbar('Could not update task');
    }
  }

  function discardChanges() {
    hideEditorMenu();
    openConfirm('Discard changes?', 'Your changes will be lost.', 'Discard', () => {
      navigate(window.location.href, 'replace', { skipSave: true });
    });
  }

  function deleteTask() {
    hideEditorMenu();
    const form = getForm();
    if (!form) return;
    if (form.dataset.new === 'true') {
      navigate(closeEditorUrl(), 'push', { skipSave: true });
      return;
    }
    const id = form.dataset.id;
    openConfirm('Delete task?', 'This task will be permanently deleted.', 'Delete', async () => {
      try {
        const response = await fetch(`/api/tasks/${id}`, { method: 'DELETE' });
        if (!response.ok) throw new Error('delete failed');
        navigate(closeEditorUrl(), 'push', { skipSave: true });
      } catch (error) {
        showSnackbar('Could not delete task');
      }
    });
  }

  function hideEditorMenu() {
    const menu = $('#editor-menu');
    if (menu) menu.hidden = true;
  }

  function toggleEditorMenu() {
    const menu = $('#editor-menu');
    if (menu) menu.hidden = !menu.hidden;
  }

  /* ---------- Sidebar search ---------- */

  function filterDrawer(query) {
    const needle = (query || '').trim().toLowerCase();
    $all('.drawer-group').forEach((group) => {
      let visibleCount = 0;
      $all('.drawer-filter-item', group).forEach((item) => {
        const name = (item.dataset.name || '').toLowerCase();
        const navHidden = item.dataset.navHidden === '1';
        const visible = !navHidden && (!needle || name.includes(needle));
        item.hidden = !visible;
        if (visible) visibleCount += 1;
      });
      group.hidden = group.dataset.navHidden === '1' || (Boolean(needle) && visibleCount === 0);
    });
  }

  function expandSidebarSearch() {
    const wrap = $('#sidebar-search');
    const input = $('#drawer-search-input');
    if (!wrap || !input) return;
    wrap.classList.add('expanded');
    input.value = '';
    filterDrawer('');
    input.focus();
  }

  function closeSidebarSearch() {
    const wrap = $('#sidebar-search');
    const input = $('#drawer-search-input');
    if (!wrap || !input) return;
    wrap.classList.remove('expanded');
    input.value = '';
    filterDrawer('');
  }

  /* ---------- Search screen ---------- */

  function navigateSearch(value) {
    const params = new URLSearchParams(window.location.search);
    params.set('view', 'search');
    if (value) params.set('q', value);
    else params.delete('q');
    navigate('/?' + params.toString(), 'replace');
  }

  function scheduleSearch(value) {
    clearTimeout(searchDebounce);
    searchDebounce = setTimeout(() => navigateSearch(value), 250);
  }

  /* ---------- Sort drawer ---------- */

  function showSortPanel(panel) {
    const modal = $('#modal-sort');
    if (!modal) return;
    $all('[data-sort-panel]', modal).forEach((element) => {
      element.hidden = element.dataset.sortPanel !== panel;
    });
  }

  function openSortDrawer(panel = 'main') {
    if (!$('#modal-sort')) return;
    showSortPanel(panel);
    openModal('modal-sort');
  }

  async function updateSortSettings(patch) {
    try {
      const response = await fetch('/api/sort-settings', {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(patch),
      });
      if (!response.ok) throw new Error('sort update failed');
      await navigate(window.location.pathname + window.location.search, 'replace', {
        reopenSort: true,
      });
    } catch (error) {
      showSnackbar('Could not update sort settings');
      console.error(error);
    }
  }

  /* ---------- Action dispatch ---------- */

  function handleAction(action, element, event) {
    switch (action) {
      case 'close-drawer':
        getApp()?.classList.remove('drawer-open');
        return true;
      case 'toggle-sidebar':
        toggleSidebar();
        return true;
      case 'toggle-drawer-group':
        toggleDrawerGroup(element);
        return true;
      case 'expand-sidebar-search':
        expandSidebarSearch();
        return true;
      case 'close-sidebar-search':
        closeSidebarSearch();
        return true;
      case 'open-settings': {
        const params = new URLSearchParams(window.location.search);
        params.set('settings', 'home');
        navigate('/?' + params.toString());
        return true;
      }
      case 'set-theme':
        settings.theme = element.dataset.themeValue || 'system';
        saveSettings();
        applySettings();
        return true;
      case 'set-color':
        settings.color = element.dataset.color || DEFAULT_SETTINGS.color;
        saveSettings();
        applySettings();
        return true;
      case 'open-sort':
        openSortDrawer('main');
        return true;
      case 'sort-open-picker':
        showSortPanel(element.dataset.panel || 'main');
        return true;
      case 'sort-picker-back':
        showSortPanel('main');
        return true;
      case 'sort-set': {
        const field = element.dataset.field;
        const value = element.dataset.value;
        if (field) updateSortSettings({ [field]: value });
        return true;
      }
      case 'sort-toggle': {
        const field = element.dataset.field;
        if (!field) return true;
        updateSortSettings({ [field]: element.dataset.current !== 'true' });
        return true;
      }
      case 'open-search': {
        const app = getApp();
        if (!app || app.dataset.view !== 'search') {
          try {
            sessionStorage.setItem(SEARCH_RETURN_KEY, window.location.pathname + window.location.search);
          } catch (error) {}
        }
        const params = new URLSearchParams(window.location.search);
        params.set('view', 'search');
        params.delete('q');
        navigate('/?' + params.toString(), 'push');
        return true;
      }
      case 'search-close': {
        let target = '/?view=all';
        try {
          target = sessionStorage.getItem(SEARCH_RETURN_KEY) || '/?view=all';
        } catch (error) {}
        navigate(target, 'push');
        return true;
      }
      case 'toggle-section':
        toggleSection(element);
        return true;
      case 'toggle-notes': {
        const notes = element.closest('.task-notes');
        if (!notes) return true;
        const expanded = notes.classList.toggle('expanded');
        element.textContent = expanded ? 'Show less' : 'Show more';
        return true;
      }
      case 'toggle-task':
        toggleTask(element);
        return true;
      case 'toggle-subtasks':
        toggleSubtasks(element);
        return true;
      case 'open-list-picker':
        openListPicker();
        return true;
      case 'pick-list':
        pickList(element);
        return true;
      case 'open-tag-picker':
        openTagPicker();
        return true;
      case 'toggle-pick-tag': {
        const id = Number(element.dataset.id);
        const ids = new Set(getTagIds());
        if (ids.has(id)) ids.delete(id);
        else ids.add(id);
        setTagIds([...ids]);
        renderEditorTags();
        element.classList.toggle('selected', ids.has(id));
        return true;
      }
      case 'remove-tag': {
        const id = Number(element.dataset.id);
        setTagIds(getTagIds().filter((value) => value !== id));
        renderEditorTags();
        return true;
      }
      case 'open-date-picker':
        openDateModal(element.dataset.target || 'due');
        return true;
      case 'date-quick':
        handleDateQuick(element);
        return true;
      case 'date-apply':
        applyDateModal();
        return true;
      case 'remove-reminder': {
        const reminders = getReminders();
        reminders.splice(Number(element.dataset.index), 1);
        setReminders(reminders);
        return true;
      }
      case 'open-recurrence':
        openRecurrenceModal();
        return true;
      case 'set-recurrence':
        setRecurrence(element.dataset.value || '');
        return true;
      case 'set-priority':
        setPriority(element.dataset.value || '0');
        return true;
      case 'add-subtask':
        addSubtaskRow();
        return true;
      case 'toggle-subtask-row':
        toggleSubtaskRow(element);
        return true;
      case 'remove-subtask-row':
        removeSubtaskRow(element);
        return true;
      case 'save-close':
        saveAndClose();
        return true;
      case 'toggle-complete-editor':
        toggleCompleteEditor();
        return true;
      case 'toggle-editor-menu':
        toggleEditorMenu();
        return true;
      case 'discard-changes':
        discardChanges();
        return true;
      case 'delete-task':
        deleteTask();
        return true;
      case 'sync-all':
        syncAll();
        return true;
      case 'open-caldav-account':
        openCaldavModal();
        return true;
      case 'connect-caldav':
        connectCaldav();
        return true;
      case 'remove-account':
        removeAccount(element);
        return true;
      case 'export-backup':
        exportBackup();
        return true;
      case 'clear-completed':
        clearCompletedTasks();
        return true;
      case 'reset-settings':
        resetSettings();
        return true;
      case 'open-new-entity':
        openEntityModal(element.dataset.entity || 'list', null);
        return true;
      case 'open-entity-edit':
        openEntityModal(element.dataset.entity || 'list', element.dataset.id);
        return true;
      case 'entity-color':
        entityModal.color = element.dataset.color || entityModal.color;
        updateEntitySelection();
        return true;
      case 'entity-icon':
        entityModal.icon = element.dataset.icon || entityModal.icon;
        updateEntitySelection();
        return true;
      case 'entity-save':
        saveEntity();
        return true;
      case 'entity-delete':
        deleteEntity();
        return true;
      case 'confirm-accept': {
        const callback = confirmCallback;
        confirmCallback = null;
        closeModal();
        if (callback) callback();
        return true;
      }
      case 'snackbar-action': {
        const callback = snackbarUndo;
        hideSnackbar();
        if (callback) callback();
        return true;
      }
      default:
        return false;
    }
  }

  document.addEventListener('click', (event) => {
    if (!event.target.closest || !event.target.closest('.menu-anchor')) hideEditorMenu();
    if (event.target.classList && event.target.classList.contains('modal-backdrop')) {
      closeModal();
      event.preventDefault();
      return;
    }
    const closer = event.target.closest('[data-close-modal]');
    if (closer) {
      closeModal();
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    const actionElement = event.target.closest('[data-action]');
    if (actionElement) {
      const handled = handleAction(actionElement.dataset.action, actionElement, event);
      if (handled) {
        event.preventDefault();
        event.stopPropagation();
        return;
      }
    }
    const anchor = event.target.closest('a[href]');
    if (
      anchor &&
      !event.metaKey &&
      !event.ctrlKey &&
      !event.shiftKey &&
      !event.altKey &&
      anchor.target !== '_blank'
    ) {
      const href = anchor.getAttribute('href');
      if (href && !href.startsWith('#') && !/^[a-z][a-z0-9+.-]*:/i.test(href)) {
        event.preventDefault();
        navigate(href);
        return;
      }
    }
    const navElement = event.target.closest('[data-nav]');
    if (navElement) {
      event.preventDefault();
      const href = navElement.dataset.href;
      if (href) navigate(href);
    }
  });

  document.addEventListener('submit', (event) => {
    if (event.target.id === 'search-form') {
      event.preventDefault();
      const input = $('#search-input');
      navigateSearch(input ? input.value : '');
    } else if (event.target.id === 'editor-form') {
      event.preventDefault();
      saveAndClose();
    }
  });

  document.addEventListener('input', (event) => {
    const target = event.target;
    if (!target) return;
    if (target.id === 'editor-title' || target.id === 'editor-notes') {
      autosize(target);
    } else if (target.id === 'search-input') {
      scheduleSearch(target.value);
    } else if (target.id === 'drawer-search-input') {
      filterDrawer(target.value);
    } else if (target.id === 'list-picker-search') {
      renderListPicker(target.value);
    } else if (target.matches && target.matches('#subtasks-list .subtask-input')) {
      syncEditorSubtasksToMainView();
    }
  });

  document.addEventListener('change', (event) => {
    const target = event.target;
    if (!target || !target.matches) return;
    if (target.matches('[data-account-interval]')) {
      updateAccountInterval(target);
      return;
    }
    if (target.matches('[data-sort-bool]')) {
      const field = target.dataset.sortBool;
      if (field) updateSortSettings({ [field]: target.checked });
      return;
    }
    if (target.matches('[data-setting]')) {
      const key = target.dataset.setting;
      if (!key) return;
      let value;
      if (target.type === 'checkbox') value = target.checked;
      else if (key === 'defaultPriority') value = Number(target.value) || 0;
      else value = target.value;
      settings[key] = value;
      saveSettings();
      applyClientSettings();
    }
  });

  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') {
      if (modalOpen()) {
        closeModal();
        event.preventDefault();
      } else if (getApp()?.classList.contains('drawer-open')) {
        getApp().classList.remove('drawer-open');
      } else {
        hideEditorMenu();
      }
      return;
    }
    const target = event.target;
    if (
      (event.key === 'Enter' || event.key === ' ') &&
      target &&
      target.matches &&
      target.matches('.sort-row[role="button"]')
    ) {
      event.preventDefault();
      target.click();
      return;
    }
    if ((event.key === 'Enter' || event.key === ' ') && target && target.matches && target.matches('[data-nav]')) {
      if (target.tagName !== 'BUTTON') {
        event.preventDefault();
        const href = target.dataset.href;
        if (href) navigate(href);
      }
    }
  });

  window.addEventListener('popstate', () => {
    navigate(window.location.href, 'none');
  });

  window.addEventListener('resize', () => {
    applySidebarState();
  });

  const colorScheme = window.matchMedia('(prefers-color-scheme: dark)');
  if (colorScheme.addEventListener) {
    colorScheme.addEventListener('change', () => {
      if (settings.theme === 'system') applySettings();
    });
  }

  /* ---------- Page initialization ---------- */

  function initPage() {
    loadState();
    applySidebarState();
    applyClientSettings();
    applyDrawerGroupState();
    applySectionState();
    $all('#editor-title, #editor-notes').forEach(autosize);
    const app = getApp();
    const view = app ? app.dataset.view : '';
    if (
      !bootstrapped &&
      !new URLSearchParams(window.location.search).has('view') &&
      settings.openLastViewedList &&
      settings.lastView
    ) {
      bootstrapped = true;
      navigate('/?view=' + encodeURIComponent(settings.lastView), 'replace');
      return;
    }
    bootstrapped = true;
    const onSettings = Boolean(app && app.classList.contains('settings-app'));
    if (!onSettings && view && view !== 'search' && settings.lastView !== view) {
      settings.lastView = view;
      saveSettings();
    }
    const form = getForm();
    if (form) {
      applyNewTaskDefaults();
      refreshEditorDueDisplay();
      if ($('#reminders-list')) renderReminderRows(getReminders());
      initializeSubtaskPreviewBaseline();
    }
    if (view === 'search') {
      const search = $('#search-input');
      if (search) {
        search.focus();
        const length = search.value.length;
        try {
          search.setSelectionRange(length, length);
        } catch (error) {}
      }
    } else if (form && form.dataset.new === 'true') {
      const title = $('#editor-title');
      if (title) title.focus();
    }
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', initPage);
  } else {
    initPage();
  }
})();
