const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const {openBank,revealIndex} = require('../learned-admin');
const question = '研究城市表彰不需要什么？';
const original = {id:11, question, answer:'黄金'};
function tmp(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(),'warpath-bank-'));
  t.after(()=>fs.rmSync(dir,{force:true,recursive:true}));
  return dir;
}
test('review is atomic, versioned and isolated to one question', t=>{
  const dir=tmp(t);
  const bank=openBank(dir,()=>({items:[original],pending:[{question,answer:'资源'}]}));
  bank.change({revision:0,op:'approve',index:0,answer:'弹药'});
  assert.equal(bank.items[0].answer,'弹药');
  assert.equal(bank.snapshot().pending.length,0);
  assert.throws(()=>bank.change({revision:0,op:'delete',index:0}),/stale/);
  assert.throws(()=>bank.change({revision:1,op:'edit',index:0,answer:' '}),/invalid/);
  bank.change({revision:1,op:'edit',index:0,answer:'勋章'});
  bank.change({revision:2,op:'delete',index:0});
  assert.equal(bank.items.length,0);
  bank.queue([{question,answer:'勋章'}],'cloudflare');
  assert.equal(bank.snapshot().pending.length,0);
  bank.change({revision:3,op:'restore',index:1});
  const reopened=openBank(dir,()=>assert.fail());
  assert.equal(reopened.items[0].answer,'弹药');
  assert.equal(reopened.items[0].id,11);
  assert.equal(reopened.snapshot().history.length,5);
});
test('reject and publish new items without overwriting existing ones',t=>{
  const bank=openBank(tmp(t),()=>({items:[original],pending:[]}));
  const next={question:'测试中的另一道题？',answer:'3次'};
  bank.queue([next],'client');
  bank.change({revision:1,op:'reject',index:0});
  bank.queue([next],'cloudflare');
  assert.equal(bank.snapshot().pending.length,0);
  bank.queue([next],'client');
  bank.change({revision:3,op:'approve',index:0,answer:'4次'});
  assert.equal(bank.items.length,2);
  assert.equal(bank.items[0].answer,'黄金');
  assert.equal(bank.items[1].answer,'4次');
});
test('reveal pairing never crosses devices or matches an ordinary miss',async t=>{
  const dir=tmp(t);
  fs.mkdirSync(path.join(dir,'pc'));
  const txt={deviceId:'pc',name:'learned_20261228_182617_118.txt',size:120};
  fs.writeFileSync(path.join(dir,'pc',txt.name),'题目：'+question+'\r\n选项：黄金 | 资源\r\n揭晓答案：弹药\r\n选项：D\r\n');
  const pic={deviceId:'other',name:txt.name.replace('.txt','.png')};
  assert.deepEqual(await revealIndex(dir,[txt,pic]),[]);
  pic.deviceId='pc';
  const [row]=await revealIndex(dir,[txt,pic]);
  assert.equal(row.choice,'D');
  assert.equal(row.answer,'弹药');
});
