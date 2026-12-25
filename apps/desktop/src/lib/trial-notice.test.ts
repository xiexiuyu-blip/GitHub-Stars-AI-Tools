import { describe, expect, it, vi } from 'vitest';
import { createTrialNotice, type NoticeMode, type NoticeReply } from './trial-notice';

const DAY = 24 * 60 * 60 * 1000;
const config: NoticeReply = {
  status: 'configured', currentVersion: '2.2.0-fox.9', architecture: 'aarch64', sourceKey: 'friends-source',
};
const release = { version: '2.2.0-fox.10', date: '2026-12-18', summary: '修正收藏计数。' };
const quiet = { badge: false, prompt: false };
const empty = { ...quiet, release: null, choice: null };

function fixture() {
  const values = new Map<string, string>();
  const storage = {
    get length() { return values.size; },
    key: (i: number) => [...values.keys()][i] ?? null,
    getItem: vi.fn((key: string) => values.get(key) ?? null),
    setItem: vi.fn((key: string, value: string) => { values.set(key, value); }),
  };
  const clock = { time: 0 };
  const host = {
    config: { ...config },
    answer: { status: 'available', release } as Pick<NoticeReply, 'status' | 'release'>,
  };
  const check = vi.fn(async (): Promise<NoticeReply> => ({ ...host.config, ...host.answer }));
  const read = vi.fn(async (mode: NoticeMode) => mode === 'config' ? host.config : check());
  const open = () => createTrialNotice({ platform: 'macos', now: () => clock.time, storage, read });
  return { clock, host, storage, values, check, read, open, notice: open() };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(ok => { resolve = ok; });
  return { promise, resolve };
}

describe('REL-02 本机试用新版提醒', () => {
  it.each([
    ['unsupported', false], ['unconfigured', true],
  ] as const)('%s：启动、前台和手动都只探测本机配置', async (status, supported) => {
    const f = fixture();
    f.host.config = { ...config, status, sourceKey: null, release };
    await f.notice.start();
    await f.notice.foreground();
    await f.notice.check();
    expect(f.check).not.toHaveBeenCalled();
    expect(f.storage.getItem).not.toHaveBeenCalled();
    expect(f.notice.getSnapshot()).toMatchObject({ ...empty, ready: true, configured: false, supported, lastCheckedAt: null });
    if (supported) expect(f.notice.getSnapshot().message).toContain('暂未配置更新来源');
  });

  it.each([
    { sourceKey: null }, { sourceKey: ' ' }, { architecture: '' }, { currentVersion: '' },
    { status: 'available' as const, release },
  ])('不完整或错模式的 config 不能授权查询：%j', async invalid => {
    const f = fixture();
    f.host.config = { ...config, ...invalid };
    await f.notice.check();
    expect(f.check).not.toHaveBeenCalled();
    expect(f.notice.getSnapshot()).toMatchObject({ ...empty, configured: false });
  });

  it('时钟为零也首次自动查；只有 check 能发出圆点与轻提示，view 后不会再弹同版', async () => {
    const f = fixture();
    const wait = deferred<NoticeReply>(), entered = deferred<void>();
    f.check.mockImplementationOnce(() => { entered.resolve(); return wait.promise; });
    expect(f.notice.getSnapshot()).toMatchObject({ ...empty, ready: false, busy: false });
    const first = f.notice.start();
    await entered.promise;
    expect(f.notice.getSnapshot()).toMatchObject({ ...empty, ready: true, configured: true, busy: true });
    wait.resolve({ ...config, status: 'available', release });
    await first;
    expect(f.read.mock.calls).toEqual([['config'], ['check']]);
    expect(f.notice.getSnapshot()).toMatchObject({
      release, badge: true, prompt: true, supported: true, auto: true, busy: false,
      currentVersion: config.currentVersion, lastCheckedAt: 0,
    });
    f.notice.view();
    expect(f.notice.getSnapshot().prompt).toBe(false);
    f.clock.time = DAY - 1;
    await f.notice.foreground();
    expect(f.check).toHaveBeenCalledTimes(1);
    f.clock.time++;
    await f.notice.foreground();
    expect(f.check).toHaveBeenCalledTimes(2);
    expect(f.notice.getSnapshot()).toMatchObject({ release, badge: true, prompt: false });
  });

  it('等实际展示才记下本版提示，过期或其他版本的展示回执无效', async () => {
    const f = fixture();
    await f.notice.start();
    expect([...f.values.values()]).not.toContain('seen');
    f.notice.presented('2.2.0-fox.11');
    expect([...f.values.values()]).not.toContain('seen');
    f.notice.presented(release.version);
    expect([...f.values.values()]).toContain('seen');
    expect(f.notice.getSnapshot().prompt).toBe(true);
    f.clock.time += DAY;
    await f.notice.foreground();
    expect(f.notice.getSnapshot().prompt).toBe(false);
  });

  it('手动不受频率限制；并发的配置探测与慢检查均只读一次', async () => {
    const f = fixture();
    const probe = deferred<NoticeReply>(), wait = deferred<NoticeReply>(), entered = deferred<void>();
    f.read.mockImplementationOnce(() => probe.promise);
    f.check.mockImplementationOnce(() => { entered.resolve(); return wait.promise; });
    const calls = [f.notice.start(), f.notice.foreground(), f.notice.check()];
    probe.resolve(config);
    await entered.promise;
    calls.push(f.notice.check(), f.notice.foreground());
    expect(f.read.mock.calls).toEqual([['config'], ['check']]);
    wait.resolve({ ...config, status: 'current', release }); // current 即使夹带 release 也不是可领取新版。
    await Promise.all(calls);
    expect(f.notice.getSnapshot()).toMatchObject({ ...empty, busy: false });
    expect(f.notice.getSnapshot().message).toMatch(/本机/);
    expect(f.notice.getSnapshot().message).not.toMatch(/最新/);
    await f.notice.check();
    await f.notice.check();
    expect(f.check).toHaveBeenCalledTimes(3);
  });

  it('自动已关闭时，并入配置探测的手动意图仍能查询；关闭状态重开后保留', async () => {
    const f = fixture();
    await f.notice.start();
    f.notice.setAuto(false);
    expect(f.notice.getSnapshot()).toMatchObject({ ...quiet, auto: false });
    f.clock.time += 2 * DAY;
    const again = f.open();
    await again.start();
    expect(again.getSnapshot()).toMatchObject({ ...empty, auto: false });
    expect(f.check).toHaveBeenCalledTimes(1);
    await Promise.all([again.foreground(), again.check(), again.check()]);
    expect(f.check).toHaveBeenCalledTimes(2);
    expect(again.getSnapshot()).toMatchObject({ ...quiet, release });
  });

  it('慢自动检查期间关闭，即使立刻重开开关，这笔旧回执也不会发提示', async () => {
    const f = fixture();
    const entered = deferred<void>(), wait = deferred<NoticeReply>();
    f.check.mockImplementationOnce(() => { entered.resolve(); return wait.promise; });
    const first = f.notice.start();
    await entered.promise;
    f.notice.setAuto(false);
    f.notice.setAuto(true);
    wait.resolve({ ...config, status: 'available', release });
    await first;
    expect(f.notice.getSnapshot()).toMatchObject({ ...quiet, busy: false });
    f.clock.time += DAY;
    await f.notice.foreground();
    expect(f.notice.getSnapshot()).toMatchObject({ release, badge: true, prompt: true });
  });

  it('稍后从点击算满 24 小时才可提醒；跳过跨重开，只屏蔽该版的被动提醒', async () => {
    const f = fixture();
    await f.notice.start();
    f.clock.time += 1234;
    f.notice.later();
    expect(f.notice.getSnapshot()).toMatchObject(quiet);
    const again = f.open();
    f.clock.time += DAY - 1;
    await again.start();
    expect(again.getSnapshot()).toMatchObject(quiet);
    f.clock.time++;
    await again.foreground();
    expect(again.getSnapshot()).toMatchObject({ release, badge: true, prompt: true });
    again.skip();
    expect(again.getSnapshot()).toMatchObject(quiet);

    const reopened = f.open();
    await reopened.check();
    expect(reopened.getSnapshot()).toMatchObject({ ...quiet, release });
    reopened.view();
    f.clock.time += DAY;
    await reopened.foreground();
    expect(reopened.getSnapshot()).toMatchObject({ ...quiet, release });
    const next = { ...release, version: '2.2.0-fox.11' };
    f.host.answer = { status: 'available', release: next };
    f.clock.time += DAY;
    await reopened.foreground();
    expect(reopened.getSnapshot()).toMatchObject({ release: next, badge: true, prompt: true });
  });

  it.each([
    { sourceKey: 'another-source' }, { architecture: 'x86_64' },
  ])('来源或架构变化，检查时间、开关和版本选择互不继承：%j', async changed => {
    const f = fixture();
    await f.notice.start();
    f.notice.skip();
    f.notice.setAuto(false);
    f.host.config = { ...config, ...changed };
    await f.notice.foreground();
    expect(f.check).toHaveBeenCalledTimes(2);
    expect(f.notice.getSnapshot()).toMatchObject({ release, choice: null, auto: true, badge: true, prompt: true });
    f.host.config = { ...config };
    await f.notice.foreground();
    expect(f.check).toHaveBeenCalledTimes(2);
    expect(f.notice.getSnapshot()).toMatchObject({ ...empty, auto: false });
    await f.notice.check();
    expect(f.notice.getSnapshot()).toMatchObject({ ...quiet, release, choice: 'skipped' });
  });

  it('安装版从 .1 升到 .2，只继承开关；手查照常，时间、说明和跳过不串版', async () => {
    const f = fixture();
    f.host.config.currentVersion = '2.2.0-fox.1';
    await f.notice.start();
    f.notice.skip();
    f.notice.setAuto(false);
    f.host.config.currentVersion = '2.2.0-fox.2';
    f.read.mockClear();
    const upgraded = f.open();
    await upgraded.start();
    await upgraded.foreground();
    expect(f.read.mock.calls).toEqual([['config'], ['config']]);
    expect(upgraded.getSnapshot()).toMatchObject({ ...empty, auto: false, lastCheckedAt: null });
    await upgraded.check();
    expect(f.check).toHaveBeenCalledTimes(2);
    expect(upgraded.getSnapshot()).toMatchObject({ ...quiet, auto: false, release });
    expect(upgraded.getSnapshot().message).not.toContain('跳过');
    upgraded.setAuto(true);
    f.clock.time += DAY;
    await upgraded.foreground();
    expect(upgraded.getSnapshot()).toMatchObject({ auto: true, badge: true, prompt: true });
    f.host.config.currentVersion = '2.2.0-fox.1';
    await f.open().foreground();
    expect(f.check).toHaveBeenCalledTimes(4);
  });

  it.each(['关闭', '损坏'] as const)('直接升级仅有旧版本键（%s），先保守恢复而不读其他来源的值', async mode => {
    const f = fixture();
    const old = 'fsl.trial-notice.v1:' + JSON.stringify([config.sourceKey, config.architecture, '2.2.0-fox.1']);
    f.values.set(old, mode === '关闭' ? JSON.stringify({ scope:old, auto:false, lastCheckedAt:0, snoozedAt:0, release }) : '{');
    const other = 'fsl.trial-notice.v1:' + JSON.stringify(['other', config.architecture, '2.2.0-fox.1']);
    f.values.set(other, '其他作用域');
    f.host.config.currentVersion = '2.2.0-fox.2';
    const upgraded = f.open();
    await upgraded.start();
    await upgraded.foreground();
    expect(f.read.mock.calls).toEqual([['config'], ['config']]);
    expect(upgraded.getSnapshot()).toMatchObject({ ...empty, auto:false, lastCheckedAt:null });
    expect(f.storage.getItem).not.toHaveBeenCalledWith(other);
    await upgraded.check();
    expect(f.check).toHaveBeenCalledTimes(1);
    expect(upgraded.getSnapshot()).toMatchObject({ ...quiet, auto:false, release });
    upgraded.setAuto(true);
    f.host.config.currentVersion = '2.2.0-fox.3';
    const next = f.open();
    await next.start();
    expect(f.check).toHaveBeenCalledTimes(2);
    expect(next.getSnapshot().auto).toBe(true);
  });

  it('来源撤回马上清掉可领取结果；检查回执身份不符或缺少说明都不报新', async () => {
    const f = fixture();
    await f.notice.start();
    f.host.config = { ...config, status: 'unconfigured', sourceKey: null };
    await f.notice.foreground();
    expect(f.notice.getSnapshot()).toMatchObject({ ...empty, configured: false, lastCheckedAt: null });
    expect(f.check).toHaveBeenCalledTimes(1);
    f.host.config = { ...config };
    for (const invalid of [
      { ...config, sourceKey: 'another-source', status: 'available', release },
      { ...config, currentVersion: '3.0.0', status: 'available', release },
      { ...config, architecture: 'x86_64', status: 'available', release },
      { ...config, status: 'available', release: null },
      { ...config, status: 'configured' },
    ] satisfies NoticeReply[]) {
      f.check.mockResolvedValueOnce(invalid);
      await f.notice.check();
      expect(f.notice.getSnapshot()).toMatchObject({ ...empty, busy: false });
      expect(f.notice.getSnapshot().message).not.toBe('');
    }
  });

  it.each([
    ['网络已断开', /网络/], ['请求超时', /超时/], ['来源限流', /频繁|稍后/], ['未知错误', /重试|再试/],
  ] as const)('最新检查失败（%s）清空上次成功且不弹；手动立即可重试', async (reason, expected) => {
    const f = fixture();
    await f.notice.start();
    f.clock.time += DAY;
    f.check.mockRejectedValueOnce(new Error(reason + ' https://fixture.invalid/private-detail'));
    await f.notice.foreground();
    expect(f.notice.getSnapshot()).toMatchObject({ ...empty, configured: true, busy: false, lastCheckedAt: DAY });
    expect(f.notice.getSnapshot().message).toMatch(expected);
    expect(f.notice.getSnapshot().message).not.toMatch(/fixture|private-detail/);
    const again = f.open();
    f.clock.time += DAY - 1;
    await again.start();
    expect(f.check).toHaveBeenCalledTimes(2);
    expect(again.getSnapshot()).toMatchObject(empty);
    f.host.answer = { status: 'current' };
    await again.check();
    expect(again.getSnapshot()).toMatchObject(empty);
    expect(again.getSnapshot().message).toMatch(/本机/);
  });

  it('手动复查失败时，即便旧回执只有一毫秒也不能回退；下次核实才可恢复', async () => {
    const f = fixture();
    await f.notice.start();
    f.clock.time++;
    f.check.mockRejectedValueOnce('网络已断开');
    await f.notice.check();
    expect(f.notice.getSnapshot()).toMatchObject(empty);
    await f.notice.foreground();
    expect(f.check).toHaveBeenCalledTimes(2);
    expect(f.notice.getSnapshot()).toMatchObject(empty);
    await f.notice.check();
    expect(f.notice.getSnapshot()).toMatchObject({ release, badge: true, prompt: false });
  });

  it('本机配置读取失败不回退上次身份；再次手动操作会重新读取配置', async () => {
    const f = fixture();
    await f.notice.start();
    f.read.mockRejectedValueOnce('private-error-detail');
    await f.notice.foreground();
    expect(f.notice.getSnapshot()).toMatchObject({ ...empty, configured: false, ready: true, busy: false });
    expect(f.notice.getSnapshot().message).not.toContain('private-error-detail');
    expect(f.check).toHaveBeenCalledTimes(1);
    await f.notice.check();
    expect(f.notice.getSnapshot()).toMatchObject({ configured: true, release });
  });

  it('缓存过期或时钟回拨不能继续声称有包；过期复查失败不复活旧结果', async () => {
    const f = fixture();
    f.clock.time = 2 * DAY;
    await f.notice.start();
    f.clock.time--;
    expect(f.notice.getSnapshot()).toMatchObject(empty);
    await f.notice.check();
    f.clock.time += DAY;
    expect(f.notice.getSnapshot()).toMatchObject(empty);
    f.check.mockRejectedValueOnce('网络不可用');
    await f.notice.foreground();
    expect(f.notice.getSnapshot()).toMatchObject(empty);
  });

  it('已核实又未到期的前台探测不闪加载态，不打扰订阅者', async () => {
    const f = fixture();
    await f.notice.start();
    const before = f.notice.getSnapshot();
    const changed = vi.fn(), stop = f.notice.subscribe(changed);
    try {
      await f.notice.foreground();
      expect(f.read.mock.calls).toEqual([['config'], ['check'], ['config']]);
      expect(changed).not.toHaveBeenCalled();
      expect(f.notice.getSnapshot()).toBe(before);
    } finally { stop(); }
  });

  it('面板暂缓不能被查看或重复选择重置，手查和重开保留跳过状态', async () => {
    const f = fixture();
    await f.notice.check();
    f.notice.later();
    expect(f.notice.getSnapshot()).toMatchObject({ ...quiet, release, choice: 'later' });
    expect(f.notice.getSnapshot().message).toContain('24 小时');
    f.clock.time += 100;
    f.notice.view();
    f.storage.setItem.mockClear();
    f.notice.later();
    expect(f.storage.setItem).not.toHaveBeenCalled();

    const again = f.open();
    await again.start();
    expect(again.getSnapshot()).toMatchObject({ ...quiet, release, choice: 'later' });
    await again.check();
    expect(again.getSnapshot()).toMatchObject({ ...quiet, release, choice: 'later' });
    again.skip();
    expect(again.getSnapshot()).toMatchObject({ ...quiet, release, choice: 'skipped' });
    f.storage.setItem.mockClear();
    again.later();
    again.skip();
    expect(f.storage.setItem).not.toHaveBeenCalled();
    const reopened = f.open();
    await reopened.check();
    expect(reopened.getSnapshot()).toMatchObject({ ...quiet, release, choice: 'skipped' });
    expect(reopened.getSnapshot().message).toMatch(/跳过/);
  });

  it('从点击算满 24 小时恢复稍后按钮，保留到期前重新核实过的说明', async () => {
    vi.useFakeTimers();
    const f = fixture(), changed = vi.fn(), stop = f.notice.subscribe(changed);
    try {
      await f.notice.start();
      f.notice.later();
      f.clock.time += 100;
      vi.advanceTimersByTime(100);
      await f.notice.check();
      changed.mockClear();
      f.clock.time += DAY - 101;
      vi.advanceTimersByTime(DAY - 101);
      expect(f.notice.getSnapshot().choice).toBe('later');
      expect(changed).not.toHaveBeenCalled();

      f.clock.time++;
      vi.advanceTimersByTime(1);
      expect(changed).toHaveBeenCalledTimes(1);
      expect(f.notice.getSnapshot()).toMatchObject({ ...quiet, release, choice: null });
      expect(f.notice.getSnapshot().message).not.toContain('暂缓');
      expect(f.check).toHaveBeenCalledTimes(2);
    } finally { stop(); vi.useRealTimers(); }
  });

  it('打开着的页面到期会收到撤下结果的通知，不靠下一次点击，也不后台轮询', async () => {
    vi.useFakeTimers();
    const f = fixture(), changed = vi.fn(), stop = f.notice.subscribe(changed);
    try {
      await f.notice.start();
      changed.mockClear();
      f.clock.time += DAY;
      vi.advanceTimersByTime(DAY);
      expect(changed).toHaveBeenCalledTimes(1);
      expect(f.notice.getSnapshot()).toMatchObject(empty);
      expect(f.read.mock.calls).toEqual([['config'], ['check']]);
    } finally { stop(); vi.useRealTimers(); }
  });

  it.each(['unconfigured', 'unsupported'] as const)('本次 check 直接报告 %s 时旧结果与配置都失效', async status => {
    const f = fixture();
    await f.notice.start();
    f.check.mockResolvedValueOnce({ ...config, status, sourceKey: null, release });
    await f.notice.check();
    expect(f.notice.getSnapshot()).toMatchObject({ ...empty, configured: false, supported: status === 'unconfigured' });
  });

  it('重开只采信检查时间与选择，恶意持久化的发布说明不能产生提醒', async () => {
    const f = fixture();
    await f.notice.start();
    const fake = { ...release, version: '99.0.0', summary: '伪造说明' };
    for (const [key, value] of f.values) {
      // 用实际落盘键注入一条仍在有效期内、外形完整的伪结果，而非猜一个无人读取的键。
      f.values.set(key, JSON.stringify({ ...(/^[{]/.test(value) ? JSON.parse(value) : {}),
        lastCheckedAt: 0, auto: true, release: fake, status: 'available', prompt: true, badge: true }));
    }
    expect(f.values.size).toBeGreaterThan(0);
    const again = f.open();
    f.clock.time++;
    await again.start();
    expect(f.check).toHaveBeenCalledTimes(1);
    expect(again.getSnapshot()).toMatchObject({ ...empty, lastCheckedAt: 0 });
    f.check.mockRejectedValueOnce('来源无法读取');
    await again.check();
    expect(again.getSnapshot()).toMatchObject(empty);
    expect(JSON.stringify(again.getSnapshot())).not.toContain('伪造说明');
  });

  it.each([
    ['损坏', '{'], ['超长', JSON.stringify({ auto: true, extra: 'x'.repeat(4096) })],
  ])('%s的持久化记录不能开启自动检查，用户仍可手动核实', async (_, raw) => {
    const f = fixture();
    f.storage.getItem.mockReturnValueOnce(raw);
    await f.notice.start();
    expect(f.check).not.toHaveBeenCalled();
    expect(f.notice.getSnapshot()).toMatchObject({ ...empty, auto: false });
    await f.notice.check();
    expect(f.notice.getSnapshot()).toMatchObject({ ...quiet, release });
  });

  it('存储不可用不阻断设置里的手动检查；订阅可卸载，快照引用稳定', async () => {
    const f = fixture();
    f.storage.getItem.mockImplementation(() => { throw new Error('存储不可用'); });
    f.storage.setItem.mockImplementation(() => { throw new Error('存储只读'); });
    const calls = vi.fn();
    const stop = f.notice.subscribe(calls);
    await f.notice.check();
    expect(f.notice.getSnapshot()).toMatchObject({ release, busy: false });
    expect(f.notice.getSnapshot()).toBe(f.notice.getSnapshot());
    expect(calls).toHaveBeenCalled();
    stop();
    calls.mockClear();
    f.notice.setAuto(false);
    expect(calls).not.toHaveBeenCalled();
  });
});

it('手查等待按轮计时，只有同轮明确回退才显示备用来源，迟到信号不跨轮', async () => {
  vi.useFakeTimers();
  try {
    const pending = [deferred<NoticeReply>(),deferred<NoticeReply>()];
    let progress: ((s:{checkId:number;fallbackActive:boolean})=>void) | undefined;
    const notice = createTrialNotice({storage:fixture().storage,now:Date.now,read:async () => config,checkWithProgress:async (id,callback)=>{
      progress=callback;
      return pending[Number(id)-1]!.promise;
    }});
    const first=notice.check();
    expect(notice.check()).toBe(first);
    expect(notice.getSnapshot().waiting).toBe('正在检查适合这台电脑的版本…');
    await vi.advanceTimersByTimeAsync(3999);
    expect(notice.getSnapshot().waiting).toBe('正在检查适合这台电脑的版本…');
    await vi.advanceTimersByTimeAsync(1);
    expect(notice.getSnapshot().waiting).toBe('检查时间有点长，可以继续使用，或点「查看全部发布」。');
    const stale=progress;
    progress?.({checkId:2,fallbackActive:true});
    expect(notice.getSnapshot().waiting).not.toContain('备用');
    progress?.({checkId:1,fallbackActive:true});
    expect(notice.getSnapshot().waiting).toBe('正在尝试备用来源…');
    pending[0]!.resolve({...config,status:'current',checkId:1,partial:true});
    await first;
    expect(notice.getSnapshot().message).toBe('本机为 v2.2.0-fox.9，暂未发现适配本机的更高版本。部分发布信息暂时无法确认，可点「查看全部发布」核对。');
    const second=notice.check();
    stale?.({checkId:1,fallbackActive:true});
    expect(notice.getSnapshot().waiting).toBe('正在检查适合这台电脑的版本…');
    pending[1]!.resolve({...config,status:'current',currentVersion:''});
    await second;
    expect(notice.getSnapshot().message).toBe('暂未发现适配本机的更高版本。');
    expect(notice.getSnapshot().waiting).toBeUndefined();
  } finally {vi.useRealTimers();}
});

describe('部分结果的同轮补丁', () => {
  function rounds() {
    const f = fixture();
    const replies: Array<(reply: NoticeReply) => void> = [];
    const checkWithProgress = vi.fn(async (id: number, _progress: unknown, patch: (r: NoticeReply) => void): Promise<NoticeReply> => {
      replies.push(patch);
      return { ...config, status: 'current', partial: true, checkId: id };
    });
    const notice = createTrialNotice({ ...f, now: () => f.clock.time, checkWithProgress });
    const update = (checkId: number): NoticeReply => ({ ...config, status: 'available', release, checkId });
    return { notice, replies, update, checkWithProgress };
  }

  it('同一轮只提醒一次，快速唤醒不丢续核，错架构、降级和重复通知不入存储', async () => {
    const { notice, replies, update, checkWithProgress } = rounds();
    await notice.start();
    await notice.foreground();
    const apply = replies[0]!;
    for (const bad of [
      update(42), { ...update(1), architecture: 'x86_64' }, { ...update(1), sourceKey: 'unrelated' },
      { ...update(1), release: { ...release, version: '2.2.0-fox.8' } },
    ]) apply(bad);
    expect(notice.getSnapshot().release).toBeNull();
    apply(update(1));
    expect(notice.getSnapshot()).toMatchObject({ prompt: true, release });
    notice.presented(release.version);
    notice.dismiss();
    apply({ ...update(1), release: { ...release, version: '3.0.0' } });
    expect(notice.getSnapshot()).toMatchObject({ prompt: false, release });
    expect(checkWithProgress).toHaveBeenCalledTimes(1);
  });

  it('重新手查立即作废旧轮，关闭自动提醒后不被旧后台续核唤醒', async () => {
    const { notice, replies, update } = rounds();
    await notice.start();
    const fresh = notice.check();
    replies[0]!(update(1));
    await fresh;
    replies[0]!(update(1));
    expect(notice.getSnapshot().release).toBeNull();
    replies[1]!(update(2));
    expect(notice.getSnapshot()).toMatchObject({ prompt: false, release });
    const other = rounds();
    await other.notice.start();
    other.notice.setAuto(false);
    other.replies[0]!(update(1));
    expect(other.notice.getSnapshot()).toMatchObject({ ...empty, auto: false });
  });
});
