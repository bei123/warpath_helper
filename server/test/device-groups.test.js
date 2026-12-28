const test = require('node:test');
const assert = require('node:assert/strict');
const { changeGroup, groupDevices } = require('../device-groups');
const ids = new Set(['a', 'b', 'c']);
const rows = [...ids].map(deviceId => ({ deviceId, hardware: { hostname: 'same' }, archived: true }));

test('same host stays separate until merged; keep latest hardware, original IDs and undo', () => {
  const meta = new Map();
  assert.equal(groupDevices(rows, meta).length, 3);
  assert.ok(changeGroup(meta, ids, {op:'merge', id:'a', target:'b'}));
  const grouped = groupDevices(rows, meta);
  assert.equal(grouped.length, 2);
  assert.equal(grouped[0].deviceId, 'b');
  assert.equal(grouped[0].latestId, 'a');
  assert.equal(grouped[0].archived, false);
  assert.deepEqual(grouped[0].members.map(m => m.id), ['a','b']);
  for (const [id,target] of [['b','a'],['b','c'],['c','a'],['c','c'],['c','unknown']])
    assert.equal(changeGroup(meta, ids, {op:'merge',id,target}), false);
  assert.ok(changeGroup(meta, ids, {op:'split',id:'a'}));
  assert.equal(groupDevices(rows, meta).length, 3);
});

test('archive and restore preserve admin notes', () => {
  const meta = new Map();
  for (const op of ['note','archive','restore']) {
    assert.ok(changeGroup(meta, ids, {op,id:'a',note:'PC'}));
    const row = groupDevices(rows, meta)[0];
    assert.equal(row.archived, op === 'archive');
    assert.equal(row.note, 'PC');
  }
});
