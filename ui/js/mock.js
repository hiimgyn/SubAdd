// In-browser mock of the GUI contract (docs/GUI_API.md). Dev harness only — never loaded inside Tauri.
// URL flags: ?state=empty|nomatch|loaded|running|done|celebrate|preview|offset|translate|translating|update
//            &lang=en &mode=sorted &tools=missing &update=1
const Q = new URLSearchParams(location.search);
document.documentElement.classList.add('mock');

const LANGS = [
  ['vie', 'Tiếng Việt', 'Vietnamese'], ['eng', 'Tiếng Anh', 'English'], ['jpn', 'Tiếng Nhật', 'Japanese'],
  ['chi', 'Tiếng Trung', 'Chinese'], ['kor', 'Tiếng Hàn', 'Korean'], ['fre', 'Tiếng Pháp', 'French'],
  ['ger', 'Tiếng Đức', 'German'], ['spa', 'Tiếng Tây Ban Nha', 'Spanish'], ['tha', 'Tiếng Thái', 'Thai'],
  ['ind', 'Tiếng Indonesia', 'Indonesian'],
];
const L = () => (st.ui_lang === 'en' ? 2 : 1);
const title = code => LANGS.find(l => l[0] === code)?.[L()] ?? null;
const tr = (vi, en) => (st.ui_lang === 'en' ? en : vi);
const sleep = ms => new Promise(r => setTimeout(r, ms));

const prov = (code, label, kind, fields, extra = {}) => ({
  code, label, kind, fields, has_key: false, key_hint: '', region: '', endpoint: '', model: '',
  default_endpoint: '', default_model: '', key_url: '', ...extra,
});
const PROVS = [
  prov('google', 'Google Dịch', 'free', []),
  prov('deepl', 'DeepL', 'mt', ['api_key'], { has_key: true, key_hint: '••••3f:fx', key_url: 'https://www.deepl.com/your-account/keys' }),
  prov('google_cloud', 'Google Cloud Translation', 'mt', ['api_key'], { key_url: 'https://console.cloud.google.com/apis/credentials' }),
  prov('azure', 'Microsoft Azure Translator', 'mt', ['api_key', 'region'], { key_url: 'https://portal.azure.com/' }),
  prov('openai', 'OpenAI', 'llm', ['api_key', 'model'], { default_model: 'gpt-4o-mini', key_url: 'https://platform.openai.com/api-keys' }),
  prov('gemini', 'Google Gemini', 'llm', ['api_key', 'model'], { default_model: 'gemini-2.0-flash', key_url: 'https://aistudio.google.com/apikey' }),
  prov('claude', 'Anthropic Claude', 'llm', ['api_key', 'model'], { has_key: true, key_hint: '••••a9Qw', default_model: 'claude-haiku-4-5', key_url: 'https://console.anthropic.com/settings/keys' }),
  prov('local', 'Local AI (Ollama / LM Studio)', 'local', ['endpoint', 'model'], { default_endpoint: 'http://localhost:11434', default_model: 'qwen2.5:7b' }),
];
const MODELS = { openai: ['gpt-4o-mini', 'gpt-4o', 'gpt-4.1-mini', 'gpt-4.1'], gemini: ['gemini-2.0-flash', 'gemini-2.0-flash-lite', 'gemini-1.5-pro'], claude: ['claude-haiku-4-5', 'claude-sonnet-4-5', 'claude-opus-4-1'] };
const SAMPLE = { vie: 'Xin chào! Đây là câu thử nghiệm.', eng: 'Hello! This is a test sentence.', jpn: 'こんにちは！これはテスト文です。', kor: '안녕하세요! 테스트 문장입니다.', chi: '你好！这是一个测试句子。' };
const pv = code => PROVS.find(p => p.code === code);
const notRunning = () => tr('Không kết nối được http://localhost:11434 — Ollama / LM Studio đã chạy chưa?', 'Cannot reach http://localhost:11434 — is Ollama / LM Studio running?');

const DIR = 'D:\\Anime\\Frieren', SUBDIR = 'D:\\Anime\\Frieren\\Subs';
const sub = (name, lang, extra = {}) => ({ path: `${SUBDIR}\\${name}`, name, lang, charenc: null, offset_ms: 0, kind: 'text', ...extra });

function demoJobs() {
  const jobs = [];
  for (let n = 1; n <= 10; n++) {
    const ep = String(n).padStart(2, '0'), name = `Frieren - ${ep}.mkv`;
    let subs = [sub(`Frieren.S01E${ep}.vi.srt`, 'vie')];
    if (n === 1) subs.push(sub(`Frieren.S01E01.en.ass`, 'eng'));
    if (n === 2) subs[0].charenc = 'CP1258';
    if (n === 3) subs[0].offset_ms = 1500;
    if (n === 4) subs = [sub(`Frieren.S01E04.eng.sup`, 'eng', { kind: 'image' })];
    if (n === 9) subs = [];
    if (n === 10) subs.push(sub(`[JP] Frieren 10.ass`, 'jpn'));
    jobs.push({ video: `${DIR}\\${name}`, name, enabled: true, subs, output: `${DIR}\\subbed\\${name}`, status: { kind: 'pending' } });
  }
  return jobs;
}

const st = {
  version: '1.0.0', ui_lang: Q.get('lang') === 'en' ? 'en' : 'vi', inputs: [], recursive: false,
  mode: Q.get('mode') === 'sorted' ? 'sorted' : 'episode', jobs: [], unmatched_videos: [], unmatched_subs: [], unreadable: [],
  options: { lang: 'vie', out_dir: null, existing: 'skip', set_default: true },
  translate: { provider: Q.get('provider') ?? 'google', to: 'vie', providers: [] },
  tools: Q.get('tools') === 'missing' ? { ok: false } : { ok: true, message: null },
  running: false, translating: false,
};

function load() {
  st.inputs = [DIR];
  st.jobs = demoJobs();
  st.unmatched_videos = [`${DIR}\\Frieren - NCOP.mkv`, `${DIR}\\Frieren - OVA.mkv`];
  st.unmatched_subs = [`${SUBDIR}\\Frieren - 09 [fansub].ass`, `${SUBDIR}\\Frieren.S01E11.vi.srt`];
  st.unreadable = [`${DIR}\\Frieren - 12.mkv.part`];
}

function snap() {
  const s = structuredClone(st);
  const subCount = s.jobs.reduce((a, j) => a + j.subs.length, 0) + s.unmatched_subs.length;
  s.counts = { videos: s.jobs.length + s.unmatched_videos.length, subs: subCount };
  s.mode_label = s.mode === 'sorted' ? tr('thứ tự tên', 'name order') : tr('số tập', 'episode no.');
  s.options.lang_title = title(s.options.lang);
  s.jobs.forEach(j => j.subs.forEach(x => (x.lang_title = title(x.lang))));
  s.translate.providers = structuredClone(PROVS);
  s.translate.providers[0].label = tr('Google Dịch', 'Google Translate');
  if (!s.tools.ok) s.tools.message = tr('Chưa có ffmpeg. Bấm Tải ffmpeg, hoặc đặt ffmpeg.exe và ffprobe.exe cạnh SubAdd.', 'ffmpeg is missing. Click Get ffmpeg, or put ffmpeg.exe and ffprobe.exe next to SubAdd.');
  return s;
}

// ---- events ---------------------------------------------------------------
const L_ = {};
export async function listen(name, cb) { (L_[name] ??= []).push(cb); return () => (L_[name] = L_[name].filter(f => f !== cb)); }
const emit = (name, payload) => (L_[name] ?? []).forEach(f => f(structuredClone(payload)));

// ---- muxing simulation --------------------------------------------------------
let timer = null;
function runLoop() {
  const q = st.jobs.map((j, i) => i).filter(i => st.jobs[i].enabled && st.jobs[i].status.kind === 'pending');
  const set = (i, status) => { st.jobs[i].status = status; emit('job-status', { job_index: i, status }); };
  let cur = null, p = 0;
  timer = setInterval(() => {
    if (cur == null) {
      cur = q.shift();
      if (cur == null) { clearInterval(timer); timer = null; st.running = false; emit('state', snap()); return; }
      const j = st.jobs[cur];
      if (!j.subs.length) { set(cur, { kind: 'skipped', message: tr('Không có phụ đề', 'No subtitle') }); cur = null; return; }
      if (cur === 5 && st.options.existing === 'skip') { set(cur, { kind: 'skipped', message: tr('Tệp xuất đã tồn tại', 'Output already exists') }); cur = null; return; }
      p = 0;
    }
    p = Math.min(1, p + 0.07 + Math.random() * 0.08);
    if (cur === 7 && p > 0.5) { set(cur, { kind: 'failed', message: tr('ffmpeg thoát với mã 1: Invalid data found when processing input', 'ffmpeg exited with code 1: Invalid data found when processing input') }); cur = null; return; }
    if (p >= 1) { set(cur, { kind: 'done', output: st.jobs[cur].output }); cur = null; } else set(cur, { kind: 'running', progress: p });
  }, Q.get('fast') ? 10 : 110);
}

// ---- translate simulation --------------------------------------------------------
let trTimer = null;
function translateLoop(idx) {
  const q = [...idx];
  let cur = null, p = 0;
  const ev = (i, kind, progress, message = null) => emit('translate-status', { job_index: i, kind, progress, message });
  trTimer = setInterval(() => {
    if (cur == null) {
      cur = q.shift();
      if (cur == null) { clearInterval(trTimer); trTimer = null; st.translating = false; emit('state', snap()); return; }
      const j = st.jobs[cur];
      if (!j.subs.some(s => s.kind === 'text')) { ev(cur, 'skipped', 0, j.subs.length ? tr('Phụ đề hình ảnh không dịch được', 'Image subtitles cannot be translated') : tr('Không có phụ đề', 'No subtitle')); cur = null; return; }
      p = 0;
    }
    p = Math.min(1, p + 0.12 + Math.random() * 0.1);
    if (p < 1) return ev(cur, 'running', p);
    const j = st.jobs[cur], src = j.subs.find(s => s.kind === 'text'), to = st.translate.to;
    if (!j.subs.some(s => s.lang === to && s.name.includes('.translated.'))) {
      const name = src.name.replace(/(\.[a-z]{2,3})?\.(srt|ass|ssa|vtt)$/i, '') + `.translated.${to}.srt`;
      j.subs.push(sub(name, to, { path: `${dirname(src.path)}\\${name}` }));
    }
    ev(cur, 'done', 1); emit('state', snap()); cur = null;
  }, Q.get('fast') ? 10 : 140);
}
const dirname = p => p.replace(/\\[^\\]*$/, '');

// ---- fake images -----------------------------------------------------------
const xml = s => s.replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
const url = svg => 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(svg);
function scene(w, h, i, t, extra = '') {
  const hue = (250 + i * 37) % 360, d = Math.sin(t / 37) * 0.06 * w;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 320 180">
  <defs><linearGradient id="s" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="hsl(${hue} 60% 72%)"/><stop offset="1" stop-color="hsl(${(hue + 40) % 360} 70% 86%)"/></linearGradient></defs>
  <rect width="320" height="180" fill="url(#s)"/>
  <circle cx="${230 + d / 4}" cy="52" r="22" fill="hsl(${(hue + 60) % 360} 90% 92%)" opacity=".9"/>
  <path d="M0 130 L60 80 L110 118 L170 64 L240 120 L320 90 L320 180 L0 180Z" fill="hsl(${hue} 35% 52%)" opacity=".75"/>
  <path d="M0 150 L80 118 L150 146 L230 112 L320 140 L320 180 L0 180Z" fill="hsl(${(hue + 330) % 360} 30% 36%)"/>
  <text x="12" y="22" font-family="Segoe UI" font-size="11" fill="#fff" opacity=".75">EP ${String(i + 1).padStart(2, '0')}</text>${extra}</svg>`;
}

const LINES = {
  vie: ['Chuyến phiêu lưu của chúng ta kết thúc rồi nhỉ.', 'Mười năm trôi qua nhanh thật đấy.', 'Ma pháp là thứ để tìm kiếm điều mình yêu thích.', 'Tôi muốn hiểu thêm về con người.', 'Cánh đồng hoa này đẹp quá.', 'Ngày mai chúng ta lên đường sớm nhé.', 'Đừng quên mang theo áo ấm.', 'Cảm ơn vì đã đồng hành cùng tôi.'],
  eng: ['Our adventure is over, isn’t it?', 'Ten years went by so fast.', 'Magic is about finding what you love.', 'I want to understand people better.', 'This field of flowers is beautiful.', 'Let’s set out early tomorrow.', 'Don’t forget your warm coat.', 'Thank you for travelling with me.'],
  jpn: ['冒険はもう終わったんだね。', '十年なんてあっという間だ。', '魔法は好きなものを探すためのもの。', '人間のことをもっと知りたい。', 'この花畑はきれいだね。', '明日は早く出発しよう。', '暖かいコートを忘れないで。', '一緒に旅してくれてありがとう。'],
};
function cues(job, si) {
  const s = st.jobs[job]?.subs[si];
  if (!s || s.kind === 'image') return [];
  const lines = LINES[s.lang] ?? LINES.eng, out = [];
  for (let k = 0; k < 330; k++) {
    const start = 8000 + k * 4300 + (k % 3) * 400 + s.offset_ms;
    out.push({ start_ms: start, end_ms: start + 2600 + (k % 4) * 300, text: lines[(k + job) % lines.length] });
  }
  return out;
}

const DUR = 1436.2;
async function preview({ jobIndex, subIndex, at }) {
  await sleep(180 + Math.random() * 350);
  const s = subIndex == null ? null : st.jobs[jobIndex]?.subs[subIndex];
  let cap = '';
  if (s?.kind === 'image') cap = 'SUBTITLE (PGS)';
  else if (s) cap = cues(jobIndex, subIndex).find(c => c.start_ms <= at * 1000 && at * 1000 < c.end_ms)?.text ?? '';
  const mm = Math.floor(at / 60), ss = (at % 60).toFixed(1).padStart(4, '0');
  const extra = `<text x="308" y="22" text-anchor="end" font-family="Consolas" font-size="10" fill="#fff" opacity=".8">${mm}:${ss}</text>` +
    (cap ? `<text x="160" y="164" text-anchor="middle" font-family="Segoe UI" font-weight="600" font-size="11" fill="#fff" stroke="#000" stroke-width="2.2" paint-order="stroke" stroke-linejoin="round">${xml(cap)}</text>` : '');
  return url(scene(960, 540, jobIndex, at, extra));
}

// ---- commands -------------------------------------------------------------
const C = {
  get_state: () => snap(),
  add_paths: () => { load(); return snap(); },
  pick_folders: async () => { await sleep(300); load(); return snap(); },
  pick_files: async () => { await sleep(300); load(); return snap(); },
  clear_inputs: () => { Object.assign(st, { inputs: [], jobs: [], unmatched_videos: [], unmatched_subs: [], unreadable: [] }); return snap(); },
  set_recursive: ({ value }) => { st.recursive = value; return snap(); },
  set_job_enabled: ({ jobIndex, enabled }) => { st.jobs[jobIndex].enabled = enabled; return snap(); },
  set_all_enabled: ({ enabled }) => { st.jobs.forEach(j => (j.enabled = enabled)); return snap(); },
  remove_sub: ({ jobIndex, subIndex }) => { const [s] = st.jobs[jobIndex].subs.splice(subIndex, 1); st.unmatched_subs.push(s.path); return snap(); },
  attach_sub: ({ jobIndex, path }) => {
    let s = null;
    const u = st.unmatched_subs.indexOf(path);
    if (u >= 0) { st.unmatched_subs.splice(u, 1); s = sub(path.split('\\').pop(), /\.vi\./.test(path) ? 'vie' : null); s.path = path; }
    else for (const j of st.jobs) { const k = j.subs.findIndex(x => x.path === path); if (k >= 0) { [s] = j.subs.splice(k, 1); break; } }
    if (!s) throw tr('Không tìm thấy phụ đề', 'Subtitle not found');
    st.jobs[jobIndex].subs.push(s); return snap();
  },
  set_sub_offset: ({ jobIndex, subIndex, offsetMs }) => { st.jobs[jobIndex].subs[subIndex].offset_ms = offsetMs; return snap(); },
  set_options: ({ options }) => {
    for (const k of ['lang', 'existing', 'set_default']) if (k in options) st.options[k] = options[k];
    if ('out_dir' in options) st.options.out_dir = options.out_dir || null;
    return snap();
  },
  pick_out_dir: async () => { await sleep(300); st.options.out_dir = 'E:\\Videos\\Frieren (subbed)'; return snap(); },
  set_ui_lang: ({ lang }) => { st.ui_lang = lang; return snap(); },
  set_translate: ({ provider, to }) => { if (provider) st.translate.provider = provider; if (to) st.translate.to = to; return snap(); },
  download_ffmpeg: () => {
    st.tools.downloading = 0;
    const t = setInterval(() => {
      st.tools.downloading = Math.min(1, st.tools.downloading + 0.04);
      if (st.tools.downloading >= 1) { clearInterval(t); st.tools = { ok: true, message: null, downloading: null }; }
      emit('state', snap());
    }, 150);
    return snap();
  },
  start: () => {
    if (!st.tools.ok) throw snap().tools.message;
    st.jobs.forEach(j => j.enabled && (j.status = { kind: 'pending' }));
    st.running = true; runLoop(); return snap();
  },
  cancel: () => {
    if (timer) { clearInterval(timer); timer = null; st.jobs.forEach((j, i) => { if (j.status.kind === 'running') { j.status = { kind: 'cancelled' }; emit('job-status', { job_index: i, status: j.status }); } }); st.running = false; }
    if (trTimer) { clearInterval(trTimer); trTimer = null; st.translating = false; }
    setTimeout(() => emit('state', snap()), 50);
  },
  set_provider_config: ({ provider, apiKey, region, endpoint, model }) => {
    const p = pv(provider);
    if (!p) throw 'unknown provider';
    if (apiKey !== undefined) Object.assign(p, apiKey ? { has_key: true, key_hint: '••••' + apiKey.slice(-4) } : { has_key: false, key_hint: '' });
    if (region !== undefined) p.region = region;
    if (endpoint !== undefined) p.endpoint = endpoint;
    if (model !== undefined) p.model = model;
    return snap();
  },
  list_models: async ({ provider }) => {
    await sleep(500);
    if (provider === 'local') throw notRunning();
    if (!pv(provider).has_key) throw tr('Chưa có API key', 'No API key set');
    return MODELS[provider] ?? [];
  },
  test_provider: async ({ provider }) => {
    await sleep(700);
    const p = pv(provider);
    if (provider === 'local') throw notRunning();
    if (p.fields.includes('api_key') && !p.has_key) throw tr('Chưa có API key', 'No API key set');
    if (provider === 'azure' && !p.region) throw tr('Azure cần điền vùng (region)', 'Azure needs a region');
    return SAMPLE[st.translate.to] ?? SAMPLE.eng;
  },
  translate: ({ jobIndexes }) => {
    const p = pv(st.translate.provider);
    if (p.fields.includes('api_key') && !p.has_key) throw tr('Chưa có API key', 'No API key set');
    const idx = jobIndexes ?? st.jobs.map((j, i) => (j.enabled ? i : -1)).filter(i => i >= 0);
    st.translating = true; translateLoop(idx); return snap();
  },
  thumbnail: async ({ jobIndex }) => { await sleep(250 + Math.random() * 900); return url(scene(320, 180, jobIndex, 200)); },
  video_info: async () => { await sleep(80); return { duration: DUR }; },
  preview,
  sub_cues: async ({ jobIndex, subIndex }) => { await sleep(60); return cues(jobIndex, subIndex); },
  video_subs: async ({ jobIndex }) => { await sleep(120); return jobIndex === 4 ? [] : [{ index: 2, lang: 'eng', codec: 'subrip', title: 'English', text: true }, { index: 3, lang: 'ind', codec: 'subrip', title: null, text: true }, { index: 4, lang: 'kor', codec: 'hdmv_pgs_subtitle', title: null, text: false }]; },
  embedded_cues: async ({ streamIndex }) => {
    await sleep(900);
    const lines = streamIndex === 3 ? LINES.ind ?? LINES.eng : LINES.eng;
    return Array.from({ length: 330 }, (_, k) => ({ start_ms: 8300 + k * 4300, end_ms: 10800 + k * 4300, text: lines[k % lines.length] }));
  },
  languages: () => LANGS.map(l => ({ code: l[0], title: l[L()] })),
  open_path: ({ path }) => console.info('[mock] open_path', path),
  open_url: ({ url }) => window.open(url, '_blank'),
  check_update: () => ({ version: '1.1.0', page_url: 'https://example.com/releases' }),
  apply_update: async () => { await sleep(1500); throw tr('Không tải được bản cập nhật (mock).', 'Could not download the update (mock).'); },
};

export async function invoke(cmd, args = {}) {
  await sleep(15);
  const f = C[cmd];
  if (!f) throw `mock: unknown command ${cmd}`;
  return structuredClone(await f(args));
}

// ---- drag & drop + window ------------------------------------------------------
export async function onDragDrop(cb) {
  let depth = 0;
  addEventListener('dragenter', e => { e.preventDefault(); if (depth++ === 0) cb({ type: 'enter', paths: [] }); });
  addEventListener('dragover', e => { e.preventDefault(); cb({ type: 'over' }); });
  addEventListener('dragleave', () => { if (--depth === 0) cb({ type: 'leave' }); });
  addEventListener('drop', e => { e.preventDefault(); depth = 0; cb({ type: 'drop', paths: [...e.dataTransfer.files].map(f => `${DIR}\\${f.name}`) }); });
}
export const win = {
  minimize: () => console.info('[mock] minimize'),
  toggleMaximize: () => console.info('[mock] toggleMaximize'),
  close: () => console.info('[mock] close'),
  isMaximized: async () => false,
  onResized: async () => () => {},
};

// ---- presets -----------------------------------------------------------
const preset = Q.get('state') ?? 'loaded';
if (preset !== 'empty') load();
if (preset === 'nomatch') { st.jobs = []; st.unmatched_subs = []; }
if (preset === 'running' || preset === 'done' || preset === 'celebrate') {
  const S = preset === 'running'
    ? ['done', 'done', 'done', ['running', 0.42]]
    : ['done', 'done', 'done', 'done', 'done', ['skipped', tr('Tệp xuất đã tồn tại', 'Output already exists')], 'done', ['failed', tr('ffmpeg thoát với mã 1: Invalid data found when processing input', 'ffmpeg exited with code 1: Invalid data found when processing input')], ['skipped', tr('Không có phụ đề', 'No subtitle')], 'done'];
  S.forEach((k, i) => {
    const [kind, x] = Array.isArray(k) ? k : [k];
    st.jobs[i].status = kind === 'running' ? { kind, progress: x } : kind === 'done' ? { kind, output: st.jobs[i].output } : { kind, message: x };
  });
  st.running = preset === 'running';
}
if (preset === 'translating') st.translating = true;
if (Q.get('update') || preset === 'update') setTimeout(() => emit('update-available', C.check_update()), 300);
if (preset === 'translating') setTimeout(() => {
  [['done', 1], ['done', 1], ['done', 1], ['skipped', 0, tr('Phụ đề hình ảnh không dịch được', 'Image subtitles cannot be translated')], ['running', 0.58]]
    .forEach(([kind, progress, message = null], i) => emit('translate-status', { job_index: i, kind, progress, message }));
}, 200);
