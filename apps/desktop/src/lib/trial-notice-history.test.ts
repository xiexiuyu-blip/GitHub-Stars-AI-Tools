import { describe, expect, it, vi } from 'vitest';
import { createTrialNotice, type NoticeMode, type NoticeReply } from './trial-notice';

const DAY = 86_400_000;
const start = Date.UTC(2026, 11, 18);
const identity = { sourceKey: 'friends-A', architecture: 'aarch64', currentVersion: '2.2.0-fox.9' };
const release = { version: '2.2.0-fox.10', date: '2026-12-18', summary: '改进收藏计数。' };
const quiet = { badge: false, prompt: false };
const empty = { ...quiet, release: null };

function fixture() {
  const clock = { at: start };
  const config: NoticeReply = { ...identity, status: 'configured' };
  const values = new Map<string, string>();
  const storage = {
    get length() { return values.size; },
    key: (i: number) => [...values.keys()][i] ?? null,
    getItem: vi.fn((key: string) => values.get(key) ?? null),
    setItem: (key: string, value: string) => { values.set(key, value); },
  };
  const check = vi.fn(async (): Promise<NoticeReply> => ({ ...config, status: 'available', release }));
  const read = vi.fn(async (mode: NoticeMode) => mode === 'config' ? { ...config } : check());
  const open = () => createTrialNotice({ storage, read, now: () => clock.at });
  return { open, read, check, storage, values, clock, config };
}

// 修改本次真实回执实际写入的记录；不是向一个可能无人读取的猜测键写夹具。
function stored(f: ReturnType<typeof fixture>) {
  const entries = [...f.values].filter(([, raw]) => raw.includes(release.summary));
  expect(entries).toHaveLength(1);
  const [key, raw] = entries[0];
  const record: Record<string, unknown> = JSON.parse(raw);
  return { key, raw, record };
}

describe('REL-02 设置只读回看上次检查', () => {
  it('同一来源、架构及安装版在 24 小时内可回看三个字段，重开和回前台都不报新或延长有效期', async () => {
    const f = fixture();
    const first = f.open();
    await first.start();
    expect(first.getSnapshot()).toMatchObject({ release, badge: true, prompt: true });
    f.clock.at += DAY - 1;
    const again = f.open(), published: boolean[] = [];
    const stop = again.subscribe(() => {
      const s = again.getSnapshot();
      published.push(s.prompt || s.badge);
    });
    try {
      await again.start();
      await again.foreground();
      again.view();
      expect(f.read.mock.calls).toEqual([['config'], ['check'], ['config'], ['config']]);
      expect(again.getSnapshot()).toMatchObject({ ...quiet, lastCheckedAt: start, message: expect.stringContaining('上次检查') });
      expect(again.getSnapshot().release).toEqual(release);
      expect(published).not.toContain(true);
      f.clock.at++;
      expect(again.getSnapshot()).toMatchObject(empty);
      expect(f.check).toHaveBeenCalledTimes(1);
    } finally { stop(); }
  });

  it.each(['skip', 'later', 'off'] as const)('%s 跨重开仍可在设置回看，但缓存不解除抑制', async action => {
    const f = fixture(), first = f.open();
    await first.start();
    if (action === 'off') first.setAuto(false);
    else first[action]();
    f.clock.at += 100;
    const again = f.open();
    await again.start();
    expect(again.getSnapshot()).toMatchObject({ ...quiet, release, auto: action !== 'off' });
    expect(again.getSnapshot().message).toContain('上次检查');
    if (action === 'skip') expect(again.getSnapshot().message).toContain('跳过');
    if (action === 'later') expect(again.getSnapshot().message).toContain('暂缓');
    if (action === 'off') again.setAuto(true);
    again.later();
    await again.foreground();
    expect(again.getSnapshot()).toMatchObject({ release, ...quiet });
    expect(again.getSnapshot().message).toContain('上次检查');
    expect(f.check).toHaveBeenCalledTimes(1);
  });

  it.each([-1, DAY, DAY + 1])('与上次检查相差 %dms，回拨、恰好到期和过期都不加载', async delta => {
    const f = fixture(), first = f.open();
    await first.start();
    first.setAuto(false);
    f.clock.at += delta;
    const again = f.open();
    await again.start();
    expect(again.getSnapshot()).toMatchObject(empty);
    expect(f.check).toHaveBeenCalledTimes(1);
  });

  it.each([
    { sourceKey: 'friends-B' }, { architecture: 'x86_64' }, { currentVersion: '2.2.0-fox.8' },
  ])('即使把整条真记录搬到新键，也不能作为 %j 的历史', async changed => {
    const f = fixture(), first = f.open();
    await first.start();
    first.setAuto(false);
    const { raw } = stored(f);
    Object.assign(f.config, changed);
    f.storage.getItem.mockReturnValueOnce(raw);
    f.check.mockResolvedValueOnce({ ...f.config, status: 'current' });
    const again = f.open();
    const details: unknown[] = [];
    const stop = again.subscribe(() => details.push(again.getSnapshot().release));
    try {
      await again.start();
      expect(again.getSnapshot()).toMatchObject(empty);
      expect(details.filter(Boolean)).toEqual([]);
    } finally { stop(); }
  });

  it.each([
    ['同版', { ...release, version: identity.currentVersion }],
    ['较早的 fox 序号', { ...release, version: '2.2.0-fox.8' }],
    ['较早的正式版', { ...release, version: '2.1.99' }],
    ['非试用渠道的后缀', { ...release, version: '3.0.0-beta.1' }],
    ['带前导零的版本', { ...release, version: '2.2.0-fox.010' }],
    ['溢出原生 u64 的版本', { ...release, version: '2.2.0-fox.18446744073709551616' }],
    ['非闰日', { ...release, date: '2026-02-29' }],
    ['被日历进位的日期', { ...release, date: '2026-04-31' }],
    ['零年', { ...release, date: '0000-12-18' }],
    ['带时区而非日期', { ...release, date: '2026-12-18T00:00:00Z' }],
    ['缺字段', { version: release.version, summary: release.summary }],
    ['日期为数值', { ...release, date: start }],
    ['未知的领取地址字段', { ...release, url: 'https://fixture.invalid/package' }],
    ['未知的额外标志', { ...release, published: true }],
    ['281 个 Unicode 字符', { ...release, summary: '字'.repeat(281) }],
    ['没有中文', { ...release, summary: 'release notes' }],
    ['隐藏方向控制符', { ...release, summary: '更新\u202e说明' }],
    ['嵌入换行', { ...release, summary: '新版\n说明' }],
    ['HTML', { ...release, summary: '<b>说明</b>' }],
    ['内嵌链接', { ...release, summary: '新版见 https://fixture.invalid/' }],
    ['Markdown 链接', { ...release, summary: '[更新](相对路径)' }],
  ])('丢弃持久化的异常发布字段：%s', async (_, invalid) => {
    const f = fixture(), first = f.open();
    await first.start();
    first.setAuto(false);
    const { key, record } = stored(f);
    f.values.set(key, JSON.stringify({ ...record, release: invalid }));
    const again = f.open();
    await again.start();
    expect(again.getSnapshot()).toMatchObject(empty);
    expect(f.check).toHaveBeenCalledTimes(1);
  });

  it.each([
    ['2.2.0-fox.9', '2.2.0-fox.10', true],
    ['2.2.0-fox.10', '2.2.0-fox.9', false],
    ['2.2.0-fox.10', '2.2.0', true],
    ['2.2.0', '2.2.0-fox.99', false],
    ['2.9.0', '2.10.0-fox.1', true],
    ['2.2.0-fox.9007199254740992', '2.2.0-fox.9007199254740993', true],
    ['无法识别', '3.0.0', false],
  ] as const)('仅历史读写做保守校验：%s → %s 可回看=%s', async (installed, offered, accepted) => {
    const f = fixture();
    f.config.currentVersion = installed;
    const details = { version: offered, date: '2024-02-29', summary: '𠀀'.repeat(280) };
    f.check.mockResolvedValueOnce({ ...f.config, status: 'available', release: details });
    const first = f.open();
    await first.check();
    const again = f.open();
    await again.start();
    expect(again.getSnapshot().release).toEqual(accepted ? details : null);
    expect(again.getSnapshot()).toMatchObject(quiet);
    expect(f.check).toHaveBeenCalledTimes(1);
  });

  it.each(['error', 'current', 'wrong-scope', 'invalid-config'] as const)('%s 作废旧记录，即使同一毫秒重开也不回退', async outcome => {
    const f = fixture();
    await f.open().start();
    const again = f.open();
    await again.start();
    expect(again.getSnapshot()).toMatchObject({ release, ...quiet });
    if (outcome === 'invalid-config') {
      f.config.status = 'unconfigured';
      await again.foreground();
      f.config.status = 'configured';
    } else {
      if (outcome === 'error') f.check.mockRejectedValueOnce('网络已断开');
      else if (outcome === 'current') f.check.mockResolvedValueOnce({ ...f.config, status: 'current' });
      else f.check.mockResolvedValueOnce({ ...f.config, sourceKey: 'other', status: 'available', release });
      await again.check();
    }
    expect(again.getSnapshot()).toMatchObject(empty);
    const reopened = f.open();
    await reopened.start();
    expect(reopened.getSnapshot()).toMatchObject(empty);
    expect(f.check).toHaveBeenCalledTimes(outcome === 'invalid-config' ? 1 : 2);
  });

  it('格式可信的本地内容也没有报新权，不能利用一个未提示过的版本制造圆点或轻提示', async () => {
    const f = fixture();
    await f.open().start();
    const { key, record } = stored(f);
    f.values.set(key, JSON.stringify({ ...record, release: { ...release, version: '99.0.0' } }));
    const again = f.open(), alerts: boolean[] = [];
    const stop = again.subscribe(() => {
      const s = again.getSnapshot();
      alerts.push(s.badge || s.prompt);
      if (s.release) expect(s.message).toContain('上次检查');
    });
    try {
      await again.start();
      await again.foreground();
      expect(alerts).not.toContain(true);
      expect(f.check).toHaveBeenCalledTimes(1);
    } finally { stop(); }
  });

  it('只保存三个说明字段，不透传回执的地址或扩展属性', async () => {
    const f = fixture();
    const enriched = { ...release, downloadUrl: 'https://fixture.invalid/package', badge: true };
    f.check.mockResolvedValueOnce({ ...f.config, status: 'available', release: enriched });
    await f.open().check();
    expect(stored(f).raw).not.toMatch(/downloadUrl|fixture\.invalid|badge/);
    const again = f.open();
    await again.start();
    expect(again.getSnapshot().release).toEqual(release);
    expect(again.getSnapshot()).toMatchObject(quiet);
  });

  it.each(['error', 'current'])('旧记录撤销写入短暂失败，手动 %s 的最终状态仍能覆盖旧成功', async outcome => {
    const f = fixture();
    await f.open().start();
    const again = f.open();
    await again.start();
    vi.spyOn(f.storage, 'setItem').mockImplementationOnce(() => { throw new Error('暂不可写'); });
    if (outcome === 'error') f.check.mockRejectedValueOnce('网络已断开');
    else f.check.mockResolvedValueOnce({ ...f.config, status: 'current' });
    await again.check();
    expect(again.getSnapshot()).toMatchObject(empty);
    const reopened = f.open();
    await reopened.start();
    expect(f.check).toHaveBeenCalledTimes(2);
    expect(reopened.getSnapshot()).toMatchObject(empty);
  });

  it('从历史点手动检查，等待与失败期间无旧结果；下一次成功才更新回看内容', async () => {
    const f = fixture();
    await f.open().start();
    const again = f.open();
    await again.start();
    expect(again.getSnapshot().message).toContain('上次检查');
    let started!: () => void, fail!: () => void;
    const entered = new Promise<void>(ok => { started = ok; });
    f.check.mockImplementationOnce(() => new Promise((_, reject) => {
      started(); fail = () => reject('检查超时');
    }));
    const checking = again.check();
    await entered;
    expect(again.getSnapshot()).toMatchObject({ ...empty, busy: true });
    fail();
    await checking;
    expect(again.getSnapshot().message).toContain('超时');
    await again.foreground();
    expect(again.getSnapshot()).toMatchObject({ ...empty, message: expect.stringContaining('超时') });

    const newer = { ...release, version: '2.2.0-fox.11', summary: '改进设置显示。' };
    f.check.mockResolvedValueOnce({ ...f.config, status: 'available', release: newer });
    await again.check();
    expect(again.getSnapshot().release).toEqual(newer);
    expect(again.getSnapshot().message).not.toContain('上次检查');
    const reopened = f.open();
    await reopened.start();
    expect(reopened.getSnapshot()).toMatchObject({ ...quiet, release: newer, message: expect.stringContaining('上次检查') });
  });
});
