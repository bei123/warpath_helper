'use strict';
const fs = require('node:fs');
const path = require('node:path');
const { parseLearnedItem, questionKey, queueCandidate } = require('./learned-review');

function fail(status, message) {
  throw Object.assign(Error(message), { status });
}

// One single-writer snapshot: a review decision and its audit entry commit together.
function openBank(dir, initial, limit = 2000) {
  const file = path.join(dir, 'learned-admin.json');
  let state;
  function commit(next) {
    const tmp = file + '.tmp';
    fs.writeFileSync(tmp, JSON.stringify(next), {mode: 0o600});
    fs.renameSync(tmp, file);
    state = next;
  }
  if (fs.existsSync(file)) {
    state = JSON.parse(fs.readFileSync(file, 'utf8'));
    if (!Array.isArray(state.items) || !Array.isArray(state.pending) || !Array.isArray(state.history)) {
      throw Error('Invalid learned-admin.json');
    }
  } else {
    const { items, pending } = initial();
    const history = items.map(row => ({ id: row.id, op:'import', question:row.question,
      before:null, after:row.answer, at:Date.now(), revision:0 }));
    commit({ items, pending, history, revision:0, nextId:1 + Math.max(0,...items.map(r => r.id)) });
  }

  function queue(items, source) {
    const approved = new Map(state.items.map(r => [questionKey(r.question), r.answer]));
    const pending = state.pending.slice();
    const dismissed = new Set(state.history.filter(h => h.op === 'reject' || h.op === 'delete')
      .map(h => JSON.stringify([questionKey(h.question), h.candidate || h.before])));
    let result = {pending:false};
    for (const row of items) {
      // A periodic mirror sync must not recreate a dismissed submission.
      if (source === 'cloudflare' && dismissed.has(JSON.stringify([questionKey(row.question), row.answer]))) continue;
      result = queueCandidate(approved, pending, row, source, limit);
    }
    if (pending.length !== state.pending.length) commit({...state, pending, revision:state.revision+1});
    return result;
  }

  function change(input) {
    if (input?.revision !== state.revision) fail(409, 'stale');
    const { op, index, answer } = input;
    if (!Number.isSafeInteger(index) || index < 0) fail(400,'invalid');
    const next = {...state, items:state.items.slice(), pending:state.pending.slice(),
      history:state.history.slice(), revision:state.revision+1};
    let candidate, target, value = answer, id;
    if (op === 'approve' || op === 'reject') {
      candidate = next.pending[index];
      if (!candidate) fail(404,'missing');
      next.pending.splice(index,1);
      target = next.items.find(r => questionKey(r.question) === questionKey(candidate.question));
    } else if (op === 'restore') {
      const version = state.history[index];
      if (!version || version.op === 'reject' || !version.id) fail(400,'invalid');
      target = next.items.find(r => questionKey(r.question) === questionKey(version.question));
      id = target?.id ?? version.id;
      value = version.after ?? version.before;
    } else if (op === 'edit' || op === 'delete') {
      target = next.items[index];
      if (!target) fail(404,'missing');
    } else fail(400,'invalid');
    const question = target?.question ?? candidate?.question ?? state.history[index].question;
    const before = target?.answer ?? null;
    let after = before;
    if (op === 'delete') {
      next.items.splice(index,1);
      after = null;
    } else if (op !== 'reject') {
      const parsed = parseLearnedItem({question,answer:value});
      if (!parsed) fail(400,'invalid_answer');
      after = parsed.answer;
      if (after === before && op !== 'approve') fail(400,'unchanged');
      if (!target && next.items.length >= limit) fail(409,'full');
      id = target?.id ?? id ?? next.nextId++;
      const row = {id, question, answer:after, updatedAt:Date.now()};
      if (target) next.items[next.items.indexOf(target)] = row;
      else next.items.push(row);
      next.pending = next.pending.filter(r => questionKey(r.question) !== questionKey(question) || r.answer !== after);
    }
    next.history.push({op, id:id ?? target?.id, question, before, after, candidate:candidate?.answer,
      source:candidate?.source, at:Date.now(), revision:next.revision});
    commit(next);
  }
  return {
    get items() { return state.items; },
    snapshot() {
      const {revision, items, pending, history} = state;
      return {revision, items, pending, history};
    },
    queue, change
  };
}

// Pair files only within one device and one capture timestamp. Never return a disk path.
async function revealIndex(dir, files) {
  const images = new Set(files.filter(f => f.name.endsWith('.png')).map(f => f.deviceId + '/' + f.name));
  const result = [];
  for (const f of files) {
    if (!/^learned_\d+_\d+_\d+\.txt$/.test(f.name) || f.size > 8192) continue;
    const name = f.name.replace(/\.txt$/, '.png');
    if (!images.has(f.deviceId + '/' + name)) continue;
    try {
      const body = await fs.promises.readFile(path.join(dir,f.deviceId,f.name), 'utf8');
      const question = /^题目：([^\r\n]+)/m.exec(body)?.[1];
      const answer = /^揭晓答案：([^\r\n]+)/m.exec(body)?.[1];
      if (!question || !answer) continue;
      result.push({question,answer,name,deviceId:f.deviceId,updatedAt:f.updatedAt,
        choice:/^选项：([ABCD])\s*$/m.exec(body)?.[1] || ''});
    } catch (err) {
      if (err.code !== 'ENOENT') throw err;
    }
  }
  return result;
}
module.exports = {openBank,revealIndex};
