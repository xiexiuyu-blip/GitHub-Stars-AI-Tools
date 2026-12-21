import { describe, expect, it, vi } from 'vitest';
import { createTrialNotice, type NoticeMode, type NoticeReply } from './trial-notice';

type Platform = 'macos' | 'windows';

function fixture() {
  const records = new Map<string, string>();
  const storage = {
    get length() { return records.size; },
    key: (i: number) => [...records.keys()][i] ?? null,
    getItem: (key: string) => records.get(key) ?? null,
    setItem: (key: string, value: string) => { records.set(key, value); },
  };
  // 特意让来源、CPU、安装版和候选版完全相同。这里只测前端分区，不模拟原生选包。
  const identity = { sourceKey: 'github-releases-v1', architecture: 'x86_64', currentVersion: '2.2.1' };
  const calls = vi.fn();
  const open = (platform: Platform, missing = false) => {
    const read = async (mode: NoticeMode): Promise<NoticeReply> => {
      if (mode === 'config') return { ...identity, status: 'configured' };
      calls(platform);
      return missing ? { ...identity, status: 'missing' } : {
        ...identity, status: 'available',
        release: { version: '2.2.2', tag: 'v2.2.2', date: '2026-12-20', summary: `适用系统：${platform}` },
      };
    };
    const deps = { platform, storage, read, now: () => Date.UTC(2026, 11, 21) };
    return createTrialNotice(deps);
  };
  return { records, calls, open };
}

describe('WIN-01 按系统隔离更新记录', () => {
  it.each([['macos', 'windows'], ['windows', 'macos']] as const)(
    '%s 跳过并关闭检查，不影响 %s 查到同版；两边重开各自保持选择',
    async (first, second) => {
      const f = fixture();
      const a = f.open(first);
      await a.start();
      a.skip();
      a.setAuto(false);
      const b = f.open(second);
      await b.start();
      expect(f.calls.mock.calls).toEqual([[first], [second]]);
      expect(b.getSnapshot()).toMatchObject({ auto: true, choice: null, badge: true, prompt: true,
        release: { summary: `适用系统：${second}` } });
      b.later();
      const aAgain = f.open(first), bAgain = f.open(second);
      await aAgain.start();
      await bAgain.start();
      expect(f.calls).toHaveBeenCalledTimes(2);
      expect(aAgain.getSnapshot()).toMatchObject({ auto: false, choice: 'skipped', prompt: false,
        release: { summary: `适用系统：${first}` } });
      expect(bAgain.getSnapshot()).toMatchObject({ auto: true, choice: 'later', badge: false,
        release: { summary: `适用系统：${second}` } });
    },
  );

  it('另一平台缺包，不回显缓存、徽标或下载入口', async () => {
    const f = fixture(), mac = f.open('macos');
    await mac.start();
    const win = f.open('windows', true);
    const seen: unknown[] = [];
    const stop = win.subscribe(() => seen.push(win.getSnapshot().release));
    try {
      await win.start();
      expect(win.getSnapshot()).toMatchObject({ release: null, badge: false, prompt: false,
        message: expect.stringContaining('未找到本机可用的安装包') });
      expect(seen.filter(Boolean)).toEqual([]);
    } finally { stop(); }
  });

  it('旧 Mac 来源已关闭：Mac 迁移选择，Windows 不从旧 Mac 记录继承关闭', async () => {
    const f = fixture();
    f.records.set('fsl.trial-notice.auto.v1:["friends-macos-v1:fixture","x86_64"]', 'off');
    const mac = f.open('macos');
    await mac.start();
    expect(mac.getSnapshot().auto).toBe(false);
    const win = f.open('windows');
    await win.start();
    expect(win.getSnapshot().auto).toBe(true);
    expect(f.calls.mock.calls).toEqual([['windows']]);
  });
});
