import { invoke } from '@tauri-apps/api/core';
import { CLEAR_LOCAL_DATA_FAILED } from './automation-view';
import { desktop } from './desktop-platform';

export type ClearStatus =
  | { phase: 'ready' | 'running' | 'complete' | 'unknown' }
  | { phase: 'pending'; completed: string[]; remaining: string[] };

export const reopenHint = desktop.platform === 'macos'
  ? '请按 ⌘Q 完全退出后重新打开。'
  : '请退出应用后重新打开。';

export async function readClearStatus(): Promise<ClearStatus> {
  try {
    const { localClear } = await invoke<{ localClear: ClearStatus }>('get_backend_status');
    if (localClear.phase === 'pending' && Array.isArray(localClear.completed) &&
      Array.isArray(localClear.remaining) && localClear.remaining.length > 0) return localClear;
    if (localClear.phase === 'running' || localClear.phase === 'complete' || localClear.phase === 'ready') return localClear;
  } catch { /* 状态未确认前不加载设置、不连接账号。 */ }
  return { phase: 'unknown' };
}

export function refusal(reason: unknown): {tab: 'backup' | 'organize' | null; message: string} {
  const text = reason instanceof Error ? reason.message : String(reason || '');
  if (text.includes('待完成的恢复') || text.includes('恢复锁') || text.includes('另一个恢复')) {
    return { tab: 'backup', message: '已有待完成的恢复或正在恢复，本次没有清空资料库。请到「设置 → 备份、恢复与导出」查看恢复状态。' };
  }
  if (text.includes('资料库有待核对用量')) {
    return { tab: 'organize', message: '资料库有待核对用量，不能清空。未核对的估算超过 24 小时也会保留。可到「设置 → 额度与自动整理」预览已结束的请求，确认是否按预留量结转。' };
  }
  if (text.includes('待核对')) {
    return { tab: 'organize', message: '有用量记录无法核实，已保留资料库。请到「设置 → 额度与自动整理」查看用量，必要时先备份资料。' };
  }
  if (text.includes('结算') || text.includes('在途') || text.includes('等待落账')) {
    return { tab: 'organize', message: '还有请求正在结算或暂时无法核对费用，已保留资料库。请到「设置 → 额度与自动整理」查看，结算后再试。' };
  }
  if (text.includes('授权') || text.includes('额度') || text.includes('撤权')) {
    return { tab: 'organize', message: '无法确认付费 AI 权限已关闭，已保留资料库。请检查本机文件夹的写入权限，再到「设置 → 额度与自动整理」查看。' };
  }
  if (text.includes('独占') || text.includes('占用') || text.includes('任务在使用') || text.includes('保存密钥')) {
    return { tab: null, message: '本机数据仍在使用，已保留资料库。请等任务结束，关闭占用资料库的程序后再试。' };
  }
  return { tab: null, message: text
    ? '无法安全清空，已保留本机资料。请检查数据文件夹的读写权限和剩余空间后再试。'
    : CLEAR_LOCAL_DATA_FAILED };
}

// 命令只提交一次。回执丢失也先向原生进程核对，不能推断清空成功或重新发起删除。
export async function submitClear() {
  let reason: unknown;
  try { await invoke('clear_local_database'); } catch (error) { reason = error; }
  const status = await readClearStatus();
  return { status, reason };
}
