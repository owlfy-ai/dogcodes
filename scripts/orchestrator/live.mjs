// P40 uses paid model calls. Keep the offline replay and normal test scripts independent.
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

process.chdir(fileURLToPath(new URL('../..', import.meta.url)));
const cases = new Map([
  ['routing', ['live_autonomous_goal', '--routing']],
  ['center', ['live_autonomous_goal', '--center']],
  ['conflict', ['live_conflict']],
  ['continuity', ['live_continuity']],
  ['worker', ['live_p40', 'worker']],
  ['lead', ['live_p40', 'lead']],
  ['concurrent', ['live_p40', 'concurrent']],
  ['development', ['live_autonomous_goal']],
  ['review', ['live_project_acceptance', '--review']],
  ['linked', ['live_p40', 'linked']],
]);
const [flag, only, ...extra] = process.argv.slice(2);
if (flag !== '--run' || extra.length || (only !== undefined && !cases.has(only))) {
  console.error(
    'Usage: node scripts/orchestrator/live.mjs --run [' + [...cases.keys()].join('|') + ']'
  );
  console.error(
    'Uses real Codex and Claude Code quota. The review case requires DOGCODES_TEST_CEF_PROFILES.'
  );
  process.exit(2);
}
const env = { ...process.env, RUST_MIN_STACK: process.env.RUST_MIN_STACK || '16777216' };
if (
  (!only || only === 'review') &&
  (!env.DOGCODES_TEST_CEF_PROFILES ||
    !existsSync(join(env.DOGCODES_TEST_CEF_PROFILES, 'runtime', 'native.json')))
) {
  throw new Error('Set DOGCODES_TEST_CEF_PROFILES to the installed Browser Use browser-profiles directory.');
}
const directory = 'target/orchestrator';
mkdirSync(directory, { recursive: true });
const output = join(directory, 'p40-' + Date.now() + '.json');
const results = [];
for (const [name, [example, ...args]] of cases) {
  if (only ? only !== name : ['routing', 'center', 'conflict', 'continuity', 'worker', 'lead'].includes(name)) continue;
  console.log('Running orchestrator', name);
  const start = Date.now();
  const record = { name, passed: false, startedAt: start, evidence: null };
  results.push(record);
  const save = () => writeFileSync(output, JSON.stringify(results, null, 2) + '\n', { mode: 0o600 });
  save();
  const child = spawn(
    'cargo',
    [
      'run',
      '--locked',
      '--target-dir',
      directory,
      '-p',
      'agent-store',
      '--example',
      example,
      '--',
      '--run',
      ...args,
    ],
    { env, stdio: ['ignore', 'pipe', 'inherit'] }
  );
  let stdout = '';
  child.stdout.setEncoding('utf8');
  child.stdout.on('data', (chunk) => {
    stdout += chunk;
    if (!record.evidence) {
      const path = stdout.match(/^(?:workflow \S+ )?evidence (.+?)(?: source [0-9a-f]+)?\r?\n/m)?.[1];
      if (path) {
        record.evidence = path;
        save();
      }
    }
    process.stdout.write(chunk);
  });
  const status = await new Promise((resolve, reject) => {
    child.once('error', reject);
    child.once('close', resolve);
  });
  const passed = status === 0 && /^PASS(?: |$)/m.test(stdout);
  Object.assign(record, {
    passed,
    elapsedMs: Date.now() - start,
    evidence: stdout.match(/^(?:workflow \S+ )?evidence (.+?)(?: source [0-9a-f]+)?$/m)?.[1] ?? null,
    // Harness never asks a human after the initial confirmation. An unhandled prompt ends the run.
    interventions: (stdout.match(/allowed=false/g) ?? []).length +
      Number(/^v\d+ NeedsAttention /m.test(stdout)),
  });
  save();
  console.log(output);
  if (!passed) {
    process.exitCode = 1;
    break;
  }
}
