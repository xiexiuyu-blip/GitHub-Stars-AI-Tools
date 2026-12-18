window.addEventListener('DOMContentLoaded', async () => {
  const { invoke, transformCallback } = window.__TAURI_INTERNALS__;
  async function rejection(command, args) {
    try {
      await invoke(command, args);
      return '意外放行';
    } catch (error) { return String(error); }
  }
  const result = { stages: [] };
  try {
    await invoke('plugin:event|listen', {
      event: 'task-progress', target: { kind: 'Any' },
      handler: transformCallback(({ payload }) => {
        const { stage, taskId, taskType, status } = payload;
        const ok = taskId === 'sync-stars' && taskType === 'sync' && !('syncCommit' in payload)
          && status === (stage === 'error' ? 'failed' : 'running');
        result.stages.push(ok ? stage : '事件格式错误');
      }),
    });
    result.ready = (await invoke('get_backend_status')).backend;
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
    result.legacy = await rejection('sync_github_stars', {});
    // 同步命令回执与最后一条事件可乱序抵达。
    for (let i = 0; i < 100 && result.stages.length < 6; i++) {
      await new Promise((done) => setTimeout(done, 20));
    }
    result.noticeConfig = await invoke('macos_update_notice', { mode: 'config' });
    // 仅默认构建能进入 check；即使误传了发布配置，探针也不访问线上清单。
    if (result.noticeConfig.status === 'unconfigured') {
      result.noticeCheck = await invoke('macos_update_notice', { mode: 'check' });
    }
    result.noticeInvalid = await rejection('macos_update_notice', { mode: 'install' });
    result.noticeExtra = await rejection('macos_update_notice', { mode: 'config', url: 'not-a-source' });
  } catch (error) { result.error = String(error); }
  await invoke('plugin:event|emit', { event: 'sync-probe-result', payload: result });
});
