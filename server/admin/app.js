(function () {
  const TOKEN_KEY = 'warpath_admin_token';
  const REQUEST_TIMEOUT_MS = 15000;
  const PREVIEW_TIMEOUT_MS = 30000;
  const PREVIEW_CONCURRENCY = 3;

  function apiBase() {
    const path = location.pathname || '/';
    const index = path.lastIndexOf('/admin');
    if (index < 0) return '/';
    const base = path.slice(0, index);
    return (base || '') + '/';
  }

  function formatTime(value) {
    if (!value) return '-';
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return String(value);
    return date.toLocaleString('zh-CN', { hour12: false });
  }

  function formatSize(bytes) {
    const size = Number(bytes) || 0;
    if (size < 1024) return size + ' B';
    if (size < 1024 * 1024) return (size / 1024).toFixed(1) + ' KB';
    return (size / (1024 * 1024)).toFixed(1) + ' MB';
  }

  function formatRam(item) {
    const bytes = Number(item && item.hardware && item.hardware.ramBytes);
    if (!bytes) return '-';
    return (bytes / (1024 * 1024 * 1024)).toFixed(1) + ' GB';
  }

  async function fetchWithTimeout(url, options, timeoutMs) {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), timeoutMs);
    try {
      return await fetch(url, { ...options, signal: controller.signal });
    } finally {
      clearTimeout(timer);
    }
  }

  Vue.createApp({
    data() {
      return {
        token: sessionStorage.getItem(TOKEN_KEY) || '',
        tokenInput: '',
        authed: false,
        loading: false,
        loginError: '',
        loadError: '',
        tab: 'devices',
        query: '',
        devices: [],
        logs: [],
        misses: [],
        openedDevice: '',
        missUrls: {},
        missLoading: {},
        missFailed: {},
      };
    },
    computed: {
      filteredDevices() {
        return this.devices.filter((item) => this.matches(item, [
          item.deviceId,
          item.appVersion,
          item.ip,
          this.hardwareValue(item, 'hostname'),
          this.hardwareValue(item, 'cpu'),
        ]));
      },
      filteredLogs() {
        return this.logs.filter((item) => this.matches(item, [
          item.deviceId,
          item.appVersion,
          item.text,
        ]));
      },
      filteredMisses() {
        return this.misses.filter((item) => this.matches(item, [
          item.deviceId,
          item.name,
        ]));
      },
    },
    watch: {
      tab(value) {
        if (value === 'misses') this.$nextTick(() => this.observeMisses());
      },
      filteredMisses() {
        if (this.tab === 'misses') this.$nextTick(() => this.observeMisses());
      },
    },
    mounted() {
      this.previewQueue = [];
      this.previewActive = 0;
      this.missObserver = null;
      if (this.token) this.loginWithToken(this.token);
    },
    beforeUnmount() {
      this.stopMissObserver();
      this.revokeMissUrls();
    },
    methods: {
      formatTime,
      formatSize,
      formatRam,
      pretty(value) {
        return JSON.stringify(value, null, 2);
      },
      hardwareValue(item, key) {
        return item && item.hardware ? item.hardware[key] : '';
      },
      matches(item, fields) {
        if (!this.query) return true;
        const needle = this.query.toLowerCase();
        return fields.some((field) => String(field || '').toLowerCase().includes(needle));
      },
      missKey(item) {
        return item.deviceId + '/' + item.name;
      },
      isPng(item) {
        return String(item.name || '').toLowerCase().endsWith('.png');
      },
      toggleDevice(deviceId) {
        this.openedDevice = this.openedDevice === deviceId ? '' : deviceId;
      },
      headers() {
        return { Authorization: 'Bearer ' + this.token };
      },
      async requestJson(path) {
        const response = await fetchWithTimeout(apiBase() + path, { headers: this.headers() }, REQUEST_TIMEOUT_MS);
        const payload = await response.json().catch(() => ({ error: 'invalid_json' }));
        if (!response.ok) {
          const error = new Error(payload.error || 'request_failed');
          error.status = response.status;
          throw error;
        }
        return payload;
      },
      async login() {
        this.loginError = '';
        try {
          await this.loginWithToken(this.tokenInput.trim());
        } catch (err) {
          this.loginError = '暂时无法连接管理接口';
        }
      },
      async loginWithToken(token) {
        if (!token) {
          this.loginError = '请输入管理口令';
          return;
        }
        this.loading = true;
        this.token = token;
        try {
          await this.loadAll();
          this.authed = true;
          sessionStorage.setItem(TOKEN_KEY, token);
          this.tokenInput = '';
        } catch (err) {
          this.authed = false;
          this.token = '';
          sessionStorage.removeItem(TOKEN_KEY);
          this.loginError = err && err.status === 401 ? '口令不正确' : '暂时无法连接管理接口';
        } finally {
          this.loading = false;
        }
      },
      logout() {
        this.stopMissObserver();
        this.revokeMissUrls();
        this.authed = false;
        this.token = '';
        this.tokenInput = '';
        this.devices = [];
        this.logs = [];
        this.misses = [];
        this.openedDevice = '';
        this.tab = 'devices';
        sessionStorage.removeItem(TOKEN_KEY);
      },
      async refresh() {
        try {
          await this.loadAll();
        } catch (err) {
          // loadAll already records the error state.
        }
      },
      async loadAll() {
        this.loadError = '';
        this.loading = true;
        try {
          const [devices, logs, misses] = await Promise.all([
            this.requestJson('api/admin/devices'),
            this.requestJson('api/admin/logs'),
            this.requestJson('api/admin/misses'),
          ]);
          this.devices = devices.items || [];
          this.logs = logs.items || [];
          this.misses = misses.items || [];
          this.revokeMissUrls();
          if (this.tab === 'misses') this.$nextTick(() => this.observeMisses());
        } catch (err) {
          if (err && err.status === 401) {
            this.logout();
            this.loginError = '口令已失效，请重新输入';
          } else if (this.authed) {
            this.loadError = '刷新失败，请稍后重试';
          }
          throw err;
        } finally {
          this.loading = false;
        }
      },
      stopMissObserver() {
        if (this.missObserver) {
          this.missObserver.disconnect();
          this.missObserver = null;
        }
        this.previewQueue = [];
      },
      revokeMissUrls() {
        Object.values(this.missUrls).forEach((url) => URL.revokeObjectURL(url));
        this.missUrls = {};
        this.missLoading = {};
        this.missFailed = {};
      },
      observeMisses() {
        this.stopMissObserver();
        if (!this.authed) return;
        this.missObserver = new IntersectionObserver((entries) => {
          entries.forEach((entry) => {
            if (!entry.isIntersecting) return;
            const key = entry.target.getAttribute('data-miss-key');
            this.queueMissPreview(key);
            this.missObserver.unobserve(entry.target);
          });
        }, { rootMargin: '240px' });
        document.querySelectorAll('[data-miss-key]').forEach((node) => this.missObserver.observe(node));
      },
      queueMissPreview(key) {
        if (!key || this.missUrls[key] || this.missLoading[key] || this.missFailed[key]) return;
        this.missLoading = { ...this.missLoading, [key]: true };
        this.previewQueue.push(key);
        this.pumpMissQueue();
      },
      pumpMissQueue() {
        while (this.previewActive < PREVIEW_CONCURRENCY && this.previewQueue.length) {
          const key = this.previewQueue.shift();
          this.previewActive += 1;
          this.loadOneMiss(key).finally(() => {
            this.previewActive -= 1;
            this.pumpMissQueue();
          });
        }
      },
      async loadOneMiss(key) {
        const item = this.misses.find((entry) => this.missKey(entry) === key);
        if (!item) {
          this.missLoading = { ...this.missLoading, [key]: false };
          return;
        }
        try {
          const response = await fetchWithTimeout(
            apiBase() + 'api/admin/misses/' + encodeURIComponent(item.deviceId) + '/' + encodeURIComponent(item.name),
            { headers: this.headers() },
            PREVIEW_TIMEOUT_MS,
          );
          if (!response.ok) throw new Error('preview_failed');
          const url = URL.createObjectURL(await response.blob());
          this.missUrls = { ...this.missUrls, [key]: url };
        } catch (err) {
          this.missFailed = { ...this.missFailed, [key]: true };
        } finally {
          this.missLoading = { ...this.missLoading, [key]: false };
        }
      },
      async openMiss(item) {
        const key = this.missKey(item);
        if (!this.missUrls[key]) await this.loadOneMiss(key);
        if (this.missUrls[key]) window.open(this.missUrls[key], '_blank', 'noopener');
      },
    },
  }).mount('#app');
})();
