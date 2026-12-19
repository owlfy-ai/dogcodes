import assert from 'node:assert/strict';
import test from 'node:test';
import { measure, quality } from './quality.mjs';

const nodes = ['implement', 'test', 'review'].map((kind) => ({
  kind,
  id: kind,
  executor: { providerId: kind === 'test' ? 'b' : 'a' },
}));
const plan = { projectId: 'p', nodes, delivery: { base: 'a' } };
const reply = { dispatch: { id: 'w', plan } };
const attempt = (taskId) => [{ taskId, phase: { state: 'succeeded' } }];
const run = {
  id: 'w',
  plan,
  status: 'completed',
  desk: { approved: 'b' },
  attempts: Object.fromEntries(nodes.map((n) => [n.id, attempt(n.id)])),
  delivery: {
    ready: true,
    head: 'b',
    round: 2,
    checks: ['node', 'acceptance'].map((check) => ({ round: 2, head: 'b', check, exit: 0 })),
  },
};
const result = { passed: true, interventions: 0 };
test('planning repair and missing evidence stay in denominator', () => {
  assert.equal(measure(result, { ...reply, formatIssues: ['invalid_json'] }, run).first, false);
  assert.equal(measure(result, { ...reply, correctionReason: 'graph' }, run).first, false);
  assert.equal(measure({}, null, null).first, false);
  const single = { ...plan, nodes: nodes.map((n) => ({ ...n, executor: { providerId: 'a' } })) };
  assert.equal(measure(result, { dispatch: { id: 'w', plan: single } }, run).first, false);
  for (const stale of [
    null,
    { ...run, id: 'other' },
    { ...run, desk: { approved: 'a' } },
    { ...run, delivery: { ...run.delivery, round: 3 } },
    { ...run, attempts: {} },
  ]) {
    assert.ok(measure(result, reply, stale).inconsistent);
  }
  assert.ok(
    measure(result, reply, { ...run, attempts: { ...run.attempts, test: attempt('review') } }).duplicate
  );
});
test('no green result on insufficient, repeated or incomplete samples', () => {
  const rows = Array.from({ length: 20 }, (_, id) => ({ ...measure(result, reply, run), id: String(id) }));
  assert.equal(quality(rows.slice(1)).status, 'insufficient');
  assert.equal(quality(rows.concat(rows)).status, 'failed');
  assert.equal(quality([...rows, { interventions: 2 }]).status, 'failed');
  assert.equal(quality([...rows, {}]).status, 'insufficient');
  rows[0].first = false;
  for (const row of rows.slice(0, 3)) row.completed = false;
  assert.equal(quality(rows).status, 'passed');
  rows[3].completed = false;
  assert.equal(quality(rows).status, 'failed');
});
