'use strict';

const crypto = require('crypto');
const fs = require('fs');
const fsp = require('fs/promises');
const http = require('http');
const path = require('path');
const { pipeline } = require('stream/promises');

const ROOT = __dirname;
const PORT = Number(process.env.PORT || 8787);
const DATA_DIR = path.resolve(process.env.DATA_DIR || path.join(ROOT, 'data'));
const UPDATE_DIR = path.resolve(process.env.UPDATE_DIR || path.join(DATA_DIR, 'updates'));
const DEVICE_DIR = path.join(DATA_DIR, 'devices');
const LOG_DIR = path.join(DATA_DIR, 'logs');
const MISS_DIR = path.join(DATA_DIR, 'misses');
const GITHUB_REPO = process.env.GITHUB_REPO || 'bei123/warpath_helper';
const SYNC_SECONDS = Number(process.env.SYNC_SECONDS || 300);
const MAX_BODY = 1024 * 1024;
const MAX_MISS_BODY = 8 * 1024 * 1024;
const TOKEN_FILE = path.join(DATA_DIR, 'admin_token.txt');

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

function adminPage() {
  return `<!doctype html>
<html lang="zh-CN">
<head>
  <meta charset="utf-8">
  <title>战火勋章助手设备与日志</title>
  <style>
    body { font-family: sans-serif; background: #101214; color: #e8e2d6; margin: 24px; }
    input, button { font-size: 14px; padding: 6px 10px; }
    table { border-collapse: collapse; width: 100%; margin-top: 16px; }
    th, td { border-bottom: 1px solid #2c343c; text-align: left; padding: 8px; vertical-align: top; }
    pre { white-space: pre-wrap; background: #0c0e10; padding: 12px; }
    a { color: #d4a24a; }
  </style>
</head>
<body>
  <h1>设备与运行日志</h1>
  <p>输入管理口令后查看已上报的硬件信息和日志。</p>
  <input id="token" type="password" placeholder="ADMIN_TOKEN" size="48">
  <button onclick="loadAll()">查看</button>
  <h2>设备</h2>
  <div id="devices">还没有数据</div>
  <h2>日志</h2>
  <div id="logs">还没有数据</div>
  <h2>未命中截图</h2>
  <div id="misses">还没有数据</div>
  <script>
    const adminBase = location.pathname.replace(/\/admin\/?$/, '/');
    async function loadAll() {
      const token = document.getElementById('token').value.trim();
      const headers = { Authorization: 'Bearer ' + token };
      const devices = await fetch(adminBase + 'api/admin/devices', { headers }).then(r => r.json());
      const logs = await fetch(adminBase + 'api/admin/logs', { headers }).then(r => r.json());
      const misses = await fetch(adminBase + 'api/admin/misses', { headers }).then(r => r.json());
      if (devices.error) { document.getElementById('devices').textContent = devices.error; return; }
      document.getElementById('devices').innerHTML = '<table><tr><th>设备</th><th>版本</th><th>主机</th><th>系统</th><th>CPU</th><th>更新时间</th></tr>' +
        (devices.items || []).map(item => '<tr><td>' + (item.deviceId || '') + '</td><td>' + (item.appVersion || '') + '</td><td>' +
        ((item.hardware && item.hardware.hostname) || '') + '</td><td>' + ((item.hardware && item.hardware.os) || '') + '</td><td>' +
        ((item.hardware && item.hardware.cpu) || '') + '</td><td>' + (item.updatedAt || '') +
        '</td></tr><tr><td colspan="6"><pre>' + JSON.stringify(item.hardware || item, null, 2) + '</pre></td></tr>').join('') + '</table>';
      document.getElementById('logs').innerHTML = (logs.items || []).map(item =>
        '<h3>' + (item.deviceId || '') + ' · ' + (item.updatedAt || '') + '</h3><pre>' +
        String(item.text || '').replace(/[&<>]/g, ch => ({'&':'&amp;','<':'&lt;','>':'&gt;'}[ch])) + '</pre>').join('') || '还没有数据';
      document.getElementById('misses').innerHTML = (misses.items || []).map(item => {
        const href = adminBase + 'api/admin/misses/' + encodeURIComponent(item.deviceId) + '/' + encodeURIComponent(item.name) + '?token=' + encodeURIComponent(token);
        const preview = String(item.name || '').endsWith('.png')
          ? '<div><a href="' + href + '" target="_blank"><img src="' + href + '" style="max-width:480px;border:1px solid #2c343c"></a></div>'
          : '<div><a href="' + href + '" target="_blank">打开文本</a></div>';
        return '<h3>' + (item.deviceId || '') + ' · ' + (item.name || '') + '</h3>' + preview;
      }).join('') || '还没有数据';
    }
  </script>
</body>
</html>`;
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
    return send(res, 200, adminPage(), { 'Content-Type': 'text/html; charset=utf-8' });
  }

  if (req.method === 'GET' && pathname === '/api/admin/devices') {
    if (!authorized(req, url)) return sendJson(res, 401, { error: 'unauthorized' });
    return sendJson(res, 200, { items: listJsonFiles(DEVICE_DIR) });
  }

  if (req.method === 'GET' && pathname === '/api/admin/logs') {
    if (!authorized(req, url)) return sendJson(res, 401, { error: 'unauthorized' });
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
      ip: req.socket.remoteAddress || '',
    };
    if (pathname === '/api/device') {
      fs.writeFileSync(path.join(DEVICE_DIR, `${deviceId}.json`), JSON.stringify(record, null, 2));
    } else {
      const text = String(payload.text || '');
      fs.writeFileSync(path.join(LOG_DIR, `${deviceId}.json`), JSON.stringify({
        deviceId,
        appVersion: payload.appVersion || '',
        updatedAt: record.updatedAt,
        ip: record.ip,
        text: text.slice(-200000),
      }, null, 2));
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

async function main() {
  try {
    await syncGithub();
  } catch (err) {
    console.log(`GitHub sync skipped: ${err instanceof Error ? err.message : err}`);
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

  http.createServer((req, res) => {
    handle(req, res).catch((err) => {
      console.error(err);
      if (!res.headersSent) sendJson(res, 500, { error: 'server_error' });
    });
  }).listen(PORT, '0.0.0.0', () => {
    console.log(`Serving updates from ${UPDATE_DIR} on http://0.0.0.0:${PORT}`);
    console.log(`Admin page: http://0.0.0.0:${PORT}/admin`);
    console.log(`Admin token file: ${TOKEN_FILE}`);
  });
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
