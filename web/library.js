// 稿库、文件夹树、分页与批量整理。
const PAGE = 40;
const ZERO = { all: 0, recent: 0, starred: 0, trash: 0 };
const FOLDER = '<path d="M3.5 7A1.5 1.5 0 0 1 5 5.5h4l2 2.2h8A1.5 1.5 0 0 1 20.5 9.2V17.5A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5z"/>';
const I = {
  all: '<path d="M12 3.5 3.5 8 12 12.5 20.5 8z"/><path d="m3.5 12.5 8.5 4.5 8.5-4.5M3.5 16.5 12 21l8.5-4.5"/>',
  recent: '<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/>',
  star: '<path d="m12 3.6 2.6 5.3 5.8.8-4.2 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8-4.2-4.1 5.8-.8z"/>',
  inbox: '<path d="M4 13.5 6.5 5h11l2.5 8.5V19H4z"/><path d="M4 13.5h4.5l1 2h5l1-2H20"/>',
  trash: '<path d="M4.5 7h15M9.5 7V4.5h5V7M6.5 7l.8 12.5h9.4L17.5 7M10 11v5M14 11v5"/>',
  folder: FOLDER,
  folderPlus: FOLDER + '<path d="M12 10.5v5.5M9.25 13.25h5.5"/>',
  move: FOLDER + '<path d="M8.5 13.3h6.5M12.5 10.8l2.5 2.5-2.5 2.5"/>',
  doc: '<path d="M6.5 3.5h7.5l4 4v13h-11.5z"/><path d="M13.5 3.5V8h4.5M9.5 12.5h5.5M9.5 16h3.5"/>',
  search: '<circle cx="11" cy="11" r="6.5"/><path d="m20 20-4.2-4.2"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  import: '<path d="M12 4v11M7.5 10.5 12 15l4.5-4.5M4.5 15.5v4h15v-4"/>',
  export: '<path d="M12 15V4M7.5 8.5 12 4l4.5 4.5M4.5 14.5v5h15v-5"/>',
  play: '<path d="M8 5.5v13l10.5-6.5z"/>',
  edit: '<path d="M4.5 19.5h4L19 9l-4-4L4.5 15.5z"/><path d="m13.5 6.5 4 4"/>',
  rename: '<path d="M4 7.5v-2h10v2M9 5.5v13M7 18.5h4M14.5 12.5h6M17.5 12.5v6"/>',
  more: '<circle cx="5.5" cy="12" r="1.3" fill="currentColor"/><circle cx="12" cy="12" r="1.3" fill="currentColor"/><circle cx="18.5" cy="12" r="1.3" fill="currentColor"/>',
  chev: '<path d="m9.5 6 6 6-6 6"/>',
  restore: '<path d="M4.5 12a7.5 7.5 0 1 0 2.2-5.3L4.5 9"/><path d="M4.5 4.5V9H9"/>',
  side: '<rect x="3.5" y="4.5" width="17" height="15" rx="2"/><path d="M9.5 4.5v15"/>',
  key: '<rect x="3" y="6.5" width="18" height="11" rx="2"/><path d="M7 10h.01M10.5 10h.01M14 10h.01M17 10h.01M8 14h8"/>',
  book: '<path d="M12 6.5c-2-1.5-4.8-2-8-1.8v13.6c3.2-.2 6 .3 8 1.8 2-1.5 4.8-2 8-1.8V4.7c-3.2-.2-6 .3-8 1.8zM12 6.5v13.6"/>',
  db: '<ellipse cx="12" cy="6" rx="7" ry="2.5"/><path d="M5 6v12c0 1.4 3.1 2.5 7 2.5s7-1.1 7-2.5V6M5 12c0 1.4 3.1 2.5 7 2.5s7-1.1 7-2.5"/>',
  backup: '<rect x="3.5" y="4.5" width="17" height="4" rx="1"/><path d="M5 8.5v11h14v-11M10 12.5h4"/>',
  x: '<path d="M6.5 6.5l11 11M17.5 6.5l-11 11"/>',
};
const MARK = '<svg class="lib-mark" viewBox="0 0 32 32" aria-hidden="true" focusable="false"><rect x="1" y="1" width="30" height="30" rx="9"/><path class="m-l" d="M13 10h10M13 22h7"/><path class="m-r" d="M13 16h12"/><path class="m-c" d="M6.5 12.6 10 16l-3.5 3.4z"/></svg>';
const ESC = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };
const esc = s => String(s ?? '').replace(/[&<>"']/g, c => ESC[c]);
const ic = (n, c = '') => `<svg class="lib-ic ${c}" viewBox="0 0 24 24" aria-hidden="true" focusable="false">${I[n]}</svg>`;
const msg = e => (e && e.message) || String(e || '操作失败');
const pad = n => String(n).padStart(2, '0');
const num = n => (Number(n) || 0).toLocaleString('zh-CN');
const TITLES = { all: '全部稿件', recent: '最近提词', starred: '收藏', trash: '回收站' };
const NAV = [['all', '全部稿件', 'all'], ['recent', '最近提词', 'recent'], ['starred', '收藏', 'star'], ['uncat', '未分类', 'inbox'], ['trash', '回收站', 'trash']];
const SORTS = [['updated', '最近更新'], ['created', '创建时间'], ['title', '标题'], ['words', '字数']];

function dur(w, speed) {
  w = Number(w) || 0;
  if (!w) return '—';
  const m = Math.floor(w / speed);
  if (m < 1) return '不足 1 分钟';
  return m < 60 ? `约 ${m} 分钟` : `约 ${Math.floor(m / 60)} 小时 ${m % 60} 分`;
}
function rel(iso) {
  const d = new Date(iso || '');
  if (!iso || isNaN(d)) return '—';
  const now = new Date(), s = (now - d) / 1000, hm = `${pad(d.getHours())}:${pad(d.getMinutes())}`;
  if (s > -60 && s < 60) return '刚刚';
  if (s > 0 && s < 3600) return `${Math.floor(s / 60)} 分钟前`;
  const day = x => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const dd = Math.round((day(now) - day(d)) / 864e5);
  if (dd === 0) return `今天 ${hm}`;
  if (dd === 1) return `昨天 ${hm}`;
  if (d.getFullYear() === now.getFullYear()) return `${d.getMonth() + 1}月${d.getDate()}日`;
  return `${d.getFullYear()}/${d.getMonth() + 1}/${d.getDate()}`;
}
const full = iso => { const d = new Date(iso || ''); return isNaN(d) ? '' : d.toLocaleString('zh-CN', { hour12: false }); };

const SKELETON = `
<aside class="lib-side" aria-label="稿库导航">
  <div class="lib-brand">${MARK}<div><strong>提词器</strong><span>稿库</span></div></div>
  <nav class="lib-nav" data-nav aria-label="视图"></nav>
  <div class="lib-tree-head"><span>文件夹</span><button type="button" class="lib-icbtn sm" data-act="new-folder" title="新建文件夹" aria-label="新建文件夹">${ic('folderPlus')}</button></div>
  <div class="lib-tree" data-tree aria-label="文件夹"></div>
  <div class="lib-side-foot">
    <button type="button" class="lib-link" data-act="sample">${ic('book')}<span>打开示例</span></button>
    <button type="button" class="lib-link" data-act="shortcuts">${ic('key')}<span>快捷键说明</span><kbd>F1</kbd></button>
  </div>
</aside>
<section class="lib-main">
  <header class="lib-top">
    <button type="button" class="lib-icbtn" data-act="toggle-side" aria-expanded="true" aria-label="收起侧栏" title="收起侧栏">${ic('side')}</button>
    <div class="lib-crumb" data-crumb></div>
    <div class="lib-search" role="search">${ic('search')}<input type="text" data-q placeholder="搜索标题或正文" aria-label="搜索稿件" autocomplete="off" spellcheck="false" enterkeyhint="search"><button type="button" class="lib-clear" data-act="clear-search" aria-label="清除搜索" hidden>${ic('x')}</button></div>
    <select class="lib-sort" data-sort aria-label="排序方式">${SORTS.map(([v, t]) => `<option value="${v}">${t}</option>`).join('')}</select>
    <button type="button" class="lib-btn" data-act="import-menu" data-fk="import-menu" aria-haspopup="menu" aria-expanded="false">${ic('import')}<span>导入</span></button>
    <button type="button" class="lib-btn primary" data-act="new-doc">${ic('plus')}<span>新建稿件</span></button>
    <button type="button" class="lib-icbtn" data-act="more-menu" data-fk="more-menu" aria-haspopup="menu" aria-expanded="false" aria-label="更多操作" title="更多操作">${ic('more')}</button>
  </header>
  <div class="lib-bar" data-bar hidden></div>
  <div class="lib-scroll" data-scroll><div class="lib-list" data-list></div></div>
  <footer class="lib-pager" data-pager hidden></footer>
</section>`;

export function createLibrary(root, api) {
  const st = {
    view: 'all', folderId: null, q: '', page: 1, sort: 'updated', loaded: false, side: true, anchor: -1,
    data: { items: [], total: 0, folders: [], counts: { ...ZERO } },
    docs: new Set(), dirs: new Set(), closed: new Set(),
  };
  let idx = { fm: new Map(), km: new Map() }, seq = 0, timer = 0, composing = false, menu = null, dialog = null;

  root.classList.add('library');
  root.innerHTML = SKELETON;
  const $ = s => root.querySelector(s);
  const el = {
    nav: $('[data-nav]'), tree: $('[data-tree]'), crumb: $('[data-crumb]'), q: $('[data-q]'), clear: $('[data-act="clear-search"]'),
    sort: $('[data-sort]'), bar: $('[data-bar]'), scroll: $('[data-scroll]'), list: $('[data-list]'), pager: $('[data-pager]'),
    sideBtn: $('[data-act="toggle-side"]'),
  };
  const active = () => root.isConnected && root.getClientRects().length > 0;
  const curFolder = () => (st.view === 'folder' ? st.folderId : null);
  const doc = id => st.data.items.find(d => d.id === id);
  const selCount = () => st.docs.size + st.dirs.size;

  // ---------- 文件夹索引 ----------
  function index() {
    const fm = new Map(st.data.folders.map(f => [f.id, f])), km = new Map();
    for (const f of st.data.folders) {
      const k = f.parentId != null && f.parentId !== f.id && fm.has(f.parentId) ? f.parentId : 'root';
      if (!km.has(k)) km.set(k, []);
      km.get(k).push(f);
    }
    for (const a of km.values()) a.sort((x, y) => String(x.name).localeCompare(String(y.name), 'zh-CN', { numeric: true }));
    idx = { fm, km };
  }
  const kids = id => idx.km.get(id) || [];
  function path(id) {
    const out = [], seen = new Set();
    for (let f = idx.fm.get(id); f && !seen.has(f.id); f = idx.fm.get(f.parentId)) { seen.add(f.id); out.unshift(f); }
    return out;
  }
  const where = id => (id == null ? '未分类' : path(id).map(f => f.name).join(' / ') || '未分类');
  function subtree(id, into = new Set()) {
    if (into.has(id)) return into;
    into.add(id);
    kids(id).forEach(c => subtree(c.id, into));
    return into;
  }
  const docsIn = ids => { const s = new Set(); ids.forEach(id => subtree(id, s)); let n = 0; s.forEach(id => { n += Number(idx.fm.get(id)?.count) || 0; }); return n; };
  function dirRows() {
    if (st.q.trim() || st.page !== 1) return [];
    if (st.view === 'all') return kids('root');
    if (st.view === 'folder' && st.folderId != null) return kids(st.folderId);
    return [];
  }

  // ---------- 数据 ----------
  async function load() {
    const my = ++seq;
    root.classList.add('is-busy');
    let res;
    try {
      res = await api.call('list', { view: st.view, folderId: curFolder(), q: st.q.trim(), page: st.page, pageSize: PAGE, sort: st.sort });
    } catch (e) {
      if (my === seq) { root.classList.remove('is-busy'); if(!st.loaded) el.list.textContent='打开稿库失败，'+msg(e); api.toast(msg(e), 'error'); }
      return;
    }
    if (my !== seq) return;
    root.classList.remove('is-busy');
    st.data = {
      items: Array.isArray(res?.items) ? res.items : [], total: Number(res?.total) || 0,
      folders: Array.isArray(res?.folders) ? res.folders : [], counts: { ...ZERO, ...(res?.counts || {}) },
    };
    index();
    if (st.view === 'folder' && st.folderId != null && !idx.fm.has(st.folderId)) { st.view = 'all'; st.folderId = null; st.page = 1; return load(); }
    const pages = Math.max(1, Math.ceil(st.data.total / PAGE));
    if (st.page > pages) { st.page = pages; return load(); }
    const ids = new Set(st.data.items.map(d => d.id)), dirs = new Set(dirRows().map(f => f.id));
    st.docs.forEach(id => ids.has(id) || st.docs.delete(id));
    st.dirs.forEach(id => dirs.has(id) || st.dirs.delete(id));
    st.loaded = true;
    render();
  }
  async function run(fn, ok, clear) {
    try {
      await fn();
      if (clear) { st.docs.clear(); st.dirs.clear(); st.anchor = -1; }
      if (ok) api.toast(ok, 'success');
    } catch (e) { api.toast(msg(e), 'error'); }
    await load();
  }
  function go(view, folderId = null) {
    closeMenu(false);
    Object.assign(st, { view, folderId, page: 1, anchor: -1 });
    st.docs.clear(); st.dirs.clear();
    if (folderId != null) path(folderId).slice(0, -1).forEach(f => st.closed.delete(f.id));
    el.scroll.scrollTop = 0;
    render();
    load();
  }
  function setQ(v) {
    clearTimeout(timer);
    el.clear.hidden = !el.q.value;
    if (st.q === v) return;
    Object.assign(st, { q: v, page: 1, anchor: -1 });
    st.docs.clear(); st.dirs.clear();
    el.scroll.scrollTop = 0;
    load();
  }
  const queueQ = () => { clearTimeout(timer); el.clear.hidden = !el.q.value; timer = setTimeout(() => setQ(el.q.value), 260); };

  // ---------- 渲染 ----------
  function paint(fn) {
    const a = document.activeElement, fk = a && root.contains(a) ? a.closest('[data-fk]')?.dataset.fk : null;
    fn();
    if (fk && !root.contains(document.activeElement)) root.querySelector(`[data-fk="${CSS.escape(fk)}"]`)?.focus({ preventScroll: true });
  }
  const render = () => paint(() => {
    renderNav(); renderTree(); renderCrumb(); renderBar(); renderList(); renderPager();
    el.sort.value = st.sort;
    el.sort.disabled = st.view === 'recent';
    el.clear.hidden = !el.q.value;
    root.classList.toggle('is-trash', st.view === 'trash');
  });
  const renderSel = () => { renderBar(); renderList(); };

  function renderNav() {
    el.nav.innerHTML = NAV.map(([k, label, icon]) => {
      const on = k === 'uncat' ? st.view === 'folder' && st.folderId == null : st.view === k;
      const n = k === 'uncat' ? 0 : st.data.counts[k];
      return `<button type="button" class="lib-navi${on ? ' is-on' : ''}" data-act="nav" data-view="${k}" data-fk="nav:${k}"${on ? ' aria-current="page"' : ''}>${ic(icon)}<span>${label}</span>${n ? `<em>${num(n)}</em>` : ''}</button>`;
    }).join('');
  }
  function renderTree() {
    const rows = [];
    const walk = (pid, d) => kids(pid).forEach(f => {
      const has = kids(f.id).length > 0, open = !st.closed.has(f.id), on = st.view === 'folder' && st.folderId === f.id;
      rows.push(`<div class="lib-trow${on ? ' is-on' : ''}" data-depth="${d}">${has
        ? `<button type="button" class="lib-caret" data-act="toggle-node" data-id="${f.id}" tabindex="-1" aria-expanded="${open}" aria-label="${open ? '折叠' : '展开'}">${ic('chev')}</button>`
        : '<span class="lib-caret"></span>'}<button type="button" class="lib-tname" data-act="nav" data-view="folder" data-folder="${f.id}" data-fk="tree:${f.id}"${on ? ' aria-current="page"' : ''}${has ? ` aria-expanded="${open}"` : ''}>${ic('folder')}<span>${esc(f.name)}</span>${f.count ? `<em>${num(f.count)}</em>` : ''}</button><button type="button" class="lib-tmore" data-act="dir-more" data-id="${f.id}" data-fk="tmore:${f.id}" aria-haspopup="menu" aria-expanded="false" aria-label="文件夹操作：${esc(f.name)}">${ic('more')}</button></div>`);
      if (has && open) walk(f.id, d + 1);
    });
    walk('root', 0);
    el.tree.innerHTML = rows.join('') || '<p class="lib-tree-empty">还没有文件夹。点右上角 + 可以新建，用来整理稿件。</p>';
    el.tree.querySelectorAll('[data-depth]').forEach(n => n.style.setProperty('--d', n.dataset.depth));
  }
  function renderCrumb() {
    let h;
    if (st.view !== 'folder') h = `<h1>${TITLES[st.view]}</h1>`;
    else if (st.folderId == null) h = '<h1>未分类</h1>';
    else {
      const p = path(st.folderId);
      h = p.slice(0, -1).map(f => `<button type="button" class="lib-crumbi" data-act="nav" data-view="folder" data-folder="${f.id}">${esc(f.name)}</button>${ic('chev', 'sep')}`).join('') + `<h1>${esc(p.at(-1)?.name || '')}</h1>`;
    }
    el.crumb.innerHTML = h + (st.loaded ? `<span class="lib-total">${num(st.data.total)} 篇</span>` : '');
  }
  const bbtn = (a, i, t, c = '') => `<button type="button" class="lib-btn sm ${c}" data-act="${a}" data-fk="${a}">${ic(i)}<span>${t}</span></button>`;
  function renderBar() {
    const dirs = dirRows(), nAll = st.data.items.length + dirs.length, n = selCount();
    el.bar.hidden = !st.loaded || (!nAll && !n);
    if (el.bar.hidden) return;
    const all = n > 0 && n === nAll;
    const cb = `<input type="checkbox" class="lib-check" data-act="sel-page" data-fk="sel-page" aria-label="选择当页全部"${all ? ' checked' : ''}>`;
    if (!n) {
      el.bar.className = 'lib-bar';
      const tl = st.view === 'recent' ? '最近提词' : st.sort === 'created' ? '创建时间' : '更新时间';
      el.bar.innerHTML = `${cb}<span>名称</span><span class="c-where">位置</span><span class="c-len">字数 · 时长</span><span class="c-time">${tl}</span><span class="c-act"></span>`;
    } else {
      el.bar.className = 'lib-bar is-bulk';
      const nd = st.docs.size, nf = st.dirs.size, parts = [];
      if (st.view === 'trash') parts.push(bbtn('bulk-restore', 'restore', '恢复'), bbtn('bulk-purge', 'trash', '彻底删除', 'danger'));
      else {
        parts.push(bbtn('bulk-move', 'move', '移动到…'));
        if (nd) {
          const on = [...st.docs].every(id => doc(id)?.starred);
          parts.push(`<button type="button" class="lib-btn sm" data-act="bulk-star" data-v="${on ? 0 : 1}" data-fk="bulk-star">${ic('star')}<span>${on ? '取消收藏' : '收藏'}</span></button>`);
        }
        parts.push(bbtn('bulk-trash', 'trash', nf ? '删除' : '移到回收站', 'danger'));
      }
      const label = [nd && `${nd} 篇稿件`, nf && `${nf} 个文件夹`].filter(Boolean).join('、');
      el.bar.innerHTML = `${cb}<strong class="lib-count">已选 ${label}</strong><span class="lib-grow"></span>${parts.join('')}${bbtn('bulk-clear', 'x', '取消选择', 'ghost')}`;
    }
    el.bar.querySelector('.lib-check').indeterminate = n > 0 && !all;
  }
  function dirRow(f) {
    const on = st.dirs.has(f.id), sub = kids(f.id).length, name = esc(f.name);
    return `<div class="lib-row is-dir${on ? ' is-sel' : ''}" data-row="dir:${f.id}">
<input type="checkbox" class="lib-check" data-act="sel-dir" data-id="${f.id}" data-fk="cdir:${f.id}" aria-label="选择文件夹 ${name}"${on ? ' checked' : ''}>
<button type="button" class="lib-main-btn" data-act="open-dir" data-id="${f.id}" data-fk="dir:${f.id}" data-main><span class="lib-glyph">${ic('folder')}</span><span class="lib-txt"><strong>${name}</strong><small>${sub ? `${sub} 个子文件夹 · ` : ''}${num(docsIn([f.id]))} 篇稿件</small></span></button>
<span class="c-where"></span><span class="c-len"></span><span class="c-time"></span>
<span class="c-act"><button type="button" class="lib-icbtn sm" data-act="dir-more" data-id="${f.id}" data-fk="dmore:${f.id}" aria-haspopup="menu" aria-expanded="false" aria-label="文件夹操作">${ic('more')}</button></span></div>`;
  }
  function docRow(d) {
    const id = d.id, on = st.docs.has(id), trash = st.view === 'trash', title = esc(d.title || '未命名稿件');
    const pre = esc(String(d.preview || '').replace(/\s+/g, ' ').trim()) || '（空白稿件）';
    const t = st.view === 'recent' ? d.lastPlayed || d.updatedAt : st.sort === 'created' ? d.createdAt : d.updatedAt;
    const loc = esc(d.trashPath?.join(" / ") || where(d.folderId)), p = Math.max(0, Math.min(1, Number(d.progress) || 0));
    const acts = trash
      ? `<button type="button" class="lib-btn sm" data-act="restore" data-id="${id}" data-fk="restore:${id}">${ic('restore')}<span>恢复</span></button>`
      : `<button type="button" class="lib-star${d.starred ? ' is-on' : ''}" data-act="star" data-id="${id}" data-fk="star:${id}" aria-pressed="${!!d.starred}" aria-label="收藏" title="${d.starred ? '取消收藏' : '收藏'}">${ic('star')}</button>
<button type="button" class="lib-btn sm ghost" data-act="edit" data-id="${id}" data-fk="edit:${id}" title="编辑稿件">${ic('edit')}<span>编辑</span></button>
<button type="button" class="lib-btn sm primary" data-act="play" data-id="${id}" data-fk="play:${id}" title="开始提词">${ic('play', 'fill')}<span>提词</span></button>`;
    return `<div class="lib-row${on ? ' is-sel' : ''}" data-row="doc:${id}">
<input type="checkbox" class="lib-check" data-act="sel-doc" data-id="${id}" data-fk="cdoc:${id}" aria-label="选择 ${title}"${on ? ' checked' : ''}>
<button type="button" class="lib-main-btn" data-act="${trash ? 'pick' : 'play'}" data-id="${id}" data-fk="doc:${id}" data-main title="${trash ? '点击选择' : '点击开始提词'}"><span class="lib-glyph">${ic('doc', 'g1')}${ic('play', 'g2 fill')}</span><span class="lib-txt"><strong>${title}</strong><small>${pre}</small>${st.view === 'recent' && p > 0 ? `<i class="lib-prog" title="已读 ${Math.round(p * 100)}%"><b data-p="${p}"></b></i>` : ''}</span></button>
<span class="c-where" title="${loc}">${loc}</span>
<span class="c-len"><b>${num(d.words)} 字</b><small>${dur(d.words, api.prefs.speed)}</small></span>
<span class="c-time" title="${esc(full(t))}">${esc(rel(t))}</span>
<span class="c-act">${acts}<button type="button" class="lib-icbtn sm" data-act="doc-more" data-id="${id}" data-fk="more:${id}" aria-haspopup="menu" aria-expanded="false" aria-label="更多操作">${ic('more')}</button></span></div>`;
  }
  function renderList() {
    if (!st.loaded) { el.list.innerHTML = ''; return; }
    const items = st.data.items, dirs = dirRows();
    if (!items.length && !dirs.length) { el.list.innerHTML = emptyHTML(); return; }
    el.list.innerHTML = dirs.map(dirRow).join('') + items.map(docRow).join('');
    el.list.querySelectorAll('[data-p]').forEach(n => { n.style.width = `${n.dataset.p * 100}%`; });
  }
  const box = (i, h, p, acts = '') => `<div class="lib-empty"><span class="lib-empty-ic">${ic(i)}</span><h2>${h}</h2><p>${p}</p>${acts ? `<div class="lib-empty-acts">${acts}</div>` : ''}</div>`;
  const ebtn = (a, i, t, c = '') => `<button type="button" class="lib-btn ${c}" data-act="${a}">${ic(i)}<span>${t}</span></button>`;
  function emptyHTML() {
    const q = st.q.trim(), c = st.data.counts;
    if (q) return box('search', `没有找到与“${esc(q)}”相关的稿件`, st.view === 'all' ? '换个关键词试试，标题和正文都会被搜索。' : '当前范围内没有匹配结果，可以回到“全部稿件”里再搜。', ebtn('clear-search', 'x', '清除搜索'));
    if (st.view === 'all' && !c.all && !st.data.folders.length) return `<div class="lib-guide">${MARK}<h2>开始建立你的稿库</h2><p>稿件保存在本机。选一种方式开始，之后可以用文件夹整理、给常用稿件加星标。</p>
<div class="lib-guide-grid">
<button type="button" class="lib-card" data-act="new-doc">${ic('plus')}<strong>新建稿件</strong><span>直接输入或粘贴文稿</span><kbd>Ctrl N</kbd></button>
<button type="button" class="lib-card" data-act="import-files">${ic('import')}<strong>导入文件</strong><span>也可以把文件拖进窗口</span><kbd>Ctrl O</kbd></button>
<button type="button" class="lib-card" data-act="import-folder">${ic('folder')}<strong>导入文件夹</strong><span>一次导入整个文件夹的文稿</span></button>
<button type="button" class="lib-card" data-act="import-legacy">${ic('db')}<strong>迁入旧版数据</strong><span>选择旧库或合并稿库备份</span></button>
</div><div class="lib-guide-foot">${ebtn('sample', 'book', '打开示例', 'primary')}${ebtn('shortcuts', 'key', '快捷键说明', 'ghost')}</div></div>`;
    if (st.view === 'trash') return box('trash', '回收站是空的', '删除的稿件会先放在这里，可以随时恢复。');
    if (st.view === 'starred') return box('star', '还没有收藏', '在稿件行点星标，常用稿件就会集中在这里。');
    if (st.view === 'recent') return box('recent', '还没有提词记录', '开始提词后，最近用过的稿件会按播放时间排在这里。');
    return box('folder', '这里还没有稿件', '新建一篇，或者把文件导入到当前位置。', ebtn('new-doc', 'plus', '新建稿件', 'primary') + ebtn('import-files', 'import', '导入文件'));
  }
  function jumpPage(page) {
    const max=Math.max(1,Math.ceil(st.data.total/PAGE));
    const next=Math.min(max,Math.max(1,Math.trunc(Number(page))||st.page));
    if(st.page===next){renderPager();return;}
    st.page=next;st.anchor=-1;st.docs.clear();st.dirs.clear();
    el.scroll.scrollTop=0;load();
  }
  function focusPage() {
    if(el.pager.hidden)return;
    const input=el.pager.querySelector('input');
    input?.focus();input?.select();
  }
  function renderPager() {
    const pages = Math.max(1, Math.ceil(st.data.total / PAGE));
    el.pager.hidden = !st.loaded || pages <= 1;
    if (el.pager.hidden) return;
    el.pager.innerHTML = `<span>第 ${st.page} / ${pages} 页 · 共 ${num(st.data.total)} 篇</span><div class="lib-pages">
<label class="lib-jump">跳至 <input type="text" inputmode="numeric" maxlength="8" value="${st.page}" title="输入页码后按回车 Ctrl+G" aria-label="跳转页码"> 页</label>
<button type="button" class="lib-icbtn sm" data-act="page" data-dir="-1" data-fk="pg-prev" aria-label="上一页"${st.page <= 1 ? ' disabled' : ''}>${ic('chev', 'flip')}</button>
<button type="button" class="lib-icbtn sm" data-act="page" data-dir="1" data-fk="pg-next" aria-label="下一页"${st.page >= pages ? ' disabled' : ''}>${ic('chev')}</button></div>`;
  }
  function applySide() {
    root.classList.toggle('is-collapsed', !st.side);
    const t = st.side ? '收起侧栏' : '展开侧栏';
    el.sideBtn.setAttribute('aria-expanded', String(st.side));
    el.sideBtn.setAttribute('aria-label', t);
    el.sideBtn.title = t;
  }

  // ---------- 选择 ----------
  function pick(id, e) {
    const ids = st.data.items.map(d => d.id), i = ids.indexOf(id);
    if (e?.shiftKey && st.anchor >= 0 && i >= 0) ids.slice(Math.min(st.anchor, i), Math.max(st.anchor, i) + 1).forEach(x => st.docs.add(x));
    else { st.docs.has(id) ? st.docs.delete(id) : st.docs.add(id); st.anchor = i; }
    paint(renderSel);
  }
  function pickDir(id) { st.dirs.has(id) ? st.dirs.delete(id) : st.dirs.add(id); paint(renderSel); }
  function selectPage() {
    const nAll = st.data.items.length + dirRows().length;
    if (selCount() === nAll) { st.docs.clear(); st.dirs.clear(); }
    else { st.data.items.forEach(d => st.docs.add(d.id)); dirRows().forEach(f => st.dirs.add(f.id)); }
    paint(renderSel);
  }
  function clearSel() { st.docs.clear(); st.dirs.clear(); st.anchor = -1; paint(renderSel); }

  // ---------- 操作流程 ----------
  async function trashFlow(ids, folderIds) {
    if (!ids.length && !folderIds.length) return;
    const nf = folderIds.length;
    const message = nf
      ? `将删除 ${nf} 个文件夹及其全部子文件夹${ids.length ? `，并把另外选中的 ${ids.length} 篇稿件移到回收站` : ''}。文件夹内的 ${docsIn(folderIds)} 篇稿件会移到回收站。恢复稿件时会重建对应的文件夹，空文件夹不保留。`
      : `${ids.length} 篇稿件将移到回收站，之后可以在回收站中恢复。`;
    const ok = await api.confirm({ title: nf ? '删除文件夹' : '移到回收站', message, ok: nf ? '删除文件夹' : '移到回收站', danger: true });
    if (ok) await run(() => api.call('trash', { ids, folderIds }), '已移到回收站', true);
  }
  async function purgeFlow(ids) {
    if (!ids.length) return;
    if (!await api.confirm({ title: '彻底删除', message: `将彻底删除 ${ids.length} 篇稿件，删除后无法恢复。`, ok: '继续', danger: true })) return;
    if (!await api.confirm({ title: '再次确认', message: '此操作不可撤销。确定要永久删除所选稿件吗？', ok: '永久删除', danger: true })) return;
    await run(() => api.call('purge', { ids }), '已彻底删除', true);
  }
  async function moveFlow(ids, folderIds) {
    if (!ids.length && !folderIds.length) return;
    const target = await pickFolder(folderIds, ids.length + folderIds.length);
    if (target !== undefined) await run(() => api.call('move', { ids, folderIds, target }), '已移动', true);
  }
  async function newFolder(parentId) {
    const name = (await api.prompt({ title: parentId == null ? '新建文件夹' : '新建子文件夹', label: '文件夹名称', value: '', ok: '创建' }))?.trim();
    if (!name) return;
    if (parentId != null) st.closed.delete(parentId);
    await run(() => api.call('folder', { id: null, name, parentId }), '已创建文件夹');
  }
  async function renameFolder(f) {
    const name = (await api.prompt({ title: '重命名文件夹', label: '文件夹名称', value: f.name, ok: '保存' }))?.trim();
    if (name && name !== f.name) await run(() => api.call('folder', { id: f.id, name, parentId: f.parentId ?? null }), '已重命名');
  }
  async function renameDoc(d) {
    const title = (await api.prompt({ title: '重命名稿件', label: '稿件标题', value: d.title || '', ok: '保存' }))?.trim();
    if (title && title !== d.title) await run(() => api.call('rename', { id: d.id, title }), '已重命名');
  }
  const star = (ids, value) => run(() => api.call('star', { ids, value }), '', false);

  // ---------- 菜单 ----------
  function openMenu(anchor, items) {
    if (menu?.anchor === anchor) { closeMenu(); return; }
    closeMenu(false);
    const m = document.createElement('div');
    m.className = 'lib-menu';
    m.setAttribute('role', 'menu');
    for (const it of items) {
      if (it === '-') { const s = document.createElement('div'); s.className = 'lib-sep'; s.setAttribute('role', 'separator'); m.append(s); continue; }
      const b = document.createElement('button');
      b.type = 'button'; b.tabIndex = -1; b.className = 'lib-mi' + (it.danger ? ' danger' : '');
      b.setAttribute('role', 'menuitem');
      b.innerHTML = ic(it.icon);
      const s = document.createElement('span'); s.textContent = it.label; b.append(s);
      if (it.hint) { const k = document.createElement('kbd'); k.textContent = it.hint; b.append(k); }
      b.addEventListener('click', () => { closeMenu(true); it.run(); });
      m.append(b);
    }
    m.addEventListener('keydown', e => {
      const bs = [...m.querySelectorAll('.lib-mi')], i = bs.indexOf(document.activeElement);
      const k = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: bs.length - 1 }[e.key];
      if (k !== undefined) { e.preventDefault(); bs[(k + bs.length) % bs.length].focus(); }
      else if (e.key === 'Tab') { e.preventDefault(); closeMenu(true); }
    });
    root.append(m);
    anchor.setAttribute('aria-expanded', 'true');
    menu = { el: m, anchor, fk: anchor.dataset.fk };
    const r = anchor.getBoundingClientRect(), w = m.offsetWidth, h = m.offsetHeight, W = innerWidth, H = innerHeight;
    let x = r.right - w;
    if (x < 8) x = r.left;
    x = Math.max(8, Math.min(x, W - w - 8));
    let y = r.bottom + 6;
    if (y + h > H - 8) y = r.top - h - 6 >= 8 ? r.top - h - 6 : Math.max(8, H - h - 8);
    m.style.left = `${x}px`;
    m.style.top = `${y}px`;
    m.querySelector('.lib-mi')?.focus();
  }
  function closeMenu(focus = true) {
    if (!menu) return;
    const { el: m, anchor, fk } = menu;
    menu = null;
    m.remove();
    anchor.setAttribute('aria-expanded', 'false');
    if (!focus) return;
    const t = anchor.isConnected ? anchor : fk && root.querySelector(`[data-fk="${CSS.escape(fk)}"]`);
    t?.focus({ preventScroll: true });
  }
  function docMenu(b, id) {
    const d = doc(id);
    if (!d) return;
    openMenu(b, st.view === 'trash' ? [
      { icon: 'restore', label: '恢复', run: () => run(() => api.call('restore', { ids: [id] }), '已恢复') },
      '-', { icon: 'trash', label: '彻底删除…', danger: true, run: () => purgeFlow([id]) },
    ] : [
      { icon: 'play', label: '开始提词', run: () => api.play(id) },
      { icon: 'edit', label: '编辑', run: () => api.edit(id) },
      { icon: 'rename', label: '重命名…', hint: 'F2', run: () => renameDoc(d) },
      { icon: 'star', label: d.starred ? '取消收藏' : '收藏', run: () => star([id], !d.starred) },
      { icon: 'move', label: '移动到…', run: () => moveFlow([id], []) },
      { icon: 'export', label: '导出', run: () => api.exportDoc(id) },
      '-', { icon: 'trash', label: '移到回收站', hint: 'Del', danger: true, run: () => trashFlow([id], []) },
    ]);
  }
  function dirMenu(b, id) {
    const f = idx.fm.get(id);
    if (!f) return;
    openMenu(b, [
      { icon: 'folder', label: '打开', run: () => go('folder', id) },
      { icon: 'plus', label: '在此新建稿件', run: () => api.newDoc(id) },
      { icon: 'import', label: '导入文件到此处', run: () => api.importFiles(id) },
      { icon: 'folderPlus', label: '新建子文件夹…', run: () => newFolder(id) },
      { icon: 'rename', label: '重命名…', run: () => renameFolder(f) },
      { icon: 'move', label: '移动到…', run: () => moveFlow([], [id]) },
      '-', { icon: 'trash', label: '删除文件夹…', danger: true, run: () => trashFlow([], [id]) },
    ]);
  }

  // ---------- 移动弹窗 ----------
  function pickFolder(exclude, n) {
    return new Promise(resolve => {
      const prev = document.activeElement, ban = new Set();
      exclude.forEach(id => subtree(id, ban));
      const opts = [{ id: null, name: '顶层 / 未分类', d: 0 }];
      const walk = (pid, d) => kids(pid).forEach(f => { if (!ban.has(f.id)) { opts.push({ id: f.id, name: f.name, d }); walk(f.id, d + 1); } });
      walk('root', 1);
      const back = document.createElement('div');
      back.className = 'lib-scrim';
      back.innerHTML = `<div class="lib-dialog" role="dialog" aria-modal="true" aria-label="移动到"><header><h2>移动到</h2><p></p></header><div class="lib-pick" role="listbox" aria-label="目标位置"></div><footer><button type="button" class="lib-btn ghost" data-d="cancel">取消</button><button type="button" class="lib-btn primary" data-d="ok" disabled>移动到此处</button></footer></div>`;
      const dlg = back.firstElementChild, list = dlg.querySelector('.lib-pick'), okBtn = dlg.querySelector('[data-d="ok"]');
      dlg.querySelector('p').textContent = `已选 ${n} 项，选择目标位置（不包括所选文件夹及其子文件夹）`;
      let sel;
      const btns = opts.map((o, i) => {
        const b = document.createElement('button');
        b.type = 'button'; b.className = 'lib-opt'; b.tabIndex = i ? -1 : 0;
        b.setAttribute('role', 'option'); b.setAttribute('aria-selected', 'false');
        b.style.setProperty('--d', o.d);
        b.innerHTML = ic(o.id == null ? 'inbox' : 'folder');
        const s = document.createElement('span'); s.textContent = o.name; b.append(s);
        b.addEventListener('click', () => choose(i));
        b.addEventListener('dblclick', () => { choose(i); done(true); });
        list.append(b);
        return b;
      });
      function choose(i) {
        sel = opts[i].id;
        btns.forEach((b, j) => { b.setAttribute('aria-selected', String(j === i)); b.tabIndex = j === i ? 0 : -1; });
        okBtn.disabled = false;
        btns[i].focus();
      }
      function done(ok) {
        if (dialog !== api_) return;
        dialog = null;
        back.remove();
        if (prev?.isConnected) prev.focus({ preventScroll: true });
        resolve(ok && sel !== undefined ? sel : undefined);
      }
      const api_ = { close: () => done(false) };
      list.addEventListener('keydown', e => {
        const i = btns.indexOf(document.activeElement);
        if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); choose(Math.max(0, Math.min(btns.length - 1, i + (e.key === 'ArrowDown' ? 1 : -1)))); }
        else if (e.key === 'Enter' && sel !== undefined) { e.preventDefault(); done(true); }
      });
      dlg.addEventListener('click', e => { const d = e.target.closest('[data-d]')?.dataset.d; if (d) done(d === 'ok'); });
      dlg.addEventListener('keydown', e => {
        if (e.key !== 'Tab') return;
        const f = [...dlg.querySelectorAll('button:not(:disabled)')].filter(b => b.tabIndex >= 0);
        if (e.shiftKey && document.activeElement === f[0]) { e.preventDefault(); f.at(-1).focus(); }
        else if (!e.shiftKey && document.activeElement === f.at(-1)) { e.preventDefault(); f[0].focus(); }
      });
      back.addEventListener('pointerdown', e => { if (e.target === back) done(false); });
      dialog = api_;
      root.append(back);
      btns[0].focus();
    });
  }

  // ---------- 事件 ----------
  const H = {
    nav: b => { const v = b.dataset.view; v === 'uncat' ? go('folder', null) : v === 'folder' ? go('folder', +b.dataset.folder) : go(v); },
    'toggle-node': (b, id) => { st.closed.has(id) ? st.closed.delete(id) : st.closed.add(id); paint(renderTree); },
    'open-dir': (b, id, e) => (e.ctrlKey || e.metaKey || selCount() ? pickDir(id) : go('folder', id)),
    play: (b, id, e) => (b.hasAttribute('data-main') && (e.ctrlKey || e.metaKey || e.shiftKey || selCount()) ? pick(id, e) : api.play(id)),
    pick: (b, id, e) => pick(id, e),
    edit: (b, id) => api.edit(id),
    star: (b, id) => star([id], !doc(id)?.starred),
    restore: (b, id) => run(() => api.call('restore', { ids: [id] }), '已恢复'),
    'doc-more': (b, id) => docMenu(b, id),
    'dir-more': (b, id) => dirMenu(b, id),
    'sel-doc': (b, id, e) => pick(id, e),
    'sel-dir': (b, id) => pickDir(id),
    'sel-page': () => selectPage(),
    'bulk-move': () => moveFlow([...st.docs], [...st.dirs]),
    'bulk-star': b => star([...st.docs], b.dataset.v === '1'),
    'bulk-trash': () => trashFlow([...st.docs], [...st.dirs]),
    'bulk-restore': () => run(() => api.call('restore', { ids: [...st.docs] }), `已恢复 ${st.docs.size} 篇稿件`, true),
    'bulk-purge': () => purgeFlow([...st.docs]),
    'bulk-clear': () => clearSel(),
    'new-doc': () => api.newDoc(curFolder()),
    'new-folder': () => newFolder(curFolder()),
    'import-files': () => api.importFiles(curFolder()),
    'import-folder': () => api.importFolder(curFolder()),
    'import-legacy': () => api.importLegacy(),
    sample: () => api.sample(),
    shortcuts: () => api.shortcuts(),
    'toggle-side': () => { st.side = !st.side; applySide(); },
    'clear-search': () => { el.q.value = ''; setQ(''); el.q.focus(); },
    page: b => jumpPage(st.page+Number(b.dataset.dir)),
    'import-menu': b => openMenu(b, [
      { icon: 'import', label: '导入文件…', hint: 'Ctrl O', run: () => api.importFiles(curFolder()) },
      { icon: 'folder', label: '导入文件夹…', run: () => api.importFolder(curFolder()) },
      '-', { icon: 'db', label: '迁入旧版数据库或备份…', run: () => api.importLegacy() },
    ]),
    'more-menu': b => openMenu(b, [
      { icon: 'folderPlus', label: '新建文件夹…', run: () => newFolder(curFolder()) },
      { icon: 'backup', label: '备份稿库…', run: () => api.backup() },
      { icon: 'db', label: '关于与数据位置', run: () => api.about() },
      '-', { icon: 'book', label: '打开示例', run: () => api.sample() },
      { icon: 'key', label: '快捷键说明', hint: 'F1', run: () => api.shortcuts() },
    ]),
  };
  root.addEventListener('click', e => {
    const b = e.target.closest('[data-act]');
    if (b?.closest('.lib-list, .lib-bar, .lib-pager') && (root.classList.contains('is-busy') || st.q!==el.q.value)) {
      e.preventDefault();return;
    }
    if (!b || !root.contains(b) || b.disabled || b.closest('.lib-menu, .lib-scrim')) return;
    H[b.dataset.act]?.(b, b.dataset.id != null ? +b.dataset.id : null, e);
  });
  root.addEventListener('contextmenu', e => {
    const row = e.target.closest('.lib-row, .lib-trow');
    const m = row?.querySelector('[data-act="doc-more"], [data-act="dir-more"]');
    if (!m) return;
    e.preventDefault();
    m.click();
  });
  const focusRow = i => { const r = el.list.querySelectorAll('[data-main]'); if (r.length) r[Math.max(0, Math.min(r.length - 1, i))].focus(); };
  el.list.addEventListener('keydown', e => {
    const row = e.target.closest('.lib-row');
    if (!row || e.altKey || e.isComposing || e.keyCode===229) return;
    if(root.classList.contains('is-busy') || st.q!==el.q.value){e.preventDefault();return;}
    const rows = [...el.list.querySelectorAll('.lib-row')], i = rows.indexOf(row);
    const [kind, sid] = row.dataset.row.split(':'), id = +sid, has = selCount() > 0;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      if (e.key === 'ArrowUp' && i === 0) el.q.focus(); else focusRow(i + (e.key === 'ArrowDown' ? 1 : -1));
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a') { e.preventDefault(); selectPage(); }
    else if (e.key === 'Delete') {
      e.preventDefault();
      const ids = has ? [...st.docs] : kind === 'doc' ? [id] : [];
      if (st.view === 'trash') purgeFlow(ids);
      else trashFlow(ids, has ? [...st.dirs] : kind === 'dir' ? [id] : []);
    } else if (e.key === 'F2' && st.view !== 'trash') {
      e.preventDefault();
      if (kind === 'doc' && doc(id)) renameDoc(doc(id)); else if (kind === 'dir' && idx.fm.has(id)) renameFolder(idx.fm.get(id));
    }
  });
  el.tree.addEventListener('keydown', e => {
    const b = e.target.closest('.lib-tname');
    if (!b) return;
    const all = [...el.tree.querySelectorAll('.lib-tname')], i = all.indexOf(b), id = +b.dataset.folder;
    const f = idx.fm.get(id), has = kids(id).length > 0;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); all[i + (e.key === 'ArrowDown' ? 1 : -1)]?.focus(); }
    else if (e.key === 'ArrowRight' && has) { e.preventDefault(); if (st.closed.delete(id)) paint(renderTree); else all[i + 1]?.focus(); }
    else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      if (has && !st.closed.has(id)) { st.closed.add(id); paint(renderTree); }
      else if (f?.parentId != null) $(`[data-fk="tree:${f.parentId}"]`)?.focus();
    }
  });
  el.pager.addEventListener('keydown',e=>{
    if(e.target.tagName!=='INPUT'||e.isComposing)return;
    if(e.key==='Enter'){e.preventDefault();jumpPage(e.target.value);}
  });
  el.q.addEventListener('compositionstart', () => { composing = true; });
  el.q.addEventListener('compositionend', () => { composing = false; queueQ(); });
  el.q.addEventListener('input', () => { if (!composing) queueQ(); });
  el.q.addEventListener('keydown', e => {
    if (e.isComposing) return;
    if (e.key === 'Enter') { e.preventDefault(); setQ(el.q.value); }
    else if (e.key === 'ArrowDown') { e.preventDefault(); focusRow(0); }
  });
  el.sort.addEventListener('change', () => { st.sort = el.sort.value; st.page = 1; st.docs.clear(); st.dirs.clear(); el.scroll.scrollTop = 0; load(); });
  document.addEventListener('pointerdown', e => {
    if (!menu || !active() || menu.el.contains(e.target) || menu.anchor.contains(e.target)) return;
    closeMenu(false);
  }, true);
  window.addEventListener('resize', () => closeMenu(false));
  el.scroll.addEventListener('scroll', () => closeMenu(false), { passive: true });
  el.tree.addEventListener('scroll', () => closeMenu(false), { passive: true });

  applySide();
  render();

  return {
    showImported: (folderId) => { clearTimeout(timer); st.q=''; el.q.value=''; el.clear.hidden=true; st.sort='updated'; el.sort.value='updated'; st.page=1; st.docs.clear(); st.dirs.clear(); el.scroll.scrollTop=0; st.view=folderId==null?'all':'folder'; st.folderId=folderId??null; return load(); },
    refresh: () => { closeMenu(false); dialog?.close(); return load(); },
    search: () => { el.q.focus(); el.q.select(); },
    newDoc: () => api.newDoc(curFolder()),
    importFiles: () => api.importFiles(curFolder()),
    clearSelection: () => clearSel(),
    hasOverlay: () => active() && !!(menu || dialog),
    escape: () => {
      if (!active()) return false;
      if (menu) { closeMenu(true); return true; }
      if (dialog) { dialog.close(); return true; }
      if (selCount()) { clearSel(); return true; }
      if (el.q.value) { el.q.value = ''; setQ(''); return true; }
      return false;
    },
    getFolderId: () => curFolder(),focusPage,
  };
}
