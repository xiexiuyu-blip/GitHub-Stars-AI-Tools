import { describe, it, expect, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { readClearStatus, refusal, submitClear } from './local-clear';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
const call = vi.mocked(invoke);
describe('清空本机数据', () => {
  it('只让宿主裁决清空，拒绝时保留原始原因', async () => {
    call.mockReset().mockRejectedValueOnce('已有待完成的恢复，本次没有清空资料库。')
      .mockResolvedValueOnce({localClear:{phase:'ready'}});
    const result = await submitClear();
    expect(result.status.phase).toBe('ready');
    expect(refusal(result.reason).tab).toBe('backup');
    expect(call.mock.calls).toEqual([['clear_local_database'],['get_backend_status']]);
  });

  it('回执丢失后只查询状态，不能重提删除或误报完成', async () => {
    call.mockReset().mockRejectedValueOnce('已断开').mockResolvedValueOnce({
      localClear:{phase:'pending',completed:['本机设置'],remaining:['GitHub 令牌']},
    });
    expect((await submitClear()).status).toEqual({phase:'pending',completed:['本机设置'],remaining:['GitHub 令牌']});
    expect(call.mock.calls).toEqual([['clear_local_database'],['get_backend_status']]);
  });

  it('无法核对时不假定进程可用', async () => {
    for (const bad of [undefined, {}, {phase:'pending'}, {phase:'pending',remaining:[],completed:[]}, {phase:'bad'}]) {
      call.mockReset().mockResolvedValueOnce({localClear:bad});
      expect(await readClearStatus()).toEqual({phase:'unknown'});
    }
  });

  it('记录来源不明或仍待落账时保留资料库，不引导用户确认估算', () => {
    for (const reason of ['无法确认待核对用量的来源，已保留原记录。', '还有请求正在处理或等待落账，请稍后再核对。']) {
      const result = refusal(reason);
      expect(result.tab).toBe('organize');
      expect(result.message).toContain('已保留资料库');
      expect(result.message).not.toContain('结转');
    }
  });

  it('待核对占额说明持续影响，物理占用不会误导用户操作恢复', () => {
    expect(refusal('资料库有待核对用量，不能清空。').message).toContain('按预留量结转');
    expect(refusal('资料库有待核对用量，不能清空。')).toMatchObject({tab:'organize', message:expect.stringContaining('超过 24 小时')});
    expect(refusal('当前资料库无法独占或收齐日志，已停止恢复：busy').tab).toBeNull();
  });
});
