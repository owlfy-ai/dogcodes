import test from 'node:test';
import assert from 'node:assert/strict';
import { CASES, SURFACES, computeMetrics, promptFor, renderComparison, strictPass, summarize } from './computer-use-form-acceptance.mjs';

const event = (sequence, tool, extra = {}) => ({ sequence, payload: { tool, ...extra } });

test('every case expects a distinct, tag-specific final state', () => {
  const states = Object.values(CASES).map(make => JSON.stringify(make('abc').expected));
  assert.equal(new Set(states).size, states.length);
  for (const make of Object.values(CASES)) assert.notDeepEqual(make('abc').expected, make('xyz').expected);
});

test('the prompt never teaches a technique, on any surface', () => {
  for (const surface of Object.keys(SURFACES)) {
    for (const make of Object.values(CASES)) {
      const text = promptFor('inst', 1, make('t').task, surface).toLowerCase();
      for (const word of ['run_steps', 'batch', 'element_token', 'expect', 'role', 'by name', 'set_value', 'input event']) assert.ok(!text.includes(word), word);
    }
  }
});

test('every surface only lists cases that exist, and select is web only', () => {
  for (const { cases } of Object.values(SURFACES)) for (const name of cases) assert.ok(CASES[name], name);
  assert.ok(!SURFACES.native.cases.includes('select'));
  assert.ok(SURFACES['web-controlled'].cases.includes('select'));
  assert.match(promptFor('i', 7, 'task', 'web-plain'), /browser window titled 'dog.codes Web Form Fixture - i' in process 7/);
  assert.match(promptFor('i', 7, 'task', 'native'), /existing window titled 'dog.codes Form Fixture - i'/);
});

test('verification classes and foreground fallbacks are summed from batch shapes', () => {
  const { expected } = CASES.select('t');
  const actions = [
    event(1, 'run_steps', { mode: 'foreground', batch: { verification: { commit_unproven: 2, effect_not_verified: 1 }, foregroundFallback: true, resultKeys: ['ok', 'tool'] } }),
    event(2, 'run_steps', { batch: { verification: { sent_unverified: 1 }, resultKeys: ['message', 'ok'] } }),
  ];
  const metrics = computeMetrics({ actions, summary: { turnCompleted: true }, result: expected, expected });
  assert.equal(metrics.commitUnproven, 2);
  assert.equal(metrics.effectNotVerified, 1);
  assert.equal(metrics.sentUnverified, 1);
  assert.equal(metrics.foregroundFallbacks, 1);
  assert.equal(metrics.foregroundCalls, 1);
  assert.deepEqual(metrics.resultKeys, ['message', 'ok', 'tool']);
});

test('strict pass compares every field exactly', () => {
  const { expected } = CASES.toggle('t');
  assert.ok(strictPass({ ...expected, instance: 'x' }, expected));
  assert.ok(!strictPass({ ...expected, archive: false }, expected));
  assert.ok(!strictPass(null, expected));
});

test('metrics count shapes, single-then-read pairs and false completion', () => {
  const { expected } = CASES.simple('t');
  const actions = [
    event(3, 'click'), event(1, 'list_windows'), event(2, 'get_window_state'),
    event(4, 'get_window_state'),
    event(5, 'run_steps', { isError: true, batch: { steps: 3, named: 2, tokened: 0, expects: 2, failedPhase: 'expect' } }),
    event(6, 'run_steps', { isError: false, batch: { steps: 2, named: 1, tokened: 1, expects: 1 } }),
  ];
  const wrong = computeMetrics({ actions, summary: { turnCompleted: true, elapsedMs: 10, requests: [{}, {}] }, result: { ...expected, notes: 'nope' }, expected });
  assert.equal(wrong.calls, 6);
  assert.equal(wrong.singleThenRead, 1);
  assert.equal(wrong.readThenBatch, 1);
  assert.equal(wrong.readRead, 0);
  assert.equal(wrong.batches, 2);
  assert.equal(wrong.batchErrors, 1);
  assert.equal(wrong.named, 3);
  assert.equal(wrong.tokened, 1);
  assert.equal(wrong.expects, 3);
  assert.deepEqual(wrong.failedPhases, ['expect']);
  assert.equal(wrong.modelRequests, 2);
  assert.equal(wrong.strict, false);
  assert.equal(wrong.falseCompletion, true);
  const right = computeMetrics({ actions: [], summary: { turnCompleted: true }, result: expected, expected });
  assert.equal(right.strict, true);
  assert.equal(right.falseCompletion, false);
  const crashed = computeMetrics({ actions: [], summary: null, result: null, expected });
  assert.equal(crashed.falseCompletion, false);
});

test('medians use strict passes only and the table lists both arms', () => {
  const run = (strict, calls, extra = {}) => ({ case: 'simple', strict, falseCompletion: !strict, calls, singleThenRead: 0, elapsedMs: calls * 10, batches: 1, batchErrors: 0, named: 0, tokened: 0, expects: 0, ...extra });
  const before = [run(true, 20), run(true, 10), run(false, 1)];
  const after = [run(true, 4, { named: 2, expects: 2 })];
  const summary = summarize(before);
  assert.equal(summary["native/simple"].medianCalls, 15);
  assert.equal(summary["native/simple"].strict, 2);
  assert.equal(summary["native/simple"].falseCompletions, 1);
  const web = [{ ...run(true, 6), surface: 'web-controlled', commitUnproven: 2 }];
  assert.ok(summarize(web)['web-controlled/simple'].commitUnproven === 2);
  const table = renderComparison(before, after);
  assert.match(table, /\| native\/simple \| before \| 3 \| 2 \| 1 \| 15 \|/);
  assert.match(table, /\| native\/simple \| after \| 1 \| 1 \| 0 \| 4 \|/);
});
