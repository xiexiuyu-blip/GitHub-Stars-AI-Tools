window.addEventListener('DOMContentLoaded', async () => {
  const { invoke, transformCallback } = window.__TAURI_INTERNALS__;
  async function rejection(command, args) {
    try {
      await invoke(command, args);
      return '意外放行';
    } catch (error) { return error; }
  }
  const result = { stages: [], searchProgress: [], searchStream: [] };
  try {
    await invoke('plugin:event|listen', {
      event: 'task-progress', target: { kind: 'Any' },
      handler: transformCallback(({ payload }) => {
        const { stage, taskId, taskType, status } = payload;
        if (taskId === 'ai-search') {
          result.searchProgress.push(taskType === 'ai' ? [stage, status] : null);
          return;
        }
        const ok = taskId === 'sync-stars' && taskType === 'sync' && !('syncCommit' in payload)
          && status === (stage === 'error' ? 'failed' : 'running');
        result.stages.push(ok ? stage : '事件格式错误');
      }),
    });
    await invoke('plugin:event|listen', {
      event: 'ai-stream', target: { kind: 'Any' },
      handler: transformCallback(({ payload }) => {
        const { requestId, taskType, stage, status, delta, text, message, repositoryId, createdAt } = payload;
        const ok = requestId === 'wire-search' && taskType === 'ai-search' && delta === null
          && text === null && repositoryId === null && typeof message === 'string' && Number.isFinite(Date.parse(createdAt));
        result.searchStream.push(ok ? [stage, status] : null);
      }),
    });
    result.ready = (await invoke('get_backend_status')).backend;
    const review = await invoke('review_ai_estimates', {previewId:null,confirmed:false});
    result.estimates = [review.previewId, review.onDemand.length, review.background.length,
      String(await rejection('review_ai_estimates',{previewId:'stale',confirmed:true})).includes('已失效')];
    const original = await invoke('get_ai_spend_snapshot');
    const demand = await invoke('set_ai_on_demand_budget', {tokens:50000});
    const pause = await invoke('set_all_paid_ai_paused', {paused:true});
    const resume = await invoke('set_all_paid_ai_paused', {paused:false});
    result.spendScope = [original.onDemandLimit,demand.onDemandLimit,pause.pauseAllPaidAi,resume.pauseAllPaidAi,resume.onDemandLimit,resume.backgroundLimit];
    await invoke('set_ai_on_demand_budget', {tokens:0});
    const found = await invoke('search_repositories', {
      request: { accountId: '42', requestId: 'wire-search', query: 'fixture/demo' },
    });
    result.search = [found.totalCount, found.results.map(row => row.repository.id), found.aiEnhanced, found.vectorApplied];
    const page = await invoke('list_library_cards', { keyword: 'fixture', limit: 1, offset: 0 });
    const end = await invoke('list_library_cards', { keyword: 'fixture', limit: 1, offset: 1 });
    result.library = [page.totalCount, page.items.map(row => row.id), end.items];
    result.missingItem = await rejection('get_library_item', { id: '42:absent' });
    const inbox = await invoke('list_inbox', { limit: 1, offset: 0 });
    result.inbox = [inbox.totalCount, inbox.items, inbox.counts.pending];
    const {trial: initialTrial} = await invoke('get_library_detail', {id:'42:9'});
    const saved = await invoke('save_trial_record', {request:{original:initialTrial, note:'wire',tags:['fixture']}});
    const wrong = await rejection('save_trial_record', {request:{original:{...saved,accountId:'other'},note:'x'}});
    const post = await invoke('get_local_capture_record', {id:'wire-local'});
    const missing = await rejection('get_local_capture_record', {id:'absent'});
    result.trial = [saved.note==='wire' && saved.tags[0]==='fixture',
      String(wrong).includes('账号已变化'), post.body==='demo',String(missing).includes('归档或不存在')];
    const feedback=await invoke('get_solve_feedback',{ids:['42:9','unknown']});
    const noCandidates=await rejection('get_solve_feedback',{ids:[]});
    result.feedback=[feedback.length===1 && feedback[0].trialNote==='wire',String(noCandidates).includes('候选范围')];
    result.reading=[
      String(await rejection('open_reading',{sourceRef:{fullName:'bad'}})).includes('公开 GitHub'),
      String(await rejection('load_reading_image',{documentId:'x',revision:'v',index:0})).includes('重新打开'),
      String(await rejection('star_reading_project',{documentId:'x',revision:'v',accountId:'42',confirmed:false,repair:false})).includes('重新打开'),
    ];
    result.clearReading=[
      String(await rejection('clear_reading_cache',{confirmed:false})).includes('确认清空'),
    ];
    result.translate=[
      String(await rejection('read_segments',{request:{items:[],requestId:'',lang:'zh',confirmed:false}})).includes('请先确认'),
      String(await rejection('cancel_reading',{requestId:''})).includes('无效'),
    ];
    result.publicSearch=[
      String(await rejection('discover_intent',{text:'',requestId:'',confirmed:false})).includes('确认'),
      String(await rejection('search_public_projects',{requestId:'',confirmed:false})).includes('确认'),
      String(await rejection('verify_public_projects',{request:{requestId:'',ticket:'',confirmed:false,older:false}})).includes('无效'),
      String(await rejection('cancel_discovery',{requestId:''})).includes('无效'),
    ];
    result.discovery_marks=[
      String(await rejection('list_discovery_marks',{items:[]})).includes('无效'),
    ];
    result.channels=[
      String(await rejection('discovery_channels',{request:{op:'invalid'}})).includes('无效'),
    ];
    result.localCheck=[
      String(await rejection('check_local_search',{})).includes('本机服务未启动'),
    ];
    const backup = await invoke('create_backup_now');
    const backups = await invoke('list_backups');
    result.backup = [backup.kind, backup.repositoryCount, backup.schemaVersion,
      backup.bytes > 0 && backups.some(row => row.fileName === backup.fileName)];
    result.missingBackup = await rejection('request_restore_backup', { fileName: 'missing.sqlite3' });
    result.noRestore = await rejection('restart_for_pending_restore', {});
    result.denied = await rejection('arch_sync_forbidden_probe', {});
    // 隔离 HOME 内只比较测试值，窗口回执只传布尔结果。
    const read = await invoke('get_local_api_search_token');
    const capture = await invoke('get_local_api_capture_token');
    const newRead = await invoke('rotate_local_api_search_token');
    const sameCapture = capture === await invoke('get_local_api_capture_token');
    const newCapture = await invoke('rotate_local_api_capture_token');
    result.localScopes = sameCapture && new Set([read, capture, newRead, newCapture]).size === 4
      && newRead === await invoke('get_local_api_search_token')
      && newCapture === await invoke('get_local_api_capture_token');
    result.invalid = await rejection('sync_github_stars', { requestId: -1 });
    const item = {accountId: '42', repoId: '42:9'};
    const before = await invoke('get_item_progress', item);
    const retry = {...item, step: 'queue', version: before.version};
    result.pending = before.queue.retryable;
    await invoke('retry_item_step', retry);
    const after = await invoke('get_item_progress', item);
    result.item = [after.queue.state, after.card.state, after.hasCard];
    result.stale = await rejection('retry_item_step', retry);
    result.other = await rejection('get_item_progress', {...item, accountId: '12'});
    result.badStep = await rejection('retry_item_step', {...retry, step: 'all'});
    const preview = (await invoke('get_ai_automation')).spendPreview;
    const request = {accountId:'42', itemId:'local'};
    result.star = await rejection('star_inbox_repository', {request});
    result.reconcile = await rejection('reconcile_inbox_repository', {request});
    result.oldConfirm = await rejection('start_full_scan', {confirmed:true});
    const args = {confirmed:true, previewId:preview.previewId};
    const scan = (await invoke('start_full_scan',args)).fullScan;
    const stopped = (await invoke('stop_full_scan')).lastFullScan;
    result.spend = [preview.estimateTokens,preview.stopTokens,scan.total,stopped.reason];
    result.replay = await rejection('start_full_scan',args);
    result.current = await rejection('sync_github_stars', { requestId: 7 });
    result.disconnected = await rejection('sync_github_stars', {});
    // 首次鉴权失败后已经断连。等独立测试账号重连的原生回执，再覆盖旧版无参数入口。
    let acknowledge;
    const connected = new Promise(resolve => { acknowledge = resolve; });
    await invoke('plugin:event|listen', {
      event: 'sync-probe-reconnected', target: { kind: 'Any' },
      handler: transformCallback(acknowledge, true),
    });
    await invoke('plugin:event|emit', {event: 'sync-probe-reconnect', payload: null});
    await connected;
    result.legacy = await rejection('sync_github_stars', {});
    // 同步命令回执与最后一条事件可乱序抵达。
    for (let i = 0; i < 100 && (result.stages.length < 6 || result.searchStream.length < 6 || result.searchProgress.length < 4); i++) {
      await new Promise((done) => setTimeout(done, 20));
    }
    result.noticeSignals = [];
    await invoke('plugin:event|listen', {
      event:'trial-notice-progress', target:{kind:'Any'},
      handler:transformCallback(({payload})=>{
        if (payload.checkId !== 71) return;
        const update=payload.update;
        result.noticeSignals.push(payload.started ? 'started' : payload.fallbackActive ? 'fallback'
          : update?.checkId === 71 && update.status === 'available' && update.release.tag);
      }),
    });
    await invoke('plugin:event|emit',{event:'sync-notice-ready',payload:null});
    result.noticeConfig = await invoke('macos_update_notice', { mode: 'config' });
    // 仅默认构建能进入 check；即使误传了发布配置，探针也不访问线上清单。
    if (result.noticeConfig.status === 'unconfigured') {
      result.noticeCheck = await invoke('macos_update_notice', { mode: 'check' });
    }
    for (let i=0; i<100 && result.noticeSignals.length<3; i++) await new Promise(resolve=>setTimeout(resolve,10));
    result.noticeInvalid = await rejection('macos_update_notice', { mode: 'install' });
    result.noticeExtra = await rejection('macos_update_notice', { mode: 'config', url: 'not-a-source' });
  } catch (error) { result.error = String(error); }
  await invoke('plugin:event|emit', { event: 'sync-probe-result', payload: result });
});
