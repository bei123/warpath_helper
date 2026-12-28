const test = require('node:test');
const assert = require('node:assert/strict');
const { events, logFilter, openStore } = require('../mysql-store');

const row = { deviceId:'pc', ip:'127.0.0.1', updatedAt:new Date().toISOString(),
  appVersion:'1', text:'[2026-12-28T12:00:00] 错误\ntrace\n[2026-12-28T12:00:01] next' };

test('old snapshot overlap and multiline messages', () => {
  const entries = events(row);
  assert.equal(entries.length, 2);
  assert.equal(entries[0][5], 'error');
  assert.equal(entries[0][6], '错误\ntrace');
  assert.deepEqual(events({...row,text:row.text.split('\n').pop()})[0][1], entries[1][1]);
});

test('incremental retry keeps stable identity across batch boundaries', () => {
  const batch = {...row,session:'1234-5',sequence:8};
  const second = {...batch,text:row.text.split('\n').pop(),sequence:9};
  assert.deepEqual(events(batch)[1][1],events(second)[0][1]);
  assert.notDeepEqual(events(batch)[1][1],events({...second,sequence:10})[0][1]);
});

test('group filter covers previous IDs and searches literal text', () => {
  const {args,where} = logFilter(new URLSearchParams({device:'pc',q:'A_%'}),
    new Map([['old',{parent:'pc'}]]), []);
  assert.deepEqual(args,['pc','old','a_%','a_%','a_%']);
  assert.equal(where.includes('a_%'),false);
});

test('missing DB configuration fails closed', async () => {
  await assert.rejects(openStore({}), /configuration/);
});

test('MySQL dedicated test database: writes, dedup, filtering, pagination', {
  skip: !/^warpath_test_[a-z0-9_]+$/.test(process.env.WARPATH_TEST_DB || '')
}, async t => {
  const store = await openStore({...process.env, MYSQL_DATABASE:process.env.WARPATH_TEST_DB},
    () => ({devices:[],logs:[],groups:new Map()}));
  t.after(() => store.close());
  const deviceId = 'test-' + Date.now();
  await store.device({...row,deviceId});
  const text = Array.from({length:101}, (_,i) => '[2026-12-28T12:00:00] hello '+i).join('\n');
  for (let i=0;i<2;i++) await store.logs({...row,deviceId,text});
  const result = await store.page(new URLSearchParams({device:deviceId,page:'2',q:'hello'}));
  assert.equal(result.counts.all,101);
  assert.equal(result.items.length,1);
  assert.ok((await store.devices()).some(d => d.deviceId === deviceId));
});
