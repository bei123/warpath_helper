// Devices send a snapshot, not an append-only stream. Never merge snapshots.
(function (root) {
  const stamp = /^\[(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|[+-]\d\d:\d\d)?)\]\s*/;

  function severity(text) {
    if (/\b(error|fatal|panic|exception|failed|failure)\b|失败|错误|异常|崩溃|无法|拒绝/i.test(text)) return 'error';
    if (/\b(warn(ing)?|timeout|retry)\b|警告|重试|超时|未找到|未命中|未识别|暂停|跳过/i.test(text)) return 'warn';
    return 'info';
  }

  function parseLogs(snapshots) {
    const result = [];
    for (const item of snapshots) {
      let time = '', group = 0, order = Date.parse(item.updatedAt) || 0;
      const lines = String(item.text || '').split(/\r?\n/);
      lines.forEach((raw, index) => {
        if (!raw.trim()) return;
        const match = stamp.exec(raw);
        const valid = match && Number.isFinite(Date.parse(match[1]));
        if (valid) {
          group = index;
          time = match[1];
          order = Date.parse(time);
        }
        const text = valid ? raw.slice(match[0].length) : raw;
        result.push({ deviceId: item.deviceId, version: item.appVersion, time, order, index, group,
          raw, text, level: severity(text), key: item.deviceId + ':' + index });
      });
    }
    return result.sort((a, b) => b.order - a.order || a.deviceId.localeCompare(b.deviceId) || b.group - a.group || a.index - b.index);
  }

  function parts(text, query) {
    if (!query) return [text];
    const escaped = query.replace(/[.*+?^$()|[\]{}\\]/g, '\\$&');
    return text.split(new RegExp('(' + escaped + ')', 'gi'));
  }

  const api = { parseLogs, severity, parts };
  if (typeof module !== 'undefined') module.exports = api;
  else root.LogView = api;
})(globalThis);
