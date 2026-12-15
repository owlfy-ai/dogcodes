const {test} = require('node:test');
const assert = require('node:assert/strict');
const {windowsFrom, planLevel} = require('./quota-reader.cjs');
const {credential} = require('./credentials.cjs');
test('maps subscription windows, with the monthly MCP allowance kept apart', () => {
  const windows = windowsFrom({limits:[
    {type:'TIME_LIMIT',unit:5,number:1,usage:1000,currentValue:120,percentage:12,nextResetTime:1791165601999},
    {type:'TOKENS_LIMIT',unit:3,number:5,percentage:0},
    {type:'TOKENS_LIMIT',unit:6,number:1,percentage:61,nextResetTime:1789264801996}
  ]});
  assert.equal(windows.find(w=>w.windowMinutes===300).usedPercent,0);
  assert.equal(windows.find(w=>w.windowMinutes===10080).resetsAtUnix,1789264801);
  assert.deepEqual(windows.map(w => [w.windowMinutes, w.scope]), [[300, null], [10080, null], [43200, 'MCP']]);
  assert.equal(windows[2].usedPercent, 12);
  assert.equal(windows[2].resetsAtUnix, 1791165601);
  // The tool allowance alone is no plan reading.
  assert.throws(() => windowsFrom({limits:[{type:'TIME_LIMIT',unit:5,number:1,percentage:3}]}));
});
test('names the plan tier the monitor reports', () => {
  assert.equal(planLevel({level:'pro'}), 'Pro');
  assert.equal(planLevel({}), null);
});
test('rejects malformed cipher and percentages', () => {
  assert.throws(()=>credential('enc:v2:invalid'));
  assert.throws(()=>windowsFrom({limits:[{type:'TOKENS_LIMIT',unit:3,number:5,percentage:101}]}));
});
