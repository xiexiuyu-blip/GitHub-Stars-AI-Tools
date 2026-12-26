import {invoke} from '@tauri-apps/api/core';
import {listen,type UnlistenFn} from '@tauri-apps/api/event';
import type {NoticeProgress,NoticeReply} from './trial-notice';

type Signal = NoticeProgress & {started?: boolean; update?: NoticeReply};

// 窗口侧的轮次还包括仅取配置的唤醒。原生编号由实际发起网络读取的一轮分配，
// 桥接时先核对原生编号，再交给对应的窗口轮次。IPC 仍只接受 mode。
export async function checkWithProgress(
  localId: number, progress: (signal: NoticeProgress) => void, patch: (reply: NoticeReply) => void,
): Promise<NoticeReply> {
  let nativeId: number | undefined;
  let partial = false;
  let pending: NoticeReply | undefined;
  let stop: UnlistenFn | undefined;
  let expiry: ReturnType<typeof setTimeout> | undefined;
  function close() {
    clearTimeout(expiry);
    const off = stop;
    stop = undefined;
    if (off) void Promise.resolve(off()).catch(() => {});
  }
  function deliver(update: NoticeReply) {
    if (!stop || !partial || nativeId !== update.checkId) return;
    close();
    patch({ ...update, checkId:localId });
  }
  try {
    stop = await listen<Signal>('trial-notice-progress', ({ payload }) => {
      if (!payload || !Number.isSafeInteger(payload.checkId) || payload.checkId <= 0) return;
      if (payload.started && nativeId === undefined) nativeId = payload.checkId;
      if (payload.checkId !== nativeId) return;
      if (payload.fallbackActive === true && !partial) progress({checkId:localId, fallbackActive:true});
      if (payload.update?.checkId === nativeId && payload.update.status === 'available') {
        if (partial) deliver(payload.update);
        else pending = payload.update;
      }
    }).catch(() => undefined);
    const reply = await invoke<NoticeReply>('macos_update_notice', {mode:'check'});
    if (reply.checkId === undefined) return reply;
    if (nativeId !== undefined && nativeId !== reply.checkId) throw Error('更新轮次不匹配');
    nativeId = reply.checkId;
    if (stop && reply.partial && Number.isSafeInteger(nativeId)) {
      partial = true;
      // 事件与 IPC 走不同通道，极快的补丁事件可能先到。
      expiry = setTimeout(close, 24_000);
      if (pending) setTimeout(() => { if (pending) deliver(pending); }, 0);
    }
    return { ...reply, checkId:localId };
  } finally {
    if (!partial) close();
  }
}
