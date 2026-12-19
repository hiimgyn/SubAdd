import { invoke, listen, onDragDrop, win, isMock } from './api.js';
import { S, $, call, setState, onState, esc, t, icon, langBadge, fmtOffset, basename, dirname, toast } from './ui.js';
import { setLang } from './i18n.js';
import { openPreview } from './preview.js';
import { openTranslate, refreshTranslate } from './translate.js';

const Q = new URLSearchParams(location.search);
const ui = { rail: innerWidth >= 1000, notice: null, dragging: false, max: false };

// ---------------------------------------------------------------- render
function render() {
  const st = S.state;
  setLang(st.ui_lang);
  const empty = !st.inputs.length;
  document.body.classList.remove('is-loading');
  document.body.classList.toggle('is-empty', empty);
  document.body.classList.toggle('rail-closed', !ui.rail);
  renderTitlebar();
  if (empty) return renderEmpty();
  const focus = document.activeElement?.id;
  $('#rail').innerHTML = railView();
  $('#toolbar').innerHTML = toolbarView();
  $('#list').innerHTML = st.jobs.length ? st.jobs.map(rowView).join('') : noPairsView();
  $('#notices').innerHTML = noticesView();
  $('#actionbar').innerHTML = actionView();
  if (focus) document.getElementById(focus)?.focus();
  observeThumbs();
}

const setHtml = (el, h) => { if (el._h !== h) el.innerHTML = el._h = h; };

function renderTitlebar() {
  const st = S.state;
  $('#tbVer').textContent = 'v' + st.version;
  document.querySelectorAll('[data-act=lang]').forEach(b => b.setAttribute('aria-checked', b.dataset.v === st.ui_lang));
  const pill = $('#updPill');
  pill.hidden = !S.update;
  if (S.update) pill.innerHTML = `${icon('circle-arrow-up', 14)}<span>${esc(t('updatePill', S.update.version))}</span>`;
  const set = (id, ic, label) => { const b = $(id); b.innerHTML = icon(ic, id === '#wMax' ? 13 : 16); b.setAttribute('aria-label', label); b.dataset.tip = label; };
  set('#wMin', 'minus', t('minimize'));
  set('#wMax', ui.max ? 'copy' : 'square', t(ui.max ? 'restore' : 'maximize'));
  set('#wClose', 'x', t('close'));
}

const emptyView = () => `
  <div class="dz-card glass">
    <div class="dz-ring" aria-hidden="true"></div>
    <img class="dz-art" src="assets/drop-hero.svg" alt="" width="300" height="225">
    <h1>${esc(t(ui.dragging ? 'dropNow' : 'dropTitle'))}</h1>
    <p class="muted">${esc(t('dropSub'))}</p>
    <div class="dz-btns">
      <button class="btn primary lg" data-act="pick-folders">${icon('folder-plus', 18)}${esc(t('addFolder'))}</button>
      <button class="btn lg" data-act="pick-files">${icon('file-plus', 18)}${esc(t('addFiles'))}</button>
    </div>
    <div class="dz-formats" aria-hidden="true">${['MKV', 'MP4', 'SRT', 'ASS', 'VTT', 'SUP'].map(f => `<span>${f}</span>`).join('')}</div>
    <div class="dz-ff" id="dzFf"></div>
  </div>`;
// Ô ffmpeg vẽ riêng: tiến độ tải đổi liên tục mà không vẽ lại (và chạy lại hiệu ứng) cả thẻ.
function renderEmpty() {
  setHtml($('#empty'), emptyView());
  const st = S.state;
  setHtml($('#dzFf'), st.tools.ok ? '' : ffProgress() || `<span class="ab-warn">${icon('triangle-alert', 16)}${esc(st.tools.message)}</span>${ffButton()}`);
}

// Thiếu ffmpeg: nút tải, hoặc thanh tiến độ khi đang tải (dùng ở màn hình trống và thanh dưới).
const ffButton = () => `<button class="btn" data-act="get-ff">${icon('download', 16)}${esc(t('getFf'))}</button>`;
function ffProgress() {
  const dl = S.state.tools.downloading;
  return dl == null ? '' : `<div class="ab-prog">
      <div class="ab-line"><span class="ab-label">${icon('loader', 16, 'spin')}${esc(t('ffDl'))}</span><b class="ab-count">${Math.round(dl * 100)}%</b></div>
      <div class="bar" role="progressbar" aria-valuenow="${Math.round(dl * 100)}"><i style="--p:${dl}"></i></div>
    </div>`;
}

function railView() {
  const o = S.state.options, st = S.state, out = o.out_dir, dis = st.running || st.translating ? 'disabled' : '';
  const toggle = (id, act, on, ic, label) => `
    <label class="rail-row toggle-row" data-tip-rail="${esc(label)}">
      <span class="rail-ic">${icon(ic, 18)}</span><span class="rail-lbl">${esc(label)}</span>
      <input type="checkbox" class="switch" id="${id}" data-act="${act}" ${on ? 'checked' : ''} ${dis}>
    </label>`;
  return `
    <div class="rail-head">
      <span class="rail-title">${icon('sliders', 16)}<span>${esc(t('settings'))}</span></span>
      <button class="icon-btn" id="railBtn" data-act="rail" aria-label="${esc(t(ui.rail ? 'collapse' : 'expand'))}" data-tip="${esc(t(ui.rail ? 'collapse' : 'expand'))}">${icon(ui.rail ? 'panel-left-close' : 'panel-left-open', 18)}</button>
    </div>
    <div class="rail-group">
      <div class="rail-row stack" data-tip-rail="${esc(t('subLang'))}" data-act-rail="rail">
        <span class="rail-cap"><span class="rail-ic">${icon('captions', 18)}</span><span class="rail-lbl">${esc(t('subLang'))}</span></span>
        <div class="lang-select">${langBadge(o.lang)}
          <select id="optLang" data-act="opt-lang" ${dis} aria-label="${esc(t('subLang'))}">${langOptions(o.lang, o.lang_title)}</select>
          ${icon('chevron-down', 16, 'sel-chev')}
        </div>
      </div>
      ${toggle('optDefault', 'opt-default', o.set_default, 'star', t('setDefault'))}
      ${toggle('optRec', 'opt-rec', st.recursive, 'folder-tree', t('recursive'))}
    </div>
    <div class="rail-group">
      <div class="rail-row stack" data-tip-rail="${esc(t('existing'))}" data-act-rail="rail">
        <span class="rail-cap"><span class="rail-ic">${icon(o.existing === 'skip' ? 'skip-forward' : 'refresh-cw', 18)}</span><span class="rail-lbl">${esc(t('existing'))}</span></span>
        <div class="seg full" role="radiogroup" aria-label="${esc(t('existing'))}">
          <button role="radio" id="exSkip" data-act="opt-existing" data-v="skip" ${dis} aria-checked="${o.existing === 'skip'}">${icon('skip-forward', 14)}${esc(t('skip'))}</button>
          <button role="radio" id="exOver" data-act="opt-existing" data-v="overwrite" ${dis} aria-checked="${o.existing === 'overwrite'}">${icon('refresh-cw', 14)}${esc(t('overwrite'))}</button>
        </div>
      </div>
      <div class="rail-row stack" data-tip-rail="${esc(t('outDir'))}" data-act-rail="rail">
        <span class="rail-cap"><span class="rail-ic">${icon('folder-open', 18)}</span><span class="rail-lbl">${esc(t('outDir'))}</span></span>
        <div class="out-pill ${out ? '' : 'is-default'}" data-tip="${esc(out ?? t('outDefault'))}">${icon(out ? 'folder' : 'folder-tree', 14)}<bdi>${esc(out ?? t('outDefault'))}</bdi></div>
        <div class="out-btns">
          <button class="btn sm" id="outPick" data-act="pick-out" ${dis}>${icon('folder', 14)}${esc(t('change'))}</button>
          ${out ? `<button class="btn sm ghost" id="outReset" data-act="reset-out" ${dis}>${icon('rotate-ccw', 14)}${esc(t('reset'))}</button>` : ''}
        </div>
      </div>
    </div>`;
}

let langList = null, langListFor = null;
function langOptions(cur, curTitle) {
  const list = langList ?? [{ code: cur, title: curTitle ?? cur }];
  return list.map(l => `<option value="${esc(l.code)}" ${l.code === cur ? 'selected' : ''}>${esc(l.title)}</option>`).join('');
}
async function ensureLanguages() {
  if (langListFor === S.state.ui_lang) return;
  langListFor = S.state.ui_lang;
  langList = await call('languages').catch(() => null);
  render();
}

function toolbarView() {
  const st = S.state, jobs = st.jobs;
  const on = jobs.filter(j => j.enabled).length;
  const all = jobs.length && on === jobs.length;
  const sorted = st.mode === 'sorted';
  const busy = st.running || st.translating;
  return `
    <label class="cb" data-tip="${esc(t('selectAll'))}">
      <input type="checkbox" id="cbAll" data-act="all" ${all ? 'checked' : ''} ${busy || !jobs.length ? 'disabled' : ''} aria-label="${esc(t('selectAll'))}">
      <span class="cb-box ${on && !all ? 'mixed' : ''}">${icon(on && !all ? 'minus' : 'check', 12)}</span>
    </label>
    <div class="stats">
      <span class="stat">${icon('film', 16)}<b>${st.counts.videos}</b><span>${esc(t('videos'))}</span></span>
      <span class="stat">${icon('captions', 16)}<b>${st.counts.subs}</b><span>${esc(t('subs'))}</span></span>
      <span class="stat mode ${sorted ? 'warn' : ''}" ${sorted ? `data-tip="${esc(t('sortedHint'))}"` : ''}>${icon(sorted ? 'triangle-alert' : 'hash', 15)}<span class="hide-sm">${esc(t('matchBy'))}</span><b>${esc(st.mode_label)}</b></span>
    </div>
    <div class="tb-actions">
      <button class="btn" id="btnAdd" data-act="add-menu" ${busy ? 'disabled' : ''} aria-haspopup="menu">${icon('plus', 16)}<span>${esc(t('add'))}</span></button>
      <button class="btn" id="btnTr" data-act="translate" ${busy || !jobs.length ? 'disabled' : ''}>${icon('languages', 16)}<span>${esc(t('translate'))}</span></button>
      <button class="icon-btn" id="btnClear" data-act="clear" ${busy ? 'disabled' : ''} aria-label="${esc(t('clear'))}" data-tip="${esc(t('clear'))}">${icon('trash', 17)}</button>
    </div>`;
}

function rowView(j, i) {
  const st = S.state, s = j.status, busy = st.running || st.translating;
  const ext = j.name.match(/\.[^.]+$/)?.[0] ?? '', stem = j.name.slice(0, j.name.length - ext.length);
  const th = S.thumbs.get(j.video);
  const tr = S.tr.get(i);
  // Errors are long (ffmpeg stderr): a short "Error" pill, full text in the tooltip, click copies it.
  const err = s.kind === 'failed' ? s.message : tr?.kind === 'failed' ? tr.message : '';
  const detail = err ? '' : s.kind === 'skipped' ? s.message
    : tr && tr.kind !== 'done' ? (tr.kind === 'running' ? `${t('translatingJob')} ${Math.round(tr.progress * 100)}%` : tr.message) : '';
  const noSub = !j.subs.length;
  const hasText = j.subs.some(x => x.kind === 'text');
  return `
  <div class="job ${j.enabled ? '' : 'off'} ${noSub ? 'nosub' : ''} st-${s.kind}" role="listitem" data-i="${i}">
    <label class="cb"><input type="checkbox" id="en${i}" data-act="enable" data-i="${i}" ${j.enabled ? 'checked' : ''} ${busy ? 'disabled' : ''} aria-label="${esc(t('toggleJob'))}: ${esc(j.name)}"><span class="cb-box">${icon('check', 12)}</span></label>
    <button class="thumb" data-act="preview" data-i="${i}" data-thumb="${i}" aria-label="${esc(t('preview'))}" tabindex="-1">${th ? `<img src="${th}" alt="">` : '<span class="skel"></span>'}<span class="thumb-eye">${icon('eye', 18)}</span></button>
    <div class="jname">
      <div class="nm" title="${esc(j.video)}">${esc(stem)}<span class="ext">${esc(ext)}</span></div>
      <div class="emb" data-emb="${i}">${embView(j.video)}</div>
      ${err ? errPill(err) : ''}
      ${detail ? `<div class="detail" title="${esc(detail)}">${esc(detail)}</div>` : ''}
    </div>
    <span class="arrow" aria-hidden="true">${icon('arrow-right', 16)}</span>
    <div class="chips">${noSub ? `<span class="nosub-tag">${icon('triangle-alert', 14)}${esc(t('noSub'))}</span>` : j.subs.map((x, k) => chipView(x, i, k, busy)).join('')}</div>
    <div class="acts">
      <button class="icon-btn" data-act="preview" data-i="${i}" aria-label="${esc(t('preview'))}" data-tip="${esc(t('preview'))}">${icon('eye', 17)}</button>
      <button class="icon-btn" data-act="offset" data-i="${i}" ${noSub ? 'disabled' : ''} aria-label="${esc(t('offset'))}" data-tip="${esc(t('offset'))}">${icon('timer', 17)}</button>
      <button class="icon-btn" data-act="translate" data-i="${i}" ${!hasText || busy ? 'disabled' : ''} aria-label="${esc(t('translateJob'))}" data-tip="${esc(t('translateJob'))}">${icon('languages', 17)}</button>
      <button class="icon-btn" id="att${i}" data-act="attach" data-i="${i}" ${busy ? 'disabled' : ''} aria-haspopup="menu" aria-label="${esc(t('addSub'))}" data-tip="${esc(t('addSub'))}">${icon('plus', 17)}</button>
    </div>
    <div class="stat-cell" data-stat="${i}">${statusView(s, tr)}</div>
    ${s.kind === 'running' ? `<div class="row-prog" style="--p:${s.progress}"></div>` : ''}
  </div>`;
}

function errPill(msg) {
  return `<button class="err-pill" data-act="copy-err" data-copy="${esc(msg)}" data-tip="${esc(msg)}

${esc(t('clickCopy'))}" aria-label="${esc(t('errLbl'))}: ${esc(msg)}">${icon('circle-alert', 13)}${esc(t('errLbl'))}${icon('copy', 11, 'err-copy')}</button>`;
}

// Badges for the subtitle tracks already inside the video (loaded with the thumbnail).
export function embView(video) {
  const e = S.emb.get(video);
  if (!e?.length) return '';
  return `<span class="emb-ic" data-tip="${esc(t('inVideo'))}">${icon('film', 12)}</span>` +
    e.map(x => langBadge(x.lang, [x.title, x.codec].filter(Boolean).join(' · '))).join('');
}

function chipView(x, i, k, busy) {
  const tip = [x.lang_title, x.path].filter(Boolean).join(' · ');
  return `<span class="chip ${x.kind === 'image' ? 'img' : ''}">
    <button class="chip-main" data-act="preview" data-i="${i}" data-s="${k}" data-tip="${esc(tip)}" aria-label="${esc(t('preview'))}: ${esc(x.name)}">
      ${langBadge(x.lang)}<span class="cn">${esc(x.name)}</span>
      ${x.kind === 'image' ? `<span class="mini" aria-label="${esc(t('imageSub'))}">${icon('image', 13)}</span>` : ''}
      ${x.charenc ? `<span class="tag enc">${esc(x.charenc)}</span>` : ''}
      ${x.offset_ms ? `<span class="tag off">${icon('timer', 11)}${fmtOffset(x.offset_ms)}</span>` : ''}
    </button>
    ${busy ? '' : `<button class="chip-x" data-act="rmsub" data-i="${i}" data-s="${k}" aria-label="${esc(t('removeSub'))}" data-tip="${esc(t('removeSub'))}">${icon('x', 12)}</button>`}
  </span>`;
}

function statusView(s, tr) {
  if (tr?.kind === 'running') return ring(tr.progress, 'tr', t('translatingJob'), 'languages');
  switch (s.kind) {
    case 'running': return ring(s.progress, '', t('st_running'));
    case 'done': return `<span class="st ok" data-tip="${esc(t('st_done'))} · ${esc(s.output)}">${icon('circle-check', 20)}</span>`;
    case 'skipped': return `<span class="st skip" data-tip="${esc(t('st_skipped'))}: ${esc(s.message)}">${icon('skip-forward', 18)}</span>`;
    case 'failed': return `<span class="st err" data-act="copy-err" data-copy="${esc(s.message)}" data-tip="${esc(s.message)}

${esc(t('clickCopy'))}">${icon('circle-alert', 20)}</span>`;
    case 'cancelled': return `<span class="st skip" data-tip="${esc(t('st_cancelled'))}">${icon('ban', 18)}</span>`;
    default: return S.state.running ? `<span class="st wait" data-tip="${esc(t('st_pending'))}"><i></i></span>` : '';
  }
}
function ring(p, cls, label, ic) {
  const C = 2 * Math.PI * 9;
  return `<span class="st ring ${cls}" role="progressbar" aria-valuenow="${Math.round(p * 100)}" aria-label="${esc(label)}" data-tip="${esc(label)} ${Math.round(p * 100)}%">
    <svg width="26" height="26" viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" class="ring-bg"/><circle cx="12" cy="12" r="9" class="ring-fg" stroke-dasharray="${C}" stroke-dashoffset="${C * (1 - p)}"/></svg>
    ${ic ? icon(ic, 11, 'ring-ic') : `<small>${Math.round(p * 100)}</small>`}</span>`;
}

const noPairsView = () => `
  <div class="no-pairs">
    <img src="assets/empty-list.svg" alt="" width="240" height="180">
    <h2>${esc(t('noPairsTitle'))}</h2>
    <p class="muted">${esc(t('noPairsSub'))}</p>
    <div class="dz-btns"><button class="btn" data-act="pick-folders">${icon('folder-plus', 16)}${esc(t('addFolder'))}</button><button class="btn" data-act="pick-files">${icon('file-plus', 16)}${esc(t('addFiles'))}</button></div>
  </div>`;

function noticesView() {
  const st = S.state;
  const kinds = [['videos', st.unmatched_videos, 'film', 'nUnmatchedVideos'], ['subs', st.unmatched_subs, 'captions', 'nUnmatchedSubs'], ['unreadable', st.unreadable, 'file-x', 'nUnreadable']].filter(k => k[1].length);
  if (!kinds.length) return '';
  if (!kinds.some(k => k[0] === ui.notice)) ui.notice = null;
  const open = kinds.find(k => k[0] === ui.notice);
  return `
    <div class="notice-pills">${kinds.map(([k, arr, ic, key]) => `
      <button class="npill ${k === 'unreadable' ? 'err' : ''}" id="np-${k}" data-act="notice" data-v="${k}" aria-expanded="${k === ui.notice}">${icon(ic, 14)}${esc(t(key, arr.length))}${icon('chevron-down', 14, 'chev')}</button>`).join('')}
    </div>
    ${open ? `<ul class="notice-list">${open[1].map(p => `<li title="${esc(p)}">${icon(open[2], 14)}<span>${esc(basename(p))}</span><span class="muted dir">${esc(dirname(p))}</span></li>`).join('')}</ul>` : ''}`;
}

function progressInfo() {
  const jobs = S.state.jobs.filter(j => j.enabled);
  let sum = 0, fin = 0;
  for (const j of jobs) {
    const k = j.status.kind;
    if (k === 'running') sum += j.status.progress;
    else if (k !== 'pending') { sum += 1; fin++; }
  }
  return { total: jobs.length, fin, frac: jobs.length ? sum / jobs.length : 0 };
}

function actionView() {
  const st = S.state;
  const ready = st.jobs.filter(j => j.enabled && j.subs.length).length;
  const { total, fin, frac } = progressInfo();
  const anyDone = st.jobs.some(j => j.status.kind === 'done');
  const started = st.running || fin > 0;
  const dl = st.tools.downloading;
  const reason = !st.tools.ok ? st.tools.message : st.translating ? t('busyTranslating') : !ready ? t('nothingToDo') : '';
  const left = started
    ? `<div class="ab-prog">
        <div class="ab-line"><span class="ab-label">${st.running ? `${icon('loader', 16, 'spin')}${esc(t('muxing'))}` : `${icon('check-check', 16)}${esc(t('doneSummary', ...counts()))}`}</span><b class="ab-count">${fin}/${total}</b></div>
        <div class="bar" role="progressbar" aria-valuenow="${Math.round(frac * 100)}"><i style="--p:${frac}"></i></div>
      </div>`
    : dl != null ? ffProgress()
    : `<div class="ab-ready">${!st.tools.ok ? `<span class="ab-warn">${icon('triangle-alert', 16)}${esc(st.tools.message)}</span>` : `<span class="ab-ic">${icon('film', 16)}</span><span>${esc(t('ready', ready))}</span>`}</div>`;
  return `${left}
    <div class="ab-btns">
      ${!st.tools.ok && dl == null && !started ? ffButton() : ''}
      ${anyDone && !st.running ? `<button class="btn" data-act="open-out">${icon('folder-open', 16)}${esc(t('openOut'))}</button>` : ''}
      ${st.running ? `<button class="btn danger" id="btnCancel" data-act="cancel">${icon('square', 14)}${esc(t('cancel'))}</button>`
        : `<span class="tipwrap" ${reason ? `data-tip="${esc(reason)}"` : ''}><button class="btn primary lg" id="btnStart" data-act="start" ${reason ? 'disabled' : ''}>${icon('play', 16)}${esc(t('start'))}</button></span>`}
    </div>`;
}
function counts() {
  const c = { done: 0, skipped: 0, failed: 0 };
  S.state.jobs.forEach(j => j.status.kind in c && c[j.status.kind]++);
  return [c.done, c.skipped, c.failed];
}

// ---------------------------------------------------------------- thumbnails (lazy, 2 at a time)
const pending = new Set(), queue = [];
let active = 0;
const io = new IntersectionObserver(es => es.forEach(e => {
  if (!e.isIntersecting) return;
  io.unobserve(e.target);
  const job = S.state.jobs[+e.target.dataset.thumb];
  if (job && !S.thumbs.has(job.video) && !pending.has(job.video)) { pending.add(job.video); queue.push(job.video); pump(); }
}), { root: $('#list'), rootMargin: '200px' });
function observeThumbs() { document.querySelectorAll('#list [data-thumb]').forEach(el => !el.querySelector('img') && io.observe(el)); }
function pump() {
  while (active < 2 && queue.length) {
    const video = queue.shift(), idx = S.state.jobs.findIndex(j => j.video === video);
    if (idx < 0) { pending.delete(video); continue; }
    active++;
    const at = () => S.state.jobs.findIndex(j => j.video === video);
    const thumb = call('thumbnail', { jobIndex: idx }).then(url => {
      S.thumbs.set(video, url);
      const sk = document.querySelector(`#list [data-thumb="${at()}"] .skel`);
      if (sk) { const img = new Image(); img.alt = ''; img.src = url; img.className = 'fade-in'; sk.replaceWith(img); }
    }).catch(() => {});
    const emb = S.emb.has(video) ? null : invoke('video_subs', { jobIndex: idx }).catch(() => []).then(list => {
      S.emb.set(video, list);
      const el = document.querySelector(`#list [data-emb="${at()}"]`);
      if (el) el.innerHTML = embView(video);
    });
    Promise.all([thumb, emb]).finally(() => { active--; pending.delete(video); pump(); });
  }
}

// ---------------------------------------------------------------- popup menu
function openMenu(anchor, html) {
  const m = $('#menu');
  m.innerHTML = html; m.hidden = false;
  const r = anchor.getBoundingClientRect(), mw = m.offsetWidth, mh = m.offsetHeight;
  m.style.left = Math.max(8, Math.min(innerWidth - mw - 8, r.right - mw)) + 'px';
  const top = r.bottom + 6 + mh > innerHeight - 8 ? r.top - mh - 6 : r.bottom + 6;
  m.style.top = Math.max(48, Math.min(innerHeight - mh - 8, top)) + 'px';
  m.querySelector('button')?.focus({ preventScroll: true });
  m._anchor = anchor;
}
function closeMenu() { const m = $('#menu'); if (!m.hidden) { m.hidden = true; m._anchor?.isConnected && m._anchor.focus({ preventScroll: true }); } }
function attachMenu(i) {
  const st = S.state;
  const items = st.unmatched_subs.map(p => `<button class="mi" data-act="do-attach" data-i="${i}" data-path="${esc(p)}">${icon('captions', 15)}<span>${esc(basename(p))}</span></button>`).join('');
  const other = st.jobs.flatMap((j, k) => k === i ? [] : j.subs.map(x => `<button class="mi" data-act="do-attach" data-i="${i}" data-path="${esc(x.path)}">${langBadge(x.lang)}<span>${esc(x.name)}</span><small>${esc(j.name)}</small></button>`)).join('');
  return (items ? `<div class="mh">${esc(t('unmatched'))}</div>${items}` : '') + (other ? `<div class="mh">${esc(t('fromOther'))}</div>${other}` : '') || `<div class="mh">${esc(t('nothingToAttach'))}</div>`;
}

// ---------------------------------------------------------------- celebrate
let celebrateTimer;
function celebrate() {
  const el = $('#celebrate');
  el.innerHTML = `<div class="cel-card glass" role="status">
      <img src="assets/done.svg" alt="" width="240" height="180">
      <h2>${esc(t('doneTitle'))}</h2><p class="muted">${esc(t('doneSummary', ...counts()))}</p>
      <button class="btn primary" data-act="open-out">${icon('folder-open', 16)}${esc(t('openOut'))}</button>
    </div>`;
  el.hidden = false;
  clearTimeout(celebrateTimer);
  if (Q.get('state') !== 'celebrate') celebrateTimer = setTimeout(() => (el.hidden = true), 6000);
}
$('#celebrate').addEventListener('click', e => { if (!e.target.closest('button')) $('#celebrate').hidden = true; });

function outDir() {
  const st = S.state;
  return st.options.out_dir ?? dirname(st.jobs.find(j => j.status.kind === 'done')?.status.output ?? st.jobs[0]?.output);
}

// ---------------------------------------------------------------- actions
// Sub theo ngôn ngữ chính (options.lang) nếu có, không thì sub đầu tiên.
const mainSub = i => Math.max(0, S.state.jobs[i]?.subs.findIndex(s => s.lang === S.state.options.lang) ?? 0);

const A = {
  'pick-folders': () => { closeMenu(); return call('pick_folders'); },
  'pick-files': () => { closeMenu(); return call('pick_files'); },
  'add-menu': el => openMenu(el, `<button class="mi" data-act="pick-folders">${icon('folder-plus', 16)}<span>${esc(t('addFolder'))}</span></button><button class="mi" data-act="pick-files">${icon('file-plus', 16)}<span>${esc(t('addFiles'))}</span></button>`),
  clear: () => { S.tr.clear(); return call('clear_inputs'); },
  rail: () => { ui.rail = !ui.rail; render(); },
  'opt-lang': el => call('set_options', { options: { lang: el.value } }),
  'opt-default': el => call('set_options', { options: { set_default: el.checked } }),
  'opt-rec': el => call('set_recursive', { value: el.checked }),
  'opt-existing': el => call('set_options', { options: { existing: el.dataset.v } }),
  'pick-out': () => call('pick_out_dir'),
  'copy-err': el => navigator.clipboard.writeText(el.dataset.copy).then(() => toast(t('copied'), 'success', 2000), e => toast(String(e))),
  'reset-out': () => call('set_options', { options: { out_dir: '' } }),
  all: el => call('set_all_enabled', { enabled: el.checked }),
  enable: el => call('set_job_enabled', { jobIndex: +el.dataset.i, enabled: el.checked }),
  rmsub: el => call('remove_sub', { jobIndex: +el.dataset.i, subIndex: +el.dataset.s }),
  attach: el => openMenu(el, attachMenu(+el.dataset.i)),
  'do-attach': el => { closeMenu(); return call('attach_sub', { jobIndex: +el.dataset.i, path: el.dataset.path }); },
  preview: el => openPreview(+el.dataset.i, el.dataset.s != null ? +el.dataset.s : mainSub(+el.dataset.i)),
  offset: el => openPreview(+el.dataset.i, 0, true),
  translate: el => openTranslate(el.dataset.i != null ? +el.dataset.i : null),
  notice: el => { ui.notice = ui.notice === el.dataset.v ? null : el.dataset.v; render(); },
  start: () => { S.tr.clear(); return call('start'); },
  'get-ff': () => call('download_ffmpeg'),
  cancel: () => call('cancel'),
  'open-out': () => { $('#celebrate').hidden = true; return call('open_path', { path: outDir() }); },
  lang: el => switchLang(el.dataset.v),
  'win-min': () => win.minimize(),
  'win-max': () => win.toggleMaximize(),
  'win-close': () => win.close(),
  'update-pop': el => openMenu(el, `<div class="upd-pop">
      <img src="assets/logo.svg" alt="" width="44" height="44">
      <div class="upd-head"><b>${esc(t('newVersion'))}</b><small>v${esc(S.state.version)} → <b>v${esc(S.update.version)}</b></small></div>
      <button class="btn primary full" data-act="do-update">${icon('download', 16)}${esc(t('updateRestart'))}</button>
      <button class="btn ghost full" data-act="view-release">${icon('external-link', 16)}${esc(t('viewRelease'))}</button></div>`),
  'do-update': async el => {
    el.disabled = true; el.innerHTML = `${icon('loader', 16, 'spin')}${esc(t('updating'))}`;
    try { await call('apply_update'); } catch { closeMenu(); }
  },
  'view-release': () => { closeMenu(); return call('open_url', { url: S.update.page_url }); },
};

async function switchLang(l) {
  if (l === S.state.ui_lang) return;
  setState({ ...S.state, ui_lang: l }); // instant; backend-localised labels follow with the reply
  await call('set_ui_lang', { lang: l }).catch(() => {});
  langListFor = null; // danh sách có thể đã nạp trước khi backend đổi ngôn ngữ → nạp lại
  ensureLanguages();
}

document.addEventListener('click', e => {
  const menu = $('#menu');
  let el = e.target.closest('[data-act]');
  if (!el && document.body.classList.contains('rail-closed')) el = e.target.closest('[data-act-rail]') && $('#railBtn');
  if (!menu.hidden && !e.target.closest('#menu') && el !== menu._anchor) closeMenu();
  if (!el || el.closest('dialog') || el.tagName === 'SELECT' || el.tagName === 'INPUT') return;
  if (el === menu._anchor && !menu.hidden) return closeMenu();
  Promise.resolve(A[el.dataset.act]?.(el, e)).catch(() => {});
});
document.addEventListener('change', e => {
  const el = e.target.closest('[data-act]');
  if (el && !el.closest('dialog') && (el.tagName === 'SELECT' || el.tagName === 'INPUT')) Promise.resolve(A[el.dataset.act]?.(el, e)).catch(() => {});
});
document.addEventListener('keydown', e => { if (e.key === 'Escape') { closeMenu(); $('#celebrate').hidden = true; } });
addEventListener('resize', closeMenu);
$('#list').addEventListener('scroll', closeMenu, { passive: true });

// ---------------------------------------------------------------- tooltip
const tip = $('#tip');
function showTip(el) {
  const railSide = !el.dataset.tip;
  const text = el.dataset.tip || (document.body.classList.contains('rail-closed') && el.dataset.tipRail);
  if (!text) return (tip.hidden = true);
  tip.textContent = text; tip.hidden = false;
  const r = el.getBoundingClientRect(), tw = tip.offsetWidth, th = tip.offsetHeight;
  const x = railSide ? r.right + 10 : r.left + r.width / 2 - tw / 2;
  let y = railSide ? r.top + r.height / 2 - th / 2 : r.top - th - 8;
  if (y < 44) y = r.bottom + 8;
  tip.style.left = Math.max(6, Math.min(innerWidth - tw - 6, x)) + 'px';
  tip.style.top = y + 'px';
}
const tipTarget = e => e.target.closest?.('[data-tip],[data-tip-rail]');
document.addEventListener('mouseover', e => { const el = tipTarget(e); el ? showTip(el) : (tip.hidden = true); });
document.addEventListener('focusin', e => { const el = tipTarget(e); if (el && e.target.matches(':focus-visible')) showTip(el); });
document.addEventListener('focusout', () => (tip.hidden = true));
document.addEventListener('mousedown', () => (tip.hidden = true));
document.addEventListener('scroll', () => (tip.hidden = true), true);

// ---------------------------------------------------------------- drag & drop
function setDragging(v) {
  if (ui.dragging === v) return;
  ui.dragging = v;
  document.body.classList.toggle('dragging', v);
  $('#dropOverlay').innerHTML = `<div class="drop-target">${icon('cloud-upload', 44)}<b>${esc(t('dropNow'))}</b></div>`;
  if (!S.state.inputs.length) renderEmpty();
}
onDragDrop(p => {
  if (S.state.running || S.state.translating) return;
  if (p.type === 'enter' || p.type === 'over') setDragging(true);
  else if (p.type === 'leave') setDragging(false);
  else if (p.type === 'drop') { setDragging(false); if (p.paths?.length) call('add_paths', { paths: p.paths }).catch(() => {}); }
});

// ---------------------------------------------------------------- live updates
let rafStat = 0;
function patchStatuses() {
  rafStat = 0;
  S.state.jobs.forEach((j, i) => {
    const row = document.querySelector(`.job[data-i="${i}"]`);
    if (!row) return;
    if (!row.classList.contains(`st-${j.status.kind}`)) return (row.outerHTML = rowView(j, i));
    if (j.status.kind !== 'running') return;
    row.querySelector('[data-stat]').innerHTML = statusView(j.status, S.tr.get(i));
    row.querySelector('.row-prog')?.style.setProperty('--p', j.status.progress);
  });
  $('#actionbar').innerHTML = actionView();
  observeThumbs();
}

onState((st, prev) => {
  if (prev && prev.ui_lang !== st.ui_lang) langListFor = null;
  render();
  ensureLanguages();
  if (prev?.running && !st.running) {
    const [d, s, f] = counts();
    if (st.jobs.some(j => j.status.kind === 'cancelled')) toast(t('st_cancelled'), 'info');
    else if (d) celebrate();
    else toast(t('doneSummary', d, s, f), 'error');
  }
  refreshTranslate();
});

listen('state', st => setState(st));
listen('job-status', ({ job_index, status }) => {
  const j = S.state?.jobs[job_index];
  if (!j) return;
  j.status = status;
  rafStat ||= requestAnimationFrame(patchStatuses);
});
listen('translate-status', p => {
  S.tr.set(p.job_index, p);
  const j = S.state?.jobs[p.job_index], row = document.querySelector(`.job[data-i="${p.job_index}"]`);
  if (j && row) row.outerHTML = rowView(j, p.job_index);
  observeThumbs();
  refreshTranslate();
});
listen('update-available', u => { S.update = u; renderTitlebar(); });
win.onResized?.(async () => { ui.max = await win.isMaximized(); renderTitlebar(); });

// ---------------------------------------------------------------- boot
if (isMock) {
  window.__S = S; // dev aid
  addEventListener('error', e => toast('JS: ' + e.message));
  addEventListener('unhandledrejection', e => console.error(e.reason));
}
setState(await call('get_state'));
// Backend có thể đã phát 'update-available' trước khi listener gắn xong → hỏi lại một lần.
if (!isMock) invoke('check_update').then(u => { if (u) { S.update = u; renderTitlebar(); } }).catch(() => {});
if (isMock) {
  const preset = Q.get('state');
  if (Q.get('rail') === '0') { ui.rail = false; render(); }
  if (preset === 'preview') openPreview(0, 0);
  if (preset === 'offset') openPreview(2, 0, true);
  if (preset === 'translate' || preset === 'translating') openTranslate(null);
  if (preset === 'celebrate') celebrate();
  if (preset === 'update') setTimeout(() => A['update-pop']($('#updPill')), 500);
  if (preset === 'menu') setTimeout(() => { $('#att8').closest('.job').scrollIntoView({ block: 'center' }); setTimeout(() => A.attach($('#att8')), 300); }, 900);
  if (Q.get('trtest')) setTimeout(() => document.querySelector('[data-tr=test]')?.click(), 800);
  if (preset === 'drag') setDragging(true);
}
