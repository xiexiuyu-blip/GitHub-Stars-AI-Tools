/* 隔离验收数据：所有 Tauri 调用在浏览器内响应，不访问实际数据库、账号或 AI。 */
export function installFixture(testName, desktopPlatform = 'macos') {
  const windows = desktopPlatform === 'windows';
  // 覆盖 navigator 上的入口。只改一次读取到的 UAData，在 Chrome 下随后读取仍会拿到宿主平台。
  Object.defineProperties(navigator, {
    platform: { configurable: true, value: windows ? 'Win32' : 'MacIntel' },
    userAgentData: { configurable: true, value: Object.freeze({ platform: windows ? 'Windows' : 'macOS' }) },
    userAgent: { configurable: true, value: windows
      ? 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)' : 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)' },
  });
  const dataDir = windows ? 'C:\\夹具 空间\\资料' : '/fixture/data';
  const separator = windows ? '\\' : '/';
  const today = new Date().toISOString();
  const ago = (days) => new Date(Date.now() - days * 86400000).toISOString();
  const items = ['封面工具', '旧版配图工具', '归档海报工具', '待整理工具'].map((title, index) => ({
    id: `fixture:${index + 1}`, fullName: `fixture/${['cover', 'legacy', 'archived', 'pending'][index]}`,
    htmlUrl: `https://example.invalid/${index}`, description: title, language: 'TypeScript', starsCount: 100 - index,
    starredAt: today, pushedAt: index === 1 ? ago(500) : index === 3 ? null : ago(10), archived: index === 2,
    oneLiner: title, form: 'app', scenarioIds: ['design'], readingStatus: 'unread', readingGroup: 'unseen',
    hasCard: index !== 3, confidence: 0.8, cardReview: 'suggested', matchReasons: ['name'], matchStars: 4,
  }));
  const syncTest = testName === 'UI-01' || testName.includes('-sync-');
  const autoSync = testName === '26-sync-auto-today';
  const state = {
    pauseCommit: autoSync,
    pauseReturn: autoSync,
    pendingReads: [],
    delayNext: '',
    failNext: '',
    calls: [],
    pendingPacks: [],
    pendingSearches: [],
    pendingDiscoverSearches: [],
    pendingDiscoverFeeds: [],
    delaySearches: false,
    delayDiscoverSearch: false,
    delayDiscoverFeed: false,
    delayPacks: false,
    failPacks: false,
    pagedLibrary: false,
    pagedInserted: false,
    readmeVersion: 1,
    readmeMissing: false,
    clipboard: '',
    clipboardWrites: [],
    listeners: {},
    callbacks: {},
    nextId: 1,
    items,
  };
  window.__FSL_ACCEPTANCE__ = state;
  // 新 context 不造精选偏好；刷新不覆盖用户已经显式设置的值。
  function makeSpendFixture(storage, key) {
    const defaults = {
      providerConfigured: false, paused: false, pauseAllPaidAi: false, fullScanActive: false,
      onDemandLimit: 0, onDemandUsed: 0, onDemandReserved: 0, onDemandPending: 0,
      backgroundLimit: 0, backgroundUsed: 0, backgroundReserved: 0, backgroundPending: 0,
      rerankUsed: 0, rerankReserved: 0, rerankPending: 0, oldRerank: 0,
      fullScan24h: 0, fullScanReserved: 0, fullScanPending: 0,
      singleRedo24h: 0, singleRedoReserved: 0, singleRedoPending: 0,
      probe24h: 0, probeReserved: 0, probePending: 0, legacy24h: 0, legacyReserved: 0, legacyPending: 0,
      queued: 1, running: 0, failed: 0, estimatedInput: 700, sentReranks: 0, sentProbes: 0,
    };
    const d = {...defaults};
    const uncertain = 'AI 额度：当前无法确认额度与授权状态，为安全起见没有发出付费请求。请重新打开应用，或到「设置 → 额度与自动整理」检查设置。';
    let loaded;
    function read() {
      try {
        const raw = storage.getItem(key);
        if (raw === loaded) return;
        const saved = raw === null ? {} : JSON.parse(raw);
        if (!saved || typeof saved !== 'object' || Array.isArray(saved)) throw new Error();
        const next = {...defaults, ...saved};
        if (Object.entries(defaults).some(([k, v]) => typeof next[k] !== typeof v ||
          (typeof v === 'number' && (!Number.isSafeInteger(next[k]) || next[k] < 0))) ||
          next.onDemandLimit > 2000000) throw new Error();
        Object.assign(d, next);
        loaded = raw;
      } catch { throw new Error(uncertain); }
    }
    function snapshot() {
      read();
      const {providerConfigured, estimatedInput, sentReranks, sentProbes, oldRerank, ...s} = d;
      const allowed = s.onDemandLimit >= 20000;
      const rerankLimit = Math.min(300000, Math.floor(s.onDemandLimit / 2));
      return {...s, rerankLimit,
        onDemandRemaining: allowed ? Math.max(0, s.onDemandLimit - s.onDemandUsed - s.onDemandReserved - s.onDemandPending - oldRerank) : 0,
        backgroundRemaining: Math.max(0, s.backgroundLimit - s.backgroundUsed - s.backgroundReserved - s.backgroundPending - oldRerank),
        rerankRemaining: allowed ? Math.max(0, rerankLimit - s.rerankUsed - s.rerankReserved - s.rerankPending - oldRerank) : 0,
        total24h: s.onDemandUsed + s.backgroundUsed + s.fullScan24h + s.singleRedo24h + s.probe24h + s.legacy24h};
    }
    function put(patch) {
      read();
      storage.setItem(key, JSON.stringify({...d, ...patch}));
      return snapshot();
    }
    const refused = message => ({status:'refused', items:[], noneFit:false, note:null, message, tokens:0});
    function rerank(answer) {
      const s = snapshot(), need = Math.max(10000, d.estimatedInput + 4096);
      if (s.pauseAllPaidAi) return refused('AI 额度：已开启「暂停全部付费 AI」，没有发出新请求。要恢复请到「设置 → 额度与自动整理」点「恢复付费 AI 权限」。');
      if (!d.providerConfigured) return refused('还未配置 AI 服务，本次按本地排序');
      if (!s.onDemandLimit) return refused('AI 额度：按需 AI 额度当前为 0，本次未调用 AI，按本地结果展示。要开启请到「设置 → 额度与自动整理」设置「按需 AI 额度」。');
      if (s.onDemandLimit < 20000) return refused('AI 额度：旧按需额度不足 2 万 token，请到「设置 → 额度与自动整理」重新确认按需额度。');
      if (s.onDemandRemaining < need) return refused(`AI 额度：最近 24 小时按需已用 ${s.onDemandUsed + d.oldRerank}，已预留 ${s.onDemandReserved + s.onDemandPending}。本次需预留约 ${need}，会超过 ${s.onDemandLimit} token 的上限，暂未发送。请稍后再试，或到「设置 → 额度与自动整理」调整按需额度。`);
      if (s.rerankRemaining < need) return refused(`AI 额度：本次需预留约 ${need} token，超过精选剩余额度 ${s.rerankRemaining} token，按本地排序展示。`);
      if (!answer) throw new Error('已授权的验收用例必须准备精选回包');
      // 这是一次已收到回执的合成请求，7 是本例实付，不是发送前的预留。
      put({sentReranks:d.sentReranks + 1, onDemandUsed:d.onDemandUsed + 7, rerankUsed:d.rerankUsed + 7});
      return structuredClone(answer);
    }
    return {
      get data() { read(); return d; }, seed:put, snapshot, rerank,
      budget({tokens}) {
        if (!Number.isSafeInteger(tokens) || tokens < 0 || tokens > 2000000 || (tokens > 0 && tokens < 20000))
          throw new Error('无效的按需额度');
        return put({onDemandLimit:tokens});
      },
      pause({paused}) {
        if (typeof paused !== 'boolean') throw new Error('无效的停付状态');
        return put({pauseAllPaidAi:paused});
      },
      probe() {
        if (snapshot().pauseAllPaidAi) throw new Error('AI 额度：已开启「暂停全部付费 AI」，连接测试也已暂停。请先到「设置 → 额度与自动整理」恢复付费 AI 权限后再测试。');
        if (!d.providerConfigured) throw new Error('还未配置 AI 服务');
        put({sentProbes:d.sentProbes + 1, probe24h:d.probe24h + 2});
        return {model:'fixture',summaryZh:'OK',outputTokens:2};
      },
    };
  }
  const backupFile = 'manual-fixture.sqlite3';
  const pendingRestoreKey = 'fsl.mock.pendingRestore';
  function restoreState() {
    try {
      const pending = sessionStorage.getItem(pendingRestoreKey);
      return pending === null ? 'none' : pending === backupFile ? 'pending' : 'unknown';
    } catch { return 'unknown'; }
  }
  function requestRestore({ fileName }) {
    if (restoreState() !== 'none' || fileName !== backupFile) throw new Error('无法确认恢复状态，请先检查备份。');
    sessionStorage.setItem(pendingRestoreKey, fileName);
  }
  function restartPending(args) {
    const state = restoreState();
    if (state === 'none') throw new Error('没有等待恢复的备份。');
    if (state !== 'pending' || Object.keys(args).length) throw new Error('无法确认恢复状态，请先检查备份。');
    // 只模拟本次提交；不重启浏览器、不删待办、不冒充新进程的完成结果。
    return null;
  }
  const spend = makeSpendFixture(sessionStorage, 'fsl.fixture.spend');
  state.spend = spend;
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async (text) => { state.clipboard = text; state.clipboardWrites.push(text); }, readText: async () => state.clipboard } });
  const tier = (item) => item.archived ? 'archived' : !item.pushedAt ? null : Date.now() - Date.parse(item.pushedAt) > 365 * 86400000 ? 'stale' : 'active';
  const counts = { total: 4, scenarios: { design: 4 }, reading: { unseen: 4, want: 0, tried: 0, in_use: 0, dropped: 0 }, cardState: { done: 3, pending: 1 }, forms: { app: 4 }, maintenance: { active: 1, slow: 0, stale: 1, archived: 1 } };
  const inbox = [];
  const bodies = new Map();
  const linkedSources = new Map();
  const captureLinks = [
    ['https://x.com/fixture/status/42', 'x_post', 'x'],
    ['https://x.com/fixture/status/43', 'x_post', 'x'],
    ['https://github.com/fixture/skills/blob/main/cover/SKILL.md', 'github_skill', 'github'],
    ['https://github.com/fixture/skills/blob/main/other/SKILL.md', 'github_skill', 'github'],
  ];
  const captureRows = (text) => captureLinks.filter(([url]) => text.includes(url)).map(([url, kind, platform]) => ({
    url, normalizedUrl: url, kind, platform, owner: null, name: null, blockedReason: null,
    status: inbox.some((item) => item.normalizedUrl === url) ? 'inbox' : 'new',
  }));
  function inboxEntry({ originalUrl = '', title, platform, canOpenSource }) {
    const id = `capture:${state.nextId++}`;
    const entry = {
      id, title, originalUrl, normalizedUrl: originalUrl || id, sourceContext: '',
      userNote: '', status: 'pending', platform, createdAt: today, repositoryId: null,
      itemType: originalUrl ? 'webpage' : 'document', canOpenSource,
      fetchStatus: originalUrl && platform === 'x' ? 'pending' : 'skipped',
      fetchError: '', quote: '', sources: [],
    };
    inbox.unshift(entry);
    return entry;
  }
  function sourceView(id) {
    const entry = inbox.find((item) => item.id === id);
    const body = bodies.get(id) || '';
    return {
      title: entry.title, originalUrl: entry.originalUrl, body, fetchedExcerpt: '',
      candidates: captureRows(body).filter((row) => row.normalizedUrl !== entry.normalizedUrl).map((row) => ({
        ...row, linked: linkedSources.get(row.normalizedUrl)?.has(id) ?? false,
      })),
    };
  }
  const pagedItems = Array.from({ length: 250 }, (_, idx) => ({
    id: `paged:${idx + 1}`,
    fullName: `fixture/paged-${idx + 1}`,
    htmlUrl: `https://example.invalid/paged/${idx + 1}`,
    description: `分页项目 ${idx + 1}`,
    language: 'TypeScript',
    starsCount: 1000 - idx,
    starredAt: today,
    pushedAt: ago(5),
    archived: false,
    oneLiner: `分页项目 ${idx + 1}`,
    form: 'app',
    scenarioIds: ['design'],
    readingStatus: 'unread',
    readingGroup: 'unseen',
    hasCard: true,
    confidence: 0.9,
    cardReview: 'suggested',
    matchReasons: [],
    matchStars: 0,
  }));
  // UI-04 需要真实跨过一页的边界。保留原第 23 项的插入场景，两个夹具互不影响。
  if (testName === 'UI-04') items.splice(0, items.length, ...pagedItems.slice(0, 81));
  const libraryPages = testName.includes('-lib-pages-');
  if (libraryPages || testName === '30-sync-scroll' || testName.includes('-sync-reselect-')) items.splice(0, items.length, ...pagedItems);
  const seo = testName === '43-sync-thin';
  if (seo) items.splice(0, items.length, ...pagedItems.slice(0, 14).map((item) => ({ ...item, scenarioIds: ['scn-seo'] })));
  const scenarios = [{ id: 'design', slug: 'design', nameZh: '图文设计', count: items.length, sortOrder: 1, thin: false }];
  function libraryCounts() {
    if (!syncTest && !libraryPages && testName !== 'UI-04') return counts;
    const total = items.length;
    const reading = { unseen: 0, want: 0, tried: 0, in_use: 0, dropped: 0 };
    const maintenance = { active: 0, slow: 0, stale: 0, archived: 0 };
    for (const item of items) {
      reading[item.readingGroup]++;
      const key = tier(item);
      if (key) maintenance[key]++;
    }
    const done = items.filter((item) => item.hasCard).length;
    const design = items.filter((item) => item.scenarioIds.includes('design')).length;
    return { total, reading, maintenance, scenarios: { design }, forms: { app: total }, cardState: { done, pending: total - done } };
  }
  let syncedAt = today;
  const auth = { hasToken: true, user: { id: 1, login: 'fixture-user', name: '验收数据', avatarUrl: null, htmlUrl: null } };
  function emit(event, payload) {
    for (const handler of state.listeners[event] || []) state.callbacks[handler]?.({ event, id: 1, payload });
  }
  state.emit = emit;
  state.resolvePacks = () => { for (const pending of state.pendingPacks.splice(0)) pending.resolve(pending.output); };
  state.rejectPacks = () => { for (const pending of state.pendingPacks.splice(0)) pending.reject('验收：交接单生成失败'); };
  const makeFeedItem = (fullName, description, rank = 1) => ({
    rank,
    fullName,
    htmlUrl: `https://github.com/${fullName}`,
    description,
    language: 'TypeScript',
    starsCount: 500 - rank,
    starsDelta: 50,
    deltaLabel: '今日 +50',
    pushedAt: ago(1),
    createdAt: ago(10),
    topics: ['ai'],
    sourceNote: null,
    mine: false,
    inInbox: false,
    fetchedAt: today,
  });
  // 刷新只重载页面，模拟进程必须显式换代。记录与前端 IPC 分开，便于核对实际副作用。
  const clearKey = 'fsl.fixture.local-clear';
  const steps = ['OpenAI 密钥','OpenAI 兼容服务密钥','Anthropic 密钥','检索服务密钥','本机设置','GitHub 令牌','清空进度记录'];
  const clear = JSON.parse(sessionStorage.getItem(clearKey) || '{"phase":"ready","effects":[]}');
  state.clear = clear;
  if (clear.phase !== 'ready' || clear.fresh) items.splice(0);
  if (clear.fresh || clear.phase === 'complete') { auth.hasToken = false; auth.user = null; }
  state.newProcess = () => {
    if (clear.phase !== 'complete') throw new Error('模拟新进程必须等剩余清理结束');
    sessionStorage.setItem(clearKey, JSON.stringify({...clear,phase:'ready',fresh:true}));
  };
  function clearDatabase() {
    if (clear.phase === 'ready') {
      if (restoreState() !== 'none') throw new Error('已有待完成的恢复，本次没有清空资料库。');
      if (state.clearRefusal) throw new Error(state.clearRefusal);
      items.splice(0);
      clear.effects.push('资料库');
    } else if (clear.phase !== 'pending') throw new Error('请勿重复清空');
    const start = clear.effects.length-1;
    for (const step of steps.slice(start)) {
      if (state.failStep === step || (step==='GitHub 令牌' && state.failNext==='clear_github_token')) {
        state.failStep = state.failNext = '';
        break;
      }
      if (step === 'GitHub 令牌') { auth.hasToken = false; auth.user = null; }
      clear.effects.push(step);
    }
    clear.phase = clear.effects.length === steps.length+1 ? 'complete' : 'pending';
    sessionStorage.setItem(clearKey, JSON.stringify(clear));
  }
  function clearStatus() {
    return {phase:clear.phase, completed:clear.effects.slice(1), remaining:steps.slice(clear.effects.length-1)};
  }
  const handlers = {
    get_ai_spend_snapshot: () => spend.snapshot(),
    set_ai_on_demand_budget: args => spend.budget(args),
    set_all_paid_ai_paused: args => spend.pause(args),
    test_ai_connection: () => spend.probe(),
    get_app_settings: () => ({ general: { showWelcomeOnStartup: !!clear.fresh }, sync: { enableAutoSync: autoSync }, ai: { enableAutoSummary: spend.data.backgroundLimit > 0, ...(spend.data.providerConfigured ? {provider:'openai',model:'fixture'} : {}) }, theme: { mode: 'system' } }),
    get_github_auth_state: () => ({ ...auth }),
    clear_ai_api_key: () => null,
    clear_embedding_api_key: () => null,
    clear_app_settings: () => null,
    clear_local_database: clearDatabase,
    clear_github_token: () => { auth.user = null; auth.hasToken = false; },
    save_github_token: () => {
      if (state.reconnectSame) {
        auth.hasToken = true;
        auth.user = { id: 1, login: 'fixture-user', name: '验收数据' };
        return auth.user;
      }
      auth.user = { id: 2, login: 'fixture-second', name: '第二账号' };
      auth.hasToken = true;
      items.splice(0, items.length, { ...items[0], id: 'second:1', fullName: 'fixture/second', oneLiner: '第二账号的工具' });
      return auth.user;
    },
    get_app_identity: () => ({
      displayName: '隔离验收', bundleIdentifier: 'invalid.fixture.desktop',
      appBundleName: windows ? 'Fixture.exe' : 'Fixture.app',
      dmgFilePattern: windows ? 'Fixture_<version>_x64-setup.exe' : 'Fixture_<version>_aarch64.dmg',
      dataDir, configDir: dataDir, databaseFile: 'fixture.db', databasePath: dataDir + separator + 'fixture.db',
      settingsFile: 'fixture.json', settingsPath: dataDir + separator + 'fixture.json',
      credentialService: 'fixture-service', annotationGistFile: 'fixture-marks.json',
      updateEndpoint: '隔离验收', repositoryUrl: 'https://example.invalid/fixture',
    }),
    macos_update_notice: (args) => {
      if (Object.keys(args).length !== 1 || !['config', 'check'].includes(args.mode)) throw new Error('无效的检查模式');
      // 与 Rust 的回执同形：选包与 CPU 由宿主裁决，不从 Win32 / MacIntel 推测。
      const identity = { currentVersion: '2.2.1', architecture: windows ? 'x86_64' : 'aarch64',
        sourceKey: windows ? 'github-releases-v1' : null };
      if (!windows) return { ...identity, status: 'unconfigured', release: null };
      if (args.mode === 'config') return { ...identity, status: 'configured', release: null };
      return { ...identity, status: 'available', release: { version: '2.2.2', tag: 'v2.2.2',
        date: '2026-12-20', summary: '隔离验收：已找到适用的 Windows x64 安装包。' } };
    },
    get_backend_status: () => ({ localClear:clearStatus(), backend: '隔离验收', storage: '测试夹具', worker: '未启动', provider: '无真实服务' }),
    has_ai_api_key: () => spend.data.providerConfigured, has_embedding_api_key: () => false,
    list_repositories: () => ({ items: [], totalCount: 0, limit: 80, offset: 0 }),
    get_repository_filter_counts: () => ({ totalCount: 0, languageCounts: {}, tagCounts: {} }),
    // 对照 Rust，偏少看场景全部有效收藏，筛选栏的数字看当前结果。
    list_scenarios: () => seo
      ? [{ id: 'scn-seo', slug: 'seo', nameZh: '搜索优化', count: items.length, sortOrder: 1, thin: items.length <= 14 }]
      : scenarios,
    preview_capture: ({ text }) => {
      const rows = captureRows(text);
      const fresh = rows.filter((row) => row.status === 'new').length;
      return { rows, counts: { new: fresh, starred: 0, blocked: 0, inbox: rows.length - fresh } };
    },
    commit_capture_batch: ({ text }) => {
      const rows = captureRows(text);
      const fresh = rows.filter((row) => row.status === 'new');
      for (const row of fresh) {
        inboxEntry({ originalUrl: row.url, title: row.url, platform: row.platform, canOpenSource: row.kind === 'x_post' });
      }
      const skipped = rows.length - fresh.length;
      return { created: fresh.length, skipped, alreadyInInbox: skipped, alreadyStarred: 0, blocked: 0, duplicateBatch: false, linksFound: rows.length };
    },
    list_inbox: ({ status = 'pending', limit = 100, offset = 0 }) => {
      const found = inbox.filter((item) => item.status === status);
      return { items: found.slice(offset, offset + limit), totalCount: found.length, counts: { pending: inbox.length, ready: 0, failed: 0, archived: 0 } };
    },
    fetch_inbox_pending: ({ id }) => {
      const pending = inbox.filter((item) => id ? item.id === id : item.fetchStatus === 'pending');
      for (const item of pending) {
        item.fetchStatus = 'failed';
        item.fetchError = '帖子不存在、已删除或需要登录才能看';
      }
      return { done: 0, skipped: 0, failed: pending.length, remaining: 0 };
    },
    save_capture_source: ({ request }) => {
      const { text, sourceUrl, sourcePlatform } = request;
      const existing = inbox.find((item) => sourceUrl ? item.originalUrl === sourceUrl : !item.originalUrl && bodies.get(item.id) === text);
      const entry = existing ?? inboxEntry({
        originalUrl: sourceUrl,
        title: sourceUrl ?? text.split('\n')[0],
        platform: sourcePlatform,
        canOpenSource: true,
      });
      if (!bodies.get(entry.id)) {
        bodies.set(entry.id, text);
        entry.hasSourceBody = Boolean(text);
        entry.quote = text;
      }
      return { sourceId: entry.id, created: !existing, duplicateSubmission: false };
    },
    get_capture_source: ({ id }) => sourceView(id),
    save_capture_source_body: ({ id, text }) => {
      const item = inbox.find((entry) => entry.id === id);
      bodies.set(id, text);
      item.hasSourceBody = true;
      item.quote = text;
      return sourceView(id);
    },
    collect_capture_candidates: ({ id, urls }) => {
      let created = 0;
      let linked = 0;
      for (const row of sourceView(id).candidates.filter((candidate) => urls.includes(candidate.normalizedUrl))) {
        let item = inbox.find((entry) => entry.normalizedUrl === row.normalizedUrl);
        if (!item) {
          item = inboxEntry({ originalUrl: row.url, title: row.url, platform: row.platform, canOpenSource: false });
          created++;
        }
        const origins = linkedSources.get(row.normalizedUrl) ?? new Set();
        if (!origins.has(id)) {
          origins.add(id);
          linkedSources.set(row.normalizedUrl, origins);
          item.sources = [...origins].map((originId) => ({ id: originId, title: inbox.find((entry) => entry.id === originId).title }));
          linked++;
        }
      }
      return { created, linked, source: sourceView(id) };
    },
    get_today_view: () => {
      const { total, reading, cardState } = libraryCounts();
      return { picks: items.slice(0, 3), weekNew: [...items], counts: { total, unseen: reading.unseen, weekNew: total, cardsPending: cardState.pending, cardsSuggested: cardState.done }, syncedAt };
    },
    set_library_reading: ({ ids, group }) => {
      if (state.readingFailure === 'zero') return 0;
      if (state.readingFailure === 'reject') throw new Error('隔离验收：保存失败');
      const statuses = { unseen: 'unread', want: 'want_to_try', tried: 'tried', in_use: 'in_use', dropped: 'deprecated' };
      if (!statuses[group]) throw new Error('无效的阅读状态');
      let changed = 0;
      items.forEach((item, index) => {
        if (!ids.includes(item.id)) return;
        items[index] = { ...item, readingGroup: group, readingStatus: statuses[group] };
        changed++;
      });
      return changed;
    },
    list_library_view: ({ filters = {} }) => {
      if (state.pagedLibrary) {
        const limit = Number(filters.limit) || 80;
        const offset = Number(filters.offset) || 0;
        if (offset > 0 && !state.pagedInserted) {
          state.pagedInserted = true;
          pagedItems.unshift({
            ...pagedItems[0],
            id: 'paged:0',
            fullName: 'fixture/paged-0',
            oneLiner: '新插入的分页项目 0',
          });
        }
        const slice = pagedItems.slice(offset, offset + limit);
        const total = pagedItems.length;
        return {
          items: slice,
          totalCount: total,
          counts: {
            total,
            scenarios: { design: total },
            reading: { unseen: total, want: 0, tried: 0, in_use: 0, dropped: 0 },
            cardState: { done: total, pending: 0 },
            forms: { app: total },
            maintenance: { active: total, slow: 0, stale: 0, archived: 0 },
          },
        };
      }
      let found = items.filter((item) => !filters.maintenance || tier(item) === filters.maintenance);
      if (filters.scenario) found = found.filter((item) => item.scenarioIds.includes(filters.scenario));
      if (filters.keyword) found = found.filter((item) => `${item.fullName} ${item.oneLiner}`.includes(filters.keyword));
      if (filters.cardState === 'pending') found = found.filter((item) => !item.hasCard);
      if (filters.cardState === 'done') found = found.filter((item) => item.hasCard);
      if (filters.reading) found = found.filter((item) => item.readingGroup === filters.reading);
      const { offset = 0, limit = 80 } = filters;
      const rows = found.slice(offset, offset + limit);
      const retainedId = filters.selectedId && !rows.some((row) => row.id === filters.selectedId)
        ? found.find((item) => item.id === filters.selectedId)?.id : undefined;
      const totals = libraryCounts();
      if (seo) totals.scenarios = { 'scn-seo': found.length };
      return { items: rows, retainedId, totalCount: found.length, counts: totals };
    },
    list_discover: ({ scenarioId = null }) => ({ scenarios: [], selected: scenarioId, candidates: [] }),
    list_discover_feed: ({ feedId = 'trending_daily', language = null }) => {
      const feedKey = language ? `${feedId}:${language}` : feedId;
      const feedItems = feedId === 'trending_daily'
        ? [makeFeedItem('fixture/daily-star', '今日飙升示例项目', 1)]
        : feedId === 'trending_weekly'
          ? [makeFeedItem('fixture/weekly-star', '本周热门示例项目', 1)]
          : [makeFeedItem(`fixture/${feedId}-star`, `${feedId} 示例项目`, 1)];
      const output = { feedId, language, feedKey, lastFetchedAt: today, usedFallback: false, message: null, items: feedItems };
      if (state.delayDiscoverFeed) {
        return new Promise((resolve, reject) => state.pendingDiscoverFeeds.push({ feedId, language, output, resolve, reject }));
      }
      return output;
    },
    search_discover_github: ({ query = '' }) => {
      const output = {
        query,
        totalCount: 1,
        items: [makeFeedItem(`fixture/search-${query}`, `搜索结果 ${query}`, 1)],
        message: null,
        rateLimitResetAt: null,
      };
      if (state.delayDiscoverSearch) {
        return new Promise((resolve, reject) => state.pendingDiscoverSearches.push({ query, output, resolve, reject }));
      }
      return output;
    },
    get_item_progress: ({accountId, repoId}) => {
      if (accountId !== String(auth.user?.id) || state.switched) throw new Error('账号已经切换');
      const hasCard = !!items.find(item => item.id === repoId)?.hasCard;
      return { accountId, repoId, version: 'v1', hasCard, readme: {state:'done'}, classify: {state:'done'},
        queue: {state:hasCard?'done':'none'}, card: {state:hasCard?'done':'none'}, ...state.progress?.[repoId] };
    },
    retry_item_step: (args) => {
      if (!state.retryItem) throw new Error('此项无需再试');
      return state.retryItem(args);
    },
    get_library_detail: ({ id }) => ({ ...(items.find((item) => item.id === id) ?? state.removed?.find((item) => item.id === id)), whatItIs: state.progress && state.readmeMissing ? '只有 GitHub 简介，没有 README：用于测试的项目' : syncTest ? `详情版本 ${state.readmeVersion} · ${id}` : '隔离验收：用于制作封面和海报。', capabilities: ['批量制作封面'], problemsSolved: ['制作封面'], useWhen: ['准备图文素材'], notFor: ['不支持视频剪辑'], howToTry: '打开演示，导入一张图片。', integratesWith: [], alternativesHint: [], inspirationForFox: null, risks: ['请先用测试素材试用'], license: 'MIT', maturity: null, zhFriendly: true, keywords: ['封面'], topics: ['design'], forksCount: 1, readmeExcerpt: null }),
    get_repository_detail: () => ({ readme: state.readmeMissing ? null : { rawMarkdown: state.readmeMarkdown ?? `# 隔离项目说明\n\nREADME验收版本${state.readmeVersion}\n\n用于制作封面。`, sourcePath: state.readmeSourcePath ?? 'README.md' } }),
    get_ai_automation: () => ({ enabled: (spend.data.backgroundLimit > 0 || spend.data.fullScanActive) && !spend.data.paused && !spend.data.pauseAllPaidAi, dailyBudgetTokens: spend.data.backgroundLimit, paused: spend.data.paused, pauseReason: null, tokens24h: spend.snapshot().total24h, budgetRemaining: spend.snapshot().backgroundRemaining, queued: spend.data.queued, running: spend.data.running, failed: spend.data.failed, providerConfigured: spend.data.providerConfigured || !!state.progress, model: spend.data.providerConfigured ? 'fixture' : null, unlimited: spend.data.fullScanActive, fullScan: null, lastFullScan: null, activeRepos: 4, needsOrganizing: 1 }),
    get_ai_queue_status: () => ({ succeeded24h: 0 }),
    get_local_api_status: () => ({ enabled: false, host: '127.0.0.1', port: 39217, listening: false, hasToken: false }),
    list_backups: () => [{fileName:backupFile, kind:'manual', createdAt:'2026-10-03T12:00:00Z', bytes:4096, repositoryCount:1, schemaVersion:'044'}],
    get_backup_status: () => ({ lastAutoAt:null, nextAutoAt:null, lastRestore:null, restoreState:restoreState() }),
    request_restore_backup: requestRestore,
    restart_for_pending_restore: restartPending,
    solve_v2: ({ query }) => {
      const hits = items.map((item) => ({ ...item, matched: ['封面'], missing: [], why: '可处理封面素材', score: 100, fullMatch: true }));
      const byId = new Map(hits.map((hit) => [hit.id, hit]));
      const take = (ids) => ids.map((id) => byId.get(id)).filter(Boolean);
      const shown = state.hitIds ? take(state.hitIds) : hits;
      return {
        query, intents: ['封面'], extras: [], hits: shown, moreHits: take(state.moreIds ?? []),
        preselected: state.defaults ?? items.slice(0, 2).map((item) => item.id), fullMatchCount: shown.length,
        gapIntents: [], suggestedScenarioId: 'design', suggestedScenarioCount: shown.length, pendingMatches: 0,
      };
    },
    open_reading: function () { throw new Error("未能确认该项目为公开 GitHub 内容"); },
    load_reading_image: function () { throw new Error("图片暂时不可用"); },
    star_reading_project: function () { throw new Error("项目或账号已变化"); },
    clear_reading_cache: function () { return null; },
    read_segments: function () { return []; },
    cancel_reading: function () { return false; },
    discover_intent: function () { throw Error('本次没有调用 AI（未配置模型）。请确认要公开搜索的关键词。'); },
    search_public_projects: function () { return {items:[],automatic:false,ticket:''}; },
    verify_public_projects: function () { return {items:[],ticket:''}; },
    cancel_discovery: function () { return null; },
    list_discovery_marks: function () {return [];},
    discovery_channels: function () {return {channels:[]};},
    check_local_search: function () { throw new Error('本机服务未启动，请先开启本地接口。'); },
    get_solve_feedback: ({ ids }) => {
      if (!ids.length || ids.length > 32) throw new Error('请核对候选范围');
      return items.filter(item => ids.includes(item.id)).map(({ id, readingGroup, archived }) =>
        ({ id, readingGroup, archived, trialNote: null }));
    },
    solve_rerank_v2: () => spend.rerank(state.rerankOutput),
    scan_local_capabilities: () => [],
    copy_item_for_codex: ({ repoId, problem }) => problem
      ? `工具 ${repoId} 任务：${problem.match(/^[^。！？\n]*[。！？]?/u)[0]}` : `工具 ${repoId}`,
    build_reference_pack_v2: ({ request, format }) => {
      const mode = request.mode === 'direct' ? 'direct' : 'use_tools';
      const tools = request.items.map((item, n) => ({
        ...item, rank: n + 1, fullName: items.find((i) => i.id === item.repoId)?.fullName,
      }));
      const body = mode === 'direct' ? '## 先这样做' : tools.map((item) => `${item.rank}. ${item.fullName}${item.why ? ` — ${item.why}` : ''}`).join('\n');
      const summary = request.problem.match(/^[^。！？\n]*[。！？]?/u)[0];
      const content = format === 'json'
        ? JSON.stringify({ schema: 'fox-stars-lab.handoff/2', task: { problem: request.problem, mode }, items: tools })
        : format === 'agents'
          ? `# 交接单（长期放在工作文件夹里）：${summary}\n\n${body}\n\n## 工作规则`
          : `# 当前交接单\n\n任务：${request.problem}\n\n${body}`;
      const output = { format, content, itemCount: tools.length, missing: [], warnings: [] };
      if (state.failPacks) return Promise.reject('验收：交接单生成失败');
      if (state.delayPacks) return new Promise((resolve, reject) => state.pendingPacks.push({ resolve, reject, output }));
      return output;
    },
    search_command_palette: ({ query }) => {
      const output = items.filter((item) => item.fullName.includes(query) || item.oneLiner.includes(query)).map((item) => ({ kind: 'repository', id: item.id, title: item.fullName, subtitle: item.oneLiner }));
      if (state.delaySearches) return new Promise((resolve, reject) => state.pendingSearches.push({ query, output, resolve, reject }));
      return output;
    },
    confirm_library_card: () => null,
    regenerate_library_card: () => Promise.reject('验收：还没配置 AI 服务'),
    sync_github_stars: async ({ requestId }) => {
      if (state.expireSync) {
        auth.user = null;
        auth.hasToken = false;
        throw new Error('请先连接 GitHub 账号');
      }
      const user = auth.user;
      if (state.pauseCommit) await new Promise((resolve) => { state.commit = resolve; });
      state.readmeVersion += 1;
      const bulk = testName === '33-sync-bulk';
      const inserted = syncTest && !items.some((item) => item.id === 'fixture:sync') ? (bulk ? 251 : 1) : 0;
      if (inserted) {
        syncedAt = new Date().toISOString();
        if (bulk) items.unshift(...pagedItems);
        items.unshift({ ...items[0], id: 'fixture:sync', fullName: 'fixture/new-star', htmlUrl: 'https://example.invalid/new-star', oneLiner: '同步新增的收藏', starredAt: syncedAt });
        if (state.pauseClassification) items[0].scenarioIds = [];
        scenarios[0] = { ...scenarios[0], count: libraryCounts().scenarios.design };
      }
      const total = items.length;
      const accountId = String(user.id);
      const syncCommit = { accountId, requestId, createdCount: inserted };
      const event = { taskId: 'sync-stars', taskType: 'sync', status: 'succeeded', stage: 'done', current: total, total, message: '隔离同步完成', createdAt: syncedAt, syncCommit };
      state.lastSync = event;
      if (!state.omitEvent) emit('task-progress', event);
      // 入库、规则归类、其余 README 完成分别放行。归类无变化不发通知。
      let scenariosChanged = false;
      if (state.pauseClassification) {
        await new Promise((resolve) => { state.classify = resolve; });
        const index = items.findIndex((item) => item.id === 'fixture:sync');
        if (inserted && index >= 0 && !items[index].scenarioIds.includes('design')) {
          items[index] = { ...items[index], scenarioIds: ['design'] };
          scenarios[0] = { ...scenarios[0], count: libraryCounts().scenarios.design };
          state.readmeVersion++;
          scenariosChanged = true;
          if (!state.omitClassification) emit('sync-scenarios-changed', syncCommit);
        }
      }
      if (state.pauseReturn) await new Promise((resolve) => { state.finish = resolve; });
      return { accountId, scenariosChanged, accountLogin: user.login, activeCount: total, createdCount: inserted, updatedCount: total - inserted, removedCount: 0, scannedCount: total };
    },
    get_repository_last_synced_at: () => syncedAt,
    get_repo_community: () => ({ issues: [], discussions: [], fetchedAt: null }),
  };
  window.__TAURI_INTERNALS__ = {
    invoke: async (command, args = {}) => {
      state.calls.push({ command, args });
      if (command === 'plugin:event|listen') { (state.listeners[args.event] ||= []).push(args.handler); return state.nextId++; }
      if (command.startsWith('plugin:')) return null;
      if (state.delayFailure === command) {
        state.delayFailure = '';
        const failure = state.failureMessage ?? 'Token 无效或权限不足（HTTP 401）';
        return new Promise((_, reject) => state.pendingReads.push(() => reject(failure)));
      }
      if (state.failNext === command) {
        state.failNext = '';
        throw new Error('隔离验收：读取失败');
      }
      if (state.delayNext === command) {
        state.delayNext = '';
        const snapshot = structuredClone(handlers[command](args));
        return new Promise((resolve) => state.pendingReads.push(() => resolve(snapshot)));
      }
      if (handlers[command]) return handlers[command](args);
      if (command.startsWith('list_')) return [];
      return null;
    },
    transformCallback: (callback) => { const id = state.nextId++; state.callbacks[id] = callback; return id; },
    unregisterCallback: (id) => { delete state.callbacks[id]; }, convertFileSrc: (path) => path,
    metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' } },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.isTauri = true;
}
