'use strict';

const repairs = require('./learned-repairs.json');
const questionKey = q => q.normalize('NFKC').replace(/[\s？?，,。:：“”"']/gu, '');

function parseLearnedItem(row, repair = false) {
  if (typeof row?.question !== 'string' || typeof row.answer !== 'string') return null;
  const question = row.question.trim();
  const answer = row.answer.trim();
  if (question.length < 6 || question.length > 180 || !answer || answer.length > 80) return null;
  const text = question + ' ' + answer;
  if (/深夜已至|报名人数|积分进度|参与联盟答|联盟积分奖励|个人积分进度|测试标记|并非游戏题目|权限验证|[<>\x00-\x1f\uFFFD]/u.test(text)) return null;
  if (!/\p{Script=Han}/u.test(question)) return null;
  const known = repairs.find(r => questionKey(r.question) === questionKey(question) && r.bad === answer);
  if (known) return repair ? {question, answer: known.answer} : null;
  if (/TRTR|[¬ア-ン]|^(?:KC|K0|KO|TR店|TE川|侦香|e23“|X)$/iu.test(answer)) return null;
  return { question, answer };
}

function queueCandidate(approved, pending, row, source, limit) {
  const key = questionKey(row.question);
  if (approved.get(key) === row.answer) return { pending: false, added: false };
  if (pending.some(r => questionKey(r.question) === key && r.answer === row.answer)) {
    return { pending: true, added: false };
  }
  if (pending.length >= limit) throw Object.assign(Error('review_queue_full'), { status: 507 });
  pending.push({ ...row, source, receivedAt: Date.now() });
  return { pending: true, added: true };
}

module.exports = { parseLearnedItem, questionKey, queueCandidate };
