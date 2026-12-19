// Quick preview modal: frame scrubbing with burned-in subtitle, offset tuning, cue list.
import { invoke } from './api.js';
import { S, $, call, onState, esc, t, icon, langBadge, fmtTime, fmtOffset, toast } from './ui.js';

const dlg = $('#preview');
let P = null; // { job, video, sub, at, dur, cues, token, timer, active }

export async function openPreview(job, sub = 0, focusOffset = false) {
  const j = S.state.jobs[job];
  if (!j) return;
  P = { job, video: j.video, sub: j.subs.length ? Math.min(sub, j.subs.length - 1) : null, at: 0, dur: 0, cues: [], token: 0, active: -1 };
  dlg.innerHTML = shell(j);
  dlg.showModal();
  renderSide();
  const info = await call('video_info', { jobIndex: job }).catch(() => null);
  if (!P) return;
  P.dur = info?.duration || 24 * 60;
  const slider = $('#pvSlider', dlg);
  slider.max = P.dur;
  $('#pvDur', dlg).textContent = fmtTime(P.dur);
  await loadCues();
  const first = P.cues.find(c => c.start_ms > 0);
  seek(first ? first.start_ms / 1000 + 0.6 : P.dur * 0.1, true);
  if (focusOffset) $('[data-pv=off][data-v="100"]', dlg)?.focus();
}

const shell = j => `
  <div class="dlg-head">
    <span class="dlg-ic">${icon('eye', 18)}</span>
    <div class="dlg-titles"><h2>${esc(t('qp'))}</h2><small title="${esc(j.video)}">${esc(j.name)}</small></div>
    <button class="icon-btn" data-pv="close" aria-label="${esc(t('close'))}">${icon('x', 18)}</button>
  </div>
  <div class="pv-body">
    <div class="pv-stage">
      <div class="pv-frame" id="pvFrame"><img id="pvImg" alt=""><span class="pv-spin">${icon('loader', 28, 'spin')}</span></div>
      <div class="pv-timeline">
        <span class="pv-time" id="pvTime">0:00.0</span>
        <input type="range" autofocus id="pvSlider" min="0" max="1" step="0.1" value="0" aria-label="${esc(t('seek'))}">
        <span class="pv-time muted" id="pvDur">--:--</span>
      </div>
      <div class="pv-steps">
        <button class="btn sm" data-pv="step" data-v="-5" aria-label="${esc(t('back5'))}">${icon('chevrons-left', 15)}5s</button>
        <button class="btn sm" data-pv="step" data-v="-1" aria-label="${esc(t('back1'))}">${icon('chevron-left', 15)}1s</button>
        <button class="btn sm" data-pv="step" data-v="1" aria-label="${esc(t('fwd1'))}">1s${icon('chevron-right', 15)}</button>
        <button class="btn sm" data-pv="step" data-v="5" aria-label="${esc(t('fwd5'))}">5s${icon('chevrons-right', 15)}</button>
        <span class="pv-keys muted">${esc(t('keysHint'))}</span>
      </div>
    </div>
    <aside class="pv-side" id="pvSide"></aside>
  </div>`;

function curSub() { return P.sub == null ? null : S.state.jobs[P.job]?.subs[P.sub]; }

function renderSide() {
  const j = S.state.jobs[P.job], s = curSub(), off = s?.offset_ms ?? 0;
  const can = s && !S.state.running && !S.state.translating;
  $('#pvSide', dlg).innerHTML = `
    <div class="pv-subs" role="radiogroup" aria-label="${esc(t('subs'))}">
      ${j.subs.map((x, k) => `<button role="radio" class="pv-sub" data-pv="sub" data-v="${k}" aria-checked="${k === P.sub}" title="${esc(x.name)}">${langBadge(x.lang)}<span>${esc(x.name)}</span>${x.kind === 'image' ? icon('image', 13) : ''}</button>`).join('')}
      <button role="radio" class="pv-sub" data-pv="sub" data-v="" aria-checked="${P.sub == null}">${icon('ban', 14)}<span>${esc(t('noSubOpt'))}</span></button>
    </div>
    <div class="pv-offset ${can ? '' : 'disabled'}">
      <div class="pv-off-head">${icon('timer', 16)}<span>${esc(t('offsetLbl'))}</span>
        <output id="pvOffset" tabindex="-1" class="${off ? 'nonzero' : ''}">${off ? fmtOffset(off) : '0s'}</output></div>
      <div class="pv-off-btns">
        <button class="btn sm" data-pv="off" data-v="-1000" ${can ? '' : 'disabled'} aria-label="−1s · ${esc(t('earlier'))}">−1s</button>
        <button class="btn sm" data-pv="off" data-v="-100" ${can ? '' : 'disabled'} aria-label="−100ms · ${esc(t('earlier'))}">−0.1</button>
        <button class="btn sm" data-pv="off" data-v="100" ${can ? '' : 'disabled'} aria-label="+100ms · ${esc(t('later'))}">+0.1</button>
        <button class="btn sm" data-pv="off" data-v="1000" ${can ? '' : 'disabled'} aria-label="+1s · ${esc(t('later'))}">+1s</button>
        <button class="icon-btn" data-pv="off0" ${can && off ? '' : 'disabled'} aria-label="${esc(t('reset'))}" title="${esc(t('reset'))}">${icon('rotate-ccw', 15)}</button>
      </div>
      <div class="pv-off-scale muted"><span>${icon('chevron-left', 12)}${esc(t('earlier'))}</span><span>${esc(t('later'))}${icon('chevron-right', 12)}</span></div>
    </div>
    <div class="pv-cues-head">${icon('captions', 16)}<span>${esc(t('cues'))}</span><small class="muted">${P.cues.length || ''}</small></div>
    <ol class="pv-cues" id="pvCues">${cuesHtml(s)}</ol>`;
  P.active = -1;
  highlight();
}

function cuesHtml(s) {
  if (!s) return `<li class="pv-empty">${icon('ban', 28)}<span>${esc(t('noSubOpt'))}</span></li>`;
  if (s.kind === 'image') return `<li class="pv-empty">${icon('image', 28)}<span>${esc(t('imageNoCues'))}</span></li>`;
  if (!P.cues.length) return `<li class="pv-empty">${icon('captions', 28)}<span>${esc(t('noCues'))}</span></li>`;
  return P.cues.map((c, k) => `<li><button data-pv="cue" data-v="${k}"><span class="ct">${fmtTime(c.start_ms / 1000)}</span><span class="cx">${esc(c.text)}</span></button></li>`).join('');
}

async function loadCues() {
  const s = curSub();
  P.cues = s && s.kind === 'text' ? await call('sub_cues', { jobIndex: P.job, subIndex: P.sub }).catch(() => []) : [];
  if (P) renderSide();
}

function highlight() {
  const ms = P.at * 1000;
  let k = P.cues.findIndex(c => c.start_ms <= ms && ms < c.end_ms);
  const now = k >= 0;
  if (!now) k = P.cues.findIndex(c => c.start_ms > ms);
  const list = $('#pvCues', dlg), items = list?.querySelectorAll('button');
  if (!items?.length) return;
  items.forEach((b, i) => { b.classList.toggle('on', now && i === k); b.classList.toggle('next', !now && i === k); });
  if (k !== P.active && k >= 0) {
    const b = items[k], top = b.offsetTop - list.clientHeight / 2 + b.offsetHeight / 2;
    list.scrollTo({ top, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches || P.active < 0 ? 'auto' : 'smooth' });
  }
  P.active = k;
}

function seek(at, now = false) {
  P.at = Math.max(0, Math.min(P.dur || at, Math.round(at * 10) / 10));
  $('#pvSlider', dlg).value = P.at;
  $('#pvSlider', dlg).style.setProperty('--fill', (P.dur ? P.at / P.dur : 0) * 100 + '%');
  $('#pvTime', dlg).textContent = fmtTime(P.at, true);
  highlight();
  clearTimeout(P.timer);
  P.timer = setTimeout(frame, now ? 0 : 250);
}

async function frame() {
  const tok = ++P.token, box = $('#pvFrame', dlg);
  box.classList.add('loading');
  try {
    const url = await invoke('preview', { jobIndex: P.job, subIndex: P.sub, at: P.at });
    if (P?.token !== tok) return;
    $('#pvImg', dlg).src = url;
    box.classList.add('has-img');
  } catch (e) {
    // a newer request replaced this one ("Superseded…") — expected while scrubbing
    if (P?.token === tok && !/supersed|thay th/i.test(String(e))) toast(String(e?.message ?? e));
  }
  if (P?.token === tok) box.classList.remove('loading');
}

async function setOffset(ms) {
  await call('set_sub_offset', { jobIndex: P.job, subIndex: P.sub, offsetMs: Math.round(ms) }).catch(() => {});
  if (!P) return;
  await loadCues();
  seek(P.at, true);
}

dlg.addEventListener('click', e => {
  if (e.target === dlg) return dlg.close(); // backdrop click
  const b = e.target.closest('[data-pv]');
  if (!b || !P) return;
  const v = b.dataset.v;
  switch (b.dataset.pv) {
    case 'close': return dlg.close();
    case 'step': return seek(P.at + +v);
    case 'cue': return seek(P.cues[+v].start_ms / 1000 + 0.05);
    case 'sub': P.sub = v === '' ? null : +v; loadCues().then(() => seek(P.at, true)); return;
    case 'off': return setOffset((curSub()?.offset_ms ?? 0) + +v);
    case 'off0': return setOffset(0);
  }
});
dlg.addEventListener('input', e => { if (e.target.id === 'pvSlider' && P) seek(+e.target.value); });
dlg.addEventListener('keydown', e => {
  if (!P || (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') || e.target.closest('.pv-subs')) return;
  e.preventDefault();
  seek(P.at + (e.key === 'ArrowLeft' ? -1 : 1) * (e.shiftKey ? 5 : 1));
});
dlg.addEventListener('close', () => { if (P) clearTimeout(P.timer); P = null; dlg.innerHTML = ''; });

onState(st => {
  if (!P || !dlg.open) return;
  const j = st.jobs[P.job];
  if (!j || j.video !== P.video) return dlg.close();
  if (P.sub != null && P.sub >= j.subs.length) P.sub = j.subs.length ? 0 : null;
  renderSide();
});
