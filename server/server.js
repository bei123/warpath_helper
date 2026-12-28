'use strict';

const crypto = require('crypto');
const fs = require('fs');
const fsp = require('fs/promises');
const http = require('http');
const path = require('path');
const { pipeline } = require('stream/promises');
const { clientIp } = require('./client-ip');

const OUTBOUND_PROXY = String(process.env.WARPATH_HTTP_PROXY || process.env.HTTPS_PROXY || process.env.HTTP_PROXY || '').trim();
if (OUTBOUND_PROXY && process.env.NODE_USE_ENV_PROXY !== '1') {
  const { spawnSync } = require('child_process');
  const result = spawnSync(process.execPath, process.argv.slice(1), {
    stdio: 'inherit',
    env: {
      ...process.env,
      HTTP_PROXY: process.env.HTTP_PROXY || OUTBOUND_PROXY,
      HTTPS_PROXY: process.env.HTTPS_PROXY || OUTBOUND_PROXY,
      NO_PROXY: process.env.NO_PROXY || '127.0.0.1,localhost',
      NODE_USE_ENV_PROXY: '1',
    },
  });
  process.exit(result.status ?? 1);
}

const ROOT = __dirname;
const ADMIN_DIR = path.join(ROOT, 'admin');
const PORT = Number(process.env.PORT || 8787);
const DATA_DIR = path.resolve(process.env.DATA_DIR || path.join(ROOT, 'data'));
const UPDATE_DIR = path.resolve(process.env.UPDATE_DIR || path.join(DATA_DIR, 'updates'));
const { changeGroup, groupDevices } = require('./device-groups');
const GROUP_FILE = path.join(DATA_DIR, 'device-groups.json');
function deviceMeta() {
  return fs.existsSync(GROUP_FILE) ? new Map(JSON.parse(fs.readFileSync(GROUP_FILE, 'utf8'))) : new Map();
}
const DEVICE_DIR = path.join(DATA_DIR, 'devices');
const LOG_DIR = path.join(DATA_DIR, 'logs');
const MISS_DIR = path.join(DATA_DIR, 'misses');
const LEARNED_FILE = path.join(DATA_DIR, 'learned.json');
const GITHUB_REPO = process.env.GITHUB_REPO || 'bei123/warpath_helper';
const SYNC_SECONDS = Number(process.env.SYNC_SECONDS || 300);
const LEARNED_SYNC_SECONDS = Number(process.env.LEARNED_SYNC_SECONDS || 300);
const MAX_BODY = 1024 * 1024;
const MAX_MISS_BODY = 8 * 1024 * 1024;
const MAX_LEARNED_BODY = 4096;
const MAX_LEARNED_ITEMS = 2000;
const MAX_LEARNED_WRITES_PER_MINUTE = 40;
const TOKEN_FILE = path.join(DATA_DIR, 'admin_token.txt');
const CLOUDFLARE_LEARNED_URL = 'https://warpath-quiz-bank.zhibei66.workers.dev/learned';
const LEARNED_TOKEN = (process.env.LEARNED_TOKEN || 'a5cc88b80592ec1739dc074a956288f20734160c94a666f8f772094d5ea52edb').trim();
const LEARNED_SEED = [
  ['蓝鹰阵营榴弹炮对工事伤害倍率是多少？', '300%'],
  ['赤熊阵营火箭炮对工事伤害倍率是多少？', '350%'],
  ['战斗机的干扰能力会影响轰炸机的：', '轰炸伤害'],
  ['一天最多可以进行多少次战役快速补给？', '9'],
  ['升级研究所建筑最多可以提升多少研究速度？', '30%'],
  ['联盟军演的一场战斗持续多长时间?', '15分钟'],
  ['联盟军演活动期间，可以通过哪种方式获得军演捐献道具?', '消耗体力'],
  ['辖区事务每周哪一天的所有阶段均为“部队培养”？', '星期四'],
  ['雷达任务存储数量未达上限时，系统每隔多久补充一批任务？', '6小时'],
  ['已经完成但尚未领取奖励的雷达任务，会怎样处理?', '被新出现的任务替换'],
  ['获取雷达任务时，未加入联盟的指挥官无法刷出哪种任务?', '战斗演练'],
  ['联盟军演战斗开始后，共有多少个军演建筑可以进攻?', '4个'],
  ['雷达达到多少级后，会解锁批量领取和一键完成功能?', '8级'],
];
const learnedWrites = [];

function ensureDir(dir) {
  fs.mkdirSync(dir, { recursive: true });
}

function readAdminToken() {
  if (process.env.ADMIN_TOKEN && process.env.ADMIN_TOKEN.trim()) {
    return process.env.ADMIN_TOKEN.trim();
  }
  if (fs.existsSync(TOKEN_FILE)) {
    const text = fs.readFileSync(TOKEN_FILE, 'utf8').trim();
    if (text) return text;
  }
  const token = crypto.randomBytes(24).toString('hex');
  fs.writeFileSync(TOKEN_FILE, `${token}\n`, { encoding: 'utf8', mode: 0o600 });
  return token;
}

ensureDir(DATA_DIR);
ensureDir(UPDATE_DIR);
ensureDir(DEVICE_DIR);
ensureDir(LOG_DIR);
ensureDir(MISS_DIR);
const ADMIN_TOKEN = readAdminToken();
let learnedBank = loadLearnedBank();

function send(res, status, body, headers = {}) {
  const payload = Buffer.isBuffer(body) ? body : Buffer.from(body);
  res.writeHead(status, {
    'Content-Length': payload.length,
    'Cache-Control': 'no-store',
    ...headers,
  });
  res.end(payload);
}

function sendJson(res, status, obj) {
  send(res, status, JSON.stringify(obj), { 'Content-Type': 'application/json; charset=utf-8' });
}

function safeName(value) {
  return String(value || '')
    .trim()
    .replace(/[^a-zA-Z0-9._-]+/g, '_')
    .slice(0, 80);
}

function compareVersions(left, right) {
  const a = String(left).split(/[^0-9]+/).filter(Boolean).map(Number);
  const b = String(right).split(/[^0-9]+/).filter(Boolean).map(Number);
  const n = Math.max(a.length, b.length);
  for (let i = 0; i < n; i += 1) {
    const x = a[i] || 0;
    const y = b[i] || 0;
    if (x !== y) return x > y ? 1 : -1;
  }
  return 0;
}

function localVersion() {
  const manifestPath = path.join(UPDATE_DIR, 'latest.json');
  if (!fs.existsSync(manifestPath)) return '';
  try {
    const row = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
    return String(row.version || '').trim();
  } catch {
    return '';
  }
}

async function sha256File(file) {
  const hash = crypto.createHash('sha256');
  const stream = fs.createReadStream(file);
  for await (const chunk of stream) hash.update(chunk);
  return hash.digest('hex');
}

async function downloadFile(url, dest) {
  const response = await fetch(url, {
    headers: { 'User-Agent': 'warpath_helper' },
    redirect: 'follow',
  });
  if (!response.ok || !response.body) {
    throw new Error(`download failed ${response.status}`);
  }
  await pipeline(response.body, fs.createWriteStream(dest));
}

async function syncGithub() {
  const response = await fetch(`https://api.github.com/repos/${GITHUB_REPO}/releases/latest`, {
    headers: {
      'User-Agent': 'warpath_helper',
      Accept: 'application/vnd.github+json',
    },
  });
  if (!response.ok) throw new Error(`GitHub latest failed ${response.status}`);
  const release = await response.json();
  const version = String(release.tag_name || '').trim().replace(/^v/, '');
  if (!version) throw new Error('GitHub latest release has no version');
  const setup = (release.assets || []).find((asset) => /Setup.*\.exe$/i.test(asset.name || ''));
  if (!setup) throw new Error(`GitHub release ${version} has no Setup exe`);

  const current = localVersion();
  if (current && compareVersions(version, current) <= 0) {
    console.log(`GitHub ${version} is not newer than local ${current}, keep current package`);
    return;
  }

  const temp = path.join(UPDATE_DIR, `${setup.name}.part`);
  await downloadFile(setup.browser_download_url, temp);
  const stat = fs.statSync(temp);
  if (setup.size && stat.size !== setup.size) {
    fs.unlinkSync(temp);
    throw new Error(`GitHub installer size mismatch: ${stat.size} != ${setup.size}`);
  }
  const sha = await sha256File(temp);
  const digest = String(setup.digest || '').trim().toLowerCase().replace(/^sha256:/, '');
  if (digest && sha !== digest) {
    fs.unlinkSync(temp);
    throw new Error('GitHub installer hash mismatch');
  }

  const dest = path.join(UPDATE_DIR, setup.name);
  fs.renameSync(temp, dest);
  const notes = String(release.body || release.name || `战火勋章助手 ${version}`).trim();
  const manifest = {
    version,
    notes,
    sha256: sha,
    size: stat.size,
    file: setup.name,
  };
  fs.writeFileSync(path.join(UPDATE_DIR, 'latest.json'), JSON.stringify(manifest));
  for (const name of fs.readdirSync(UPDATE_DIR)) {
    if (/^warpath_helper-Setup-.*\.exe$/i.test(name) && name !== setup.name) {
      fs.unlinkSync(path.join(UPDATE_DIR, name));
    }
  }
  console.log(`Synced GitHub ${version} sha256=${sha} size=${stat.size}`);
}

function readBody(req, limit = MAX_BODY) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let size = 0;
    req.on('data', (chunk) => {
      size += chunk.length;
      if (size > limit) {
        reject(new Error('payload_too_large'));
        req.destroy();
        return;
      }
      chunks.push(chunk);
    });
    req.on('end', () => resolve(Buffer.concat(chunks)));
    req.on('error', reject);
  });
}

function isLobbyText(text) {
  return ['深夜已至', '报名人数', '积分进度', '参与联盟答', '联盟积分奖励', '个人积分进度'].some((needle) => text.includes(needle));
}

function parseLearnedItem(payload) {
  if (!payload || typeof payload !== 'object') return null;
  const question = String(payload.question || '').trim();
  const answer = String(payload.answer || '').trim();
  if (question.length < 6 || question.length > 180 || answer.length < 1 || answer.length > 80) return null;
  if (isLobbyText(question) || isLobbyText(answer)) return null;
  return { question, answer };
}

function publicLearnedItems(items) {
  return items.map((item) => ({
    id: item.id,
    version: 'learned',
    question: item.question,
    answer: item.answer,
  }));
}

function loadLearnedBank() {
  if (fs.existsSync(LEARNED_FILE)) {
    try {
      const rows = JSON.parse(fs.readFileSync(LEARNED_FILE, 'utf8'));
      if (Array.isArray(rows)) {
        return rows
          .map((row, index) => {
            const parsed = parseLearnedItem(row);
            if (!parsed) return null;
            return {
              id: Number(row.id) || index + 1,
              question: parsed.question,
              answer: parsed.answer,
              updatedAt: Number(row.updatedAt) || Date.now(),
            };
          })
          .filter(Boolean);
      }
    } catch {
      // Fall through to the seed bank.
    }
  }
  const now = Date.now();
  return LEARNED_SEED.map(([question, answer], index) => ({
    id: index + 1,
    question,
    answer,
    updatedAt: now,
  }));
}

function saveLearnedBank() {
  fs.writeFileSync(LEARNED_FILE, JSON.stringify(learnedBank, null, 2));
}

function nextLearnedId() {
  return learnedBank.reduce((max, item) => Math.max(max, Number(item.id) || 0), 0) + 1;
}

function upsertLearned(question, answer, { persist = true } = {}) {
  const now = Date.now();
  const existing = learnedBank.find((item) => item.question === question);
  if (existing) {
    const updated = existing.answer !== answer;
    if (updated) {
      existing.answer = answer;
      existing.updatedAt = now;
    }
    if (persist) saveLearnedBank();
    return { count: learnedBank.length, updated };
  }
  if (learnedBank.length >= MAX_LEARNED_ITEMS) {
    const err = new Error('bank_full');
    err.status = 507;
    throw err;
  }
  learnedBank.push({
    id: nextLearnedId(),
    question,
    answer,
    updatedAt: now,
  });
  if (persist) saveLearnedBank();
  return { count: learnedBank.length, updated: true };
}

function learnedWriteAllowed() {
  const now = Date.now();
  while (learnedWrites.length && learnedWrites[0] < now - 60_000) learnedWrites.shift();
  if (learnedWrites.length >= MAX_LEARNED_WRITES_PER_MINUTE) return false;
  learnedWrites.push(now);
  return true;
}

function learnedAuthorized(req) {
  const header = String(req.headers.authorization || '');
  const bearer = header.replace(/^Bearer\s+/i, '').trim();
  return Boolean(LEARNED_TOKEN) && bearer === LEARNED_TOKEN;
}

async function syncLearnedFromCloudflare() {
  const response = await fetch(CLOUDFLARE_LEARNED_URL, {
    headers: { 'User-Agent': 'warpath_helper' },
  });
  if (!response.ok) throw new Error(`Cloudflare learned failed ${response.status}`);
  const rows = await response.json();
  if (!Array.isArray(rows)) throw new Error('Cloudflare learned is not an array');
  let added = 0;
  for (const row of rows) {
    const parsed = parseLearnedItem(row);
    if (!parsed) continue;
    if (learnedBank.some((item) => item.question === parsed.question)) continue;
    upsertLearned(parsed.question, parsed.answer, { persist: false });
    added += 1;
  }
  if (added > 0 || !fs.existsSync(LEARNED_FILE)) saveLearnedBank();
  if (added > 0) console.log(`Learned bank synced ${added} new items from Cloudflare`);
}

async function forwardLearnedToCloudflare(question, answer) {
  const response = await fetch(CLOUDFLARE_LEARNED_URL, {
    method: 'POST',
    headers: {
      'User-Agent': 'warpath_helper',
      Authorization: `Bearer ${LEARNED_TOKEN}`,
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({ question, answer }),
  });
  if (!response.ok) {
    throw new Error(`Cloudflare learned upload failed ${response.status}`);
  }
}

function missFileName(value) {
  const name = path.basename(String(value || '').trim());
  return /^(miss|learned)_[0-9_]+\.(png|txt)$/i.test(name) ? name : '';
}

function listMisses() {
  if (!fs.existsSync(MISS_DIR)) return [];
  const items = [];
  for (const deviceId of fs.readdirSync(MISS_DIR)) {
    const dir = path.join(MISS_DIR, deviceId);
    if (!fs.statSync(dir).isDirectory()) continue;
    for (const name of fs.readdirSync(dir)) {
      if (!missFileName(name)) continue;
      const file = path.join(dir, name);
      const stat = fs.statSync(file);
      items.push({
        deviceId,
        name,
        size: stat.size,
        updatedAt: stat.mtime.toISOString(),
      });
    }
  }
  return items.sort((a, b) => String(b.updatedAt).localeCompare(String(a.updatedAt)));
}

function authorized(req, url) {
  const header = String(req.headers.authorization || '');
  const bearer = header.replace(/^Bearer\s+/i, '').trim();
  const query = url.searchParams.get('token') || '';
  return bearer === ADMIN_TOKEN || query === ADMIN_TOKEN;
}

function requestUrl(req) {
  let raw = String(req.url || '/');
  const queryAt = raw.indexOf('?');
  let pathname = queryAt >= 0 ? raw.slice(0, queryAt) : raw;
  const query = queryAt >= 0 ? raw.slice(queryAt) : '';
  pathname = pathname.replace(/\/{2,}/g, '/');
  if (!pathname.startsWith('/')) pathname = `/${pathname}`;
  if (pathname === '/warpath' || pathname.startsWith('/warpath/')) {
    pathname = pathname.slice('/warpath'.length) || '/';
  }
  return new URL(pathname + query, `http://${req.headers.host || 'localhost'}`);
}

function listJsonFiles(dir) {
  if (!fs.existsSync(dir)) return [];
  return fs.readdirSync(dir)
    .filter((name) => name.endsWith('.json'))
    .map((name) => {
      const file = path.join(dir, name);
      try {
        return JSON.parse(fs.readFileSync(file, 'utf8'));
      } catch {
        return { id: name.replace(/\.json$/, ''), error: 'invalid_json' };
      }
    })
    .sort((a, b) => String(b.updatedAt || '').localeCompare(String(a.updatedAt || '')));
}

function adminContentType(file) {
  if (file.endsWith('.html')) return 'text/html; charset=utf-8';
  if (file.endsWith('.js')) return 'text/javascript; charset=utf-8';
  if (file.endsWith('.css')) return 'text/css; charset=utf-8';
  if (file.endsWith('.svg')) return 'image/svg+xml';
  if (file.endsWith('.png')) return 'image/png';
  return 'application/octet-stream';
}

function serveAdminFile(res, relativePath) {
  const safeRelative = String(relativePath || 'index.html').replace(/\\/g, '/');
  if (!safeRelative || safeRelative.includes('..')) {
    return sendJson(res, 404, { error: 'not_found' });
  }
  const file = path.resolve(ADMIN_DIR, safeRelative);
  const root = path.resolve(ADMIN_DIR);
  if (file !== root && !file.startsWith(root + path.sep)) {
    return sendJson(res, 404, { error: 'not_found' });
  }
  if (!fs.existsSync(file) || !fs.statSync(file).isFile()) {
    return sendJson(res, 404, { error: 'not_found' });
  }
  return send(res, 200, fs.readFileSync(file), {
    'Content-Type': adminContentType(file),
    'Cache-Control': 'no-store',
  });
}

async function handle(req, res) {
  const url = requestUrl(req);
  const pathname = decodeURIComponent(url.pathname);

  if (req.method === 'GET' && (pathname === '/' || pathname === '/latest.json')) {
    const file = path.join(UPDATE_DIR, 'latest.json');
    if (!fs.existsSync(file)) return sendJson(res, 404, { error: 'no_update' });
    return send(res, 200, fs.readFileSync(file), { 'Content-Type': 'application/json; charset=utf-8' });
  }

  if (req.method === 'GET' && pathname === '/admin') {
    res.writeHead(302, { Location: 'admin/', 'Cache-Control': 'no-store' });
    res.end();
    return;
  }

  if (req.method === 'GET' && (pathname === '/admin/' || pathname === '/admin/index.html')) {
    return serveAdminFile(res, 'index.html');
  }

  if (req.method === 'GET' && pathname.startsWith('/admin/')) {
    return serveAdminFile(res, pathname.slice('/admin/'.length));
  }

  if (req.method === 'GET' && pathname === '/learned') {
    return send(res, 200, JSON.stringify(publicLearnedItems(learnedBank)), {
      'Content-Type': 'application/json; charset=utf-8',
      'Cache-Control': 'public, max-age=15',
    });
  }

  if (req.method === 'POST' && pathname === '/learned') {
    if (!learnedAuthorized(req)) return sendJson(res, 401, { error: 'unauthorized' });
    if (!learnedWriteAllowed()) return sendJson(res, 429, { error: 'rate_limited' });
    let payload;
    try {
      payload = JSON.parse((await readBody(req, MAX_LEARNED_BODY)).toString('utf8'));
    } catch (err) {
      const message = err instanceof Error ? err.message : 'invalid_json';
      return sendJson(res, message === 'payload_too_large' ? 413 : 400, { error: message });
    }
    const parsed = parseLearnedItem(payload);
    if (!parsed) return sendJson(res, 400, { error: 'invalid_item' });
    try {
      const result = upsertLearned(parsed.question, parsed.answer);
      forwardLearnedToCloudflare(parsed.question, parsed.answer).catch((err) => {
        console.log(`Cloudflare learned forward skipped: ${err instanceof Error ? err.message : err}`);
      });
      return sendJson(res, 200, { ok: true, ...result });
    } catch (err) {
      const message = err instanceof Error ? err.message : 'upsert_failed';
      const status = err && err.status ? err.status : 500;
      return sendJson(res, status, { error: message });
    }
  }

  if (req.method === 'GET' && pathname === '/api/admin/devices') {
    if (!authorized(req, url)) return sendJson(res, 401, { error: 'unauthorized' });
    return sendJson(res, 200, { items: store ? await store.devices() : groupDevices(listJsonFiles(DEVICE_DIR), deviceMeta()) });
  }

  if (req.method === 'POST' && pathname === '/api/admin/devices') {
    if (!req.headers.authorization || !authorized(req, url)) return sendJson(res, 401, { error: 'unauthorized' });
    let action;
    try {
      action = JSON.parse((await readBody(req, 4096)).toString('utf8'));
    } catch {
      return sendJson(res, 400, { error: 'invalid_action' });
    }
    if (store) {
      const ok = await store.change(action);
      return sendJson(res, ok ? 200 : 409, ok ? { ok } : { error: 'invalid_device_change' });
    }
    const meta = deviceMeta();
    const ids = new Set(listJsonFiles(DEVICE_DIR).map(row => row.deviceId).filter(Boolean));
    if (!changeGroup(meta, ids, action)) return sendJson(res, 409, { error: 'invalid_device_change' });
    fs.writeFileSync(GROUP_FILE + '.tmp', JSON.stringify([...meta]));
    fs.renameSync(GROUP_FILE + '.tmp', GROUP_FILE);
    return sendJson(res, 200, { ok: true });
  }

  if (req.method === 'GET' && pathname === '/api/admin/logs') {
    if (!authorized(req, url)) return sendJson(res, 401, { error: 'unauthorized' });
    if (store) return sendJson(res, 200, await store.page(url.searchParams));
    return sendJson(res, 200, { items: listJsonFiles(LOG_DIR) });
  }

  if (req.method === 'GET' && pathname === '/api/admin/misses') {
    if (!authorized(req, url)) return sendJson(res, 401, { error: 'unauthorized' });
    return sendJson(res, 200, { items: listMisses() });
  }

  const missAdmin = pathname.match(/^\/api\/admin\/misses\/([^/]+)\/([^/]+)$/);
  if (req.method === 'GET' && missAdmin) {
    if (!authorized(req, url)) return sendJson(res, 401, { error: 'unauthorized' });
    const deviceId = safeName(decodeURIComponent(missAdmin[1]));
    const name = missFileName(decodeURIComponent(missAdmin[2]));
    const file = path.join(MISS_DIR, deviceId, name);
    if (!deviceId || !name || !file.startsWith(MISS_DIR) || !fs.existsSync(file)) {
      return sendJson(res, 404, { error: 'not_found' });
    }
    const type = name.endsWith('.png') ? 'image/png' : 'text/plain; charset=utf-8';
    return send(res, 200, fs.readFileSync(file), { 'Content-Type': type });
  }

  if (req.method === 'POST' && pathname === '/api/miss') {
    const deviceId = safeName(req.headers['x-device-id']);
    const name = missFileName(req.headers['x-file-name']);
    if (!deviceId || !name) return sendJson(res, 400, { error: 'invalid_miss' });
    let body;
    try {
      body = await readBody(req, MAX_MISS_BODY);
    } catch (err) {
      const message = err instanceof Error ? err.message : 'invalid_body';
      return sendJson(res, message === 'payload_too_large' ? 413 : 400, { error: message });
    }
    if (!body.length) return sendJson(res, 400, { error: 'empty_file' });
    const dir = path.join(MISS_DIR, deviceId);
    ensureDir(dir);
    fs.writeFileSync(path.join(dir, name), body);
    return sendJson(res, 200, { ok: true });
  }

  if (req.method === 'POST' && (pathname === '/api/device' || pathname === '/api/logs')) {
    let payload;
    try {
      payload = JSON.parse((await readBody(req)).toString('utf8'));
    } catch (err) {
      const message = err instanceof Error ? err.message : 'invalid_json';
      return sendJson(res, message === 'payload_too_large' ? 413 : 400, { error: message });
    }
    const deviceId = safeName(payload.deviceId);
    if (!deviceId) return sendJson(res, 400, { error: 'invalid_device' });
    const record = {
      ...payload,
      deviceId,
      updatedAt: new Date().toISOString(),
      ip: clientIp(req),
    };
    if (store) {
      if (pathname === '/api/device') {
        delete record.firstSeen;
        await store.device(record);
      } else {
        await store.logs(record);
      }
      return sendJson(res, 200, { ok: true, incremental: true });
    }
    if (pathname === '/api/device') {
      const file = path.join(DEVICE_DIR, `${deviceId}.json`);
      record.firstSeen = record.updatedAt;
      if (fs.existsSync(file)) {
        const previous = JSON.parse(fs.readFileSync(file, 'utf8'));
        record.firstSeen = previous.firstSeen || previous.updatedAt || record.updatedAt;
      }
      fs.writeFileSync(file + '.tmp', JSON.stringify(record, null, 2));
      fs.renameSync(file + '.tmp', file);
    } else {
      const text = String(payload.text || '');
      fs.writeFileSync(path.join(LOG_DIR, `${deviceId}.json`), JSON.stringify({
        deviceId,
        appVersion: payload.appVersion || '',
        updatedAt: record.updatedAt,
        ip: record.ip,
        text: text.slice(-200000),
      }, null, 2));
      const deviceFile = path.join(DEVICE_DIR, `${deviceId}.json`);
      if (fs.existsSync(deviceFile)) {
        try {
          const existing = JSON.parse(fs.readFileSync(deviceFile, 'utf8'));
          if (existing && typeof existing === 'object') {
            existing.ip = record.ip;
            fs.writeFileSync(deviceFile, JSON.stringify(existing, null, 2));
          }
        } catch (err) {}
      }
    }
    return sendJson(res, 200, { ok: true });
  }

  if (req.method === 'GET') {
    const name = path.basename(pathname);
    if (!name || name !== pathname.replace(/^\//, '')) return sendJson(res, 404, { error: 'not_found' });
    const file = path.join(UPDATE_DIR, name);
    if (!file.startsWith(UPDATE_DIR) || !fs.existsSync(file) || !fs.statSync(file).isFile()) {
      return sendJson(res, 404, { error: 'not_found' });
    }
    const type = name.endsWith('.json') ? 'application/json; charset=utf-8' : 'application/octet-stream';
    res.writeHead(200, {
      'Content-Type': type,
      'Content-Length': fs.statSync(file).size,
      'Cache-Control': name.endsWith('.json') ? 'no-store' : 'public, max-age=60',
    });
    fs.createReadStream(file).pipe(res);
    return;
  }

  sendJson(res, 404, { error: 'not_found' });
}

let store;
async function main() {
  if (process.env.WARPATH_STORAGE === 'mysql') {
    store = await require('./mysql-store').openStore(process.env, () => {
      const backup = path.join(DATA_DIR, 'before-mysql-' + Date.now());
      fs.mkdirSync(backup, { mode: 0o700 });
      for (const file of [DEVICE_DIR, LOG_DIR, GROUP_FILE]) {
        if (fs.existsSync(file)) fs.cpSync(file, path.join(backup, path.basename(file)), { recursive: true });
      }
      const devices = listJsonFiles(DEVICE_DIR);
      const logs = listJsonFiles(LOG_DIR);
      if ([...devices, ...logs].some(row => !row?.deviceId || !row.updatedAt)) {
        throw Error('Invalid JSON telemetry; migration stopped');
      }
      return { devices, logs, groups: deviceMeta() };
    });
    console.log('MySQL telemetry storage ready');
  } else if (process.env.WARPATH_STORAGE && process.env.WARPATH_STORAGE !== 'json') {
    throw Error('Invalid WARPATH_STORAGE');
  }
  try {
    await syncGithub();
  } catch (err) {
    console.log(`GitHub sync skipped: ${err instanceof Error ? err.message : err}`);
  }
  try {
    await syncLearnedFromCloudflare();
  } catch (err) {
    if (!fs.existsSync(LEARNED_FILE)) saveLearnedBank();
    console.log(`Learned bank sync skipped: ${err instanceof Error ? err.message : err}`);
  }
  if (!fs.existsSync(path.join(UPDATE_DIR, 'latest.json'))) {
    console.log(`No latest.json in ${UPDATE_DIR}. Waiting for GitHub sync or a local package.`);
  }
  if (SYNC_SECONDS > 0) {
    setInterval(() => {
      syncGithub().catch((err) => {
        console.log(`GitHub sync skipped: ${err instanceof Error ? err.message : err}`);
      });
    }, SYNC_SECONDS * 1000);
  }
  if (LEARNED_SYNC_SECONDS > 0) {
    setInterval(() => {
      syncLearnedFromCloudflare().catch((err) => {
        console.log(`Learned bank sync skipped: ${err instanceof Error ? err.message : err}`);
      });
    }, LEARNED_SYNC_SECONDS * 1000);
  }

  http.createServer((req, res) => {
    handle(req, res).catch((err) => {
      console.error('Request failed', err.code || err.name);
      if (!res.headersSent) sendJson(res, 500, { error: 'server_error' });
    });
  }).listen(PORT, '0.0.0.0', () => {
    console.log(`Serving updates from ${UPDATE_DIR} on http://0.0.0.0:${PORT}`);
    console.log(`Admin page: http://0.0.0.0:${PORT}/admin`);
    console.log(`Admin token file: ${TOKEN_FILE}`);
    const proxy = process.env.HTTPS_PROXY || process.env.HTTP_PROXY || '';
    if (proxy) {
      console.log(`Outbound proxy: ${proxy}`);
      if (process.env.NODE_USE_ENV_PROXY !== '1') {
        console.log('NODE_USE_ENV_PROXY is not 1, GitHub and Cloudflare requests may ignore the proxy');
      }
    }
  });
}

if (require.main === module) {
  main().catch((err) => {
    console.error('Startup failed', err.code || err.message);
    process.exit(1);
  });
}

module.exports = { clientIp };
