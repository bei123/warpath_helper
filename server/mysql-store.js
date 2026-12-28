'use strict';
const { createHash } = require('node:crypto');
const { severity } = require('./admin/log-view');
const { changeGroup, groupDevices } = require('./device-groups');

const schema = [
  'CREATE TABLE IF NOT EXISTS wh_state (k VARCHAR(100) PRIMARY KEY, v LONGTEXT NOT NULL)',
  'CREATE TABLE IF NOT EXISTS wh_devices (device VARCHAR(80) PRIMARY KEY, first_seen VARCHAR(40) NOT NULL, payload JSON NOT NULL)',
  `CREATE TABLE IF NOT EXISTS wh_logs (
    id BIGINT UNSIGNED PRIMARY KEY AUTO_INCREMENT, device VARCHAR(80) NOT NULL,
    fingerprint BINARY(32) NOT NULL, version VARCHAR(128) NOT NULL,
    stamp VARCHAR(48) NOT NULL, received BIGINT NOT NULL,
    severity VARCHAR(8) NOT NULL, message MEDIUMTEXT NOT NULL,
    UNIQUE KEY dedup(device,fingerprint), KEY by_device(device,id),
    KEY by_level(severity,id), KEY expiry(severity,received)
  )`
];

function hash(text) { return createHash('sha256').update(text).digest('hex'); }

function events(row) {
  const sequenced = typeof row.session === 'string' && /^\d{1,20}-\d{1,12}$/.test(row.session)
    && Number.isSafeInteger(row.sequence) && row.sequence >= 0;
  const seen = new Map();
  const result = [];
  const parts = String(row.text || '').split(/\r?\n(?=\[\d{4}-\d\d-\d\dT)/);
  for (const raw of parts) {
    if (!raw.trim()) continue;
    const match = /^\[([\dT:.Z+-]{10,48})\]\s*/.exec(raw);
    const message = match ? raw.slice(match[0].length) : raw;
    const n = seen.get(raw) || 0;
    seen.set(raw, n + 1);
    result.push([row.deviceId, Buffer.from(hash(JSON.stringify(sequenced ? [row.session, row.sequence + result.length, raw] : [row.appVersion, raw, n])), 'hex'),
      String(row.appVersion || '').slice(0,128), match?.[1] || '', Date.parse(row.updatedAt) || Date.now(),
      severity(message), message]);
  }
  return result;
}

async function writeDevice(db, row, importing = false) {
  await db.execute(`INSERT INTO wh_devices(device,first_seen,payload) VALUES(?,?,?)
    ON DUPLICATE KEY UPDATE payload=${importing ? 'payload' : 'VALUES(payload)'}`,
  [row.deviceId, row.firstSeen || row.updatedAt, JSON.stringify(row)]);
}

async function writeLogs(db, row, importing = false) {
  const key = 'snapshot:' + row.deviceId;
  const digest = hash(JSON.stringify([row.appVersion, row.text, row.ip, row.session, row.sequence]));
  const [last] = await db.execute('SELECT v FROM wh_state WHERE k=?', [key]);
  if (last[0]?.v === digest) return;
  const entries = events(row);
  for (let i = 0; i < entries.length; i += 200) {
    const batch = entries.slice(i, i + 200);
    await db.execute(`INSERT INTO wh_logs(device,fingerprint,version,stamp,received,severity,message)
      VALUES ${batch.map(() => '(?,?,?,?,?,?,?)').join(',')} ON DUPLICATE KEY UPDATE id=id`, batch.flat());
  }
  if (!importing) {
    await db.execute("UPDATE wh_devices SET payload=JSON_SET(payload,'$.ip',?) WHERE device=?", [row.ip, row.deviceId]);
  }
  await db.execute('REPLACE INTO wh_state(k,v) VALUES(?,?)', [key, digest]);
}

function logFilter(params, meta, devices) {
  const clauses = [], args = [];
  const device = params.get('device');
  const q = params.get('q')?.trim().slice(0,256);
  if (device) {
    const ids = [device, ...[...meta].filter(([,v]) => v.parent === device).map(([id]) => id)];
    clauses.push('device IN (' + ids.map(() => '?').join(',') + ')');
    args.push(...ids);
  }
  if (q) {
    const ids = devices.filter(d => String(d.hardware?.hostname || '').toLowerCase().includes(q.toLowerCase())).map(d => d.deviceId);
    clauses.push('(LOCATE(?,LOWER(message)) OR LOCATE(?,LOWER(device)) OR LOCATE(?,LOWER(version))' +
      (ids.length ? ' OR device IN (' + ids.map(() => '?').join(',') + ')' : '') + ')');
    args.push(q.toLowerCase(), q.toLowerCase(), q.toLowerCase(), ...ids);
  }
  return { where: clauses.length ? ' WHERE ' + clauses.join(' AND ') : '', args };
}

async function openStore(env, legacy) {
  if (!env.MYSQL_USER || !env.MYSQL_DATABASE || !env.MYSQL_PASSWORD) throw Error('Missing MySQL configuration');
  const pool = require('mysql2/promise').createPool({
    host: env.MYSQL_HOST || '127.0.0.1', port: Number(env.MYSQL_PORT || 3306),
    user: env.MYSQL_USER, password: env.MYSQL_PASSWORD, database: env.MYSQL_DATABASE,
    charset: 'utf8mb4', connectionLimit: 6, queueLimit: 100, supportBigNumbers: true
  });
  async function tx(fn) {
    const db = await pool.getConnection();
    try {
      await db.beginTransaction();
      const result = await fn(db);
      await db.commit();
      return result;
    } catch (err) {
      await db.rollback();
      throw err;
    } finally { db.release(); }
  }
  async function meta(db, lock = false) {
    const [rows] = await db.query("SELECT v FROM wh_state WHERE k='groups'" + (lock ? ' FOR UPDATE' : ''));
    return new Map(JSON.parse(rows[0].v));
  }
  async function devices(db) {
    const [rows] = await db.query('SELECT first_seen,payload FROM wh_devices');
    return rows.map(r => ({ ...r.payload, firstSeen: r.first_seen }))
      .sort((a,b) => b.updatedAt.localeCompare(a.updatedAt));
  }
  async function cleanup() {
    for (const level of ['info','warn','error']) {
      const days = Number(level === 'error' ? env.ERROR_LOG_DAYS || 90 : env.LOG_DAYS || 30);
      if (!Number.isInteger(days) || days < 1) throw Error('Invalid retention');
      await pool.execute('DELETE FROM wh_logs WHERE severity=? AND received<? LIMIT 5000',
        [level, Date.now() - days * 86400000]);
    }
  }
  try {
    for (const sql of schema) await pool.query(sql + ' ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin');
    await pool.query("INSERT INTO wh_state(k,v) VALUES('migration-v1','pending') ON DUPLICATE KEY UPDATE k=k");
    await tx(async db => {
      const [rows] = await db.query("SELECT v FROM wh_state WHERE k='migration-v1' FOR UPDATE");
      if (rows[0].v === 'done') return;
      const { devices, logs, groups } = legacy();
      await db.execute("INSERT INTO wh_state(k,v) VALUES('groups',?)", [JSON.stringify([...groups])]);
      for (const row of devices) await writeDevice(db, row, true);
      for (const row of logs) await writeLogs(db, row, true);
      await db.query("UPDATE wh_state SET v='done' WHERE k='migration-v1'");
    });
    await cleanup();
  } catch (err) { await pool.end(); throw err; }
  const timer = setInterval(() => cleanup().catch(e => console.error('Log cleanup failed',e.code)), 3600000);
  timer.unref();
  return {
    close() { clearInterval(timer); return pool.end(); },
    device: row => writeDevice(pool,row),
    logs: row => tx(db => writeLogs(db,row)),
    devices: () => tx(async db => groupDevices(await devices(db), await meta(db))),
    change: action => tx(async db => {
      const groups = await meta(db,true);
      if (!changeGroup(groups,new Set((await devices(db)).map(d => d.deviceId)),action)) return false;
      await db.execute("UPDATE wh_state SET v=? WHERE k='groups'",[JSON.stringify([...groups])]);
      return true;
    }),
    page: params => tx(async db => {
      const { where, args } = logFilter(params, await meta(db), params.get('q') ? await devices(db) : []);
      const [stats] = await db.execute('SELECT severity,COUNT(*) n FROM wh_logs' + where + ' GROUP BY severity',args);
      const counts = { all:0, info:0, warn:0, error:0 };
      for (const r of stats) { counts[r.severity] = Number(r.n); counts.all += Number(r.n); }
      const level = params.get('level');
      const filter = ['info','warn','error'].includes(level);
      const offset = (Math.min(10000000,Math.max(1,parseInt(params.get('page'),10)||1))-1)*100;
      const order = params.get('sort') === 'asc' ? 'ASC' : 'DESC';
      const [items] = await db.execute('SELECT id,device AS deviceId,version,stamp AS time,received,severity AS level,message AS text FROM wh_logs' +
        where + (filter ? (where ? ' AND ' : ' WHERE ') + 'severity=?' : '') +
        ' ORDER BY id ' + order + ' LIMIT 100 OFFSET ' + offset, filter ? [...args,level] : args);
      return { counts, items: items.map(r => ({ ...r, key:String(r.id), raw:r.time ? '[' + r.time + '] ' + r.text : r.text,
        time:r.time || new Date(Number(r.received)).toISOString() })) };
    })
  };
}
module.exports = { openStore, events, logFilter };
