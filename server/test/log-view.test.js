const test = require('node:test');
const assert = require('node:assert/strict');
const { parseLogs, severity, parts } = require('../admin/log-view');

test('sort snapshots by event time, preserving a multiline message', () => {
  const rows = parseLogs([
    { deviceId: 'a', text: '[2026-12-27T16:33:56.112233] 就绪\r\n[2026-12-27T16:34:00.013] 下载失败\r\n  detail\r\n' },
    { deviceId: 'b', text: '[2026-12-27T16:33:57.012] 等待重试' },
  ]);
  assert.deepEqual(rows.map(r => r.text), ['下载失败', '  detail', '等待重试', '就绪']);
  assert.equal(rows[0].time, rows[1].time);
  assert.equal(rows[2].version, undefined);
  assert.equal(new Set(rows.map(r => r.key)).size, 4);
});

test('empty snapshots and partial first lines do not invent timestamps', () => {
  const rows = parseLogs([{ deviceId: 'empty' }, { deviceId: 'x', text: 'partial\n\n[2026-99-01T00:00:00] old' }]);
  assert.equal(rows.length, 2);
  assert.equal(rows[0].time, '');
  assert.equal(rows[1].text, rows[1].raw);
});

test('levels are inferred from text, not the hostname', () => {
  assert.equal(severity('识别失败'), 'error');
  assert.equal(severity('WARNING: timeout'), 'warn');
  assert.equal(severity('等待重试'), 'warn');
  assert.equal(severity('已完成'), 'info');
});

test('highlight keywords as literal text and preserve casing', () => {
  assert.deepEqual(parts('ABC.* abc.*', 'abc.*'), ['', 'ABC.*', ' ', 'abc.*', '']);
  assert.deepEqual(parts('x[a]y', '[a]'), ['x', '[a]', 'y']);
  assert.deepEqual(parts('<img>', ''), ['<img>']);
});
