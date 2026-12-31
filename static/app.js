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
  let entityModal = { entity: 'list', id: null, color: '#2196F3', icon: 'list' };
  let caldavModalAccountId = null;
  let searchDebounce = null;
  let navSeq = 0;
  let bootstrapped = false;
  let editorSaveTimer = null;
  let editorSavePending = false;
  let editorSaveChain = Promise.resolve();
  let listRefreshTimer = null;
  let listRefreshSeq = 0;
  let subtaskTokenSeq = 0;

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
    value.textContent = formatRecurrenceSummary(recurrence);
    value.classList.toggle('muted', !recurrence);
  }

  function applyTimeFormat() {
    $all('[data-format-time]').forEach((element) => {
      const raw = element.dataset.formatTime;
      if (raw) element.textContent = formatClockTime(raw);
    });
    if (getForm()) {
      refreshEditorDueDisplay();
      refreshEditorStartDisplay();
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
    const isSheet = Boolean(
      target && (target.classList.contains('sort-sheet') || target.classList.contains('date-sheet')),
    );
    backdrop.classList.toggle('sheet-open', isSheet);
    backdrop.classList.toggle('dialog-open', id === 'modal-time' || id === 'modal-recurrence-custom');
  }

  function closeModal() {
    const backdrop = $('#modal-backdrop');
    if (!backdrop) return;
    backdrop.hidden = true;
    backdrop.classList.remove('sheet-open');
    backdrop.classList.remove('dialog-open');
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
    listRefreshSeq += 1;
    if (listRefreshTimer) {
      clearTimeout(listRefreshTimer);
      listRefreshTimer = null;
    }
    if (!options.skipSave) {
      const form = getForm();
      if (form) {
        try {
          await flushEditorSave();
        } catch (error) {
          showSnackbar('Could not save task');
          console.error(error);
          return;
        }
      }
    } else if (editorSaveTimer) {
      clearTimeout(editorSaveTimer);
      editorSaveTimer = null;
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
    flushEditorSave().catch(() => {});
  }

  function removeSubtaskRow(button) {
    const row = button.closest('.subtask-row');
    if (!row) return;
    row.remove();
    const card = $('#subtasks-card');
    const list = $('#subtasks-list');
    if (card && list && list.children.length === 0) card.hidden = true;
    syncEditorSubtasksToMainView();
    flushEditorSave().catch(() => {});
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
      start_time: field('#editor-start-time') || null,
      start_relative: normalizeStartRelative(field('#editor-start-relative')) || null,
      priority: Number(field('#editor-priority') || 0),
      completed: field('#editor-completed') === 'true',
      recurrence: field('#editor-recurrence') || null,
      reminders,
      tags,
      subtasks,
    };
  }

  function updateUrlForSavedTask(id) {
    const params = new URLSearchParams(window.location.search);
    if (params.get('task') === 'new') {
      params.set('task', String(id));
      history.replaceState({}, '', '/?' + params.toString());
    }
  }

  function scheduleListRefresh(delay = 0) {
    if (listRefreshTimer) clearTimeout(listRefreshTimer);
    listRefreshTimer = setTimeout(() => {
      listRefreshTimer = null;
      refreshListPane();
    }, delay);
  }

  async function refreshListPane() {
    if (!getForm()) return;
    const seq = ++listRefreshSeq;
    const url = window.location.pathname + window.location.search;
    try {
      const response = await fetch(url, { headers: { 'X-Requested-With': 'fetch' } });
      if (!response.ok) return;
      const html = await response.text();
      if (seq !== listRefreshSeq) return;
      if (window.location.pathname + window.location.search !== url) return;
      const doc = new DOMParser().parseFromString(html, 'text/html');
      const newApp = doc.getElementById('app');
      if (!newApp) return;

      const oldList = $('.list-pane');
      const newList = newApp.querySelector('.list-pane');
      if (oldList && newList) {
        const oldScroll = $('#list-scroll');
        const scrollTop = oldScroll ? oldScroll.scrollTop : 0;
        oldList.replaceWith(document.importNode(newList, true));
        const newScroll = $('#list-scroll');
        if (newScroll) newScroll.scrollTop = scrollTop;
      }

      const oldSidebar = $('#sidebar');
      const newSidebar = newApp.querySelector('#sidebar');
      if (oldSidebar && newSidebar) {
        const oldDrawerScroll = $('#drawer-scroll');
        const drawerTop = oldDrawerScroll ? oldDrawerScroll.scrollTop : 0;
        oldSidebar.replaceWith(document.importNode(newSidebar, true));
        const newDrawerScroll = $('#drawer-scroll');
        if (newDrawerScroll) newDrawerScroll.scrollTop = drawerTop;
        applyDrawerGroupState();
        applyNavigationVisibility();
      }

      const newData = newApp.querySelector('#app-data');
      if (newData) {
        try {
          const parsed = JSON.parse(newData.textContent || '{}');
          if (typeof parsed.revision === 'number') state.revision = parsed.revision;
          if (parsed.today) state.today = parsed.today;
        } catch (error) {}
      }

      applySectionState();
      applyTimeFormat();
    } catch (error) {
      console.error(error);
    }
  }

  async function syncEditorSubtaskIds(taskId, tokens) {
    if (!tokens || tokens.length === 0) return;
    try {
      const response = await fetch(`/api/tasks/${taskId}/subtasks`);
      if (!response.ok) return;
      const subtasks = await response.json();
      if (!Array.isArray(subtasks)) return;
      const rows = $all('#subtasks-list .subtask-row');
      for (const subtask of subtasks) {
        const index = Number(subtask.position);
        const token = tokens[index];
        if (!token) continue;
        const row = rows.find((candidate) => candidate.dataset.saveToken === token);
        if (row) row.dataset.id = String(subtask.id);
      }
    } catch (error) {
      console.error(error);
    } finally {
      $all('#subtasks-list .subtask-row').forEach((row) => delete row.dataset.saveToken);
    }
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
    const subtaskRows = $all('#subtasks-list .subtask-row').filter((row) => {
      const input = row.querySelector('.subtask-input');
      const title = input ? input.value : '';
      return row.dataset.id || title.trim() !== '';
    });
    const subtaskTokens = subtaskRows.map((row) => {
      const token = `s${++subtaskTokenSeq}`;
      row.dataset.saveToken = token;
      return token;
    });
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
    if (isNew) {
      form.dataset.new = 'false';
      form.dataset.id = String(task.id);
      updateUrlForSavedTask(task.id);
    }
    if (payload.subtasks.some((subtask) => subtask.id == null)) {
      await syncEditorSubtaskIds(task.id, subtaskTokens);
    } else {
      subtaskRows.forEach((row) => delete row.dataset.saveToken);
    }
    return { task, id: task.id };
  }

  function requestEditorSave() {
    const form = getForm();
    if (!form) return Promise.resolve(null);
    editorSavePending = true;
    const run = editorSaveChain.then(async () => {
      if (!editorSavePending) return null;
      editorSavePending = false;
      const result = await saveEditor();
      if (result && result.task) {
        form.dataset.currentCompleted = result.task.completed ? 'true' : 'false';
        scheduleListRefresh(0);
      }
      return result;
    });
    editorSaveChain = run.catch((error) => {
      showSnackbar('Could not save task');
      console.error(error);
    });
    return run;
  }

  function scheduleEditorSave(delay = 350) {
    if (!getForm()) return;
    if (editorSaveTimer) clearTimeout(editorSaveTimer);
    editorSaveTimer = setTimeout(() => {
      editorSaveTimer = null;
      requestEditorSave().catch(() => {});
    }, delay);
  }

  function flushEditorSave() {
    if (editorSaveTimer) {
      clearTimeout(editorSaveTimer);
      editorSaveTimer = null;
    }
    return requestEditorSave();
  }

  async function saveAndClose() {
    try {
      await flushEditorSave();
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
      const result = await flushEditorSave();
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

  /* ---------- Date and time pickers ---------- */

  const MORNING_TIME = '09:00';
  const AFTERNOON_TIME = '13:00';
  const EVENING_TIME = '17:00';
  const NIGHT_TIME = '20:00';
  const SHORT_WEEKDAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
  const LONG_WEEKDAYS = [
    'Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday',
  ];
  const LONG_MONTHS = [
    'January', 'February', 'March', 'April', 'May', 'June',
    'July', 'August', 'September', 'October', 'November', 'December',
  ];
  const START_RELATIVE_LABELS = {
    due_date: 'Due date',
    due_time: 'Due time',
    day_before_due: 'Day before due',
    week_before_due: 'Week before due',
  };

  let datePickerState = {
    target: 'due',
    selectedDay: '',
    selectedTime: '',
    mode: 'none',
    viewYear: new Date().getFullYear(),
    viewMonth: new Date().getMonth(),
    inputMode: false,
    returnModal: '',
  };
  let timePickerState = {
    hour: 9,
    minute: 0,
    selectorMode: 'hour',
    inputMode: false,
  };

  function normalizeStartRelative(value) {
    return Object.prototype.hasOwnProperty.call(START_RELATIVE_LABELS, value) ? value : '';
  }

  function weekdayIndex(value) {
    const parts = splitYmd(value);
    return new Date(parts.year, parts.month - 1, parts.day).getDay();
  }

  function resolveStartDayFor(mode, chosenTime, fallbackDay) {
    const dueDate = $('#editor-due-date')?.value || '';
    if (!dueDate) return '';
    if (mode === 'due_date' || mode === 'due_time') return dueDate;
    if (mode === 'day_before_due') return addDays(dueDate, -1);
    if (mode === 'week_before_due') return addDays(dueDate, -7);
    return fallbackDay || '';
  }

  function resolveStartValues(mode, chosenTime) {
    const dueDate = $('#editor-due-date')?.value || '';
    const dueTime = $('#editor-due-time')?.value || '';
    if (!dueDate) return { date: '', time: '' };
    const offsets = {
      due_date: 0,
      due_time: 0,
      day_before_due: -1,
      week_before_due: -7,
    };
    const date = addDays(dueDate, offsets[mode] ?? 0);
    if (mode === 'due_time') return { date, time: dueTime };
    return { date, time: chosenTime || '' };
  }

  function customDateLabelLong(value) {
    const base = todayStr();
    const diff = dayDiff(value, base);
    if (diff === 0) return 'Today';
    if (diff === 1) return 'Tomorrow';
    if (diff === -1) return 'Yesterday';
    if (Math.abs(diff) <= 6) return LONG_WEEKDAYS[weekdayIndex(value)];
    const parts = splitYmd(value);
    const baseParts = splitYmd(base);
    const baseLabel = `${LONG_MONTHS[parts.month - 1]} ${parts.day}`;
    return parts.year === baseParts.year ? baseLabel : `${baseLabel}, ${parts.year}`;
  }

  function dayForNewTime(time) {
    const today = todayStr();
    const [hour, minute] = time.split(':').map(Number);
    const now = new Date();
    const candidate = new Date(
      now.getFullYear(),
      now.getMonth(),
      now.getDate(),
      hour || 0,
      minute || 0,
    );
    return candidate.getTime() > now.getTime() ? today : addDays(today, 1);
  }

  function refreshEditorStartDisplay() {
    const value = $('#editor-start-value');
    if (!value) return;
    const relative = normalizeStartRelative($('#editor-start-relative')?.value || '');
    const date = $('#editor-start-date')?.value || '';
    const time = $('#editor-start-time')?.value || '';
    const dueDate = $('#editor-due-date')?.value || '';
    const row = $('#editor-start-row');
    let text = 'No start date';
    let muted = true;
    let error = false;
    if (relative) {
      text = START_RELATIVE_LABELS[relative] || 'No start date';
      if (relative !== 'due_time' && time) text = `${text} ${formatClockTime(time)}`;
      muted = false;
      error = !dueDate;
    } else if (date) {
      text = humanDate(date);
      if (time) text = `${text} ${formatClockTime(time)}`;
      muted = false;
      error = dayDiff(date, todayStr()) < 0;
    }
    value.textContent = text;
    value.classList.toggle('muted', muted && !error);
    value.classList.toggle('error-text', error);
    if (row) {
      row.classList.toggle('error', error);
      row.style.setProperty('--row-tint', error ? 'var(--error)' : '');
    }
  }

  function syncRelativeStartToDue() {
    const relative = normalizeStartRelative($('#editor-start-relative')?.value || '');
    if (!relative) return;
    const chosenTime = $('#editor-start-time')?.value || '';
    const resolved = resolveStartValues(relative, chosenTime);
    setEditorValue('#editor-start-date', resolved.date);
    setEditorValue('#editor-start-time', resolved.time);
    refreshEditorStartDisplay();
  }

  function makeShortcutButton(action, attrs, icon, text, selected) {
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'shortcut-btn' + (selected ? ' selected' : '');
    button.dataset.action = action;
    for (const [key, value] of Object.entries(attrs || {})) {
      button.dataset[key] = value;
    }
    button.append(iconSpan(icon));
    const label = document.createElement('span');
    label.className = 'shortcut-label';
    label.textContent = text;
    button.append(label);
    return button;
  }

  function openDateModal(target, options = {}) {
    const today = todayStr();
    let selectedDay = '';
    let selectedTime = '';
    let mode = 'none';
    if (target === 'recurrence_end') {
      selectedDay = (recurrenceState && recurrenceState.endDate) || addMonthsDate(today, 1);
      selectedTime = '';
      mode = 'absolute';
    } else if (target === 'due') {
      selectedDay = $('#editor-due-date')?.value || '';
      selectedTime = $('#editor-due-time')?.value || '';
      mode = selectedDay ? 'absolute' : 'none';
    } else if (target === 'start') {
      const relative = normalizeStartRelative($('#editor-start-relative')?.value || '');
      if (relative) {
        mode = relative;
        selectedTime = relative === 'due_time' ? '' : $('#editor-start-time')?.value || '';
        selectedDay = resolveStartDayFor(relative, selectedTime, '');
      } else {
        selectedDay = $('#editor-start-date')?.value || '';
        selectedTime = $('#editor-start-time')?.value || '';
        mode = selectedDay ? 'absolute' : 'none';
      }
    } else {
      selectedDay = today;
      selectedTime = MORNING_TIME;
      mode = 'absolute';
    }
    const viewParts = splitYmd(selectedDay || today);
    datePickerState = {
      target,
      selectedDay,
      selectedTime,
      mode,
      viewYear: viewParts.year,
      viewMonth: viewParts.month - 1,
      inputMode: false,
      returnModal: options.returnModal || '',
    };
    renderDatePicker();
    openModal('modal-date');
  }

  function renderDatePicker() {
    const scroll = $('#modal-date .date-sheet-scroll');
    const scrollTop = scroll ? scroll.scrollTop : 0;
    const state = datePickerState;
    const target = state.target;
    const today = todayStr();
    const tomorrow = addDays(today, 1);
    const nextWeek = addDays(today, 7);
    const showNoDate = target === 'due'
      ? !($('#editor-recurrence')?.value || '').trim()
      : target !== 'reminder' && target !== 'recurrence_end';
    const showNoTime = target !== 'reminder' && target !== 'recurrence_end';

    // Date shortcuts
    const dateCol = $('#date-shortcuts');
    dateCol.textContent = '';
    if (target === 'start') {
      if (state.mode === 'absolute' && state.selectedDay) {
        dateCol.append(makeShortcutButton(
          'date-shortcut',
          { shortcut: 'custom', date: state.selectedDay },
          'today',
          customDateLabelLong(state.selectedDay),
          true,
        ));
      }
      dateCol.append(makeShortcutButton(
        'date-shortcut',
        { shortcut: 'due_date' },
        'today',
        'Due date',
        state.mode === 'due_date',
      ));
      dateCol.append(makeShortcutButton(
        'date-shortcut',
        { shortcut: 'due_time' },
        'schedule',
        'Due time',
        state.mode === 'due_time',
      ));
      dateCol.append(makeShortcutButton(
        'date-shortcut',
        { shortcut: 'day_before_due' },
        'wb_sunny',
        'Day before due',
        state.mode === 'day_before_due',
      ));
      dateCol.append(makeShortcutButton(
        'date-shortcut',
        { shortcut: 'week_before_due' },
        'calendar_view_week',
        'Week before due',
        state.mode === 'week_before_due',
      ));
      dateCol.append(makeShortcutButton(
        'date-shortcut',
        { shortcut: 'none' },
        'block',
        'No date',
        state.mode === 'none',
      ));
    } else {
      if (
        state.mode === 'absolute'
        && state.selectedDay
        && ![today, tomorrow, nextWeek].includes(state.selectedDay)
      ) {
        dateCol.append(makeShortcutButton(
          'date-shortcut',
          { shortcut: 'custom', date: state.selectedDay },
          'today',
          customDateLabelLong(state.selectedDay),
          true,
        ));
      }
      dateCol.append(makeShortcutButton(
        'date-shortcut',
        { shortcut: 'today' },
        'today',
        'Today',
        state.selectedDay === today,
      ));
      dateCol.append(makeShortcutButton(
        'date-shortcut',
        { shortcut: 'tomorrow' },
        'wb_sunny',
        'Tomorrow',
        state.selectedDay === tomorrow,
      ));
      dateCol.append(makeShortcutButton(
        'date-shortcut',
        { shortcut: 'next_week' },
        'next_week',
        `Next ${SHORT_WEEKDAYS[weekdayIndex(nextWeek)]}`,
        state.selectedDay === nextWeek,
      ));
      if (showNoDate) {
        dateCol.append(makeShortcutButton(
          'date-shortcut',
          { shortcut: 'none' },
          'block',
          'No date',
          !state.selectedDay,
        ));
      }
    }

    // Time shortcuts
    const timeCol = $('#time-shortcuts');
    timeCol.hidden = target === 'recurrence_end';
    timeCol.textContent = '';
    if (target !== 'recurrence_end') {
      const quickTimes = [
        [MORNING_TIME, 'coffee'],
        [AFTERNOON_TIME, 'wb_sunny'],
        [EVENING_TIME, 'wb_twilight'],
        [NIGHT_TIME, 'nights_stay'],
      ];
      if (state.selectedTime && !quickTimes.some(([time]) => time === state.selectedTime)) {
        timeCol.append(makeShortcutButton(
          'time-shortcut',
          { shortcut: 'custom', time: state.selectedTime },
          'schedule',
          formatClockTime(state.selectedTime),
          true,
        ));
      }
      for (const [time, icon] of quickTimes) {
        timeCol.append(makeShortcutButton(
          'time-shortcut',
          { shortcut: 'quick', time },
          icon,
          formatClockTime(time),
          state.selectedTime === time,
        ));
      }
      timeCol.append(makeShortcutButton(
        'time-open',
        {},
        'schedule',
        'Pick time',
        false,
      ));
      if (showNoTime) {
        const noTimeSelected = !state.selectedTime
          && !(target === 'start' && state.mode === 'due_time');
        timeCol.append(makeShortcutButton(
          'time-shortcut',
          { shortcut: 'none' },
          'block',
          'No time',
          noTimeSelected,
        ));
      }
    }

    // Calendar
    const monthLabel = $('#date-picker-month');
    if (monthLabel) {
      monthLabel.textContent = `${LONG_MONTHS[state.viewMonth]} ${state.viewYear}`;
    }
    const grid = $('#date-grid');
    if (grid) {
      grid.textContent = '';
      const firstWeekday = new Date(state.viewYear, state.viewMonth, 1).getDay();
      const daysInMonth = new Date(state.viewYear, state.viewMonth + 1, 0).getDate();
      for (let i = 0; i < firstWeekday; i += 1) {
        const blank = document.createElement('span');
        blank.className = 'date-day-blank';
        grid.append(blank);
      }
      for (let day = 1; day <= daysInMonth; day += 1) {
        const value = `${state.viewYear}-${pad2(state.viewMonth + 1)}-${pad2(day)}`;
        const button = document.createElement('button');
        button.type = 'button';
        button.className = 'date-day';
        if (value === state.selectedDay) button.classList.add('selected');
        if (value === today) button.classList.add('today');
        button.dataset.action = 'date-pick-day';
        button.dataset.date = value;
        button.textContent = String(day);
        grid.append(button);
      }
    }
    const area = $('#date-picker-area');
    const inputArea = $('#date-input-area');
    const dateInput = $('#date-modal-date');
    const toggle = $('#date-input-toggle');
    if (area) area.hidden = state.inputMode;
    if (inputArea) inputArea.hidden = !state.inputMode;
    if (dateInput) dateInput.value = state.selectedDay || '';
    if (toggle) {
      const icon = toggle.querySelector('.material-symbols-outlined');
      if (icon) icon.textContent = state.inputMode ? 'calendar_month' : 'keyboard';
    }
    if (scroll) scroll.scrollTop = scrollTop;
  }

  function setDatePickerDay(day, syncView = true) {
    datePickerState.selectedDay = day || '';
    if (syncView && day) {
      const parts = splitYmd(day);
      datePickerState.viewYear = parts.year;
      datePickerState.viewMonth = parts.month - 1;
    }
  }

  function handleDateShortcut(button) {
    const shortcut = button.dataset.shortcut;
    const state = datePickerState;
    if (state.target === 'start') {
      if (shortcut === 'none') {
        state.mode = 'none';
        state.selectedDay = '';
        state.selectedTime = '';
      } else if (shortcut === 'due_date') {
        state.mode = 'due_date';
        setDatePickerDay(resolveStartDayFor('due_date', state.selectedTime, ''));
      } else if (shortcut === 'due_time') {
        state.mode = 'due_time';
        state.selectedTime = '';
        setDatePickerDay(resolveStartDayFor('due_time', '', ''));
      } else if (shortcut === 'day_before_due') {
        state.mode = 'day_before_due';
        setDatePickerDay(resolveStartDayFor('day_before_due', state.selectedTime, ''));
      } else if (shortcut === 'week_before_due') {
        state.mode = 'week_before_due';
        setDatePickerDay(resolveStartDayFor('week_before_due', state.selectedTime, ''));
      } else if (shortcut === 'custom') {
        state.mode = 'absolute';
      }
    } else {
      if (shortcut === 'none') {
        state.mode = 'none';
        state.selectedDay = '';
        state.selectedTime = '';
      } else if (shortcut === 'today') {
        state.mode = 'absolute';
        setDatePickerDay(todayStr());
      } else if (shortcut === 'tomorrow') {
        state.mode = 'absolute';
        setDatePickerDay(addDays(todayStr(), 1));
      } else if (shortcut === 'next_week') {
        state.mode = 'absolute';
        setDatePickerDay(addDays(todayStr(), 7));
      } else if (shortcut === 'custom') {
        state.mode = 'absolute';
      }
    }
    renderDatePicker();
  }

  function applySelectedTime(time) {
    const state = datePickerState;
    state.selectedTime = time;
    if (state.target === 'due' || state.target === 'reminder') {
      if (!state.selectedDay) {
        state.mode = 'absolute';
        setDatePickerDay(dayForNewTime(time));
      }
    } else if (state.target === 'start') {
      if (state.mode === 'none' || !state.selectedDay) {
        state.mode = 'absolute';
        setDatePickerDay(dayForNewTime(time));
      } else if (state.mode === 'due_time') {
        state.mode = 'due_date';
        setDatePickerDay(resolveStartDayFor('due_date', time, state.selectedDay));
      }
    }
  }

  function handleTimeShortcut(button) {
    const shortcut = button.dataset.shortcut;
    if (shortcut === 'none') {
      datePickerState.selectedTime = '';
      if (datePickerState.target === 'start' && datePickerState.mode === 'due_time') {
        datePickerState.mode = 'due_date';
        setDatePickerDay(resolveStartDayFor('due_date', '', datePickerState.selectedDay));
      }
    } else {
      applySelectedTime(button.dataset.time || MORNING_TIME);
    }
    renderDatePicker();
  }

  function toggleDateInputMode() {
    const state = datePickerState;
    const input = $('#date-modal-date');
    if (state.inputMode) {
      if (input && input.value) {
        setDatePickerDay(input.value);
        if (state.target === 'start') state.mode = 'absolute';
      }
      state.inputMode = false;
    } else {
      state.inputMode = true;
    }
    renderDatePicker();
  }

  function applyDateModal() {
    const state = datePickerState;
    if (state.inputMode) {
      const input = $('#date-modal-date');
      if (input && input.value) {
        state.selectedDay = input.value;
        if (state.target === 'start') state.mode = 'absolute';
      }
    }
    const date = state.selectedDay;
    if (state.target === 'recurrence_end') {
      if (recurrenceState && date) {
        recurrenceState.endSelection = 1;
        recurrenceState.endDate = date;
      }
      renderCustomRecurrence();
      openModal('modal-recurrence-custom');
      return;
    }
    if (state.target === 'due') {
      setEditorValue('#editor-due-date', date || '');
      setEditorValue('#editor-due-time', date ? state.selectedTime || '' : '');
      refreshEditorDueDisplay();
      syncRelativeStartToDue();
    } else if (state.target === 'start') {
      if (state.mode === 'absolute') {
        setEditorValue('#editor-start-relative', '');
        setEditorValue('#editor-start-date', date || '');
        setEditorValue('#editor-start-time', date ? state.selectedTime || '' : '');
      } else if (state.mode === 'none') {
        setEditorValue('#editor-start-relative', '');
        setEditorValue('#editor-start-date', '');
        setEditorValue('#editor-start-time', '');
      } else {
        const resolved = resolveStartValues(state.mode, state.selectedTime);
        setEditorValue('#editor-start-relative', state.mode);
        setEditorValue('#editor-start-date', resolved.date);
        setEditorValue('#editor-start-time', resolved.time);
      }
      refreshEditorStartDisplay();
    } else if (state.target === 'reminder') {
      if (!date) return;
      const time = state.selectedTime || MORNING_TIME;
      const reminders = getReminders();
      reminders.push(`${date}T${time}`);
      setReminders(reminders);
    }
    closeModal();
    flushEditorSave().catch(() => {});
  }

  function parseTimeParts(time) {
    const [hour, minute] = (time || '12:00').split(':').map(Number);
    return {
      hour: Number.isFinite(hour) ? Math.max(0, Math.min(23, hour)) : 12,
      minute: Number.isFinite(minute) ? Math.max(0, Math.min(59, minute)) : 0,
    };
  }

  function openTimePicker() {
    const initial = datePickerState.selectedTime || '12:00';
    const parts = parseTimeParts(initial);
    timePickerState = {
      hour: parts.hour,
      minute: parts.minute,
      selectorMode: 'hour',
      inputMode: false,
    };
    renderTimePicker();
    openModal('modal-time');
  }

  function renderTimePicker() {
    const state = timePickerState;
    const use24 = Boolean(settings.use24Hour);
    const hourDisplay = $('#time-hour-display');
    const minuteDisplay = $('#time-minute-display');
    if (hourDisplay) {
      hourDisplay.textContent = use24
        ? pad2(state.hour)
        : String(state.hour % 12 === 0 ? 12 : state.hour % 12);
      hourDisplay.classList.toggle('active', state.selectorMode === 'hour');
    }
    if (minuteDisplay) {
      minuteDisplay.textContent = pad2(state.minute);
      minuteDisplay.classList.toggle('active', state.selectorMode === 'minute');
    }
    const ampm = $('#time-ampm');
    if (ampm) {
      ampm.hidden = use24;
      $all('.time-ampm-btn', ampm).forEach((button) => {
        const isAm = button.dataset.ampm === 'am';
        button.classList.toggle('selected', isAm === state.hour < 12);
      });
    }
    const dialWrap = $('#time-dial-wrap');
    const inputArea = $('#time-input-area');
    const input = $('#time-picker-input');
    const toggle = $('#time-input-toggle');
    if (dialWrap) dialWrap.hidden = state.inputMode;
    if (inputArea) inputArea.hidden = !state.inputMode;
    if (input) input.value = `${pad2(state.hour)}:${pad2(state.minute)}`;
    if (toggle) {
      const icon = toggle.querySelector('.material-symbols-outlined');
      if (icon) icon.textContent = state.inputMode ? 'schedule' : 'keyboard';
    }
    if (state.inputMode) return;

    const numbers = $('#time-dial-numbers');
    if (!numbers) return;
    numbers.textContent = '';
    const addNumber = (value, label, radius, angleDeg, inner) => {
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'time-dial-number' + (inner ? ' inner' : '');
      button.dataset.action = 'time-dial-pick';
      button.dataset.value = String(value);
      button.textContent = label;
      const radians = (angleDeg * Math.PI) / 180;
      button.style.left = `${50 + radius * Math.cos(radians)}%`;
      button.style.top = `${50 + radius * Math.sin(radians)}%`;
      numbers.append(button);
    };
    if (state.selectorMode === 'hour') {
      if (!use24) {
        for (let value = 1; value <= 12; value += 1) {
          const angle = (value % 12) * 30 - 90;
          addNumber(value, String(value), 37, angle, false);
        }
      } else {
        for (let value = 1; value <= 12; value += 1) {
          const angle = (value % 12) * 30 - 90;
          addNumber(value, String(value), 37, angle, false);
        }
        for (const value of [13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 0]) {
          const angle = (value % 12) * 30 - 90;
          addNumber(value, pad2(value), 21, angle, true);
        }
      }
    } else {
      for (let value = 0; value < 60; value += 5) {
        const angle = value * 6 - 90;
        addNumber(value, pad2(value), 37, angle, false);
      }
    }
    // Highlight selected number
    $all('.time-dial-number', numbers).forEach((button) => {
      const value = Number(button.dataset.value);
      let selected = false;
      if (state.selectorMode === 'hour') {
        selected = use24
          ? value === state.hour
          : value === (state.hour % 12 === 0 ? 12 : state.hour % 12);
      } else {
        selected = value === Math.floor(state.minute / 5) * 5;
      }
      button.classList.toggle('selected', selected);
    });
    const hand = $('#time-dial-hand');
    if (hand) {
      let angle = 0;
      let inner = false;
      if (state.selectorMode === 'hour') {
        angle = (state.hour % 12) * 30;
        if (use24 && (state.hour === 0 || state.hour >= 13)) inner = true;
      } else {
        angle = state.minute * 6;
      }
      hand.style.transform = `translateX(-50%) rotate(${angle}deg)`;
      hand.classList.toggle('inner', inner);
    }
  }

  function applyTimePickerInput() {
    const input = $('#time-picker-input');
    if (!input || !input.value) return;
    const parsed = parseTimeParts(input.value);
    timePickerState.hour = parsed.hour;
    timePickerState.minute = parsed.minute;
  }

  function applyTimePicker() {
    if (timePickerState.inputMode) applyTimePickerInput();
    const time = `${pad2(timePickerState.hour)}:${pad2(timePickerState.minute)}`;
    applySelectedTime(time);
    renderDatePicker();
    openModal('modal-date');
  }

  function cancelTimePicker() {
    renderDatePicker();
    openModal('modal-date');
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
    flushEditorSave().catch(() => {});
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

  const RECURRENCE_FREQUENCIES = ['MINUTELY', 'HOURLY', 'DAILY', 'WEEKLY', 'MONTHLY', 'YEARLY'];
  const RECURRENCE_DAY_ORDER = ['MO', 'TU', 'WE', 'TH', 'FR', 'SA', 'SU'];
  const RECURRENCE_DAY_SHORT = {
    SU: 'Sun', MO: 'Mon', TU: 'Tue', WE: 'Wed', TH: 'Thu', FR: 'Fri', SA: 'Sat',
  };
  const RECURRENCE_DAY_LONG = {
    SU: 'Sunday', MO: 'Monday', TU: 'Tuesday', WE: 'Wednesday',
    TH: 'Thursday', FR: 'Friday', SA: 'Saturday',
  };
  const RECURRENCE_MONTH_NTH = ['first', 'second', 'third', 'fourth', 'fifth'];
  const RECURRENCE_FREQ_UNITS = {
    MINUTELY: 'minute',
    HOURLY: 'hour',
    DAILY: 'day',
    WEEKLY: 'week',
    MONTHLY: 'month',
    YEARLY: 'year',
  };
  const RECURRENCE_FREQ_SINGLE = {
    MINUTELY: 'minutely',
    HOURLY: 'hourly',
    DAILY: 'daily',
    WEEKLY: 'weekly',
    MONTHLY: 'monthly',
    YEARLY: 'yearly',
  };
  const RECURRENCE_LEGACY_FREQ = {
    minutely: 'MINUTELY',
    hourly: 'HOURLY',
    daily: 'DAILY',
    weekly: 'WEEKLY',
    monthly: 'MONTHLY',
    yearly: 'YEARLY',
  };

  let recurrenceState = null;

  function addMonthsDate(value, months) {
    const parts = splitYmd(value);
    const first = new Date(Date.UTC(parts.year, parts.month - 1 + months, 1));
    const year = first.getUTCFullYear();
    const month = first.getUTCMonth();
    const lastDay = new Date(Date.UTC(year, month + 1, 0)).getUTCDate();
    const day = Math.min(parts.day, lastDay);
    return `${year}-${pad2(month + 1)}-${pad2(day)}`;
  }

  function parseRecurrence(value) {
    const trimmed = String(value || '').trim();
    if (!trimmed) return null;
    if (!trimmed.includes('=')) {
      const freq = RECURRENCE_LEGACY_FREQ[trimmed.toLowerCase()];
      if (!freq) return null;
      return {
        freq,
        interval: 1,
        count: null,
        until: null,
        byDay: [],
        byMonthDay: [],
        extra: [],
      };
    }
    const body = trimmed.replace(/^RRULE:/i, '');
    const result = {
      freq: null,
      interval: 1,
      count: null,
      until: null,
      byDay: [],
      byMonthDay: [],
      extra: [],
    };
    for (const part of body.split(';')) {
      const trimmedPart = part.trim();
      if (!trimmedPart) continue;
      const separator = trimmedPart.indexOf('=');
      if (separator <= 0) continue;
      const key = trimmedPart.slice(0, separator).trim().toUpperCase();
      const rawValue = trimmedPart.slice(separator + 1).trim();
      const valueUpper = rawValue.toUpperCase();
      if (key === 'FREQ') {
        if (RECURRENCE_FREQUENCIES.includes(valueUpper)) result.freq = valueUpper;
      } else if (key === 'INTERVAL') {
        const parsed = parseInt(rawValue, 10);
        if (Number.isFinite(parsed) && parsed > 0) result.interval = parsed;
      } else if (key === 'COUNT') {
        const parsed = parseInt(rawValue, 10);
        if (Number.isFinite(parsed) && parsed > 0) result.count = parsed;
      } else if (key === 'UNTIL') {
        if (valueUpper) result.until = valueUpper;
      } else if (key === 'BYDAY') {
        result.byDay = rawValue.split(',').map((token) => {
          const match = token.trim().toUpperCase().match(/^([+-]?\d*)(SU|MO|TU|WE|TH|FR|SA)$/);
          if (!match) return null;
          const offset = match[1] ? parseInt(match[1], 10) : 0;
          if (!Number.isFinite(offset)) return null;
          return { day: match[2], offset };
        }).filter(Boolean);
      } else if (key === 'BYMONTHDAY') {
        result.byMonthDay = rawValue
          .split(',')
          .map((token) => parseInt(token.trim(), 10))
          .filter((number) => Number.isFinite(number));
      } else if (key !== 'RSCALE' && key !== 'SKIP') {
        result.extra.push([key, valueUpper]);
      }
    }
    if (!result.freq) return null;
    return result;
  }

  function isCustomRecurrence(value) {
    const raw = String(value || '').trim();
    if (!raw) return false;
    const recur = parseRecurrence(raw);
    if (!recur) return false;
    return (
      ((recur.freq === 'WEEKLY' || recur.freq === 'MONTHLY') && recur.byDay.length > 0)
      || (recur.freq === 'MONTHLY' && recur.byMonthDay.length > 0)
      || recur.freq === 'HOURLY'
      || recur.freq === 'MINUTELY'
      || recur.until != null
      || recur.interval > 1
      || (recur.count || 0) > 0
    );
  }

  function formatRecurrenceUntil(value) {
    const datePart = String(value || '').split('T')[0];
    if (!/^\d{8}$/.test(datePart)) return '';
    const year = Number(datePart.slice(0, 4));
    const month = Number(datePart.slice(4, 6));
    const day = Number(datePart.slice(6, 8));
    if (!month || month < 1 || month > 12) return '';
    const base = `${LONG_MONTHS[month - 1]} ${day}`;
    const todayYear = Number(splitYmd(todayStr()).year);
    return year === todayYear ? base : `${base}, ${year}`;
  }

  function formatRecurrenceSummary(value) {
    const raw = String(value || '').trim();
    if (!raw) return 'Does not repeat';
    const recur = parseRecurrence(raw);
    if (!recur) return raw;
    const interval = Math.max(1, recur.interval || 1);
    const count = recur.count || 0;
    const until = recur.until ? formatRecurrenceUntil(recur.until) : '';
    const lastDayOfMonth = recur.freq === 'MONTHLY'
      && recur.byDay.length === 0
      && recur.byMonthDay.length === 1
      && recur.byMonthDay[0] === -1;
    const hasDayString = (
      (recur.freq === 'WEEKLY' || recur.freq === 'MONTHLY') && recur.byDay.length > 0
    ) || lastDayOfMonth;
    let dayString = '';
    if (hasDayString) {
      if (lastDayOfMonth) {
        dayString = 'the last day';
      } else if (recur.freq === 'WEEKLY') {
        dayString = recur.byDay.map((day) => RECURRENCE_DAY_SHORT[day.day]).join(', ');
      } else if (recur.freq === 'MONTHLY' && recur.byDay.length > 0) {
        const first = recur.byDay[0];
        const nth = first.offset === -1
          ? 'last'
          : RECURRENCE_MONTH_NTH[first.offset - 1];
        if (nth) dayString = `every ${nth} ${RECURRENCE_DAY_LONG[first.day]}`;
      }
    }
    const times = count === 1 ? 'time' : 'times';
    const frequencyLabel = interval <= 1
      ? RECURRENCE_FREQ_SINGLE[recur.freq]
      : `${interval} ${RECURRENCE_FREQ_UNITS[recur.freq]}s`;
    const prefix = interval <= 1
      ? `Repeats ${frequencyLabel}`
      : `Repeats every ${frequencyLabel}`;
    if (dayString) {
      if (count > 0) return `${prefix} on ${dayString}, occurs ${count} ${times}`;
      if (until) return `${prefix} on ${dayString}, ends on ${until}`;
      return `${prefix} on ${dayString}`;
    }
    if (count > 0) return `${prefix}, occurs ${count} ${times}`;
    if (until) return `${prefix}, ends on ${until}`;
    return prefix;
  }

  function serializeRecurrence(state) {
    const parts = [`FREQ=${state.freq}`];
    if (state.endSelection === 1) {
      parts.push(`UNTIL=${String(state.endDate || '').replace(/-/g, '')}`);
    }
    if (state.endSelection === 2) {
      parts.push(`COUNT=${Math.max(1, state.endCount || 1)}`);
    }
    if (state.interval > 1) {
      parts.push(`INTERVAL=${state.interval}`);
    }
    if (state.freq === 'MONTHLY' && state.monthSelection === 3) {
      parts.push('BYMONTHDAY=-1');
    }
    let byDay = [];
    if (state.freq === 'WEEKLY') {
      byDay = RECURRENCE_DAY_ORDER
        .filter((day) => state.selectedDays.includes(day))
        .map((day) => ({ day, offset: 0 }));
    } else if (state.freq === 'MONTHLY') {
      if (state.monthSelection === 1) {
        byDay = [{ day: state.monthDayOfWeek, offset: state.nthWeek }];
      } else if (state.monthSelection === 2) {
        byDay = [{ day: state.monthDayOfWeek, offset: -1 }];
      }
    }
    if (byDay.length > 0) {
      parts.push(`BYDAY=${byDay.map((day) => `${day.offset === 0 ? '' : day.offset}${day.day}`).join(',')}`);
    }
    for (const [key, value] of state.extra || []) {
      parts.push(`${key}=${value}`);
    }
    return parts.join(';');
  }

  function openRecurrenceModal() {
    const raw = $('#editor-recurrence')?.value || '';
    const parsed = parseRecurrence(raw);
    const custom = isCustomRecurrence(raw);
    const simpleFrequency = parsed && !custom ? parsed.freq : null;
    $all('#recurrence-options .option-row').forEach((row) => {
      if (row.id === 'recurrence-custom-option') {
        row.hidden = !custom;
        row.classList.toggle('selected', custom);
        const label = $('#recurrence-custom-label');
        if (label) label.textContent = custom ? formatRecurrenceSummary(raw) : '';
        return;
      }
      if (row.id === 'recurrence-custom-open') {
        row.classList.remove('selected');
        return;
      }
      const value = row.dataset.value || '';
      const selected = value === ''
        ? !raw
        : (simpleFrequency === RECURRENCE_LEGACY_FREQ[value]);
      row.classList.toggle('selected', selected);
    });
    openModal('modal-recurrence');
  }

  function setRecurrence(value) {
    setEditorValue('#editor-recurrence', value || '');
    refreshEditorRecurrenceDisplay();
    closeModal();
    flushEditorSave().catch(() => {});
  }

  function recurrenceDueInfo(dueDate) {
    const parts = splitYmd(dueDate);
    const date = new Date(parts.year, parts.month - 1, parts.day);
    const dayOfWeek = ['SU', 'MO', 'TU', 'WE', 'TH', 'FR', 'SA'][date.getDay()];
    const dayOfMonth = parts.day;
    const daysInMonth = new Date(parts.year, parts.month, 0).getDate();
    return {
      dayOfWeek,
      dayOfMonth,
      nthWeek: Math.min(5, Math.ceil(dayOfMonth / 7)),
      lastWeekDayOfMonth: dayOfMonth + 7 > daysInMonth,
      isLastDayOfMonth: dayOfMonth === daysInMonth,
    };
  }

  function openCustomRecurrence() {
    const raw = $('#editor-recurrence')?.value || '';
    const parsed = parseRecurrence(raw) || {
      freq: 'WEEKLY',
      interval: 1,
      count: null,
      until: null,
      byDay: [],
      byMonthDay: [],
      extra: [],
    };
    const dueDate = $('#editor-due-date')?.value || todayStr();
    const due = recurrenceDueInfo(dueDate);
    const openedWithLastDay = parsed.freq === 'MONTHLY'
      && parsed.byDay.length === 0
      && parsed.byMonthDay.length === 1
      && parsed.byMonthDay[0] === -1;
    const firstByDay = parsed.byDay[0];
    let monthSelection = 0;
    if (openedWithLastDay) {
      monthSelection = 3;
    } else if (parsed.freq === 'MONTHLY' && firstByDay) {
      monthSelection = firstByDay.offset === -1 ? 2 : 1;
    }
    const untilDate = parsed.until ? (() => {
      const datePart = parsed.until.split('T')[0];
      if (!/^\d{8}$/.test(datePart)) return '';
      return `${datePart.slice(0, 4)}-${datePart.slice(4, 6)}-${datePart.slice(6, 8)}`;
    })() : '';
    recurrenceState = {
      freq: parsed.freq || 'WEEKLY',
      interval: parsed.interval || 1,
      selectedDays: parsed.freq === 'WEEKLY' ? parsed.byDay.map((day) => day.day) : [],
      extra: parsed.extra || [],
      dueDayOfMonth: due.dayOfMonth,
      monthDayOfWeek: due.dayOfWeek,
      nthWeek: due.nthWeek,
      showLastWeek: due.lastWeekDayOfMonth || (firstByDay && firstByDay.offset === -1),
      showLastDay: due.isLastDayOfMonth || openedWithLastDay,
      monthSelection,
      endSelection: parsed.until ? 1 : (parsed.count ? 2 : 0),
      endDate: untilDate || addMonthsDate(dueDate, 1),
      endCount: parsed.count || 1,
    };
    renderCustomRecurrence();
    openModal('modal-recurrence-custom');
  }

  function updateRecurrenceFrequencyLabels() {
    if (!recurrenceState) return;
    const select = $('#recurrence-frequency');
    if (!select) return;
    for (const option of Array.from(select.options)) {
      const unit = RECURRENCE_FREQ_UNITS[option.value] || 'day';
      const interval = recurrenceState.interval;
      option.textContent = `${interval} ${unit}${interval === 1 ? '' : 's'}`;
    }
    select.value = recurrenceState.freq;
  }

  function updateRecurrenceOccurrenceLabel() {
    if (!recurrenceState) return;
    const label = $('#recurrence-occurrence-label');
    if (label) label.textContent = recurrenceState.endCount === 1 ? 'occurrence' : 'occurrences';
  }

  function updateRecurrenceEndSelectionUI() {
    if (!recurrenceState) return;
    const state = recurrenceState;
    $all('.recurrence-radio-row').forEach((row) => {
      row.classList.toggle('selected', Number(row.dataset.endRow) === state.endSelection);
    });
    const endDate = $('#recurrence-end-date');
    if (endDate) {
      endDate.textContent = customDateLabelLong(state.endDate);
      endDate.classList.toggle('active', state.endSelection === 1);
    }
  }

  function renderCustomRecurrence() {
    if (!recurrenceState) return;
    const state = recurrenceState;
    const intervalInput = $('#recurrence-interval');
    if (intervalInput) intervalInput.value = String(state.interval);
    updateRecurrenceFrequencyLabels();
    const weekly = $('#recurrence-weekly-section');
    if (weekly) weekly.hidden = state.freq !== 'WEEKLY';
    $all('.recurrence-weekday').forEach((button) => {
      const selected = state.selectedDays.includes(button.dataset.day);
      button.classList.toggle('selected', selected);
      button.setAttribute('aria-pressed', selected ? 'true' : 'false');
    });
    const monthly = $('#recurrence-monthly-section');
    if (monthly) monthly.hidden = state.freq !== 'MONTHLY';
    const monthlySelect = $('#recurrence-monthly-option');
    if (monthlySelect) {
      monthlySelect.textContent = '';
      const nth = RECURRENCE_MONTH_NTH[Math.max(0, Math.min(4, state.nthWeek - 1))] || 'fifth';
      const longWeekday = RECURRENCE_DAY_LONG[state.monthDayOfWeek] || '';
      const options = [
        [0, `Monthly on day ${state.dueDayOfMonth}`],
        [1, `Monthly on the ${nth} ${longWeekday}`],
      ];
      if (state.showLastWeek || state.monthSelection === 2) {
        options.push([2, `Monthly on the last ${longWeekday}`]);
      }
      if (state.showLastDay || state.monthSelection === 3) {
        options.push([3, 'Monthly on the last day']);
      }
      for (const [value, label] of options) {
        const option = document.createElement('option');
        option.value = String(value);
        option.textContent = label;
        monthlySelect.append(option);
      }
      monthlySelect.value = String(state.monthSelection);
    }
    updateRecurrenceEndSelectionUI();
    const countInput = $('#recurrence-count');
    if (countInput) countInput.value = String(state.endCount);
    updateRecurrenceOccurrenceLabel();
  }

  function saveCustomRecurrence() {
    if (!recurrenceState) return;
    const intervalInput = $('#recurrence-interval');
    const parsedInterval = parseInt(intervalInput?.value || '1', 10);
    recurrenceState.interval = Number.isFinite(parsedInterval)
      ? Math.max(1, Math.min(999, parsedInterval))
      : 1;
    const countInput = $('#recurrence-count');
    const parsedCount = parseInt(countInput?.value || '1', 10);
    recurrenceState.endCount = Number.isFinite(parsedCount)
      ? Math.max(1, Math.min(999, parsedCount))
      : 1;
    setRecurrenceValue(serializeRecurrence(recurrenceState));
    closeModal();
    flushEditorSave().catch(() => {});
  }

  function setRecurrenceValue(value) {
    setEditorValue('#editor-recurrence', value || '');
    refreshEditorRecurrenceDisplay();
  }

  function cancelDateModal() {
    if (datePickerState.target === 'recurrence_end') {
      renderCustomRecurrence();
      openModal('modal-recurrence-custom');
      return;
    }
    closeModal();
  }

  function setPriority(value) {
    setEditorValue('#editor-priority', value);
    $all('.priority-btn').forEach((button) => {
      const selected = Number(button.dataset.value) === Number(value);
      button.classList.toggle('selected', selected);
      button.setAttribute('aria-pressed', selected ? 'true' : 'false');
    });
    flushEditorSave().catch(() => {});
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
        await flushEditorSave();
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

  function caldavModalButtonLabel() {
    return caldavModalAccountId ? 'Save' : 'Connect';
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
      button.textContent = caldavModalButtonLabel();
    }
  }

  function openCaldavModal(account = null) {
    caldavModalAccountId = account ? account.id : null;
    const editing = Boolean(account);
    const title = $('#caldav-modal-title');
    if (title) title.textContent = editing ? 'Edit CalDAV account' : 'Add CalDAV account';
    const values = editing
      ? {
          '#caldav-name': account.name || '',
          '#caldav-server': account.server_url || '',
          '#caldav-username': account.username || '',
          '#caldav-password': '',
        }
      : {
          '#caldav-name': '',
          '#caldav-server': '',
          '#caldav-username': '',
          '#caldav-password': '',
        };
    for (const [selector, value] of Object.entries(values)) {
      const input = $(selector);
      if (input) input.value = value;
    }
    const password = $('#caldav-password');
    if (password) {
      password.placeholder = editing ? 'Leave blank to keep current password' : '';
    }
    const insecure = $('#caldav-insecure');
    if (insecure) insecure.checked = Boolean(editing && account.allow_insecure);
    const interval = $('#caldav-interval');
    if (interval) {
      interval.value = editing ? String(account.sync_interval_secs) : '30';
      if (Array.from(interval.options).every((option) => option.value !== interval.value)) {
        const option = document.createElement('option');
        option.value = interval.value;
        option.textContent = `${interval.value} seconds`;
        interval.append(option);
        interval.value = option.value;
      }
    }
    const error = $('#caldav-error');
    if (error) {
      error.hidden = true;
      error.textContent = '';
    }
    const button = $('#caldav-connect');
    if (button) {
      button.disabled = false;
      button.textContent = caldavModalButtonLabel();
    }
    openModal('modal-caldav');
    const name = $('#caldav-name');
    if (name) setTimeout(() => name.focus(), 20);
  }

  async function connectCaldav() {
    const editingId = caldavModalAccountId;
    const editing = Boolean(editingId);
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
      button.textContent = editing ? 'Saving...' : 'Connecting...';
    }
    try {
      const response = await fetch(
        editing ? `/api/caldav/accounts/${editingId}` : '/api/caldav/accounts',
        {
          method: editing ? 'PUT' : 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            name,
            server_url: serverUrl,
            username,
            password,
            allow_insecure: allowInsecure,
            sync_interval_secs: syncInterval,
          }),
        },
      );
      if (!response.ok) {
        let message = editing
          ? 'Could not update the CalDAV account.'
          : 'Could not connect to the CalDAV server.';
        try {
          const data = await response.json();
          if (data && data.error) message = data.error;
        } catch (error) {}
        showCaldavError(message);
        return;
      }
      const data = await response.json();
      if (editing) {
        closeModal();
        const account = (state.accounts || []).find((item) => item.id === editingId);
        if (account) Object.assign(account, data);
        await navigate(window.location.pathname + window.location.search, 'replace', {
          skipSave: true,
        });
        showSnackbar('CalDAV account updated');
        return;
      }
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
      showCaldavError(
        editing
          ? 'Could not update the CalDAV account.'
          : 'Could not connect to the CalDAV server.',
      );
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
        flushEditorSave().catch(() => {});
        return true;
      }
      case 'remove-tag': {
        const id = Number(element.dataset.id);
        setTagIds(getTagIds().filter((value) => value !== id));
        renderEditorTags();
        flushEditorSave().catch(() => {});
        return true;
      }
      case 'open-date-picker':
        openDateModal(element.dataset.target || 'due');
        return true;
      case 'date-cal-prev':
        datePickerState.viewMonth -= 1;
        if (datePickerState.viewMonth < 0) {
          datePickerState.viewMonth = 11;
          datePickerState.viewYear -= 1;
        }
        renderDatePicker();
        return true;
      case 'date-cal-next':
        datePickerState.viewMonth += 1;
        if (datePickerState.viewMonth > 11) {
          datePickerState.viewMonth = 0;
          datePickerState.viewYear += 1;
        }
        renderDatePicker();
        return true;
      case 'date-pick-day':
        setDatePickerDay(element.dataset.date || '');
        if (datePickerState.target === 'start') datePickerState.mode = 'absolute';
        renderDatePicker();
        return true;
      case 'date-shortcut':
        handleDateShortcut(element);
        return true;
      case 'time-shortcut':
        handleTimeShortcut(element);
        return true;
      case 'time-open':
        openTimePicker();
        return true;
      case 'date-toggle-input':
        toggleDateInputMode();
        return true;
      case 'date-apply':
        applyDateModal();
        return true;
      case 'time-select-hour':
        timePickerState.selectorMode = 'hour';
        renderTimePicker();
        return true;
      case 'time-select-minute':
        timePickerState.selectorMode = 'minute';
        renderTimePicker();
        return true;
      case 'time-dial-pick': {
        const value = Number(element.dataset.value);
        if (timePickerState.selectorMode === 'hour') {
          if (settings.use24Hour) {
            timePickerState.hour = value;
          } else {
            const isPm = timePickerState.hour >= 12;
            timePickerState.hour = (value % 12) + (isPm ? 12 : 0);
          }
          timePickerState.selectorMode = 'minute';
        } else {
          timePickerState.minute = value;
        }
        renderTimePicker();
        return true;
      }
      case 'time-ampm': {
        const isAm = element.dataset.ampm === 'am';
        if (isAm && timePickerState.hour >= 12) timePickerState.hour -= 12;
        if (!isAm && timePickerState.hour < 12) timePickerState.hour += 12;
        renderTimePicker();
        return true;
      }
      case 'time-toggle-input':
        if (timePickerState.inputMode) {
          applyTimePickerInput();
          timePickerState.inputMode = false;
        } else {
          timePickerState.inputMode = true;
        }
        renderTimePicker();
        return true;
      case 'time-apply':
        applyTimePicker();
        return true;
      case 'time-cancel':
        cancelTimePicker();
        return true;
      case 'remove-reminder': {
        const reminders = getReminders();
        reminders.splice(Number(element.dataset.index), 1);
        setReminders(reminders);
        flushEditorSave().catch(() => {});
        return true;
      }
      case 'open-recurrence':
        openRecurrenceModal();
        return true;
      case 'set-recurrence':
        setRecurrence(element.dataset.value || '');
        return true;
      case 'keep-recurrence':
        closeModal();
        return true;
      case 'open-custom-recurrence':
        openCustomRecurrence();
        return true;
      case 'close-custom-recurrence':
        openRecurrenceModal();
        return true;
      case 'recurrence-toggle-day': {
        if (!recurrenceState) return true;
        const day = element.dataset.day || '';
        if (day) {
          if (recurrenceState.selectedDays.includes(day)) {
            recurrenceState.selectedDays = recurrenceState.selectedDays.filter((item) => item !== day);
          } else {
            recurrenceState.selectedDays = [...recurrenceState.selectedDays, day];
          }
        }
        renderCustomRecurrence();
        return true;
      }
      case 'recurrence-end-type':
        if (recurrenceState) {
          recurrenceState.endSelection = Number(element.dataset.end || 0);
          updateRecurrenceEndSelectionUI();
        }
        return true;
      case 'open-recurrence-end-picker':
        if (recurrenceState) recurrenceState.endSelection = 1;
        openDateModal('recurrence_end', { returnModal: 'modal-recurrence-custom' });
        return true;
      case 'save-custom-recurrence':
        saveCustomRecurrence();
        return true;
      case 'date-cancel':
        cancelDateModal();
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
      case 'edit-account': {
        const id = Number(element.dataset.id);
        const account = (state.accounts || []).find((item) => item.id === id);
        if (account) openCaldavModal(account);
        return true;
      }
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
      scheduleEditorSave();
    } else if (target.id === 'search-input') {
      scheduleSearch(target.value);
    } else if (target.id === 'drawer-search-input') {
      filterDrawer(target.value);
    } else if (target.id === 'list-picker-search') {
      renderListPicker(target.value);
    } else if (target.matches && target.matches('#subtasks-list .subtask-input')) {
      syncEditorSubtasksToMainView();
      scheduleEditorSave();
    } else if (target.id === 'recurrence-interval' && recurrenceState) {
      const parsed = parseInt(target.value || '1', 10);
      recurrenceState.interval = Number.isFinite(parsed) ? Math.max(1, Math.min(999, parsed)) : 1;
      updateRecurrenceFrequencyLabels();
    } else if (target.id === 'recurrence-count' && recurrenceState) {
      const parsed = parseInt(target.value || '1', 10);
      recurrenceState.endCount = Number.isFinite(parsed) ? Math.max(1, Math.min(999, parsed)) : 1;
      recurrenceState.endSelection = 2;
      updateRecurrenceEndSelectionUI();
      updateRecurrenceOccurrenceLabel();
    }
  });

  document.addEventListener('change', (event) => {
    const target = event.target;
    if (!target || !target.matches) return;
    if (
      target.id === 'editor-title'
      || target.id === 'editor-notes'
      || target.matches('#subtasks-list .subtask-input')
    ) {
      flushEditorSave().catch(() => {});
      return;
    }
    if (target.id === 'date-modal-date') {
      if (target.value) {
        setDatePickerDay(target.value);
        if (datePickerState.target === 'start') datePickerState.mode = 'absolute';
        renderDatePicker();
      }
      return;
    }
    if (target.id === 'time-picker-input') {
      applyTimePickerInput();
      renderTimePicker();
      return;
    }
    if (target.id === 'recurrence-frequency') {
      if (recurrenceState) {
        recurrenceState.freq = target.value || 'WEEKLY';
        renderCustomRecurrence();
      }
      return;
    }
    if (target.id === 'recurrence-monthly-option') {
      if (recurrenceState) {
        recurrenceState.monthSelection = Number(target.value || 0);
        renderCustomRecurrence();
      }
      return;
    }
    if (target.id === 'recurrence-interval') {
      if (recurrenceState) {
        const parsed = parseInt(target.value || '1', 10);
        recurrenceState.interval = Number.isFinite(parsed) ? Math.max(1, Math.min(999, parsed)) : 1;
        target.value = String(recurrenceState.interval);
        updateRecurrenceFrequencyLabels();
      }
      return;
    }
    if (target.id === 'recurrence-count') {
      if (recurrenceState) {
        const parsed = parseInt(target.value || '1', 10);
        recurrenceState.endCount = Number.isFinite(parsed) ? Math.max(1, Math.min(999, parsed)) : 1;
        target.value = String(recurrenceState.endCount);
        updateRecurrenceOccurrenceLabel();
      }
      return;
    }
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

  document.addEventListener('focusin', (event) => {
    const target = event.target;
    if (!target || target.id !== 'recurrence-count' || !recurrenceState) return;
    recurrenceState.endSelection = 2;
    updateRecurrenceEndSelectionUI();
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
      refreshEditorStartDisplay();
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

  if ('serviceWorker' in navigator) {
    window.addEventListener('load', () => {
      navigator.serviceWorker.register('/sw.js').catch((error) => {
        console.error(error);
      });
    });
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', initPage);
  } else {
    initPage();
  }
})();
