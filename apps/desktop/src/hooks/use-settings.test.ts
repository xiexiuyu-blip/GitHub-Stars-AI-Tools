import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DEFAULT_SETTINGS } from '@/types-settings';

const invokeMock = vi.hoisted(() => vi.fn());
const harness = vi.hoisted(() => ({
  active: null as null | {
    cursor: number;
    slots: { value?: unknown; ref?: { current: unknown }; effects: (() => void)[]; cleanups: (() => void)[] };
  },
}));

const slotState = vi.hoisted(() => ({
  states: [] as unknown[],
  refs: [] as { current: unknown }[],
  didMount: false,
  cursor: 0,
  effects: [] as (() => void)[],
  cleanup: undefined as undefined | (() => void),
}));

vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('react', () => ({
  useState: <T,>(initial: T) => {
    const idx = slotState.cursor++;
    if (!(idx in slotState.states)) {
      slotState.states[idx] = initial;
    }
    return [
      slotState.states[idx] as T,
      (next: T | ((prev: T) => T)) => {
        slotState.states[idx] = typeof next === 'function' ? (next as (prev: T) => T)(slotState.states[idx] as T) : next;
      },
    ];
  },
  useRef: <T,>(initial: T) => {
    const idx = slotState.cursor++;
    if (!(idx in slotState.refs)) {
      slotState.refs[idx] = { current: initial };
    }
    return slotState.refs[idx] as { current: T };
  },
  useEffect: (effect: () => void | (() => void), deps?: unknown[]) => {
    if (!slotState.didMount && Array.isArray(deps) && deps.length === 0) {
      slotState.effects.push(() => {
        const cleanup = effect();
        if (cleanup) slotState.cleanup = cleanup;
      });
    }
  },
}));

import { useSettings } from './use-settings';

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function mountSettings() {
  slotState.states = [];
  slotState.refs = [];
  slotState.didMount = false;
  slotState.cursor = 0;
  slotState.effects = [];

  const render = () => {
    slotState.cursor = 0;
    const api = useSettings();
    if (!slotState.didMount) {
      slotState.didMount = true;
      slotState.effects.splice(0).forEach((fn) => fn());
    }
    return api;
  };
  return { render };
}

describe('useSettings 并发持久化顺序保护', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.stubGlobal('localStorage', {
      getItem: vi.fn(() => null),
      setItem: vi.fn(),
      removeItem: vi.fn(),
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('同步与 AI 的写入失败不回报成功，同值重试成功后清除错误', async () => {
    let failWrite = false;
    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_app_settings') return DEFAULT_SETTINGS;
      if (command === 'save_app_settings' && failWrite) throw new Error('write failed');
      return null;
    });
    const host = mountSettings();
    host.render();
    await vi.waitFor(() => expect(host.render().isLoading).toBe(false));

    failWrite = true;
    expect(await host.render().updateSync({ autoSyncInterval: 15 })).toBe(false);
    expect(host.render().settingsError).toContain('设置未保存');
    expect(await host.render().updateAI({ model: 'example' })).toBe(false);
    expect(host.render().settingsError).toContain('设置未保存');

    failWrite = false;
    expect(await host.render().updateSync({ autoSyncInterval: 15 })).toBe(true);
    expect(await host.render().updateAI({ model: 'example' })).toBe(true);
    expect(host.render().settingsError).toBeNull();
  });

  it('关闭当前设置错误后，下次同一错误仍会提示', async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_app_settings') return DEFAULT_SETTINGS;
      if (command === 'save_app_settings') throw new Error('write failed');
      return null;
    });
    const host = mountSettings();
    host.render();
    await vi.waitFor(() => expect(host.render().isLoading).toBe(false));
    await host.render().updateSync({ autoSyncInterval: 15 });
    expect(host.render().settingsError).toContain('设置未保存');
    host.render().dismissSettingsError();
    expect(host.render().settingsError).toBeNull();
    await host.render().updateSync({ autoSyncInterval: 15 });
    expect(host.render().settingsError).toContain('设置未保存');
  });

  it('连续并发修改 theme、ai 与 general 时按顺序合并最新状态，不互相覆盖', async () => {
    const savedSnapshots: Array<Record<string, unknown>> = [];
    const firstLookup = deferred<boolean>();

    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === 'get_app_settings') return DEFAULT_SETTINGS;
      if (command === 'has_ai_api_key') return firstLookup.promise;
      if (command === 'has_embedding_api_key') return false;
      if (command === 'save_app_settings') {
        savedSnapshots.push(JSON.parse(JSON.stringify(args?.settings ?? {})));
        return null;
      }
      return null;
    });

    const host = mountSettings();
    const firstRender = host.render();
    // Wait for initial loadSettings (resolve first has_ai_api_key check)
    firstLookup.resolve(false);
    await new Promise((r) => setTimeout(r, 10));

    // Prepare slow key lookup only for subsequent provider switch
    const slowAiLookup = deferred<boolean>();
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === 'has_ai_api_key') return slowAiLookup.promise;
      if (command === 'save_app_settings') {
        savedSnapshots.push(JSON.parse(JSON.stringify(args?.settings ?? {})));
        return null;
      }
      return null;
    });

    const api = host.render();
    const p1 = api.updateAI({ provider: 'openai-compatible', model: 'deepseek-chat' });
    const p2 = api.updateTheme({ mode: 'dark' });
    const p3 = api.updateGeneral({ showWelcomeOnStartup: false });

    slowAiLookup.resolve(true);
    await Promise.all([p1, p2, p3]);

    const latest = host.render().settings;
    expect(latest.ai.provider).toBe('openai-compatible');
    expect(latest.ai.model).toBe('deepseek-chat');
    expect(latest.theme.mode).toBe('dark');
    expect(latest.general.showWelcomeOnStartup).toBe(false);

    const lastPersisted = savedSnapshots.at(-1) as typeof DEFAULT_SETTINGS;
    expect(lastPersisted.ai.provider).toBe('openai-compatible');
    expect(lastPersisted.theme.mode).toBe('dark');
    expect(lastPersisted.general.showWelcomeOnStartup).toBe(false);
  });

  it('持久化仍在排队时，连续输入 model 和 baseUrl 立即同步更新受控状态不丢字符', async () => {
    const savedSnapshots: Array<Record<string, unknown>> = [];
    const firstLookup = deferred<boolean>();
    const initialRemoteSettings = {
      ...DEFAULT_SETTINGS,
      ai: { ...DEFAULT_SETTINGS.ai, provider: 'openai' as const, providerPreset: 'openai' as const },
    };

    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === 'get_app_settings') return initialRemoteSettings;
      if (command === 'has_ai_api_key') return firstLookup.promise;
      if (command === 'has_embedding_api_key') return false;
      if (command === 'save_app_settings') {
        savedSnapshots.push(JSON.parse(JSON.stringify(args?.settings ?? {})));
        return null;
      }
      return null;
    });

    const host = mountSettings();
    host.render();
    firstLookup.resolve(false);
    await new Promise((r) => setTimeout(r, 10));

    const firstSave = deferred<null>();
    let saveCount = 0;
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === 'has_ai_api_key') return false;
      if (command === 'save_app_settings') {
        saveCount += 1;
        savedSnapshots.push(JSON.parse(JSON.stringify(args?.settings ?? {})));
        if (saveCount === 1) {
          return firstSave.promise;
        }
        return null;
      }
      return null;
    });

    const api = host.render();
    const p0 = api.updateTheme({ mode: 'dark' });
    const p1 = api.updateAI({ model: 'g' });
    const p2 = api.updateAI({ model: 'gp' });
    const p3 = api.updateAI({ model: 'gpt-4o' });
    const p4 = api.updateAI({ baseUrl: 'https://api.example.com/v1' });

    const immediate = host.render().settings;
    expect(immediate.theme.mode).toBe('dark');
    expect(immediate.ai.model).toBe('gpt-4o');
    expect(immediate.ai.baseUrl).toBe('https://api.example.com/v1');

    firstSave.resolve(null);
    await Promise.all([p0, p1, p2, p3, p4]);

    const latest = host.render().settings;
    expect(latest.ai.model).toBe('gpt-4o');
    expect(latest.ai.baseUrl).toBe('https://api.example.com/v1');

    const lastPersisted = savedSnapshots.at(-1) as typeof DEFAULT_SETTINGS;
    expect(lastPersisted.theme.mode).toBe('dark');
    expect(lastPersisted.ai.model).toBe('gpt-4o');
    expect(lastPersisted.ai.baseUrl).toBe('https://api.example.com/v1');
  });

  it('切换服务商等待密钥检查期间用户手动输入新密钥，不会被旧占位符覆盖', async () => {
    const firstLookup = deferred<boolean>();

    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_app_settings') return DEFAULT_SETTINGS;
      if (command === 'has_ai_api_key') return firstLookup.promise;
      if (command === 'has_embedding_api_key') return false;
      return null;
    });

    const host = mountSettings();
    host.render();
    firstLookup.resolve(false);
    await new Promise((r) => setTimeout(r, 10));

    const slowAiLookup = deferred<boolean>();
    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'has_ai_api_key') return slowAiLookup.promise;
      return null;
    });

    const api = host.render();
    const switchPromise = api.updateAI({ provider: 'openai', providerPreset: 'openai' });
    expect(host.render().settings.ai.apiKey).toBe('');

    const draftPromise = api.updateAIKeyDraft('sk-live-new');
    expect(host.render().settings.ai.apiKey).toBe('sk-live-new');

    slowAiLookup.resolve(true);
    await Promise.all([switchPromise, draftPromise]);

    expect(host.render().settings.ai.apiKey).toBe('sk-live-new');
    await api.flushAIKey('sk-live-new');
  });
});

describe('清空后迟到的设置写入', () => {
  it('已退役的页面取消保存计时和排队写入，不发送删除或补写请求', async () => {
    vi.useFakeTimers();
    try {
      invokeMock.mockReset();
      invokeMock.mockImplementation(async (command: string) => command === 'get_app_settings'
        ? { ...DEFAULT_SETTINGS, ai: { ...DEFAULT_SETTINGS.ai, provider: 'openai' } } : false);
      const { render } = mountSettings();
      render();
      await vi.waitFor(() => expect(render().isLoading).toBe(false));
      const settings = render();
      invokeMock.mockClear();
      const pending = settings.updateAIKeyDraft('fixture');
      settings.stopSettingsWrites();
      await pending;
      await vi.runAllTimersAsync();
      expect(invokeMock).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });
  it('同槽换地址立即丢弃旧草稿，延时保存和慢回执不跨端点', async () => {
    const a = 'https://api.deepseek.com/v1';
    const b = 'https://generativelanguage.googleapis.com/v1beta/openai';
    const slow = deferred<boolean>();
    const settings = { ...DEFAULT_SETTINGS, ai: { ...DEFAULT_SETTINGS.ai, provider: 'openai-compatible', baseUrl: a } };
    let restart = false;
    invokeMock.mockImplementation(async (cmd: string, args) => {
      if (cmd === 'get_app_settings') return settings;
      if (cmd === 'has_ai_api_key') return args.provider.includes(b) ? slow.promise : !restart;
      if (cmd === 'save_app_settings') Object.assign(settings, args.settings);
      return false;
    });
    const host = mountSettings();
    host.render();
    await vi.waitFor(() => expect(host.render().settings.ai.apiKey).toBeTruthy());
    const api = host.render();
    const pending = api.updateAI({ baseUrl: b, providerPreset: 'gemini' });
    expect(host.render().settings.ai.apiKey).toBe('');
    const switched = api.updateAI({ baseUrl: a });
    slow.resolve(false);
    await Promise.all([pending, switched]);
    expect(host.render().settings.ai.apiKey).toBeTruthy();
    vi.useFakeTimers();
    try {
      await api.updateAIKeyDraft('synthetic-A');
      await api.updateAI({ baseUrl: b });
      await vi.advanceTimersByTimeAsync(900);
      expect(host.render().settings.ai.apiKey).toBe('');
      expect(invokeMock.mock.calls.some(([name]) => ['save_ai_api_key', 'clear_ai_api_key'].includes(name))).toBe(false);
      expect(JSON.stringify(settings)).not.toContain('synthetic-A');
    } finally {
      vi.useRealTimers();
    }
    restart = true;
    const next = mountSettings();
    next.render();
    await vi.waitFor(() => expect(next.render().settings.ai.baseUrl).toBe(b));
    expect(next.render().settings.ai.apiKey).toBe('');
  });
});

describe('启动设置读取失败时的写入隔离', () => {
  it('首次没有设置时正常初始化，已卸载的旧读取不能再写入', async () => {
    const old = deferred<null>();
    invokeMock.mockReset().mockImplementationOnce(() => old.promise).mockResolvedValue(null);
    mountSettings().render();
    slotState.cleanup?.();
    const host = mountSettings();
    host.render();
    await vi.waitFor(() => expect(host.render().isLoading).toBe(false));
    old.resolve(null);
    await old.promise;
    expect(invokeMock.mock.calls.filter(([cmd]) => cmd === 'save_app_settings')).toHaveLength(1);
    expect(await host.render().updateSync({enableAutoSync:true})).toBe(true);
    expect(host.render().settingsError).toBeNull();
  });

  it('关闭欢迎、修改设置、保存或清除密钥、定时和卸载都不能覆盖恢复可读的配置', async () => {
    const saved = { ...DEFAULT_SETTINGS, theme: { mode: 'dark' }, sync: { enableAutoSync: true, autoSyncInterval: 45 }, legacyAiEndpointFingerprint: 'original' };
    let disk = saved;
    const writes: string[] = [];
    let fail = true;
    invokeMock.mockImplementation(async (command: string, args) => {
      if (command === 'get_app_settings') {
        if (fail) throw new Error('暂时无法读取');
        return disk;
      }
      if (command.startsWith('save_') || command.startsWith('clear_')) writes.push(command);
      if (command === 'save_app_settings') disk = args.settings;
      return false;
    });
    const host = mountSettings();
    host.render();
    await vi.waitFor(() => expect(host.render().isLoading).toBe(false));
    expect(host.render().settingsError).toContain('设置没读出来');
    expect.soft(writes.slice()).toEqual([]);
    fail = false;
    vi.useFakeTimers();
    try {
      await host.render().updateGeneral({showWelcomeOnStartup:false});
      await host.render().updateTheme({mode:'light'});
      expect.soft(await host.render().updateSync({enableAutoSync:false})).toBe(false);
      expect.soft(await host.render().updateAI({provider:'openai',apiKey:''})).toBe(false);
      await host.render().updateEmbedding({provider:'openai',apiKey:''});
      await host.render().updateAIKeyDraft('synthetic');
      await vi.runAllTimersAsync();
      await host.render().updateAIKeyDraft('next');
      const attempts = await Promise.allSettled([
        host.render().flushAIKey(), host.render().flushEmbeddingKey(''), host.render().flushEmbeddingKey('synthetic'),
      ]);
      expect(attempts.map(item => item.status)).toEqual(['rejected', 'rejected', 'rejected']);
      await host.render().updateAIKeyDraft('last');
      slotState.cleanup?.();
      await vi.runAllTimersAsync();
      expect.soft(host.render().settingsError).toBeTruthy();
      expect.soft(writes).toEqual([]);
      expect.soft(disk).toEqual(saved);
    } finally { vi.useRealTimers(); }
    const restart = mountSettings();
    restart.render();
    await vi.waitFor(() => expect(restart.render().isLoading).toBe(false));
    expect(restart.render().settings.theme.mode).toBe('dark');
    expect(restart.render().settings.sync).toMatchObject(saved.sync);
  });
});
