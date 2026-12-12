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
    result.current = await rejection('sync_github_stars', { requestId: 7 });
    result.legacy = await rejection('sync_github_stars', {});
    // 同步命令回执与最后一条事件可乱序抵达。
    for (let i = 0; i < 100 && result.stages.length < 6; i++) {
      await new Promise((done) => setTimeout(done, 20));
    }
  } catch (error) { result.error = String(error); }
  await invoke('plugin:event|emit', { event: 'sync-probe-result', payload: result });
});
