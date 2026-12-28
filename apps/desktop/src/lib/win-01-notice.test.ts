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
  return { records, storage, calls, open };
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

  it.each([
    ['macos', 'aarch64', '2.2.2', '2.3.0'], ['windows', 'x86_64', '2.2.2', '2.3.0'],
    ['macos', 'aarch64', '2.3.0', '2.3.1'], ['windows', 'x86_64', '2.3.0', '2.3.1'],
  ] as const)(
    '%s %s 从 %s 升到 %s 后，不再沿用旧缓存显示提醒和徽标',
    async (platform, architecture, previous, version) => {
      const { storage } = fixture();
      const release = { version, tag: 'v' + version, date: '2026-12-26', summary: '双端更新' };
      const open = (currentVersion: string) => createTrialNotice({
        platform, storage, now: () => Date.UTC(2026, 11, 26),
        read: async (mode): Promise<NoticeReply> => {
          const identity = { architecture, currentVersion, sourceKey: 'github-releases-v1' };
          if (mode === 'config') return { ...identity, status: 'configured' };
          if (currentVersion === release.version) return { ...identity, status: 'current' };
          return { ...identity, status: 'available', release };
        },
      });
      const old = open(previous);
      await old.start();
      expect(old.getSnapshot()).toMatchObject({ prompt: true, badge: true, release });
      const upgraded = open(version);
      const flashed = vi.fn();
      const stop = upgraded.subscribe(() => {
        const { badge, prompt, release } = upgraded.getSnapshot();
        if (badge || prompt || release) flashed();
      });
      try {
        await upgraded.start();
        expect(upgraded.getSnapshot()).toMatchObject({
          currentVersion: version, prompt: false, badge: false, release: null,
        });
        expect(flashed).not.toHaveBeenCalled();
      } finally { stop(); }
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

  it('同一会话关闭提示只针对原身份；同版的新架构可以提醒，关闭不等于跳过、稍后或关自动', async () => {
    const { records, storage } = fixture();
    let architecture = 'aarch64';
    const notice = createTrialNotice({ platform: 'macos', storage, now: () => Date.UTC(2026, 11, 21),
      read: async mode => ({ architecture, currentVersion: '2.2.0', sourceKey: 'friends-source',
        status: mode === 'config' ? 'configured' : 'available',
        release: mode === 'config' ? null : { version: '2.2.2', date: '2026-12-20', summary: '架构测试。' } }),
    });
    await notice.start();
    const before = new Map(records);
    notice.dismiss();
    expect(records).toEqual(before);
    expect(notice.getSnapshot()).toMatchObject({ prompt: false, badge: true, auto: true, choice: null });
    architecture = 'x86_64';
    await notice.foreground();
    expect(notice.getSnapshot()).toMatchObject({ prompt: true, badge: true, auto: true, choice: null });
  });

  it.each([
    ['fsl.trial-notice.auto.v1:["friends-macos-v1:fixture","windows","x86_64"]', 'off'],
    ['fsl.trial-notice.auto.v1:["friends-macos-v1:x86_64","aarch64"]', 'off'],
    ['fsl.trial-notice.v1:["friends-macos-v1:old","windows","x86_64","2.1.0"]', '{"auto":false}'],
  ])('旧来源迁移不读取其他系统或架构的关闭记录 %s', async (key, value) => {
    const f = fixture();
    f.records.set(key, value);
    const mac = f.open('macos');
    await mac.start();
    expect(mac.getSnapshot()).toMatchObject({ auto: true, prompt: true });
    expect(f.calls.mock.calls).toEqual([['macos']]);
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
