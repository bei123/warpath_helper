(() => {
  const KEY = 'warpath_admin_token';
  const base = location.pathname.slice(0, location.pathname.lastIndexOf('/admin')) + '/api/admin/';
  const tabs = [
    { id: 'devices', name: '设备管理', icon: 'screen', hint: '查看设备配置、客户端版本和最后上报时间' },
    { id: 'logs', name: '运行日志', icon: 'terminal', hint: '时间来自客户端，级别按内容推断' },
    { id: 'misses', name: '未命中记录', icon: 'image', hint: '查看未命中与已学习的竞答截图和文本' },
    { id:'bank', name:'题库管理', icon:'book', hint:'审核共享答案，核对揭晓截图，恢复单题历史版本' },
  ];
  const levels = { all: '全部', error: '错误', warn: '警告', info: '信息' };
  const app = Vue.createApp({
    components: { BankPanel: window.BankPanel },
    data: () => ({
      pendingCount:null,
      tabs, levels, token: '', input: '', loading: false, error: '', updated: '',
      logStats: null, logTotal: 0, tab: 'devices', devices: [], logs: [], misses: [], query: '', device: '', version: '',
      level: 'all', kind: '', page: 1, newest: true, wrap: true, auto: false,
      archived: false, target: '', draft: '', saving: false, detail: null, toast: '', previews: {}, generation: 0,
    }),
    computed: {
      current() { return tabs.find(t => t.id === this.tab); },
      byId() {
        const map = new Map();
        for (const d of this.devices) {
          map.set(d.deviceId, d);
          for (const m of d.members || []) map.set(m.id, d);
        }
        return map;
      },
      deviceIds() {
        return [...new Set([...this.devices, ...this.logs, ...this.misses].map(i => this.primary(i.deviceId)))];
      },
      versions() { return [...new Set(this.devices.map(i => i.appVersion).filter(Boolean))]; },
      paged() { return this.tab === 'logs' && !!this.logStats; },
      logPath() {
        if (this.tab !== 'logs') return 'logs';
        return 'logs?' + new URLSearchParams({ page: this.page, level: this.level,
          device: this.device, q: this.query.trim(), sort: this.newest ? 'desc' : 'asc' });
      },
      resultCount() { return this.paged ? this.logStats[this.level] : this.filtered.length; },
      rows() { return this.logStats ? this.logs : LogView.parseLogs(this.logs); },
      totals() { return { devices: this.devices.filter(d => !d.archived).length, logs: this.logStats ? this.logTotal : this.rows.length, misses: this.misses.length }; },
      needle() { return this.query.trim().toLowerCase(); },
      matches() {
        if(this.tab==='bank') return [];
        const data = this.tab === 'logs' ? this.rows : this[this.tab];
        return data.filter(item => {
          if (this.tab === 'devices' && !!item.archived !== this.archived) return false;
          if (this.device && this.device !== this.primary(item.deviceId)) return false;
          if (this.tab === 'devices' && this.version && this.version !== item.appVersion) return false;
          if (this.tab === 'misses' && this.kind && !item.name.toLowerCase().endsWith(this.kind)) return false;
          if (!this.needle) return true;
          const hw = item.hardware || {};
          return [item.deviceId, item.note, item.members?.map(m => m.id).join(" "), this.hostname(item), item.version, item.appVersion, item.ip, hw.cpu,
            hw.os, item.raw, item.name].some(value => String(value || '').toLowerCase().includes(this.needle));
        });
      },
      counts() {
        if (this.paged) return this.logStats;
        const counts = { all: this.matches.length, info: 0, warn: 0, error: 0 };
        if (this.tab === 'logs') for (const row of this.matches) counts[row.level]++;
        return counts;
      },
      filtered() {
        if (this.paged) return this.logs;
        if (this.tab !== 'logs') return this.matches;
        const rows = this.level === 'all' ? this.matches : this.matches.filter(r => r.level === this.level);
        return this.newest ? rows : rows.slice().sort((a, b) => a.order - b.order ||
          a.deviceId.localeCompare(b.deviceId) || a.index - b.index);
      },
      perPage() { return { devices: 15, logs: 50, misses: 24, bank:20 }[this.tab]; },
      pages() { return Math.max(1, Math.ceil(this.resultCount / (this.paged ? 100 : this.perPage))); },
      visible() { return this.paged ? this.logs : this.filtered.slice((this.page - 1) * this.perPage, this.page * this.perPage); },
      filters() { return [this.archived, this.tab, this.query, this.device, this.level, this.kind, this.version, this.newest]; },
    },
    watch: {
      filters() { this.page = 1; },
      logPath() { this.scheduleLogs(); },
      pages(n) { this.page = Math.min(this.page, n); },
      visible() {
        this.$refs.body?.scrollTo(0, 0);
        if (this.tab === 'misses' || this.batch) this.resetPreview();
      },
    },
    mounted() {
      const token = sessionStorage.getItem(KEY);
      if (token) this.load(token);
      this.timer = setInterval(() => {
        if (this.auto && this.tab === 'logs' && this.token && !document.hidden && !this.detail) this.load(this.token, true);
      }, 30000);
    },
    beforeUnmount() { clearTimeout(this.logTimer); clearInterval(this.timer); clearTimeout(this.notice); this.resetPreview(); },
    methods: {
      scheduleLogs() {
        clearTimeout(this.logTimer);
        if (!this.paged || !this.token) return;
        this.logTimer = setTimeout(() => {
          if (!this.paged || !this.token) return;
          if (this.loading) return this.scheduleLogs();
          this.load(this.token, true);
        }, 250);
      },
      parts: LogView.parts,
      hostname(item) { return this.byId.get(item.deviceId)?.hardware?.hostname || item.deviceId; },
      label(id) { const name = this.hostname({ deviceId: id }); return name === id ? id : name + ' · ' + id; },
      time(value) {
        const date = new Date(value);
        return !value || isNaN(date) ? '—' : date.toLocaleString('zh-CN', { hour12: false });
      },
      ram(item) {
        const n = Number(item.hardware?.ramBytes);
        return n > 0 ? (n / 1073741824).toFixed(1) + ' GB' : '—';
      },
      reset() { this.archived = false; this.query = this.device = this.kind = this.version = ''; this.level = 'all'; this.page = 1; },
      go(tab, device = '') { this.reset(); this.tab = tab; this.device = device; this.close(); },
      async bankRequest(path, signal, body) {
        if (path.startsWith('misses/')) return this.request(path,this.token,true,signal);
        const controller = new AbortController();
        const abort = () => controller.abort();
        signal.addEventListener('abort',abort);
        const timer = setTimeout(abort,20000);
        try {
          const res = await fetch(base+path, {
            method: body ? 'POST' : 'GET', signal:controller.signal, cache:'no-store',
            headers:{ Authorization:'Bearer '+this.token, 'Content-Type':'application/json' },
            body:body ? JSON.stringify(body) : undefined,
          });
          if (res.status === 401) throw new Error('unauthorized');
          const data = await res.json();
          if (!res.ok) throw new Error(data.error);
          return data;
        } finally {
          clearTimeout(timer);
          signal.removeEventListener('abort',abort);
        }
      },
      async request(path, token, blob = false, signal) {
        const controller = new AbortController();
        const abort = () => controller.abort();
        signal?.addEventListener('abort', abort);
        const timer = setTimeout(abort, blob ? 30000 : 15000);
        try {
          const res = await fetch(base + path, {
            headers: { Authorization: 'Bearer ' + token }, signal: controller.signal, cache: 'no-store',
          });
          if (res.status === 401) throw new Error('unauthorized');
          if (!res.ok) throw new Error('request');
          if (blob) return await res.blob();
          const payload = await res.json();
          if (!Array.isArray(payload.items)) throw new Error('response');
          if (path.startsWith('logs')) return payload;
          return payload.items.filter(item => typeof item?.deviceId === 'string' && item.deviceId);
        } finally {
          clearTimeout(timer);
          signal?.removeEventListener('abort', abort);
        }
      },
      async load(token, logsOnly = false) {
        if (this.loading || !token) return;
        const generation = this.generation;
        this.loading = true;
        this.error = '';
        try {
          const names = logsOnly ? ['logs'] : ['devices', 'logs', 'misses'];
          const path = this.logPath;
          const lists = await Promise.all(names.map(name => this.request(name === 'logs' ? path : name, token)));
          if (generation !== this.generation) return;
          names.forEach((name, i) => {
            if (name === 'logs') {
              if (path !== this.logPath && this.logStats) return;
              this.logStats = lists[i].counts || null;
              if (this.logStats && (path === 'logs' || (!this.query && !this.device))) this.logTotal = this.logStats.all;
              lists[i] = lists[i].items;
              if (logsOnly && JSON.stringify(lists[i]) === JSON.stringify(this.logs)) return;
            }
            this[name] = lists[i];
          });
          this.token = token;
          this.input = '';
          sessionStorage.setItem(KEY, token);
          this.updated = new Date().toLocaleTimeString('zh-CN', { hour12: false });
        } catch (err) {
          if (generation !== this.generation) return;
          if (err.message === 'unauthorized') {
            this.logout();
            this.error = '管理口令无效或已过期，请重新输入。';
          } else this.error = '数据加载失败，请检查网络后重试。';
        } finally { if (this.generation === generation) this.loading = false; }
      },
      logout() {
        this.generation++; this.pendingCount=null;
        this.go('devices');
        this.resetPreview();
        this.auto = this.loading = false;
        this.token = this.input = this.toast = this.error = this.updated = '';
        this.logStats = null; this.logTotal = 0; this.devices = []; this.logs = []; this.misses = [];
        sessionStorage.removeItem(KEY);
      },
      notify(text) {
        this.toast = text;
        clearTimeout(this.notice);
        this.notice = setTimeout(() => { this.toast = ''; }, 2200);
      },
      format(row) { return this.label(row.deviceId) + ' | ' + row.raw; },
      async copy(text) {
        try { await navigator.clipboard.writeText(text); this.notify('已复制'); }
        catch { this.notify('无法访问剪贴板，请手动选择文本复制'); }
      },
      exportLogs() {
        const text = this.filtered.map(this.format).join('\r\n');
        const link = document.createElement('a');
        link.href = URL.createObjectURL(new Blob(['\ufeff', text], { type: 'text/plain;charset=utf-8' }));
        link.download = 'warpath-logs-' + Date.now() + '.txt';
        link.click();
        setTimeout(() => URL.revokeObjectURL(link.href), 1000);
      },
      primary(id) { return this.byId.get(id)?.deviceId || id; },
      async change(op, id, target = '') {
        if (this.saving || this.loading) return;
        if (op === 'merge' && !confirm('将 ' + id + ' 合并到 ' + target + '？保留所有原始记录，可在主设备详情中撤销。')) return;
        this.saving = true;
        const generation = this.generation;
        try {
          const res = await fetch(base + 'devices', {
            method: 'POST', headers: { Authorization: 'Bearer ' + this.token, 'Content-Type': 'application/json' },
            body: JSON.stringify({ op, id, target, note: this.draft }),
          });
          if (generation !== this.generation) return;
          if (res.status === 401) return this.logout();
          if (!res.ok) throw new Error();
          this.close();
          await this.load(this.token);
          if (!this.error) this.notify('已保存');
        } catch {
          alert('未能保存，请刷新后重试');
        } finally { this.saving = false; }
      },
      show(item) { this.target = ''; this.draft = item.note || ''; this.detail = item; this.$refs.modal.showModal(); },
      close() { this.$refs.modal?.close(); this.detail = null; },
      key(item) { return item.deviceId + '/' + item.name; },
      png(item) { return /\.png$/i.test(item.name); },
      resetPreview() {
        this.batch?.abort();
        this.batch = null;
        for (const entry of Object.values(this.previews)) if (entry.url) URL.revokeObjectURL(entry.url);
        this.previews = {};
        if (this.tab !== 'misses' || !this.token) return;
        this.batch = new AbortController();
        const queue = this.visible.filter(this.png);
        const signal = this.batch.signal;
        const next = async () => {
          while (queue.length && !signal.aborted) await this.preview(queue.shift(), signal);
        };
        for (let i = 0; i < 3; i++) next();
      },
      async preview(item, signal = this.batch.signal) {
        const key = this.key(item);
        this.previews[key] = {};
        try {
          const path = 'misses/' + encodeURIComponent(item.deviceId) + '/' + encodeURIComponent(item.name);
          const blob = await this.request(path, this.token, true, signal);
          if (signal.aborted) return;
          if (this.png(item)) this.previews[key] = { url: URL.createObjectURL(blob.slice(0, blob.size, 'image/png')) };
          else {
            const text = await blob.text();
            if (!signal.aborted) this.previews[key] = { text };
          }
        } catch (err) {
          if (signal.aborted) return;
          if (err.message === 'unauthorized') return this.logout();
          this.previews[key] = { failed: true };
        }
      },
      async openMiss(item) {
        const key = this.key(item);
        if (this.png(item) && !this.previews[key]?.url) return this.preview(item);
        this.show(item);
        if (!this.previews[key] || this.previews[key].failed) await this.preview(item);
      },
    },
  });
  app.mount('#app');
})();
