// Translate dialog: target/scope, provider picker grouped by kind, inline provider setup, live per-job progress.
import { invoke } from './api.js';
import { S, $, call, esc, t, icon, langBadge, toast } from './ui.js';

const dlg = $('#translate');
const KINDS = [['free', 'globe'], ['mt', 'languages'], ['llm', 'sparkles'], ['local', 'cpu']];
const KIND_ICON = Object.fromEntries(KINDS);
let scopeJob = null, scope = 'all', langs = null, langsFor = null, targets = [], cfgSig = '';
const tests = {}, models = {}; // per provider: test result {ok, text, busy}, loaded model names

const provs = () => S.state.translate.providers ?? [];
const cur = () => provs().find(p => p.code === S.state.translate.provider) ?? provs()[0];
const needsKey = p => p?.fields?.includes('api_key') && !p.has_key;

export async function openTranslate(job = null) {
  scopeJob = job;
  scope = job == null ? 'all' : 'one';
  render();
  dlg.showModal();
  if (langsFor !== S.state.ui_lang) {
    langsFor = S.state.ui_lang;
    langs = await call('languages').catch(() => null);
    if (dlg.open) render();
  }
}

export function refreshTranslate() {
  if (!dlg.open) return;
  if (!$('#trProv', dlg)) return render();
  const focusProv = document.activeElement?.name === 'prov';
  renderProv();
  if (focusProv) $('#trProv input:checked', dlg)?.focus();
  renderCfg();
  $('#trProgress', dlg).innerHTML = progressHtml();
  $('#trFoot', dlg).innerHTML = footHtml();
  $('#trTo', dlg).closest('.lang-select').querySelector('.lb').outerHTML = langBadge(S.state.translate.to);
  dlg.querySelectorAll('.tr-top input, .tr-top select').forEach(el => (el.disabled = S.state.translating || (el.value === 'one' && scopeJob == null)));
}

function render() {
  const st = S.state, tr = st.translate;
  const enabled = st.jobs.filter(j => j.enabled).length;
  const list = langs ?? [{ code: tr.to, title: tr.to }];
  const dis = st.translating ? 'disabled' : '';
  cfgSig = '';
  dlg.innerHTML = `
    <button class="icon-btn dlg-x" data-tr="close" aria-label="${esc(t('close'))}">${icon('x', 18)}</button>
    <div class="tr-hero">
      <img src="assets/translate.svg" alt="" width="132" height="99">
      <div><h2>${esc(t('trTitle'))}</h2><p class="muted">${esc(t('trSub'))}</p></div>
    </div>
    <div class="tr-body">
      <div class="field-row tr-top">
        <label class="field">
          <span class="field-lbl">${esc(t('trTo'))}</span>
          <span class="lang-select">${langBadge(tr.to)}
            <select id="trTo" ${dis}>${list.map(l => `<option value="${esc(l.code)}" ${l.code === tr.to ? 'selected' : ''}>${esc(l.title)}</option>`).join('')}</select>
            ${icon('chevron-down', 16, 'sel-chev')}</span>
        </label>
        <div class="field">
          <span class="field-lbl">${esc(t('scope'))}</span>
          <div class="seg full" role="radiogroup" aria-label="${esc(t('scope'))}">
            <label><input type="radio" name="scope" value="all" ${scope === 'all' ? 'checked' : ''} ${dis}><span>${icon('check-check', 14)}${esc(t('scopeAll', enabled))}</span></label>
            <label ${scopeJob == null ? '' : `title="${esc(st.jobs[scopeJob]?.name)}"`}><input type="radio" name="scope" value="one" ${scope === 'one' ? 'checked' : ''} ${scopeJob == null || st.translating ? 'disabled' : ''}><span>${icon('film', 14)}${esc(t('scopeOne'))}</span></label>
          </div>
        </div>
      </div>
      <div class="field">
        <span class="field-lbl">${esc(t('provider'))}</span>
        <div class="prov-grid" id="trProv" role="radiogroup" aria-label="${esc(t('provider'))}"></div>
      </div>
      <div id="trCfg"></div>
      <div id="trProgress"></div>
    </div>
    <div class="dlg-foot" id="trFoot"></div>`;
  renderProv();
  renderCfg();
  $('#trProgress', dlg).innerHTML = progressHtml();
  $('#trFoot', dlg).innerHTML = footHtml();
}

function renderProv() {
  const sel = cur()?.code, dis = S.state.translating ? 'disabled' : '';
  $('#trProv', dlg).innerHTML = KINDS.map(([k, ic]) => {
    const ps = provs().filter(p => p.kind === k);
    if (!ps.length) return '';
    return `<div class="prov-col k-${k}">
      <div class="prov-kind">${icon(ic, 13)}${esc(t('k_' + k))}</div>
      ${ps.map(p => {
        const [cls, label] = k === 'free' ? ['ok', t('b_free')] : k === 'local' ? ['loc', t('b_local')] : p.has_key ? ['ok', t('b_key')] : ['warn', t('b_nokey')];
        return `<label class="prov" title="${esc(p.label)}">
          <input type="radio" name="prov" value="${esc(p.code)}" ${p.code === sel ? 'checked' : ''} ${dis}>
          <span class="prov-ic">${icon(ic, 16)}</span>
          <span class="prov-txt"><b>${esc(p.label)}</b><span class="pbadge ${cls}">${cls === 'ok' && k !== 'free' ? icon('key', 10) : ''}${esc(label)}</span></span>
        </label>`;
      }).join('')}</div>`;
  }).join('');
}

function renderCfg(force = false) {
  const p = cur(), box = $('#trCfg', dlg);
  if (!p || !box) return;
  const sig = JSON.stringify([p, S.state.ui_lang, S.state.translating, models[p.code]?.length]);
  if (!force && sig === cfgSig) return renderTest();
  cfgSig = sig;
  if (p.kind === 'free') { box.innerHTML = `<p class="note">${icon('info', 16)}<span>${esc(t('n_free'))}</span></p>`; return; }
  const f = new Set(p.fields), dis = S.state.translating ? 'disabled' : '', m = models[p.code];
  box.innerHTML = `
    <div class="cfg k-${p.kind}">
      <div class="cfg-head">
        <span class="prov-ic">${icon(KIND_ICON[p.kind], 16)}</span><b>${esc(p.label)}</b>
        ${p.key_url ? `<button class="link" data-tr="key-url">${icon('external-link', 13)}${esc(t('getKey'))}</button>` : ''}
      </div>
      <p class="cfg-note">${icon(p.kind === 'local' ? 'cpu' : 'shield-check', 15)}<span>${esc(t(p.kind === 'local' ? 'n_local' : 'n_paid'))}</span></p>
      <div class="cfg-grid">
        ${f.has('api_key') ? `<label class="field wide"><span class="field-lbl">${esc(t('apiKey'))}${p.has_key ? `<span class="pbadge ok">${icon('key', 10)}${esc(t('b_key'))}</span>` : ''}</span>
          <span class="input">${icon('key', 15)}<input type="password" id="cfgKey" autocomplete="off" spellcheck="false" placeholder="${esc(p.has_key ? t('keySaved', p.key_hint) : t('keyPh'))}" ${dis}></span></label>` : ''}
        ${f.has('region') ? `<label class="field"><span class="field-lbl">${esc(t('region'))}</span>
          <span class="input">${icon('map-pin', 15)}<input id="cfgRegion" value="${esc(p.region)}" placeholder="southeastasia" spellcheck="false" ${dis}></span></label>` : ''}
        ${f.has('endpoint') ? `<label class="field wide"><span class="field-lbl">${esc(t('endpoint'))}</span>
          <span class="input">${icon('link', 15)}<input id="cfgEndpoint" value="${esc(p.endpoint)}" placeholder="${esc(p.default_endpoint)}" spellcheck="false" ${dis}></span></label>` : ''}
        ${f.has('model') ? `<div class="field wide"><label class="field-lbl" for="cfgModel">${esc(t('model'))}${m ? `<span class="pbadge loc">${esc(t('nModels', m.length))}</span>` : ''}</label>
          <div class="input-row"><span class="input">${icon('box', 15)}<input id="cfgModel" list="cfgModels" value="${esc(p.model)}" placeholder="${esc(p.default_model)}" spellcheck="false" autocomplete="off" ${dis}></span>
          <button class="btn" data-tr="models" ${dis}>${icon('download', 15)}${esc(t('loadModels'))}</button></div>
          <datalist id="cfgModels">${(m ?? []).map(x => `<option value="${esc(x)}">`).join('')}</datalist></div>` : ''}
      </div>
      <div class="cfg-actions">
        <button class="btn primary sm" data-tr="save" ${dis}>${icon('check', 14)}${esc(t('save'))}</button>
        ${p.has_key ? `<button class="btn ghost sm" data-tr="clear-key" ${dis}>${icon('trash', 14)}${esc(t('clearKey'))}</button>` : ''}
        <span class="grow"></span>
        <button class="btn sm" data-tr="test" ${dis}>${icon('zap', 14)}${esc(t('test'))}</button>
      </div>
      <div id="cfgTest" aria-live="polite"></div>
    </div>`;
  renderTest();
}

function renderTest() {
  const p = cur(), r = tests[p?.code], el = $('#cfgTest', dlg);
  if (!el) return;
  el.innerHTML = !r ? '' : r.busy ? `<div class="test-res busy">${icon('loader', 15, 'spin')}${esc(t('testing'))}</div>`
    : `<div class="test-res ${r.ok ? 'ok' : 'err'}">${icon(r.ok ? 'circle-check' : 'circle-alert', 15)}<span>${r.ok ? `“${esc(r.text)}”` : esc(r.text)}</span></div>`;
}

function progressHtml() {
  if (!S.tr.size) return '';
  const rows = [...S.tr.entries()].sort((a, b) => a[0] - b[0]).map(([i, p]) => {
    const j = S.state.jobs[i];
    if (!j) return '';
    const ic = { done: icon('circle-check', 16, 'ok'), failed: icon('circle-alert', 16, 'err'), skipped: icon('skip-forward', 15, 'skip') }[p.kind] ?? icon('loader', 16, 'spin');
    return `<li class="trp-${p.kind}" title="${esc(p.message ?? '')}">${ic}<span class="trp-name">${esc(j.name)}</span>
      ${p.kind === 'running' ? `<span class="bar sm"><i style="--p:${p.progress}"></i></span>` : `<span class="trp-msg muted">${esc(p.message ?? (p.kind === 'done' ? t('st_done') : ''))}</span>`}</li>`;
  }).join('');
  const done = [...S.tr.values()].filter(p => p.kind !== 'running').length;
  return `<div class="trp-head">${S.state.translating ? icon('loader', 15, 'spin') + esc(t('trRunning')) : icon('check-check', 15) + esc(t('trDone'))}<b>${done}/${Math.max(S.tr.size, targets.length)}</b></div><ul class="trp">${rows}</ul>`;
}

function footHtml() {
  if (S.state.translating) return `<button class="btn danger" data-tr="cancel">${icon('square', 14)}${esc(t('cancel'))}</button><button class="btn" data-tr="close">${esc(t('close2'))}</button>`;
  const reason = needsKey(cur()) ? t('needKey') : '';
  return `<button class="btn ghost" data-tr="close">${esc(t('close2'))}</button>
    <span class="tipwrap" ${reason ? `data-tip="${esc(reason)}"` : ''}><button class="btn primary" data-tr="go" ${reason ? 'disabled' : ''}>${icon('languages', 16)}${esc(t('trGo'))}</button></span>`;
}

const val = id => $(id, dlg)?.value.trim();
const A = {
  close: () => dlg.close(),
  cancel: () => call('cancel'),
  'key-url': () => call('open_url', { url: cur().key_url }),
  async go() {
    const idx = scope === 'one' && scopeJob != null ? [scopeJob] : null;
    targets = idx ?? S.state.jobs.map((j, i) => (j.enabled ? i : -1)).filter(i => i >= 0);
    S.tr.clear();
    await call('translate', { jobIndexes: idx });
  },
  async save() {
    const p = cur(), args = { provider: p.code }, key = val('#cfgKey');
    if (key) args.apiKey = key;
    if (p.fields.includes('region')) args.region = val('#cfgRegion');
    if (p.fields.includes('endpoint')) args.endpoint = val('#cfgEndpoint');
    if (p.fields.includes('model')) args.model = val('#cfgModel');
    delete tests[p.code];
    await call('set_provider_config', args);
    toast(t('saved'), 'success', 2000);
  },
  'clear-key': () => { delete tests[cur().code]; return call('set_provider_config', { provider: cur().code, apiKey: '' }); },
  async models(b) {
    const code = cur().code, typed = val('#cfgModel');
    b.disabled = true;
    try { models[code] = await call('list_models', { provider: code }); } finally { b.disabled = false; }
    renderCfg(true);
    const inp = $('#cfgModel', dlg);
    if (inp) { inp.value = typed ?? ''; inp.focus(); try { inp.showPicker(); } catch { /* not supported */ } }
  },
  async test() {
    const code = cur().code;
    tests[code] = { busy: true }; renderTest();
    try { tests[code] = { ok: true, text: await invoke('test_provider', { provider: code }) }; }
    catch (e) { tests[code] = { ok: false, text: typeof e === 'string' ? e : e?.message ?? String(e) }; }
    renderTest();
  },
};

dlg.addEventListener('click', e => {
  if (e.target === dlg) return dlg.close();
  const b = e.target.closest('[data-tr]');
  if (b) Promise.resolve(A[b.dataset.tr]?.(b)).catch(() => {});
});
dlg.addEventListener('change', e => {
  const el = e.target;
  if (el.name === 'scope') scope = el.value;
  if (el.name === 'prov') call('set_translate', { provider: el.value }).then(() => $('#trCfg', dlg)?.scrollIntoView({ block: 'nearest', behavior: 'smooth' })).catch(() => {});
  if (el.id === 'trTo') call('set_translate', { to: el.value }).catch(() => {});
});
dlg.addEventListener('keydown', e => { if (e.key === 'Enter' && e.target.closest('.cfg-grid input')) { e.preventDefault(); A.save().catch(() => {}); } });
