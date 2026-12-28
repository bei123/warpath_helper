const test = require('node:test');
const assert = require('node:assert/strict');
const { parseLearnedItem, questionKey, queueCandidate } = require('../learned-review');
const repairs = require('../learned-repairs.json');

test('only repair known bad pairs on import, reject resubmission', () => {
  for (const r of repairs) {
    const row = {question:r.question, answer:r.bad};
    assert.equal(parseLearnedItem(row), null);
    assert.equal(parseLearnedItem(row,true).answer,r.answer);
    assert.equal(parseLearnedItem({...row,answer:r.answer}).answer,r.answer);
  }
  assert.equal(parseLearnedItem({question:'授权安全测试标记题',answer:'marker'},true),null);
});

test('unreviewed client and mirror changes are deduplicated, never published', () => {
  const question = '研究城市表彰不需要什么？';
  const approved = new Map([[questionKey(question),'弹药']]);
  const pending = [];
  for (const source of ['client','cloudflare']) {
    queueCandidate(approved,pending,{question,answer:'黄金'},source,2);
  }
  assert.equal(pending.length,1);
  assert.equal(approved.get(questionKey(question)),'弹药');
  assert.equal(queueCandidate(approved,pending,{question,answer:'弹药'},'client',2).pending,false);
  assert.ok(queueCandidate(approved,pending,{question:'另一道竞答题目?',answer:'B-2'},'client',2).pending);
  assert.equal(approved.size,1);
});
