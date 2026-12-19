// Repeat offline driver runs, recording incomplete rounds even on interruption.
import { spawnSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';

process.chdir(fileURLToPath(new URL('../..', import.meta.url)));
const count = Number(process.argv[2] ?? 3);
assert(Number.isInteger(count) && count > 0 && count <= 500, 'Expected 1–500 rounds');
const started = Date.now();
const directory = 'target/orchestrator';
mkdirSync(directory, { recursive: true });
const path = directory + '/soak-' + started + '.json';
const report = { count, platform: process.platform, arch: process.arch, started, passed: false, rounds: [] };
function save() {
  writeFileSync(path, JSON.stringify(report, null, 2) + '\n', { mode: 0o600 });
}
console.log(path);
for (let i = 0; i < count; ++i) {
  const row = { started: Date.now(), passed: false };
  report.rounds.push(row);
  save();
  const { stdout, stderr, status, error } = spawnSync(process.execPath, ['scripts/orchestrator/replay.mjs'], {
    encoding: 'utf8',
    timeout: 30 * 60_000,
  });
  if (error || status !== 0) throw error ?? new Error(stderr.slice(-4000));
  row.file = stdout.match(/^target\/orchestrator\/replay-\d+\.json/m)?.[0];
  assert(row.file);
  const data = JSON.parse(readFileSync(row.file));
  if (i === 0) report.head = data.head;
  assert.equal(data.head, report.head);
  row.elapsedMs = Date.now() - row.started;
  row.passed = true;
  console.log(i + 1, row.file, data.tests);
  save();
}
report.passed = true;
report.elapsedMs = Date.now() - started;
save();
