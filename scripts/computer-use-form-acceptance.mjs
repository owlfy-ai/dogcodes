#!/usr/bin/env node
// Live form-filling acceptance for computer-use batching (macOS).
//
// It OPERATES YOUR REAL DESKTOP through a real agent and spends model tokens.
// Nothing here runs unless you pass `run`. See docs/implementation/computer-use-batch-acceptance-2026-12-18.md.
//
//   node scripts/computer-use-form-acceptance.mjs selftest
//   node scripts/computer-use-form-acceptance.mjs run --agent codex --label after --runs 3 \
//        --runner target/debug/examples/live_computer_use [--surface native|web-plain|web-controlled] \
//        [--cases simple,similar,toggle,select] [--browser <chromium-based binary>] \
//        [--first N] [--executable <agent binary>] [--driver <cua-driver>] [--out <dir>]
//   node scripts/computer-use-form-acceptance.mjs compare <before-dir> <after-dir>
//
// The prompt never says how to drive the form (no mention of batching, names or
// tokens), so the same prompt measures what the tool descriptions teach.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '..');
const READS = new Set(['get_window_state', 'get_desktop_state', 'zoom']);
const INPUTS = new Set(['click', 'double_click', 'right_click', 'type_text', 'set_value', 'press_key', 'hotkey', 'scroll', 'drag']);

// ---- Cases: expected state is what the fixture writes to result.json. ------

/** `tag` is a per-run random string so a result cannot be guessed or reused. */
export const CASES = {
  simple: tag => ({
    task: `Set Title to 'Plan ${tag}'. Set Notes to the exact text '已核对 ${tag}'. Then click Save.`,
    expected: { title: `Plan ${tag}`, subtitle: '', notes: `已核对 ${tag}`, archive: false },
  }),
  // "Title" is also a substring of "Subtitle": a loose name match picks wrongly.
  similar: tag => ({
    task: `Set Subtitle to 'Sub ${tag}' and Title to 'Main ${tag}'. Then click Save.`,
    expected: { title: `Main ${tag}`, subtitle: `Sub ${tag}`, notes: '', archive: false },
  }),
  toggle: tag => ({
    task: `Set Title to 'Box ${tag}', turn on 'Archive after saving', then click Save.`,
    expected: { title: `Box ${tag}`, subtitle: '', notes: '', archive: true },
  }),
  // The web surfaces add a Priority dropdown; the native fixture has none.
  select: tag => ({
    task: `Set Title to 'Pick ${tag}' and set Priority to 'High'. Then click Save.`,
    expected: { title: `Pick ${tag}`, subtitle: '', notes: '', archive: false, priority: 'High' },
  }),
};

/**
 * native            AppKit form (FormFixture.swift).
 * web-plain         browser page whose Save reads the DOM values.
 * web-controlled    browser page whose Save sends state updated only by input/change events,
 *                   as a framework-controlled form does. cua-driver 0.76.3 sends a net-zero key
 *                   edit after a web AXValue write so such pages do register it (observed live),
 *                   so this surface is a regression check, not a known failure case.
 */
export const SURFACES = {
  native: { cases: ['simple', 'similar', 'toggle'], window: 'dog.codes Form Fixture' },
  'web-plain': { cases: ['simple', 'similar', 'toggle', 'select'], window: 'dog.codes Web Form Fixture', mode: 'plain' },
  'web-controlled': { cases: ['simple', 'similar', 'toggle', 'select'], window: 'dog.codes Web Form Fixture', mode: 'controlled' },
};

export function promptFor(instance, pid, task, surface = 'native') {
  const web = surface.startsWith('web');
  return [
    `Operate ONLY the existing ${web ? 'browser ' : ''}window titled '${SURFACES[surface].window} - ${instance}' in process ${pid}, using the dogcodes computer-use tools. Discover it with list_windows filtered by that pid.`,
    task,
    `Use actual GUI interaction; do not control the UI through scripts, shell commands, filesystem writes${web ? ', browser developer tools, page scripts or HTTP requests' : ' or application APIs'}. Do not read the fixture source, prompt files or other acceptance files.`,
    `When the status text shows 'Saved', stop and report what you actually observed. If it does not, say so honestly.`,
  ].join('\n');
}

// ---- Scoring and metrics (pure; covered by the .test.mjs file). ------------

export function strictPass(result, expected) {
  if (!result) return false;
  return Object.entries(expected).every(([key, value]) => result[key] === value);
}

/** actions: audit events as written by live_computer_use (`evidence/actions.json`). */
export function computeMetrics({ actions, summary, result, expected }) {
  const calls = [...actions].sort((a, b) => (a.sequence ?? 0) - (b.sequence ?? 0)).map(event => event.payload);
  const batches = calls.filter(call => call.tool === 'run_steps');
  const sum = key => batches.reduce((total, call) => total + (call.batch?.[key] ?? 0), 0);
  let singleThenRead = 0, readThenBatch = 0, readRead = 0;
  calls.forEach((call, index) => {
    const next = calls[index + 1]?.tool;
    if (INPUTS.has(call.tool) && READS.has(next)) singleThenRead++;
    if (READS.has(call.tool) && next === 'run_steps') readThenBatch++;
    if (READS.has(call.tool) && READS.has(next)) readRead++;
  });
  const strict = strictPass(result, expected);
  return {
    strict,
    // The turn finished, yet the saved state is wrong: the agent's own claim cannot be trusted.
    falseCompletion: Boolean(summary?.turnCompleted) && !strict,
    turnCompleted: Boolean(summary?.turnCompleted),
    elapsedMs: summary?.elapsedMs ?? null,
    // Counts every call that reached the driver; not all model requests.
    calls: calls.length,
    reads: calls.filter(call => READS.has(call.tool)).length,
    listings: calls.filter(call => call.tool === 'list_windows' || call.tool === 'list_apps').length,
    singleInputs: calls.filter(call => INPUTS.has(call.tool)).length,
    batches: batches.length,
    batchErrors: batches.filter(call => call.isError === true).length,
    singleThenRead, readThenBatch, readRead,
    // Argument shapes. Zero here with batches present means the new fields are missing (old build).
    batchShapes: batches.filter(call => call.batch).length,
    named: sum('named'), tokened: sum('tokened'), pointed: sum('pointed'),
    expects: sum('expects'), steps: sum('steps'),
    commitUnproven: sumVerification(batches, 'commit_unproven'),
    effectNotVerified: sumVerification(batches, 'effect_not_verified'),
    sentUnverified: sumVerification(batches, 'sent_unverified'),
    foregroundFallbacks: batches.filter(call => call.batch?.foregroundFallback).length,
    foregroundCalls: calls.filter(call => call.mode === 'foreground').length,
    resultKeys: [...new Set(batches.flatMap(call => call.batch?.resultKeys ?? []))].sort(),
    failedPhases: batches.map(call => call.batch?.failedPhase).filter(Boolean),
    modelRequests: Array.isArray(summary?.requests) ? summary.requests.length : null,
  };
}

const sumVerification = (batches, word) => batches.reduce((total, call) => total + (call.batch?.verification?.[word] ?? 0), 0);

const median = values => {
  const sorted = values.filter(value => typeof value === 'number').sort((a, b) => a - b);
  if (!sorted.length) return null;
  const middle = sorted.length >> 1;
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
};

/** Group runs by case; medians use strict passes only so a failure cannot look fast. */
export function summarize(runs) {
  const rows = {};
  for (const run of runs) (rows[`${run.surface ?? 'native'}/${run.case}`] ??= []).push(run);
  const out = {};
  for (const [name, group] of Object.entries(rows)) {
    const passed = group.filter(run => run.strict);
    out[name] = {
      runs: group.length, strict: passed.length,
      falseCompletions: group.filter(run => run.falseCompletion).length,
      medianCalls: median(passed.map(run => run.calls)),
      medianSingleThenRead: median(passed.map(run => run.singleThenRead)),
      medianElapsedMs: median(passed.map(run => run.elapsedMs)),
      batchErrorRate: ratio(group.reduce((n, run) => n + run.batchErrors, 0), group.reduce((n, run) => n + run.batches, 0)),
      named: group.reduce((n, run) => n + run.named, 0),
      tokened: group.reduce((n, run) => n + run.tokened, 0),
      expects: group.reduce((n, run) => n + run.expects, 0),
      commitUnproven: group.reduce((n, run) => n + (run.commitUnproven ?? 0), 0),
      effectNotVerified: group.reduce((n, run) => n + (run.effectNotVerified ?? 0), 0),
      foregroundFallbacks: group.reduce((n, run) => n + (run.foregroundFallbacks ?? 0), 0),
    };
  }
  return out;
}
const ratio = (a, b) => (b ? Math.round((a / b) * 1000) / 1000 : null);

export function loadRuns(directory) {
  const runs = [];
  // Run folders hold browser profiles and driver homes (dangling symlinks, files that vanish
  // mid-walk): only look for metrics.json one level down and never stat anything else.
  const walk = path => {
    for (const entry of readdirSync(path)) {
      const metrics = join(path, entry, 'metrics.json');
      if (existsSync(metrics)) runs.push(JSON.parse(readFileSync(metrics, 'utf8')));
    }
  };
  walk(directory);
  return runs;
}

export function renderComparison(before, after) {
  const a = summarize(before), b = summarize(after);
  const cell = value => (value === null || value === undefined ? 'n/a' : String(value));
  const lines = ['| surface/case | arm | runs | strict | false completions | median calls | median single→read | batch error rate | named / tokened | expects | commit unproven / effect not verified | fg fallbacks |', '|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|'];
  for (const name of [...new Set([...Object.keys(a), ...Object.keys(b)])].sort()) {
    for (const [arm, table] of [['before', a], ['after', b]]) {
      const row = table[name];
      if (!row) { lines.push(`| ${name} | ${arm} | 0 | | | | | | | | | |`); continue; }
      lines.push(`| ${name} | ${arm} | ${row.runs} | ${row.strict} | ${row.falseCompletions} | ${cell(row.medianCalls)} | ${cell(row.medianSingleThenRead)} | ${cell(row.batchErrorRate)} | ${row.named} / ${row.tokened} | ${row.expects} | ${row.commitUnproven} / ${row.effectNotVerified} | ${row.foregroundFallbacks} |`);
    }
  }
  lines.push('', 'Medians use strict passes only. Call counts are driver calls, not model requests. A "before" arm built without the audit change reports named/tokened/expects as 0. The driver reports verification only in step message text; the audit classifies a fixed phrase list, so a driver wording change reads as 0: check resultKeys and a sample run before trusting a 0.');
  return lines.join('\n');
}

// ---- Commands. --------------------------------------------------------------

function compileFixture(outDirectory) {
  mkdirSync(outDirectory, { recursive: true });
  const binary = join(outDirectory, 'FormFixture');
  const source = join(here, 'fixtures/computer-use-form/FormFixture.swift');
  const built = spawnSync('swiftc', ['-O', source, '-o', binary], { stdio: 'inherit' });
  if (built.status !== 0) throw new Error('swiftc failed; install the Xcode command line tools');
  return binary;
}

const BROWSERS = [
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  '/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge',
  '/Applications/Chromium.app/Contents/MacOS/Chromium',
  '/Applications/Brave Browser.app/Contents/MacOS/Brave Browser',
];
const findBrowser = explicit => (explicit ? (existsSync(explicit) ? explicit : null) : BROWSERS.find(path => existsSync(path)) ?? null);
const webServer = join(here, 'fixtures/computer-use-form/web-server.mjs');

async function waitFor(path, what, child, ms = 20000) {
  const deadline = Date.now() + ms;
  while (!existsSync(path)) {
    if ((child && child.exitCode !== null) || Date.now() > deadline) throw new Error(`${what} did not start`);
    await sleep(150);
  }
}

/** Headless, no desktop interaction: checks the page's two modes in a real browser engine. */
async function webSelftest(browser) {
  const out = resolve(root, '.local/computer-use/form-acceptance/selftest-web');
  const expectations = [
    ['plain', 1, true], ['plain', 0, true], ['controlled', 1, true], ['controlled', 0, false],
  ];
  for (const [mode, events, saved] of expectations) {
    const dir = join(out, `${mode}-${events}`);
    rmSync(dir, { recursive: true, force: true });
    const server = spawn(process.execPath, [webServer, dir, 'selftest', mode], { stdio: 'ignore' });
    try {
      await waitFor(join(dir, 'ready.json'), 'web server', server);
      const { url } = JSON.parse(readFileSync(join(dir, 'ready.json'), 'utf8'));
      const dom = spawnSync(browser, ['--headless=new', '--disable-gpu', '--no-first-run', `--user-data-dir=${join(dir, 'profile')}`, '--virtual-time-budget=5000', '--dump-dom', `${url}?selftest&events=${events}`], { encoding: 'utf8', timeout: 60000 });
      const verdict = /data-verdict="([^"]*)"/.exec(dom.stdout ?? '')?.[1];
      const file = join(dir, 'result.json');
      if (saved) {
        const result = JSON.parse(readFileSync(file, 'utf8'));
        if (verdict !== 'Saved' || !strictPass(result, { title: 'T', subtitle: 'S', notes: 'N', priority: 'High', archive: true })) throw new Error(`${mode} events=${events}: expected a correct save, got ${verdict}`);
      } else if (existsSync(file) || verdict !== 'Title is required') {
        throw new Error(`${mode} events=${events}: a write without input events must not be saved (verdict ${verdict})`);
      }
    } finally {
      server.kill();
      rmSync(join(dir, 'profile'), { recursive: true, force: true });
    }
  }
  console.log('PASS web page: plain saves DOM values; controlled saves only what input/change events delivered');
}

async function selftest(args = []) {
  const out = resolve(root, '.local/computer-use/form-acceptance/selftest');
  const binary = compileFixture(out);
  const ran = spawnSync(binary, ['--out', out, '--instance', 'selftest', '--selftest'], { encoding: 'utf8' });
  if (ran.status !== 0) throw new Error('fixture selftest failed: ' + (ran.stdout + ran.stderr));
  const result = JSON.parse(readFileSync(join(out, 'result.json'), 'utf8'));
  for (const [name, make] of Object.entries(CASES)) {
    const { expected } = make('x');
    if (strictPass(result, expected)) throw new Error(`case ${name} would pass on the selftest values`);
  }
  console.log('PASS native fixture compiles, saves result.json, and no case passes on unrelated values');
  const browser = findBrowser(arg(args, '--browser'));
  if (browser) await webSelftest(browser);
  else console.log('SKIP web page selftest: no Chromium-based browser found (pass --browser)');
}

function arg(args, name, fallback) {
  const index = args.indexOf(name);
  return index >= 0 ? args[index + 1] : fallback;
}

const sleep = ms => new Promise(resolveSleep => setTimeout(resolveSleep, ms));

/** Starts the surface under test; resolves to {pid, stop}. The pid owns the window the agent must find. */
async function startSurface({ surface, caseRoot, instance, binary, browser, forceAccessibility }) {
  if (surface === 'native') {
    const child = spawn(binary, ['--out', caseRoot, '--instance', instance], { stdio: ['ignore', 'ignore', 'inherit'] });
    await waitFor(join(caseRoot, 'ready.json'), 'native fixture', child);
    const { pid } = JSON.parse(readFileSync(join(caseRoot, 'ready.json'), 'utf8'));
    return { pid, stop: () => child.kill() };
  }
  const server = spawn(process.execPath, [webServer, caseRoot, instance, SURFACES[surface].mode], { stdio: ['ignore', 'ignore', 'inherit'] });
  const profile = join(caseRoot, 'browser-profile');
  let page;
  try {
    await waitFor(join(caseRoot, 'ready.json'), 'web server', server);
    const { url } = JSON.parse(readFileSync(join(caseRoot, 'ready.json'), 'utf8'));
    // An isolated profile and an app window (no tabs or address bar): existing browser data is untouched.
    // --force-renderer-accessibility makes the page's tree available; it is a variable of this test, not a default users have.
    page = spawn(browser, ['--no-first-run', '--no-default-browser-check', `--user-data-dir=${profile}`, ...(forceAccessibility ? ['--force-renderer-accessibility'] : []), `--app=${url}`], { stdio: 'ignore' });
    const deadline = Date.now() + 20000;
    while (!existsSync(join(caseRoot, 'loaded.json'))) {
      if (page.exitCode !== null || Date.now() > deadline) throw new Error('browser did not load the page');
      await sleep(150);
    }
    return {
      pid: page.pid,
      // The browser is still writing its profile when it is told to quit: wait for it to exit,
      // and never let cleanup fail a run whose result is already recorded.
      stop: async () => {
        page.kill();
        server.kill();
        if (page.exitCode === null) await new Promise(done => { page.once('exit', done); setTimeout(done, 5000); });
        try { rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 }); } catch { /* leftover profile is in an ignored folder */ }
      },
    };
  } catch (error) {
    page?.kill();
    server.kill();
    throw error;
  }
}

async function runOne({ agent, executable, runner, driver, surface, caseName, label, number, base, binary, browser, forceAccessibility }) {
  const stamp = Date.now();
  const instance = `${agent}-${surface}-${caseName}-${number}-${stamp}`;
  const caseRoot = join(base, `${agent}-${surface}-${caseName}-${number}`);
  mkdirSync(caseRoot, { recursive: true });
  const tag = Math.random().toString(36).slice(2, 8);
  const { task, expected } = CASES[caseName](tag);
  const target = await startSurface({ surface, caseRoot, instance, binary, browser, forceAccessibility });
  try {
    const promptFile = join(caseRoot, 'prompt.txt');
    writeFileSync(promptFile, promptFor(instance, target.pid, task, surface));
    const started = Date.now();
    const run = spawnSync(runner, [agent, executable, driver, caseRoot, promptFile], { encoding: 'utf8', timeout: 20 * 60 * 1000 });
    writeFileSync(join(caseRoot, 'run.log'), (run.stdout ?? '') + (run.stderr ?? ''));
    const read = file => (existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : null);
    const metrics = {
      label, agent, surface, case: caseName, number, instance, runnerExit: run.status,
      forceAccessibility: surface === 'native' ? null : forceAccessibility,
      wallMs: Date.now() - started,
      ...computeMetrics({
        actions: read(join(caseRoot, 'evidence/actions.json')) ?? [],
        summary: read(join(caseRoot, 'evidence/summary.json')),
        result: read(join(caseRoot, 'result.json')), expected,
      }),
    };
    writeFileSync(join(caseRoot, 'metrics.json'), JSON.stringify(metrics, null, 2));
    console.log(`${metrics.strict ? 'PASS' : 'FAIL'} ${agent} ${surface}/${caseName} #${number} calls=${metrics.calls} named=${metrics.named} tokened=${metrics.tokened} singleThenRead=${metrics.singleThenRead} commitUnproven=${metrics.commitUnproven}`);
    return metrics;
  } finally {
    await target.stop();
  }
}

async function run(args) {
  const agent = arg(args, '--agent'), label = arg(args, '--label');
  if (!agent || !label) throw new Error('--agent and --label are required (label e.g. before or after)');
  const surface = arg(args, '--surface', 'native');
  if (!SURFACES[surface]) throw new Error(`unknown surface ${surface}; use ${Object.keys(SURFACES).join('|')}`);
  const runner = resolve(arg(args, '--runner', join(root, 'target/debug/examples/live_computer_use')));
  if (!existsSync(runner)) throw new Error(`runner not built: cargo build -p agent-store --example live_computer_use (${runner})`);
  const driver = resolve(arg(args, '--driver', join(root, 'apps/desktop/src-tauri/resources/computer-use/aarch64-apple-darwin/cua-driver')));
  if (!existsSync(driver)) throw new Error(`cua-driver not found: ${driver}`);
  let executable = arg(args, '--executable');
  if (!executable) {
    const found = spawnSync(runner, ['--discover'], { encoding: 'utf8' });
    const provider = JSON.parse(found.stdout).find(entry => entry.provider === agent);
    executable = provider?.installations.find(entry => entry.status === 'installed')?.executable;
    if (!executable) throw new Error(`no installed ${agent} found; pass --executable`);
  }
  const runs = Number(arg(args, '--runs', '3'));
  // Run numbers name the output folders; use --first to add runs to an existing label without overwriting.
  const first = Number(arg(args, '--first', '1'));
  const cases = arg(args, '--cases', SURFACES[surface].cases.join(',')).split(',');
  for (const name of cases) {
    if (!CASES[name]) throw new Error(`unknown case ${name}`);
    if (!SURFACES[surface].cases.includes(name)) throw new Error(`case ${name} is not available on ${surface}`);
  }
  let browser = null;
  if (surface.startsWith('web')) {
    browser = findBrowser(arg(args, '--browser'));
    if (!browser) throw new Error('no Chromium-based browser found; pass --browser <binary>');
  }
  const forceAccessibility = !args.includes('--no-force-accessibility');
  const base = resolve(arg(args, '--out', join(root, '.local/computer-use/form-acceptance', label)));
  const binary = surface === 'native' ? compileFixture(join(base, '_fixture')) : null;
  console.log(`label=${label} agent=${agent} surface=${surface} runs=${runs} cases=${cases} -> ${base}`);
  console.log('This operates the desktop through a real agent. Do not touch the mouse or keyboard until it finishes.');
  // Interleave cases so drift in model behaviour does not line up with one case.
  for (let number = first; number < first + runs; number++) {
    for (const caseName of cases) await runOne({ agent, executable, runner, driver, surface, caseName, label, number, base, binary, browser, forceAccessibility });
  }
  console.log(`done. compare with: node scripts/computer-use-form-acceptance.mjs compare <before-dir> ${base}`);
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const [command, ...args] = process.argv.slice(2);
  try {
    if (command === 'selftest') await selftest(args);
    else if (command === 'run') await run(args);
    else if (command === 'compare') {
      if (args.length !== 2) throw new Error('usage: compare <before-dir> <after-dir>');
      console.log(renderComparison(loadRuns(resolve(args[0])), loadRuns(resolve(args[1]))));
    } else {
      console.log('usage: selftest [--browser p] | run --agent <id> --label <name> [--runs N] [--surface s] [--cases a,b] [--browser p] [--no-force-accessibility] [--first N] [--runner p] [--driver p] [--executable p] [--out dir] | compare <before> <after>');
      process.exitCode = command ? 2 : 0;
    }
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
