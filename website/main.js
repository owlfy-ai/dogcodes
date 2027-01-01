// dog.codes website — interactive demos and multilingual copy. No build step, no dependencies.
// English lives in index.html (data-i18n) and below (dyn); every other language is a pack in
// ./i18n/<code>.js, loaded on demand: { name, short, htmlLang, ui, dyn, when, runs, os }.

import { AGENTS } from './agents.mjs';
import { chooseDownload, signedClientDownloads } from './downloads.mjs';

const SITE = {
  github: 'https://github.com/owlfy-ai/dogcodes',
  releases: 'https://github.com/owlfy-ai/dogcodes/releases/latest',
};
let clientDownloads = null;

const icon = name => `assets/agents/${AGENTS.find(a => a[0] === name)[1]}`;
// Logos that are already a filled tile are shown as they are; the rest sit on a white tile.
const OWN_TILE = new Set(['Kimi Code', 'CodeBuddy', 'WorkBuddy', 'OpenCode', 'Kiro', 'Qoder']);
const tone = name => (OWN_TILE.has(name) ? 'own-tile' : 'on-light');
// Optical size: thin or open marks are drawn larger so every logo reads at the same weight.
const SCALE = { 'Claude Code': 1.06, Codex: 1.2, 'Grok Build': 1.2, Antigravity: 1.12, Pi: 1.06, 'DeepSeek Harness': 1.22, ZCode: 1.13 };
const logo = name => `<img src="${icon(name)}" alt=""${SCALE[name] ? ` style="--s:${SCALE[name]}"` : ''}/>`;
const mini = name => `<span class="mini ${tone(name)}">${logo(name)}</span>`;
const reduced = matchMedia('(prefers-reduced-motion: reduce)').matches;
const $ = (s, el = document) => el.querySelector(s);
const sleep = ms => new Promise(r => setTimeout(r, reduced ? Math.min(ms, 60) : ms));

/* ---------------- Copy ---------------- */
const DYN = {
  en: {
    u1: 'Add rate limiting to the checkout API — 100 req/min per client.',
    c1: 'Plan: token bucket in Redis, keyed per client. Writing the middleware now.', c1t: '<b>edit</b> middleware/ratelimit.ts  +64 −3',
    h1: 'Claude Code quota exhausted → handed off to Codex · context included',
    x1: 'Picking up from the plan above. Middleware is in place — adding tests and wiring the config.', x1t: '<b>run</b> pnpm test  ✓ 42 passed',
    you: 'You', sel: n => `${n} selected`, findings: n => `${n} findings`, fixing: 'fixing…', fixed: '✓ fixed · ready to re-review',
    sent: (n, a) => `<b>→ Sent to Claude Code:</b> fix ${n} finding${n > 1 ? 's' : ''} from the Codex review. ${a}<br/>Review report attached.`,
    handTo: (name, turns) => `Handed off to ${name} · ${turns} turns of context`,
    start: ['Refactor the payment module into smaller services.', 'Split into three services — billing, refunds, ledger. Interfaces drafted in docs/payment.md.'],
    rounds: [
      ['Implement the billing service from that plan.', 'Read the plan from turn 2. Billing service implemented against the drafted interfaces — 14 tests added.'],
      ['Now extract refunds. They must stay idempotent.', 'Reused the ledger client from the last turn. Refunds extracted with a request-id guard.'],
      ['Wire all three into the gateway and run the suite.', 'Ledger extracted, all 3 services wired into the gateway. 118 tests passed — ready for review.'],
    ],
    reset: c => `resets in ${c}`, resetOn: w => `resets ${w}`, upgrade: 'Upgrade', upgraded: 'Updated', week: 'weekly', h5: '5-hour', month: 'monthly',
    hosts: {
      rail: [
        ['Install and manage agents on the host', 'Install supported agents on the server in one click, then keep an eye on their versions, updates, remaining quota and reset times.'],
        ['Open a folder on the host as a project', 'Browse the server’s directories in a visual picker and open one as a project. Nothing is copied to your computer.'],
        ['Assign tasks to agents on the host', 'Choose an agent running on that server and give it work. Replies, permission requests and questions arrive in the conversation you know.'],
      ],
      // The task and its tool lines reuse u1, c1t and x1t above.
      connected: 'connected', agents: 'Agents on gpu-box', install: 'Install', installing: 'Installing…', notInstalled: 'not installed', ready: 'ready',
      browse: 'Choose a folder on gpu-box', open: 'Open as project', opened: '✓ checkout-api is a project on gpu-box',
      reply: 'Done on gpu-box: a token bucket in Redis, keyed per client. The middleware is wired in and the tests pass.',
    },
  },
};
let lang = 'en';
const D = () => DYN[lang];
const EN = new Map();
const EN_META = { title: document.title, desc: document.querySelector('meta[name="description"]').content };
const OS_EN = { mobile: 'Get the desktop app', desktop: n => `Download for ${n}`, linux: 'Linux app coming soon' };
const WHEN_EN = ['Mon 09:00', 'Nov 4', 'Oct 23', 'Fri 22:00'];
const RUNS_EN = ['Dev server', 'Tests', 'Debug API', 'Build'];
const LANGS = [
  ['en', 'English', 'EN', 'en'], ['zh-CN', '简体中文', '简中', 'zh-CN'], ['zh-TW', '繁體中文', '繁中', 'zh-TW'], ['ja', '日本語', '日本語', 'ja'],
  ['ko', '한국어', '한국어', 'ko'], ['es', 'Español', 'ES', 'es'], ['fr', 'Français', 'FR', 'fr'], ['de', 'Deutsch', 'DE', 'de'], ['pt-BR', 'Português (BR)', 'PT', 'pt-BR'],
];
const packs = new Map();
let pack = { ui: {}, when: WHEN_EN, runs: RUNS_EN, os: OS_EN };
async function loadPack(code) {
  if (code === 'en') return { ui: {}, when: WHEN_EN, runs: RUNS_EN, os: OS_EN };
  if (!packs.has(code)) {
    const m = (await import(`./i18n/${code}.js`)).default;
    // Anything a pack leaves out falls back to English.
    packs.set(code, { ...m, dyn: { ...DYN.en, ...m.dyn }, when: m.when || WHEN_EN, runs: m.runs || RUNS_EN, os: { ...OS_EN, ...m.os } });
  }
  return packs.get(code);
}
// Pick the best supported language for the browser's preference list.
function detectLanguage() {
  for (const l of navigator.languages?.length ? navigator.languages : [navigator.language || 'en']) {
    const t = l.toLowerCase();
    if (/^zh-(tw|hk|mo|hant)/.test(t)) return 'zh-TW';
    if (t.startsWith('zh')) return 'zh-CN';
    if (t === 'pt-br' || t.startsWith('pt')) return 'pt-BR';
    const base = t.split('-')[0];
    if (LANGS.some(x => x[0] === base)) return base;
    if (base === 'en') return 'en';
  }
  return 'en';
}
const COMMIT_LANG = { 'zh-CN': 'zh', 'zh-TW': 'zh', ja: 'ja' };

async function applyLanguage(next) {
  if (!LANGS.some(x => x[0] === next)) next = 'en';
  const loaded = await loadPack(next).catch(() => null);
  if (!loaded) { if (next !== 'en') return applyLanguage('en'); return; }
  pack = loaded; lang = next;
  if (!DYN[next]) DYN[next] = loaded.dyn;
  const entry = LANGS.find(x => x[0] === next);
  document.documentElement.lang = entry[3];
  const t = key => (next !== 'en' && pack.ui[key]) || EN.get(key);
  document.querySelectorAll('[data-i18n],[data-i18n-html]').forEach(el => {
    const key = el.dataset.i18n || el.dataset.i18nHtml;
    if (!EN.has(key)) EN.set(key, el.innerHTML);
    el.innerHTML = t(key);
  });
  document.querySelectorAll('[data-i18n-alt]').forEach(el => {
    const key = el.dataset.i18nAlt;
    if (!EN.has(key)) EN.set(key, el.alt);
    el.alt = t(key);
  });
  const title = (next !== 'en' && pack.ui['meta.title']) || EN_META.title;
  const desc = (next !== 'en' && pack.ui['meta.desc']) || EN_META.desc;
  const locales = { en: 'en_US', 'zh-CN': 'zh_CN', 'zh-TW': 'zh_TW', ja: 'ja_JP', ko: 'ko_KR', es: 'es_ES', fr: 'fr_FR', de: 'de_DE', 'pt-BR': 'pt_BR' };
  document.title = title;
  document.querySelector('meta[name="description"]').content = desc;
  for (const [selector, attr, value] of [
    ['meta[property="og:title"]', 'content', title],
    ['meta[property="og:description"]', 'content', desc],
    ['meta[property="og:locale"]', 'content', locales[next] || 'en_US'],
    ['meta[name="twitter:title"]', 'content', title],
    ['meta[name="twitter:description"]', 'content', desc],
  ]) document.querySelector(selector)?.setAttribute(attr, value);
  $('#lang-cur').textContent = entry[2];
  document.querySelectorAll('#lang-list button').forEach(b => b.setAttribute('aria-checked', String(b.dataset.lang === next)));
  try { localStorage.setItem('dogcodes.site.lang', next); } catch { /* storage is optional */ }
  await wireLinks(); await osButton(); resetHandoff(); renderHosts(); renderQuota(); renderRuns(); countFindings();
  setCommitLanguage(COMMIT_LANG[next] || 'en');
}

function external(anchor, href) {
  anchor.href = href;
  anchor.target = '_blank';
  anchor.rel = 'noopener';
}

async function macArch() {
  try {
    const architecture = (await navigator.userAgentData?.getHighEntropyValues?.(['architecture']))?.architecture;
    if (architecture === 'arm') return 'arm';
    if (architecture === 'x86') return 'intel';
  } catch { /* Safari does not expose this hint. */ }
  try {
    const gl = document.createElement('canvas').getContext('webgl');
    const info = gl?.getExtension('WEBGL_debug_renderer_info');
    const renderer = info ? gl.getParameter(info.UNMASKED_RENDERER_WEBGL) : '';
    if (/Apple/.test(renderer)) return 'arm';
    if (/Intel/.test(renderer)) return 'intel';
  } catch { /* keep the Apple Silicon installer */ }
  return 'arm';
}

async function downloadHref(os) {
  const macArchName = os === 'mac' && /Mac/i.test(navigator.userAgent) ? await macArch() : 'arm';
  return chooseDownload(clientDownloads, { os, macArch: macArchName }) || SITE.releases;
}

async function wireLinks() {
  document.querySelectorAll('[data-link="github"]').forEach(a => external(a, SITE.github));
  for (const a of document.querySelectorAll('[data-link="release"]')) external(a, await downloadHref(a.dataset.os));
}

function pageLink(anchor) {
  anchor.href = '#download';
  anchor.removeAttribute('target');
  anchor.removeAttribute('rel');
}

async function osButton() {
  const ua = navigator.userAgent;
  const label = $('#hero-download span');
  const buttons = [$('#hero-download'), $('#nav-download')];
  // Phones and tablets are not install targets: offer the platform cards instead.
  if (/Android|iPhone|iPad|iPod/i.test(ua)) {
    label.textContent = pack.os.mobile;
    buttons.forEach(pageLink);
    return;
  }
  const os = /Windows/i.test(ua) ? 'win' : /Mac/i.test(ua) ? 'mac' : /Linux|X11/i.test(ua) ? 'linux' : 'mac';
  // No Linux package yet: point at the download section, which says so.
  if (os === 'linux') {
    label.textContent = pack.os.linux;
    buttons.forEach(pageLink);
    return;
  }
  const names = { mac: 'macOS', win: 'Windows', linux: 'Linux' };
  label.textContent = pack.os.desktop(names[os]);
  const href = await downloadHref(os);
  buttons.forEach(button => external(button, href));
  document.querySelectorAll('.dl a').forEach(a => a.classList.toggle('primary', a.dataset.os === os));
}

async function loadClientDownloads() {
  try {
    const response = await fetch('https://api.github.com/repos/owlfy-ai/dogcodes/releases/latest', {
      headers: { Accept: 'application/vnd.github+json' },
    });
    if (!response.ok) return;
    const release = await response.json();
    if (release.draft || release.prerelease) return;
    clientDownloads = signedClientDownloads(release.assets);
  } catch { /* the release page remains available */ }
  await wireLinks();
  await osButton();
}

/* ---------------- Shared pieces ---------------- */
const message = (agent, text, tool = '') => `<div class="msg"><div class="av ${tone(agent)}">${logo(agent)}</div><div class="body"><div class="who"><b>${agent}</b></div><div class="text">${text}</div>${tool ? `<div class="tool">${tool}</div>` : ''}</div></div>`;
const userMessage = text => `<div class="msg user"><div class="body"><div class="text">${text}</div></div></div>`;
const divider = text => `<div class="handoff">${text}</div>`;

async function typeInto(el, text, speed = 14) {
  el.classList.add('caret');
  el.textContent = '';
  for (const ch of text) { el.textContent += ch; await sleep(speed); }
  el.classList.remove('caret');
}

const HANDOFF = ['Claude Code', 'Codex', 'Grok Build', 'Antigravity'];
let current = 'Claude Code', step = 0, turns = 2, handing = false, pausedUntil = 0;
function resetHandoff() {
  const d = D();
  current = 'Claude Code'; step = 0; turns = 2;
  $('#handoff-feed').innerHTML = userMessage(d.start[0]) + message('Claude Code', d.start[1]);
  renderSwitch();
}
function renderSwitch() {
  $('#handoff-switch').innerHTML = HANDOFF.map(n => `<button type="button" data-a="${n}" aria-pressed="${n === current}">${mini(n)}${n}</button>`).join('');
}
async function handOff(name) {
  if (name === current || handing) return;
  handing = true;
  const d = D(), feed = $('#handoff-feed');
  current = name; renderSwitch();
  // Each round: switch the agent, then send the next prompt in the same conversation.
  const [prompt, reply] = d.rounds[step % d.rounds.length];
  feed.insertAdjacentHTML('beforeend', divider(d.handTo(name, turns)));
  await sleep(450);
  feed.insertAdjacentHTML('beforeend', userMessage(prompt));
  await sleep(700);
  feed.insertAdjacentHTML('beforeend', message(name, ''));
  await typeInto(feed.lastElementChild.querySelector('.text'), reply, 10);
  step += 1; turns += 2;
  while (feed.children.length > 12) feed.firstElementChild.remove();
  handing = false;
}
// Plays the handoff on its own while the demo is on screen; a click takes over for a while.
async function autoHandoff() {
  let visible = false;
  new IntersectionObserver(([e]) => { visible = e.isIntersecting; }, { threshold: 0.35 }).observe($('#handoff-feed'));
  for (;;) {
    await sleep(3200);
    if (!visible || handing || Date.now() < pausedUntil) continue;
    if (step >= D().rounds.length) { await sleep(1500); resetHandoff(); continue; }
    await handOff(HANDOFF[(HANDOFF.indexOf(current) + 1) % HANDOFF.length]);
  }
}

const FOLDER = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>';

/* ---------------- Remote hosts ---------------- */
// Grok Build starts uninstalled so the first scene can install it; Codex has an update waiting.
const HOST_AGENTS = [
  { a: 'Claude Code', v: '2.1.304', p: 62, w: 'h5', secs: 2 * 3600 + 14 * 60 },
  { a: 'Codex', v: '0.47.0', nv: '0.48.1', p: 76, w: 'week', wi: 0 },
  { a: 'Grok Build', v: '1.0.92', p: 86, w: 'month', wi: 1, absent: true },
  { a: 'Kimi Code', v: '0.9.5', p: 91, w: 'h5', secs: 4 * 3600 + 2 * 60 },
];
const HOST_START = HOST_AGENTS.map(h => ({ ...h }));
const HOST_DIRS = [['checkout-api', true], ['ml-pipeline', true], ['notes', false]];
let hostIdx = 0, hostTimer = 0, hostHoldUntil = 0, hostVisible = false, hostToken = 0;
function hostAgentRow(h, i, d) {
  const x = d.hosts, quota = h.absent ? `<em class="hx-dim">${x.notInstalled}</em>`
    : `<span class="ring-sm" style="--v:${h.p}"></span><em>${h.p}% · ${d[h.w]} · ${h.secs != null ? d.reset(`${Math.floor(h.secs / 3600)}h ${String(Math.floor(h.secs / 60) % 60).padStart(2, '0')}m`) : d.resetOn(pack.when[h.wi])}</em>`;
  const action = h.absent ? `<button type="button" class="hx-btn go" data-install="${i}">${x.install}</button>`
    : h.nv ? `<button type="button" class="hx-btn" data-upgrade="${i}">${d.upgrade} → ${h.nv}</button>`
    : `<span class="hx-ok">${x.ready}</span>`;
  return `<div class="hx-agent" data-h="${i}"><span class="ic ${tone(h.a)}">${logo(h.a)}</span><div class="hx-who"><b>${h.a}</b><small>${h.absent ? '' : `v${h.v}`}</small></div><div class="hx-quota">${quota}</div>${action}<i class="hx-progress"></i></div>`;
}
function hostScenes(d) {
  const x = d.hosts;
  return [
    `<div class="hx-title">${x.agents}</div><div class="hx-agents">${HOST_AGENTS.map((h, i) => hostAgentRow(h, i, d)).join('')}</div>`,
    `<div class="hx-title">${x.browse}</div><div class="hx-path"><span>gpu-box</span>›<span>/home/dev</span></div>
      <div class="hx-dirs">${HOST_DIRS.map(([n, git], i) => `<div class="hx-dir${i === 0 ? ' sel' : ''}">${FOLDER}<b>${n}</b>${git ? `<small>Git</small>` : ''}</div>`).join('')}</div>
      <div class="hx-foot"><span class="hx-done">${x.opened}</span><button type="button" class="hx-btn go" data-open>${x.open}</button></div>`,
    `<div class="hx-chat-head"><span class="chip">${FOLDER}checkout-api · gpu-box</span><span class="chip">${mini('Grok Build')}Grok Build</span></div>
      <div class="hx-feed" id="hx-feed"></div>`,
  ];
}
function renderHostAgents() {
  const list = $('#host-screens .hx-agents');
  if (list) list.innerHTML = HOST_AGENTS.map((h, i) => hostAgentRow(h, i, D())).join('');
}
async function installHostAgent(i) {
  const h = HOST_AGENTS[i], row = $(`#host-screens [data-h="${i}"]`);
  if (!h.absent || !row || row.classList.contains('busy')) return;
  row.classList.add('busy');
  row.querySelector('[data-install]').textContent = D().hosts.installing;
  await sleep(1800);
  h.absent = false; renderHostAgents();
  $(`#host-screens [data-h="${i}"]`)?.classList.add('fresh');
}
function upgradeHostAgent(i) {
  const h = HOST_AGENTS[i], b = $(`#host-screens [data-upgrade="${i}"]`);
  if (!h.nv || !b) return;
  b.textContent = '…';
  setTimeout(() => { h.v = h.nv; delete h.nv; renderHostAgents(); }, 900);
}
async function playHostScene(i) {
  const token = ++hostToken, live = () => token === hostToken;
  if (i === 0) {
    // Each pass of the tour starts from a host with something left to install.
    HOST_AGENTS.splice(0, HOST_AGENTS.length, ...HOST_START.map(h => ({ ...h })));
    renderHostAgents();
    await sleep(1400);
    if (live()) installHostAgent(2);
  } else if (i === 1) {
    const screen = $('#host-screens .hx-scene[data-i="1"]');
    screen.classList.remove('opened');
    await sleep(2200);
    if (live()) screen.classList.add('opened');
  } else {
    const d = D(), x = d.hosts, feed = $('#hx-feed');
    feed.innerHTML = '';
    await sleep(500); if (!live()) return;
    feed.insertAdjacentHTML('beforeend', userMessage(d.u1));
    await sleep(1100); if (!live()) return;
    feed.insertAdjacentHTML('beforeend', message('Grok Build', '', d.c1t));
    const reply = feed.lastElementChild;
    reply.querySelector('.tool').insertAdjacentHTML('afterend', `<div class="tool">${d.x1t}</div>`);
    await typeInto(reply.querySelector('.text'), x.reply);
  }
}
function showHostScene(i) {
  hostIdx = i;
  document.querySelectorAll('.hx-scene').forEach(el => el.classList.toggle('on', Number(el.dataset.i) === i));
  document.querySelectorAll('.host-item').forEach(el => el.classList.toggle('on', Number(el.dataset.i) === i));
  playHostScene(i);
  clearTimeout(hostTimer);
  if (reduced) return;
  const next = () => {
    if (!hostVisible || Date.now() < hostHoldUntil) { hostTimer = setTimeout(next, 1000); return; }
    showHostScene((hostIdx + 1) % 3);
  };
  hostTimer = setTimeout(next, 8000);
}
function renderHosts() {
  const d = D();
  $('#host-rail').innerHTML = d.hosts.rail.map(([t, p], i) => `<button type="button" class="host-item" data-i="${i}" data-n="${i + 1}"><h3>${t}</h3><p>${p}</p><i></i></button>`).join('');
  $('#host-state').textContent = d.hosts.connected;
  $('#host-screens').innerHTML = hostScenes(d).map((body, i) => `<div class="hx-scene" data-i="${i}">${body}</div>`).join('');
  $('#host-rail').classList.remove('hold');
  showHostScene(hostIdx);
}
new IntersectionObserver(([e]) => { hostVisible = e.isIntersecting; }, { threshold: 0.25 }).observe($('.host-win'));
$('#host-rail').addEventListener('click', e => {
  const b = e.target.closest('.host-item'); if (!b) return;
  hostHoldUntil = Date.now() + 25000; $('#host-rail').classList.add('hold');
  showHostScene(Number(b.dataset.i));
});
$('#host-screens').addEventListener('click', e => {
  const install = e.target.closest('[data-install]'), upgrade = e.target.closest('[data-upgrade]'), open = e.target.closest('[data-open]');
  if (install || upgrade || open) { hostHoldUntil = Date.now() + 25000; $('#host-rail').classList.add('hold'); }
  if (install) installHostAgent(Number(install.dataset.install));
  if (upgrade) upgradeHostAgent(Number(upgrade.dataset.upgrade));
  if (open) $('#host-screens .hx-scene[data-i="1"]').classList.add('opened');
});

/* ---------------- Quota grid ---------------- */
const QUOTA = [
  { a: 'Claude Code', p: 62, w: 'h5', secs: 2 * 3600 + 14 * 60 + 8, v: '2.1.301', nv: '2.1.304' },
  { a: 'Codex', p: 76, w: 'week', wi: 0, v: '0.47.0', nv: '0.48.1' },
  { a: 'Grok Build', p: 86, w: 'month', wi: 1, v: '1.0.92' },
  { a: 'Kimi Code', p: 91, w: 'h5', secs: 4 * 3600 + 2 * 60 + 41, v: '0.9.3', nv: '0.9.5' },
  { a: 'Antigravity', p: 99, w: 'week', wi: 2, v: '1.12.0' },
  { a: 'ZCode', p: 0, w: 'week', wi: 3, v: '0.6.2' },
];
const clock = s => `${Math.floor(s / 3600)}h ${String(Math.floor(s / 60) % 60).padStart(2, '0')}m ${String(s % 60).padStart(2, '0')}s`;
const resetText = (q, d) => (q.secs != null ? d.reset(clock(q.secs)) : d.resetOn(pack.when[q.wi]));
function renderQuota() {
  const d = D();
  $('#quota-grid').innerHTML = QUOTA.map((q, i) => `<div class="card qcard spot reveal ${['', 'd1', 'd2'][i % 3]}" data-i="${i}">
    <div class="head"><span class="ic ${tone(q.a)}">${logo(q.a)}</span><b>${q.a}</b><small>v${q.v}</small>${q.nv ? `<button type="button" class="up" data-up="${i}">${d.upgrade} → ${q.nv}</button>` : ''}</div>
    <div class="ring" style="--c:${q.p < 10 ? '#ff6b5b' : 'var(--blue)'}"><span>0<small>%</small></span></div>
    <div class="meta"><b>${d[q.w]}</b><span class="rt">${resetText(q, d)}</span></div></div>`).join('');
  observe(document.querySelectorAll('#quota-grid .reveal'));
  document.querySelectorAll('#quota-grid .card').forEach(spotlight);
  // Re-rendered after a language switch: replay the rings if the grid is already on screen.
  if ($('#quota-grid').classList.contains('in')) animateRings();
}
function animateRings() {
  document.querySelectorAll('#quota-grid .qcard').forEach(card => {
    const q = QUOTA[card.dataset.i], ring = card.querySelector('.ring'), label = ring.querySelector('span');
    const t0 = performance.now(), dur = reduced ? 1 : 1400;
    const tick = now => {
      const k = Math.min(1, (now - t0) / dur), e = 1 - Math.pow(1 - k, 3), v = Math.round(q.p * e);
      ring.style.setProperty('--p', v); label.innerHTML = `${v}<small>%</small>`;
      if (k < 1) requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
}
setInterval(() => {
  const d = D();
  QUOTA.forEach((q, i) => {
    if (q.secs == null) return;
    q.secs = Math.max(0, q.secs - 1);
    const el = document.querySelector(`#quota-grid [data-i="${i}"] .rt`);
    if (el) el.textContent = resetText(q, d);
  });
}, 1000);

/* ---------------- Review demo ---------------- */
function countFindings() {
  const boxes = [...document.querySelectorAll('#review .finding input')];
  const n = boxes.filter(b => b.checked && !b.closest('.finding').classList.contains('sent')).length;
  $('#review-count').textContent = D().sel(n);
  if (!$('#review-state').dataset.locked) $('#review-state').textContent = D().findings(boxes.length);
  $('#start-fix').disabled = n === 0;
}
async function startFix() {
  const d = D();
  const picked = [...document.querySelectorAll('#review .finding')].filter(f => f.querySelector('input').checked && !f.classList.contains('sent'));
  if (!picked.length) return;
  const summary = picked.map(f => `${f.querySelector('.sev').textContent}: ${f.querySelector('p span').textContent}`).join(' · ');
  picked.forEach((f, i) => setTimeout(() => f.classList.add('sent'), i * 120));
  const bubble = $('#fix-bubble');
  bubble.innerHTML = d.sent(picked.length, summary); bubble.classList.add('show');
  const state = $('#review-state'); state.dataset.locked = '1'; state.textContent = d.fixing;
  countFindings();
  await sleep(2200);
  state.textContent = d.fixed;
  await sleep(4500);
  document.querySelectorAll('#review .finding').forEach(f => f.classList.remove('sent'));
  bubble.classList.remove('show'); delete state.dataset.locked; countFindings();
}

/* ---------------- Git demo ---------------- */
const FILES = [
  ['M', 'middleware/', 'ratelimit.ts', '+64 −3', true], ['A', 'lib/', 'redis.ts', '+38', true],
  ['M', 'config/', 'limits.ts', '+6 −2', false], ['A', 'tests/', 'ratelimit.test.ts', '+20', true], ['D', 'legacy/', 'throttle.js', '−9', false],
];
const COMMIT = {
  en: 'feat(api): add Redis token-bucket rate limiting to checkout\n\n100 req/min per client; keyed by forwarded client IP.',
  zh: 'feat(api): 为结账接口添加基于 Redis 令牌桶的限流\n\n每个客户端每分钟 100 次，按转发后的客户端 IP 区分。',
  ja: 'feat(api): チェックアウト API に Redis トークンバケット方式のレート制限を追加\n\nクライアントごとに毎分 100 回、転送元 IP で識別。',
};
let msgLang = 'en';
// The commit message follows the page language until the visitor picks one.
function setCommitLanguage(l) {
  msgLang = l;
  document.querySelectorAll('#msg-lang button').forEach(x => x.setAttribute('aria-pressed', String(x.dataset.l === l)));
  if (!$('#commit-box .ph')) generateCommit();
}
function renderFiles() {
  $('#git-files').innerHTML = FILES.map((f, i) => `<div class="file ${f[4] ? 'staged' : ''}" data-f="${i}"><span class="box"></span><span class="k ${f[0]}">${f[0]}</span><span class="path"><small>${f[1]}</small>${f[2]}</span><span class="mono ${f[3].startsWith('−') ? 'del' : 'add'}" style="font-size:11.5px">${f[3]}</span></div>`).join('');
}
async function generateCommit() {
  const box = $('#commit-box');
  box.innerHTML = '<span></span>';
  const span = box.firstElementChild;
  span.style.whiteSpace = 'pre-wrap';
  await typeInto(span, COMMIT[msgLang], 12);
}

/* ---------------- Run demo ---------------- */
const RUNS = [
  { name: 'Dev server', cmd: 'pnpm dev', pin: true, out: ['<span class="dim">$ pnpm dev</span>', '  VITE v7.3.6  ready in 412 ms', '  ➜ Local:   <span class="url">http://localhost:5173/</span>', '<span class="ok">✓</span> api proxy → :8080', '<span class="dim">watching for changes…</span>'] },
  { name: 'Tests', cmd: 'pnpm test', out: ['<span class="dim">$ pnpm test</span>', ' ✓ ratelimit.test.ts (12)', ' ✓ checkout.test.ts (30)', ' Test Files  2 passed', '<span class="ok">✓ 42 passed</span> in 1.84s'] },
  { name: 'Debug API', cmd: 'go run ./cmd/api --debug', out: ['<span class="dim">$ go run ./cmd/api --debug</span>', 'debug: loading config/limits.yaml', 'debug: redis connected (2 ms)', '<span class="ok">listening</span> on <span class="url">:8080</span>', 'GET /checkout 200 3.1ms'] },
  { name: 'Build', cmd: 'pnpm build', out: ['<span class="dim">$ pnpm build</span>', 'transforming… 1,284 modules', 'dist/index.html      0.46 kB', 'dist/assets/index.js  212.4 kB │ gzip: 68.1 kB', '<span class="ok">✓ built in 4.71s</span>'] },
];
let runToken = 0;
function renderRuns() {
  $('#run-list').innerHTML = RUNS.map((r, i) => `<div class="run-item" data-r="${i}"><button class="play" type="button" aria-label="Run ${r.name}"><svg viewBox="0 0 16 16" fill="currentColor"><path d="M4 2.5v11l9-5.5-9-5.5Z"/></svg></button><div><b>${pack.runs[i]}</b><code>${r.cmd}</code></div>${r.pin ? '<span class="pin">📌</span>' : ''}</div>`).join('');
}
async function runEntry(i) {
  const token = ++runToken, term = $('#term');
  document.querySelectorAll('.run-item').forEach(el => el.classList.toggle('live', Number(el.dataset.r) === i));
  term.innerHTML = '';
  for (const line of RUNS[i].out) {
    if (token !== runToken) return;
    term.insertAdjacentHTML('beforeend', `<div>${line}</div>`);
    await sleep(380);
  }
}

/* ---------------- Per-turn usage ---------------- */
const TURNS = [[18, 52, 9, '41.2k'], [12, 66, 7, '58.9k'], [26, 41, 14, '37.5k'], [9, 74, 5, '64.1k'], [15, 60, 11, '52.3k']];
function renderTurns() {
  $('#turns').innerHTML = TURNS.map((t, i) => `<div class="turn"><span>#${i + 1}</span><div class="stack"><i class="in" data-w="${t[0]}"></i><i class="cache" data-w="${t[1]}"></i><i class="out" data-w="${t[2]}"></i></div><b>${t[3]}</b></div>`).join('');
}
const fillTurns = () => document.querySelectorAll('#turns .stack i').forEach(i => { i.style.width = `${i.dataset.w}%`; });

/* ---------------- Motion helpers ---------------- */
const io = new IntersectionObserver(entries => {
  for (const e of entries) {
    if (!e.isIntersecting) continue;
    e.target.classList.add('in');
    io.unobserve(e.target);
    if (e.target.id === 'quota-grid') animateRings();
    if (e.target.id === 'turns') fillTurns();
  }
}, { threshold: .18, rootMargin: '0px 0px -40px 0px' });
function observe(nodes) { nodes.forEach(n => io.observe(n)); }
function spotlight(el) {
  el.addEventListener('pointermove', e => {
    const r = el.getBoundingClientRect();
    el.style.setProperty('--mx', `${e.clientX - r.left}px`); el.style.setProperty('--my', `${e.clientY - r.top}px`);
  });
}

function buildAgentGrid() {
  $('#agent-grid').innerHTML = AGENTS.map(([name, , url]) =>
    `<a href="${url}" target="_blank" rel="noopener noreferrer">${logo(name)}<span>${name}</span></a>`
  ).join('');
}

// The example is local. Its steps never contact an agent or run a command.
function setupWorkflow() {
  const demo = $('.example');
  const steps = demo.querySelectorAll('[data-phase]');
  const captions = demo.querySelectorAll('[role="status"] p');
  const toggle = $('#toggle-demo');
  const controls = demo.querySelector('.playback');
  const pipes = demo.querySelectorAll('.pipe');
  let phase = captions.length - 1;
  let timer;

  function show(index) {
    phase = index;
    captions.forEach((item, i) => { item.hidden = i !== phase; });
    steps.forEach(step => {
      const n = Number(step.dataset.phase);
      step.setAttribute('aria-pressed', String(phase === n));
      step.dataset.state = phase < n ? 'pending' : phase === n && n < captions.length - 1 ? 'active' : 'done';
    });
    pipes.forEach((pipe, i) => pipe.classList.toggle('sent', i < phase));
  }
  function revealStep() {
    const row = steps[phase].getBoundingClientRect();
    const top = controls.getBoundingClientRect().bottom + 12;
    const offset = row.top < top ? row.top - top : Math.max(0, row.bottom - innerHeight + 24);
    if (offset) window.scrollBy({ top: offset, behavior: reduced ? 'instant' : 'smooth' });
  }
  function pause() {
    clearInterval(timer);
    timer = null;
    demo.classList.remove('playing');
  }
  function play(fromHero = false) {
    if (timer) pause();
    if (phase === captions.length - 1) show(0);
    // The hero link is already navigating to the section.
    if (!fromHero) revealStep();
    demo.classList.add('playing');
    timer = setInterval(() => {
      const current = steps[phase].getBoundingClientRect();
      if (document.hidden || current.bottom <= controls.getBoundingClientRect().bottom || current.top >= innerHeight) {
        pause();
        return;
      }
      show(phase + 1);
      revealStep();
      if (phase === captions.length - 1) pause();
    }, 6200);
  }
  steps.forEach(step => step.addEventListener('click', () => {
    pause();
    show(Number(step.dataset.phase));
  }));
  toggle.addEventListener('click', () => timer ? pause() : play());
  $('#watch').addEventListener('click', () => {
    pause();
    show(0);
    if (!reduced) play(true);
  });
  show(phase);
}

// Keep section URLs shareable, including links from previous versions of the site.
function setupExplorer() {
  const root = $('#explore');
  const links = root.querySelectorAll('.explorer a');
  function select(hash) {
    links.forEach(link => {
      const current = link.hash === hash;
      link.setAttribute('aria-current', current ? 'location' : 'false');
      $(link.hash).hidden = !current;
    });
  }
  function restore() {
    const match = Array.from(links).find(link => link.hash === location.hash);
    if (match) {
      select(match.hash);
      root.scrollIntoView({ behavior: 'instant' });
    }
  }
  select(links[0].hash);
  restore();
  addEventListener('hashchange', restore);
  const shortcuts = document.querySelectorAll('.capability');
  [...links, ...shortcuts].forEach(link => link.addEventListener('click', event => {
    if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
    event.preventDefault();
    if (location.hash !== link.hash) history.pushState(null, '', link.hash);
    restore();
  }));
}

/* ---------------- Boot ---------------- */
buildAgentGrid(); renderFiles(); renderTurns();
setupWorkflow(); setupExplorer();
document.querySelectorAll('[data-i18n],[data-i18n-html]').forEach(el => EN.set(el.dataset.i18n || el.dataset.i18nHtml, el.innerHTML));
let saved = null;
try { saved = localStorage.getItem('dogcodes.site.lang'); } catch { /* optional */ }
if (saved === 'zh') saved = 'zh-CN';
await applyLanguage(saved || detectLanguage());

observe(document.querySelectorAll('.reveal'));
observe([$('#fork-card'), $('#quota-grid'), $('#turns')]);
document.querySelectorAll('.spot').forEach(spotlight);

const nav = $('#nav');
const syncNav = () => nav.classList.toggle('scrolled', scrollY > 20);
addEventListener('scroll', syncNav, { passive: true });
syncNav(); // a restored scroll position must not leave the nav transparent
// Language menu: a button that opens a list of every supported language.
const langBtn = $('#lang-btn'), langList = $('#lang-list');
langList.innerHTML = LANGS.map(([code, name]) => `<li><button type="button" role="menuitemradio" data-lang="${code}" aria-checked="false" lang="${code}">${name}</button></li>`).join('');
langList.querySelector(`[data-lang="${lang}"]`)?.setAttribute('aria-checked', 'true');
const setMenu = open => { langList.hidden = !open; langBtn.setAttribute('aria-expanded', String(open)); };
langBtn.addEventListener('click', e => { e.stopPropagation(); setMenu(langList.hidden); });
langList.addEventListener('click', e => { const b = e.target.closest('button'); if (b) { setMenu(false); applyLanguage(b.dataset.lang); } });
document.addEventListener('click', () => setMenu(false));
document.addEventListener('keydown', e => { if (e.key === 'Escape') { setMenu(false); langBtn.focus(); } });
$('#handoff-switch').addEventListener('click', e => { const b = e.target.closest('button'); if (b) { pausedUntil = Date.now() + 12000; handOff(b.dataset.a); } });
$('#quota-grid').addEventListener('click', e => {
  const b = e.target.closest('[data-up]'); if (!b || b.classList.contains('done')) return;
  const q = QUOTA[b.dataset.up]; b.textContent = '…';
  setTimeout(() => { q.v = q.nv; b.classList.add('done'); b.textContent = `✓ ${D().upgraded}`; b.closest('.head').querySelector('small').textContent = `v${q.v}`; }, 900);
});
$('#review').addEventListener('change', countFindings);
$('#start-fix').addEventListener('click', startFix);
$('#git-files').addEventListener('click', e => { const f = e.target.closest('.file'); if (f) { FILES[f.dataset.f][4] = !FILES[f.dataset.f][4]; f.classList.toggle('staged'); } });
$('#gen-msg').addEventListener('click', generateCommit);
$('#msg-lang').addEventListener('click', e => {
  const b = e.target.closest('button'); if (!b) return;
  setCommitLanguage(b.dataset.l);
  generateCommit();
});
$('#run-list').addEventListener('click', e => { const it = e.target.closest('.run-item'); if (it) runEntry(Number(it.dataset.r)); });
$('#copy-cmd').addEventListener('click', async e => {
  try { await navigator.clipboard.writeText('pnpm install && pnpm desktop:dev'); e.target.textContent = '✓'; } catch { e.target.textContent = '⌘C'; }
});

loadClientDownloads();

if (!reduced) autoHandoff();
// Show the run demo working without a click.
new IntersectionObserver((es, o) => { if (es[0].isIntersecting) { runEntry(0); o.disconnect(); } }, { threshold: .4 }).observe($('#run-list'));
new IntersectionObserver((es, o) => { if (es[0].isIntersecting) { generateCommit(); o.disconnect(); } }, { threshold: .5 }).observe($('#commit-box'));
