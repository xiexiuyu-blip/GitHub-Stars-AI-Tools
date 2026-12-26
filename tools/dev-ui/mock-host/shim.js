/* 假的 Tauri 后端：让页面在普通浏览器里也能跑起来，用来做界面验收。
 * 所有 invoke 命令都在这里回答。没写的命令：list_* 返回 []，其余返回 null，并在控制台打一行 [mock] 提示。
 * 想看某个页面的真实数据形状，就在 HANDLERS 里补一个。 */
(function () {
  var calls = [];
  window.__MOCK_CALLS__ = calls;

  var USER = { id: 1, login: 'fox', name: 'Fox', avatarUrl: null, htmlUrl: 'https://github.com/fox' };

  var REPOS = [
    { id: 'r1', fullName: 'anthropics/skills', description: 'Public repository for Agent Skills', language: 'Python', htmlUrl: 'https://github.com/anthropics/skills', starsCount: 24500, readingLabel: '没看', oneLiner: '给 Claude 用的技能包合集' },
    { id: 'r2', fullName: 'openai/codex', description: 'Lightweight coding agent that runs in your terminal', language: 'Rust', htmlUrl: 'https://github.com/openai/codex', starsCount: 41200, readingLabel: '想试', oneLiner: '终端里的编程助手' },
    { id: 'r3', fullName: 'coreyhaines31/marketingskills', description: 'Marketing skills for AI agents', language: 'JavaScript', htmlUrl: 'https://github.com/coreyhaines31/marketingskills', starsCount: 3100, readingLabel: '没看', oneLiner: '营销和增长方向的技能集合' },
  ];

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
  const backupFile = 'auto-20261003-101717.sqlite3';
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
  var spend = makeSpendFixture(sessionStorage, 'fsl.mock-host.spend');
  var HANDLERS = {
    get_ai_spend_snapshot: () => spend.snapshot(),
    set_ai_on_demand_budget: args => spend.budget(args),
    set_all_paid_ai_paused: args => spend.pause(args),
    test_ai_connection: () => spend.probe(),
    solve_rerank_v2: () => spend.rerank({status:'ok',items:[],noneFit:true,note:null,message:null,tokens:7}),
    get_app_settings: function () { return { general: { showWelcomeOnStartup: false }, ai: { enableAutoSummary: spend.data.backgroundLimit > 0, ...(spend.data.providerConfigured ? {provider:'openai', model:'fixture'} : {}) } }; },
    get_github_auth_state: function () { return { hasToken: true, user: USER }; },
    clear_local_database: function () {
      if (restoreState() !== 'none') throw new Error('已有待完成的恢复，本次没有清空资料库。');
      sessionStorage.setItem('fsl.mock-host.cleared', '1');
    },
    get_backend_status: function () { return { localClear:{phase:sessionStorage.getItem('fsl.mock-host.cleared') ? 'complete' : 'ready'}, backend: '本地服务已就绪', storage: '本地数据库已就绪', worker: '后台任务队列已就绪', provider: '假后端（界面验收用）' }; },
    get_app_identity: function () { return { productName: 'Fox Stars Lab Dev', identifier: 'com.foxwork.fox-stars-lab.dev', version: '2.2.0', isDev: true }; },
    has_ai_api_key: function () { return spend.data.providerConfigured; },
    has_embedding_api_key: function () { return false; },
    get_health_summary: function () { return '假后端：495 个有效仓库，README 495，摘要 178。'; },
    get_today_actions: function () {
      return { activeRepositories: 495, suggestedCards: 86, failedJobs: 0, starredThisWeek: 4, schemaVersion: '029', topLanguages: [{ language: 'Python', count: 120 }, { language: 'TypeScript', count: 96 }] };
    },
    list_workspace_cards: function () { return { items: REPOS, totalCount: REPOS.length }; },
    get_local_api_status: function () { return { enabled: false, host: '127.0.0.1', port: 39217, listening: false, hasToken: false }; },
    get_backup_status: function () { return { lastAutoAt: '2026-10-03T10:17:17Z', nextAutoAt: '2026-10-04T06:17:17Z', lastRestore: null, restoreState:restoreState() }; },
    request_restore_backup: requestRestore,
    restart_for_pending_restore: restartPending,
    list_backups: function () {
      return [{ fileName: backupFile, kind: 'auto', createdAt: '2026-10-03T10:17:17Z', bytes: 13717504, repositoryCount: 495, schemaVersion: '029' }];
    },
    get_ai_automation: function () {
      var s = spend.snapshot();
      return {enabled:(s.backgroundLimit > 0 || s.fullScanActive) && !s.paused && !s.pauseAllPaidAi, dailyBudgetTokens:s.backgroundLimit, paused:s.paused, pauseReason:null,
        tokens24h:s.total24h, budgetRemaining:s.backgroundRemaining, queued:s.queued, running:s.running, failed:s.failed,
        providerConfigured:spend.data.providerConfigured, model:null, unlimited:s.fullScanActive, fullScan:null, lastFullScan:null, activeRepos:0, needsOrganizing:0};
    },
    list_ai_jobs: function () { return []; },
    list_ranking_board: function () { return []; },
    list_repositories: function () { return { items: [], totalCount: 0, limit: 80, offset: 0 }; },
    list_repository_languages: function () { return []; },
    get_repository_filter_counts: function () { return { totalCount: 0, languageCounts: {}, tagCounts: {} }; },
    plugin_updater_check: function () { return null; },
  };

  /* ---- 新界面（今日 / 资料库 / 找方案 / 收集）用到的命令：数据来自原型 data.json（真实的 492 个仓库） ---- */
  var DATA_PROMISE = null;
  function protoData() {
    if (!DATA_PROMISE) { DATA_PROMISE = fetch('/__mock__/data.json').then(function (r) { return r.json(); }); }
    return DATA_PROMISE;
  }
  var GROUP_TO_STATUS = { unseen: 'unread', want: 'want_to_try', tried: 'tried', in_use: 'in_use', dropped: 'deprecated' };
  var trials = Object.create(null);
  var READING = {}; // id -> group；没设过就是 unseen
  var PRESET_DONE = false;
  function presetReading(items) {
    if (PRESET_DONE) return; PRESET_DONE = true;
    var withCard = items.filter(function (i) { return i.has; });
    if (withCard[0]) READING[withCard[0].id] = 'want';
    if (withCard[1]) READING[withCard[1].id] = 'want';
    if (withCard[2]) READING[withCard[2].id] = 'in_use';
    if (withCard[3]) READING[withCard[3].id] = 'dropped';
  }
  function groupOf(i) { return READING[i.id] || 'unseen'; }
  function toItem(i, scenMap) {
    var g = groupOf(i);
    return {
      id: i.id, fullName: i.n, htmlUrl: 'https://github.com/' + i.n, description: i.d || null, language: i.l || null,
      starsCount: i.s, starredAt: i.t + 'T08:00:00Z', pushedAt: i.p ? i.p + 'T08:00:00Z' : null,
      oneLiner: i.has ? (i.z || null) : null, form: i.form || null,
      scenarioIds: (i.sc || []).slice(), readingStatus: GROUP_TO_STATUS[g], readingGroup: g,
      hasCard: !!i.has, confidence: i.has ? 0.8 : null, cardReview: i.has ? 'suggested' : null,
    };
  }
  function toDetail(i) {
    var base = toItem(i);
    return Object.assign(base, {
      whatItIs: i.has ? (i.sm || i.z || null) : null, capabilities: i.cap || [], problemsSolved: i.pr || [], useWhen: [], notFor: [],
      howToTry: i.how || null, integratesWith: [], alternativesHint: [], inspirationForFox: null, risks: [],
      license: null, maturity: i.mat || null, zhFriendly: i.cn === 1 ? true : (i.cn === 0 ? false : null),
      keywords: (i.cap || []).slice(0, 5), topics: i.tp || [], forksCount: 0,
      readmeExcerpt: i.has ? null : null,
    });
  }
  function tagId(name) { return 'fixture-' + encodeURIComponent(name); }
  function matchesFilters(i, f, skip) {
    if (skip !== 'tag' && f.tag && !(trials[i.id]?.tags || []).some(name=>tagId(name)===f.tag)) return false;
    if (!(skip === 'scenario') && f.scenario && (i.sc || []).indexOf(f.scenario) < 0) return false;
    if (!(skip === 'reading') && f.reading && groupOf(i) !== f.reading) return false;
    var cs = f.cardState || 'done';
    if (!(skip === 'cardState')) { if (cs === 'done' && !i.has) return false; if (cs === 'pending' && i.has) return false; }
    if (!(skip === 'form') && f.form && (i.form || '') !== f.form) return false;
    if (f.keyword) { var k = String(f.keyword).toLowerCase(); var text = [i.n, i.d, i.z, i.sm, (i.tp || []).join(' ')].join(' ').toLowerCase(); if (text.indexOf(k) < 0) return false; }
    return true;
  }
  var NEW_HANDLERS = {
    list_scenarios: function () {
      return protoData().then(function (D) {
        return D.scen.map(function (s, idx) {
          var count = D.items.filter(function (i) { return (i.sc || []).indexOf(s.id) >= 0; }).length;
          return { id: s.id, slug: s.id, nameZh: s.n, sortOrder: idx + 1, count: count, thin: ['ec', 'seo', 'data'].indexOf(s.id) >= 0 && count <= 14 };
        });
      });
    },
    list_library_view: function (args) {
      var f = (args && args.filters) || {};
      return protoData().then(function (D) {
        presetReading(D.items);
        var all = D.items;
        var list = all.filter(function (i) { return matchesFilters(i, f, null); });
        var sort = f.sort || 'starred';
        list.sort(function (a, b) {
          if (sort === 'stars') return b.s - a.s;
          if (sort === 'updated') return (b.p || '').localeCompare(a.p || '');
          return b.t.localeCompare(a.t);
        });
        var limit = f.limit || 80, offset = f.offset || 0;
        var counts = { total: all.length, tags: [], scenarios: {}, reading: { unseen: 0, want: 0, tried: 0, in_use: 0, dropped: 0 }, cardState: { done: 0, pending: 0 }, forms: {} };
        var tags = new Map();
        all.forEach(i => (trials[i.id]?.tags || []).forEach(name=>{
          const id = tagId(name);
          const row = tags.get(id) || {id,name,count:0};
          if (matchesFilters(i,f,'tag')) row.count++;
          tags.set(id,row);
        }));
        counts.tags = Array.from(tags.values()).filter(t=>t.count || t.id===f.tag)
          .sort((a,b)=>b.count-a.count || a.name.localeCompare(b.name) || a.id.localeCompare(b.id));
        D.scen.forEach(function (s) { counts.scenarios[s.id] = all.filter(function (i) { return matchesFilters(i, f, 'scenario') && (i.sc || []).indexOf(s.id) >= 0; }).length; });
        all.filter(function (i) { return matchesFilters(i, f, 'reading'); }).forEach(function (i) { counts.reading[groupOf(i)]++; });
        all.filter(function (i) { return matchesFilters(i, f, 'cardState'); }).forEach(function (i) { counts.cardState[i.has ? 'done' : 'pending']++; });
        all.filter(function (i) { return matchesFilters(i, f, 'form') && i.form; }).forEach(function (i) { counts.forms[i.form] = (counts.forms[i.form] || 0) + 1; });
        return { items: list.slice(offset, offset + limit).map(function (i) { return toItem(i); }), totalCount: list.length, counts: counts };
      });
    },
    get_item_progress: function (args) {
      return protoData().then(function (D) {
        var i = D.items.find(function (x) { return x.id === args.repoId; });
        if (!i) throw new Error('找不到这个项目');
        var none = { state: 'none', retryable: false };
        return { accountId: args.accountId, repoId: i.id, version: 'demo', hasCard: !!i.has,
          readme: none, classify: none, queue: none, card: i.has ? {state:'done'} : none };
      });
    },
    retry_item_step: function () { throw new Error('示例项目没有待办'); },
    get_library_detail: function (args) {
      return protoData().then(function (D) {
        var i = D.items.filter(function (x) { return x.id === (args && args.id); })[0];
        if (!i) throw new Error('找不到这个仓库');
        return Object.assign(toDetail(i), {trial:trials[i.id] || {repoId:i.id,accountId:String(USER.id),connected:true,note:'',tags:[]}});
      });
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
    get_solve_feedback: function (args) {
      if (!args.ids.length) throw new Error('请核对候选范围');
      return args.ids.map(function(id){return {id,readingGroup:READING[id]||'unseen',trialNote:trials[id]?.note,archived:false};});
    },
    save_trial_record: function (args) {
      var req = args.request, before = req.original;
      if (before.accountId !== String(USER.id)) throw new Error('账号已变化');
      return trials[before.repoId] = Object.assign({},before,{note:req.note ?? before.note,tags:req.tags ?? before.tags});
    },
    get_local_capture_record: function () { throw new Error('本机原帖已归档或不存在。'); },
    set_library_reading: function (args) {
      return protoData().then(function () {
        (args.ids || []).forEach(function (id) { READING[id] = args.group; });
        return (args.ids || []).length;
      });
    },
    get_today_view: function () {
      return protoData().then(function (D) {
        presetReading(D.items);
        var core = ['xhs', 'wx', 'dy', 'img', 'vid', 'ppt', 'wr'];
        var cand = D.items.filter(function (i) { return i.has && groupOf(i) === 'unseen'; });
        var picks = [], used = {};
        cand.forEach(function (i) {
          var sc = (i.sc || []).filter(function (s) { return core.indexOf(s) >= 0; })[0];
          if (sc && !used[sc] && picks.length < 3) { used[sc] = true; picks.push(i); }
        });
        cand.forEach(function (i) { if (picks.length < 3 && picks.indexOf(i) < 0) picks.push(i); });
        var asof = new Date(D.asof + 'T12:00:00Z').getTime();
        var week = D.items.filter(function (i) { return new Date(i.t + 'T00:00:00Z').getTime() >= asof - 7 * 864e5; }).slice(0, 8);
        return {
          picks: picks.map(function (i) { return toItem(i); }), weekNew: week.map(function (i) { return toItem(i); }),
          counts: { total: D.items.length, unseen: D.items.filter(function (i) { return groupOf(i) === 'unseen'; }).length, weekNew: week.length,
            cardsPending: D.items.filter(function (i) { return !i.has; }).length, cardsSuggested: D.items.filter(function (i) { return i.has; }).length },
          syncedAt: D.asof + 'T08:00:00Z',
        };
      });
    },
    copy_item_for_codex: function (args) {
      return protoData().then(function (D) {
        var i = D.items.filter(function (x) { return x.id === (args && (args.repoId || args.id)); })[0];
        if (!i) throw new Error('找不到这个参考项目：' + (args && args.repoId));
        return '请参考这个 GitHub 项目：' + i.n + '\n- 链接：https://github.com/' + i.n + '（★' + i.s + '）\n- 它是什么：' + (i.z || i.d || '') + '\n用法：先阅读项目主页和 README，再按我的需求借鉴它的做法；不要直接复制受限许可证的代码；不确定的地方先问我。';
      });
    },
    confirm_library_card: function () { return null; },
    regenerate_library_card: function () { return null; },
  };

  /* ---- 发现 / 社区（卡 17 的命令）：后端合并前先用假数据看界面。项目都是真实存在的，数字是编的，只用来看版式 ---- */
  var DISCOVER_FETCHED = {}; // 场景 id -> 刷新时间
  var DISCOVER_INBOX = {};   // fullName -> true（commit_capture_batch 之后会变成「已在收集箱」）
  var DISCOVER_POOL = [
    { fullName: 'microsoft/markitdown', description: 'Python tool for converting files and office documents to Markdown.', language: 'Python', starsCount: 62400, topics: ['markdown', 'pdf', 'office', 'llm'], pushedAt: '2026-09-28T08:00:00Z' },
    { fullName: 'remotion-dev/remotion', description: 'Make videos programmatically with React', language: 'TypeScript', starsCount: 31200, topics: ['video', 'react', 'animation'], pushedAt: '2026-10-02T08:00:00Z' },
    { fullName: 'marp-team/marp', description: 'The entrypoint of Markdown presentation ecosystem', language: 'TypeScript', starsCount: 9800, topics: ['markdown', 'slides', 'presentation'], pushedAt: '2026-08-14T08:00:00Z' },
    { fullName: 'Stirling-Tools/Stirling-PDF', description: '#1 Locally hosted web application that allows you to perform various operations on PDF files', language: 'Java', starsCount: 58100, topics: ['pdf', 'self-hosted', 'tools'], pushedAt: '2026-10-01T08:00:00Z' },
    { fullName: 'yt-dlp/yt-dlp', description: 'A feature-rich command-line audio/video downloader', language: 'Python', starsCount: 98700, topics: ['youtube', 'video', 'downloader'], pushedAt: '2026-10-03T02:00:00Z' },
    { fullName: 'excalidraw/excalidraw', description: 'Virtual whiteboard for sketching hand-drawn like diagrams', language: 'TypeScript', starsCount: 91500, topics: ['whiteboard', 'diagram', 'drawing'], pushedAt: '2026-09-30T08:00:00Z' },
    { fullName: 'mendableai/firecrawl', description: 'Turn entire websites into LLM-ready markdown or structured data.', language: 'TypeScript', starsCount: 47300, topics: ['crawler', 'scraper', 'llm'], pushedAt: '2026-10-02T20:00:00Z' },
    { fullName: 'slidevjs/slidev', description: null, language: 'TypeScript', starsCount: 38900, topics: [], pushedAt: '2026-07-02T08:00:00Z' },
  ];
  function discoverScenarios() {
    return protoData().then(function (D) {
      return D.scen.map(function (sc, idx) {
        var count = D.items.filter(function (i) { return (i.sc || []).indexOf(sc.id) >= 0; }).length;
        var fetched = DISCOVER_FETCHED[sc.id] || null;
        return { id: sc.id, slug: sc.id, nameZh: sc.n, sortOrder: idx + 1, myCount: count,
          thin: ['ec', 'seo', 'data'].indexOf(sc.id) >= 0 && count <= 14, candidateCount: fetched ? DISCOVER_POOL.length : 0, lastFetchedAt: fetched };
      });
    });
  }
  HANDLERS.list_discover = function (args) {
    return discoverScenarios().then(function (list) {
      var thinFirst = list.slice().sort(function (a, b) { return (Number(b.thin) - Number(a.thin)) || (a.sortOrder - b.sortOrder); });
      var pick = (args && args.scenarioId) || (thinFirst[0] && thinFirst[0].id) || null;
      var cur = list.filter(function (x) { return x.id === pick; })[0];
      var cands = cur && cur.lastFetchedAt ? DISCOVER_POOL.map(function (c, n) {
        return Object.assign({ htmlUrl: 'https://github.com/' + c.fullName, mine: n === 5, inInbox: !!DISCOVER_INBOX[c.fullName], fetchedAt: cur.lastFetchedAt }, c);
      }) : [];
      return { scenarios: list, selected: pick, candidates: cands };
    });
  };
  HANDLERS.refresh_discover = function (args) {
    return new Promise(function (resolve) {
      setTimeout(function () {
        DISCOVER_FETCHED[args.scenarioId] = new Date().toISOString();
        resolve({ scenarioId: args.scenarioId, queries: 2, failedQueries: 0, fetched: DISCOVER_POOL.length, skippedMine: 3, message: null, rateLimitResetAt: null });
      }, 1500);
    });
  };
  var COMMUNITY_FETCHED = {};
  HANDLERS.get_repo_community = function (args) {
    var id = args && args.id;
    if (args && args.refresh) { COMMUNITY_FETCHED[id] = new Date().toISOString(); }
    var fetched = COMMUNITY_FETCHED[id] || null;
    var items = !fetched ? [] : [
      { source: 'hn', title: 'Show HN: I built this to turn my notes into slides', url: 'https://news.ycombinator.com/item?id=1', points: 312, comments: 87, createdAt: '2026-08-02T10:00:00Z', state: null },
      { source: 'hn', title: 'How we use it to automate weekly reports', url: 'https://news.ycombinator.com/item?id=2', points: 96, comments: 31, createdAt: '2026-06-18T10:00:00Z', state: null },
      { source: 'github_issue', title: 'Does it work with Chinese fonts?', url: 'https://github.com/x/y/issues/12', points: null, comments: 24, createdAt: '2026-05-01T10:00:00Z', state: 'closed' },
      { source: 'github_issue', title: 'Windows install fails on Python 3.12', url: 'https://github.com/x/y/issues/48', points: null, comments: 17, createdAt: '2026-09-11T10:00:00Z', state: 'open' },
    ];
    return { repoId: id, fetchedAt: fetched, stale: !fetched, items: items, errors: [] };
  };

  if (!HANDLERS.commit_capture_batch) {
    HANDLERS.commit_capture_batch = function (args) {
      var m = /github\.com\/([^\s/]+\/[^\s/]+)/.exec((args && args.text) || '');
      if (m) { DISCOVER_INBOX[m[1]] = true; }
      return { created: 1, skipped: 0, duplicateBatch: false, alreadyStarred: 0, alreadyInInbox: 0, blocked: 0, linksFound: 1 };
    };
  }
  Object.keys(NEW_HANDLERS).forEach(function (k) { HANDLERS[k] = NEW_HANDLERS[k]; });

  function answer(cmd, args) {
    var name = String(cmd);
    if (name.indexOf('plugin:event|') === 0) { return 1; }
    if (name.indexOf('plugin:') === 0) { return null; }
    if (HANDLERS[name]) { return HANDLERS[name](args || {}); }
    console.info('[mock] 未实现的命令：' + name, args || '');
    return name.indexOf('list_') === 0 ? [] : null;
  }

  /* 真后端桥：serve.py 带了第三个参数时，页面里会有 window.__FSL_REAL_URL__。
   * 这些命令先交给真 Rust 代码（跑在开发库的副本上）回答；它回 {missing:true} 或根本连不上，就退回上面的假数据。
   * 真后端返回的错误是字符串（和 Tauri 一样）：原样 reject，界面会按真实的错误提示显示。 */
  var REAL_URL = window.__FSL_REAL_URL__ || '';
  function realInvoke(cmd, args) {
    return fetch(REAL_URL + '/invoke/' + cmd, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(args || {}) })
      .then(function (r) { return r.json(); })
      .then(function (j) {
        if (j.missing) return { missing: true };
        if (j.err !== undefined) { throw String(j.err); }
        return { value: j.ok };
      });
  }

  var callbackId = 1;
  window.__TAURI_INTERNALS__ = {
    invoke: function (cmd, args) {
      calls.push(String(cmd));
      // 模拟恢复只使用本会话的合成标记，绝不通过开发桥安排或重启宿主。
      const mockRestore = ['list_backups','get_backup_status','request_restore_backup','restart_for_pending_restore'].includes(cmd);
      if (!mockRestore && REAL_URL && String(cmd).indexOf('plugin:') !== 0) {
        return realInvoke(cmd, args).then(function (res) {
          return res.missing ? answer(cmd, args) : res.value;
        }, function (error) {
          if (typeof error === 'string') { return Promise.reject(error); }
          console.warn('[mock] 真后端连不上，退回假数据：' + cmd);
          return answer(cmd, args);
        });
      }
      try { return Promise.resolve(answer(cmd, args)); } catch (error) { return Promise.reject(error); }
    },
    transformCallback: function (callback) {
      var id = callbackId++;
      window['_' + id] = callback;
      return id;
    },
    unregisterCallback: function () {},
    convertFileSrc: function (path) { return path; },
    metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' }, windows: [{ label: 'main' }], webviews: [{ windowLabel: 'main', label: 'main' }] },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: function () {} };
  window.isTauri = true;

  window.addEventListener('error', function (event) {
    console.error('[页面报错] ' + event.message + ' @ ' + (event.filename || '') + ':' + (event.lineno || ''));
  });
  window.addEventListener('unhandledrejection', function (event) {
    console.error('[未处理的 Promise 拒绝] ' + (event.reason && (event.reason.stack || event.reason.message) || event.reason));
  });
})();
