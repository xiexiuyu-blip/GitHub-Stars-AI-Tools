import { freshNoticeTime, NOTICE_DAY as DAY, noticeKey, openNoticeStorage, type NoticeStorage } from './trial-notice-storage';
import { desktop, type DesktopPlatform } from './desktop-platform';

export type NoticeMode = 'config' | 'check';
export type NoticeRelease = { version: string; date: string; summary: string; tag?: string };
export type NoticeReply = {
  status: 'unsupported' | 'unconfigured' | 'configured' | 'current' | 'available' | 'missing';
  currentVersion: string;
  architecture: string;
  sourceKey: string | null;
  release?: NoticeRelease | null;
};

type NoticeChoice = 'later' | 'skipped';

export type NoticeSnapshot = {
  supported: boolean; configured: boolean; ready: boolean; auto: boolean; busy: boolean;
  currentVersion: string; release: NoticeRelease | null; lastCheckedAt: number | null;
  message: string; choice: NoticeChoice | null; badge: boolean; prompt: boolean;
};

const HISTORY = '上次检查记录，尚未重新核实。';
const QUIET = { badge: false, prompt: false };
const EMPTY = { ...QUIET, release: null, choice: null };
const EXPIRED = '上次检查结果已过期，请重新检查。';
const VOLATILE = '未能保存这个选择，仅在本次打开时生效。';
const AVAILABLE = '有适配本机的试用新版。';
const LATER = '已暂缓自动提醒 24 小时，仍可在这里查看新版。';
const SKIPPED = '已跳过此版本的自动提醒，仍可在这里查看。';

function checkError(reason: unknown) {
  // 只识别错误类别，不把底层地址、路径或原始响应带到面板。
  const text = (typeof reason === 'string' ? reason : reason instanceof Error ? reason.message : '').slice(0, 256);
  if (text === '暂时无法检查更新') return '暂时无法检查更新，请稍后重试。';
  if (/超时|timeout/i.test(text)) return '检查更新超时，请稍后重试。';
  if (/限流|频繁|429/.test(text)) return '检查过于频繁，请稍后重试。';
  if (/断网|离线|网络|连接|offline|network/i.test(text)) return '无法连接更新来源，请检查网络后重试。';
  return '这次没能检查更新，请稍后重试。';
}

function suppressionNote(choice: NoticeChoice | null) {
  return choice === 'skipped' ? SKIPPED : choice === 'later' ? LATER : '';
}

function availableChoice(choice: NoticeChoice | 'seen' | null, snoozed: boolean) {
  return choice === 'skipped' || (choice === 'later' && snoozed) ? choice : null;
}

type Intent = { manual: boolean; muted: boolean };
type Dependencies = { read: (mode: NoticeMode) => Promise<NoticeReply>; now: () => number; storage: NoticeStorage; platform?: DesktopPlatform };

export function createTrialNotice({ read, now, storage, platform = desktop.platform }: Dependencies) {
  let state: NoticeSnapshot = {
    supported: false, configured: false, ready: false, auto: true, busy: false,
    currentVersion: '', lastCheckedAt: null, message: '', ...EMPTY,
  };
  let scope: ReturnType<typeof openNoticeStorage> | null = null;
  let initialAuto: boolean | undefined;
  let flight: { intent: Intent; done: Promise<void> } | null = null;
  const listeners = new Set<() => void>();

  // 面板可回看历史；只有本进程的 check 回执能报新。计时器更新到期结果和暂缓状态。
  let displayedAt: number | null = null;
  let historical = false;
  // 本次关闭只留在内存，作用域与版本选择一致，不影响稍后、跳过和自动检查。
  const dismissedVersions = new Map<string, string>();
  const label = (message: string) => historical ? HISTORY + message : message;
  let expired: NoticeSnapshot | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  function getSnapshot() {
    if (displayedAt !== null) {
      const age = now() - displayedAt;
      if (age < 0 || age >= DAY) expired ??= { ...state, ...EMPTY, message: EXPIRED };
    }
    return expired ?? state;
  }
  function scheduleExpiry() {
    clearTimeout(timer);
    if (displayedAt === null || !listeners.size) return;
    const at = now();
    const snoozedAt = state.choice === 'later' ? scope?.prefs.snoozedAt : null;
    const deadline = Math.min(displayedAt + DAY, snoozedAt == null ? Infinity : snoozedAt + DAY);
    timer = setTimeout(() => publish({}), at < displayedAt ? 0 : Math.max(0, deadline - at));
  }
  function stamp(at: number | null, fromHistory = false) {
    displayedAt = at;
    historical = fromHistory;
    expired = null;
  }
  function publish(patch: Partial<NoticeSnapshot>) {
    const previous = state;
    state = getSnapshot();
    if (state !== previous) stamp(null);
    const keys = Object.keys(patch) as (keyof NoticeSnapshot)[];
    if (keys.some(key => state[key] !== patch[key])) state = { ...state, ...patch };
    if (state.choice === 'later' && !freshNoticeTime(scope?.prefs.snoozedAt, now())) {
      const message = state.message === label(LATER) ? label(historical ? '' : AVAILABLE) : state.message;
      state = { ...state, choice: null, message };
    }
    scheduleExpiry();
    if (state !== previous) listeners.forEach(listener => listener());
  }
  function clearResult(patch: Partial<NoticeSnapshot>) {
    stamp(null);
    publish({ ...EMPTY, message: '', ...patch });
  }
  function clearConfig(message: string, supported = state.supported, currentVersion = state.currentVersion) {
    scope?.forgetRelease();
    scope = null;
    initialAuto = undefined;
    clearResult({ supported, currentVersion, configured: false, ready: true, auto: true, lastCheckedAt: null, message });
  }
  function unavailable(reply: NoticeReply) {
    if (reply.status !== 'unconfigured' && reply.status !== 'unsupported') return false;
    const supported = reply.status === 'unconfigured';
    clearConfig(supported ? '暂未配置更新来源' : '', supported, reply.currentVersion);
    return true;
  }
  function configure(reply: NoticeReply) {
    if (unavailable(reply)) return null;
    const identity = { ...reply, platform };
    const key = reply.status === 'configured' && noticeKey(identity);
    if (!key) {
      clearConfig('未能确认更新来源，请稍后重试。');
      return null;
    }
    if (scope?.key !== key) {
      scope?.forgetRelease();
      scope = openNoticeStorage(storage, key, identity, now());
      if (initialAuto !== undefined) scope.save({ auto: initialAuto });
      initialAuto = undefined;
      clearResult({ ready: true, supported: true, configured: true, currentVersion: reply.currentVersion,
        auto: scope.prefs.auto, lastCheckedAt: scope.prefs.lastCheckedAt });
    }
    return scope;
  }

  async function run(intent: Intent) {
    const before = scope;
    let touched = before;
    let checking = false;
    try {
      const firstConfig = !state.ready;
      const active = configure(await read('config'));
      if (!active) return;
      touched = active;
      const at = now();
      const recent = (time: number | null) => time !== null && at - time < DAY;
      const { auto, lastCheckedAt, snoozedAt, release: previous } = active.prefs;
      if (!intent.manual && (intent.muted || !auto || recent(lastCheckedAt) || recent(snoozedAt))) {
        // 只在首次配置确认、此次不会联网时回看。不在检查失败、配置撤回或切换后回退到存储。
        if (firstConfig && !intent.muted && previous && freshNoticeTime(lastCheckedAt, at)) {
          const choice = availableChoice(active.choice(previous.version), recent(snoozedAt));
          stamp(lastCheckedAt, true);
          publish({ release: previous, choice, ...QUIET, message: label(suppressionNote(choice)) });
        }
        return;
      }

      // 失败也计入自动检查间隔；若无法保存节流时间，只允许显式手动检查。
      const saved = active.beginCheck(at, !intent.manual);
      if (!saved && !intent.manual) {
        clearResult({ message: '无法保存检查时间，请手动检查更新。' });
        return;
      }
      checking = true;
      clearResult({ lastCheckedAt: at, busy: true });
      const reply = await read('check');
      if (unavailable(reply)) return;
      if (noticeKey({ ...reply, platform }) !== active.key) {
        clearConfig('更新来源或本机版本已变化，请重新检查。');
        return;
      }
      if (!intent.manual && intent.muted) return;
      if (reply.status === 'missing') {
        stamp(now());
        publish({ ...EMPTY, message: '近期未找到本机可用的安装包。' });
        return;
      }
      if (reply.status === 'current') {
        stamp(now());
        publish({ ...EMPTY, message: '暂无适配本机的试用新版。' });
        return;
      }
      const r = reply.release;
      if (reply.status !== 'available' || !r || ![r.version, r.date, r.summary].every(v => typeof v === 'string' && v.trim())) {
        clearResult({ message: '未能确认新版信息，请稍后重试。' });
        return;
      }

      const choice = active.choice(r.version);
      const snoozed = freshNoticeTime(active.prefs.snoozedAt, now());
      const badge = active.prefs.auto && !intent.muted && !snoozed && choice !== 'skipped';
      // 手查已在面板显示。被其他提示暂避的版本等真正显示时才写入提示记录。
      const prompt = badge && !intent.manual && choice !== 'seen' && dismissedVersions.get(active.key) !== r.version;
      const details = { version: r.version, date: r.date, summary: r.summary, ...(r.tag && { tag: r.tag }) };
      const receivedAt = now();
      active.remember(details, receivedAt);
      stamp(receivedAt);
      const selection = availableChoice(choice, snoozed);
      publish({ release: details, choice: selection, badge, prompt, message: suppressionNote(selection) || AVAILABLE });
    } catch (reason) {
      if (!checking) clearConfig('暂时无法读取更新设置，请稍后重试。');
      else if (intent.manual || !intent.muted) clearResult({ message: checkError(reason) });
    } finally {
      // 手动检查不依赖存储可写；若入场清旧记录时写失败，收尾时补写最终状态，不重试网络。
      if (before !== touched) before?.flush();
      const saved = touched?.flush();
      flight = null;
      const warn = saved === false && intent.manual && state.configured;
      publish({ busy: false, ...(warn && { message: state.message + '未能保存本次检查记录。' }) });
    }
  }

  function request(manual: boolean) {
    if (!flight) {
      const intent = { manual, muted: false };
      flight = { intent, done: Promise.resolve().then(() => run(intent)) };
    }
    if (manual) {
      flight.intent.manual = true;
      if (historical) clearResult({ busy: true });
      else publish({ busy: true });
    }
    return flight.done;
  }

  function setAuto(auto: boolean) {
    if (!auto && flight) flight.intent.muted = true;
    if (!scope) {
      if (!state.ready) { initialAuto = auto; publish({ auto }); }
      return;
    }
    if (scope.prefs.auto === auto) return;
    const saved = scope.save({ auto });
    publish({ auto, ...(!auto && QUIET), ...(!saved && { message: label(VOLATILE) }) });
  }

  function choose(action: 'later' | 'skipped' | 'seen') {
    const version = getSnapshot().release?.version;
    if (!scope || !version) return;
    const previous = scope.choice(version);
    if (previous === 'skipped') return;
    if (previous === 'later' && freshNoticeTime(scope.prefs.snoozedAt, now())) {
      if (action === 'seen') publish({ prompt: false });
      if (action !== 'skipped') return;
    }
    const savedTime = action !== 'later' || scope.save({ snoozedAt: now() });
    const savedChoice = previous === action || scope.choose(version, action);
    if (action === 'seen') {
      publish({ prompt: false, ...(!savedChoice && { message: label(VOLATILE) }) });
    } else {
      const message = label(savedTime && savedChoice ? suppressionNote(action) : VOLATILE);
      publish({ ...QUIET, choice: action, message });
    }
  }

  return {
    getSnapshot,
    subscribe(listener: () => void) {
      listeners.add(listener);
      if (listeners.size === 1) scheduleExpiry();
      return () => { listeners.delete(listener); if (!listeners.size) clearTimeout(timer); };
    },
    start: () => request(false),
    foreground: () => request(false),
    check: () => request(true),
    setAuto,
    presented(version: string) {
      const visible = getSnapshot();
      if (scope && visible.prompt && visible.release?.version === version && scope.choice(version) !== 'seen') {
        scope.choose(version, 'seen');
      }
    },
    dismiss() {
      const version = getSnapshot().release?.version;
      if (scope && version) dismissedVersions.set(scope.key, version);
      publish({ prompt: false });
    },
    view: () => choose('seen'),
    later: () => choose('later'),
    skip: () => choose('skipped'),
  };
}

export type TrialNotice = ReturnType<typeof createTrialNotice>;
