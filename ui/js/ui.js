// Shared app state + small helpers used by main/preview/translate.
import { invoke } from './api.js';
import { t } from './i18n.js';
import { icon as iconFn } from './icons.js';
export { t } from './i18n.js';
export { icon } from './icons.js';

export const S = {
  state: null,
  tr: new Map(),        // job_index -> translate-status payload
  thumbs: new Map(),    // video path -> data URL
  emb: new Map(),       // video path -> subtitle tracks already in the video [{index, lang, codec, title, text}]
  update: null,         // {version, page_url}
};

const subs = new Set();
export const onState = fn => subs.add(fn);
export function setState(st) {
  const prev = S.state;
  S.state = st;
  subs.forEach(f => f(st, prev));
}

/** invoke(); AppState results are applied, rejections become an error toast (and re-throw). */
export async function call(cmd, args) {
  try {
    const r = await invoke(cmd, args);
    if (r && Array.isArray(r.jobs)) setState(r);
    return r;
  } catch (e) {
    toast(typeof e === 'string' ? e : e?.message ?? String(e), 'error');
    throw e;
  }
}

export const $ = (sel, root = document) => root.querySelector(sel);
export const esc = s => String(s ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
export const basename = p => String(p ?? '').split(/[\\/]/).pop();
export const dirname = p => String(p ?? '').replace(/[\\/][^\\/]*$/, '');

export function fmtTime(sec, tenths = false) {
  sec = Math.max(0, sec || 0);
  const h = Math.floor(sec / 3600), m = Math.floor(sec / 60) % 60, s = Math.floor(sec % 60);
  const tail = tenths ? '.' + Math.floor((sec * 10) % 10) : '';
  return (h ? h + ':' + String(m).padStart(2, '0') : m) + ':' + String(s).padStart(2, '0') + tail;
}
export const fmtOffset = ms => (ms > 0 ? '+' : ms < 0 ? '−' : '') + String(+(Math.abs(ms) / 1000).toFixed(3)) + 's';

const HUES = { vie: 4, eng: 212, jpn: 322, chi: 38, zho: 38, kor: 168, fre: 255, fra: 255, ger: 190, deu: 190, spa: 22, tha: 130, ind: 95, rus: 280, ita: 145, por: 60 };
export function langBadge(code, title) {
  const h = code ? HUES[code] ?? [...code].reduce((a, c) => a + c.charCodeAt(0) * 37, 0) % 360 : null;
  return `<span class="lb${h == null ? ' lb-none' : ''}" style="${h == null ? '' : `--lh:${h}`}" ${title ? `title="${esc(title)}"` : ''}>${esc(code ?? '???')}</span>`;
}

export function toast(msg, kind = 'error', ms = 5000) {
  const ic = { error: 'circle-alert', success: 'circle-check', info: 'info' }[kind];
  const el = document.createElement('div');
  el.className = `toast toast-${kind}`;
  el.setAttribute('role', kind === 'error' ? 'alert' : 'status');
  el.innerHTML = `${iconFn(ic, 18)}<span>${esc(msg)}</span><button class="icon-btn sm" aria-label="${esc(t('close'))}">${iconFn('x', 14)}</button>`;
  const kill = () => { el.classList.add('out'); setTimeout(() => el.remove(), 200); };
  el.querySelector('button').onclick = kill;
  document.getElementById('toasts').append(el);
  setTimeout(kill, ms);
}
