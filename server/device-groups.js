// Only admin actions write metadata. Never trust grouping fields in telemetry.
function changeGroup(meta, ids, action) {
  const { id, target, op, note } = action || {};
  if (!ids.has(id)) return false;
  const entry = meta.get(id) || {};
  const hasMembers = [...meta.values()].some(row => row.parent === id);
  if (op === 'merge') {
    if (!ids.has(target) || id === target || hasMembers || entry.parent ||
        entry.archived || meta.get(target)?.parent || meta.get(target)?.archived) return false;
    entry.parent = target;
  } else if (op === 'split' && entry.parent) {
    delete entry.parent;
  } else if (op === 'note' && typeof note === 'string' && note.length <= 80) {
    entry.note = note.trim();
  } else if (op === 'archive' && !entry.parent && !hasMembers) {
    entry.archived = true;
  } else if (op === 'restore' && entry.archived) {
    delete entry.archived;
  } else return false;
  meta.set(id, entry);
  return true;
}

function groupDevices(rows, meta) {
  // listJsonFiles supplies newest first. Keep the chosen primary ID even
  // when an older installation sends the most recent report.
  const ids = new Set(rows.map(r => r.deviceId));
  const groups = new Map();
  for (const row of rows) {
    if (!row.deviceId) continue;
    const parent = meta.get(row.deviceId)?.parent;
    const id = ids.has(parent) ? parent : row.deviceId;
    if (!groups.has(id)) {
      const settings = meta.get(id) || {};
      groups.set(id, { ...row, deviceId: id, latestId: row.deviceId,
        note: settings.note || '', archived: !!settings.archived, members: [] });
    }
    groups.get(id).members.push({ id: row.deviceId, version: row.appVersion,
      firstSeen: row.firstSeen || row.updatedAt, updatedAt: row.updatedAt });
  }
  return [...groups.values()];
}
module.exports = { changeGroup, groupDevices };
