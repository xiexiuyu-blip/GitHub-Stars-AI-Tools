import { newerForReview, reviewRelease, freshNoticeTime, NOTICE_DAY as DAY, noticeKey, openNoticeStorage, type NoticeStorage } from './trial-notice-storage';
import { desktop, type DesktopPlatform } from './desktop-platform';

export type NoticeMode = 'config' | 'check';
export type NoticeRelease = { version: string; date: string; summary: string; tag?: string };
export type NoticeProgress = { checkId: number; fallbackActive?: boolean };
export type NoticeReply = {
  partial?: boolean; fallbackActive?: boolean; checkId?: number;
  status: 'unsupported' | 'unconfigured' | 'configured' | 'current' | 'available' | 'missing';
  currentVersion: string;
  architecture: string;
  sourceKey: string | null;
  release?: NoticeRelease | null;
};

type NoticeChoice = 'later' | 'skipped';

export type NoticeSnapshot = {
  waiting?: string;
  supported: boolean; configured: boolean; ready: boolean; auto: boolean; busy: boolean;
  currentVersion: string; release: NoticeRelease | null; lastCheckedAt: number | null;
  message: string; choice: NoticeChoice | null; badge: boolean; prompt: boolean;
};

const HISTORY = '上次检查记录，尚未重新核实。';
const QUIET = { badge: false, prompt: false };
const EMPTY = { ...QUIET, release: null, choice: null };
const EXPIRED = '上次检查结果已过期，请重新检查。';
const VOLATILE = '未能保存这个选择，仅在本次打开时生效。';
const AVAILABLE = '发现适配本机的新版本。';
const WAITING = '正在检查适合这台电脑的版本…';
const SLOW = '检查时间有点长，可以继续使用，或点「查看全部发布」。';
const FALLBACK = '正在尝试备用来源…';

export function currentNotice(reply: NoticeReply) {
  const version = reply.currentVersion?.trim();
  const prefix = version ? (reply.partial ? '本机为 v' : '当前为 v') + version + '，' : '';
  return prefix + '暂未发现适配本机的更高版本。' +
    (reply.partial ? '部分发布信息暂时无法确认，可点「查看全部发布」核对。' : '');
}
const LATER = '已暂缓自动提醒 24 小时，仍可在这里查看新版。';
const SKIPPED = '已跳过此版本的自动提醒，仍可在这里查看。';

function checkError(reason: unknown) {
  // 只识别错误类别，不把底层地址、路径或原始响应带到面板。
  const text = (typeof reason === 'string' ? reason : reason instanceof Error ? reason.message : '').slice(0, 256);
  if (text === '暂时无法检查更新') return '这次未能连上 GitHub 更新来源，不影响你的资料；请稍后重试，或点「查看全部发布」。';
  if (/超时|timeout/i.test(text)) return '检查更新响应超时，不影响你的资料；请稍后重试，或点「查看全部发布」。';
  if (/限流|频繁|429/.test(text)) return 'GitHub 访问较频繁，请过几分钟再试，或点「查看全部发布」。';
  if (/断网|离线|网络|连接|offline|network/i.test(text)) return '无法连接 GitHub 更新来源，请检查网络后重试。';
  return '这次没能完成更新检查，不影响你的资料；请稍后重试。';
}

function suppressionNote(choice: NoticeChoice | null) {
  return choice === 'skipped' ? SKIPPED : choice === 'later' ? LATER : '';
}

function availableChoice(choice: NoticeChoice | 'seen' | null, snoozed: boolean) {
  return choice === 'skipped' || (choice === 'later' && snoozed) ? choice : null;
}

type Intent = { id:number; manual: boolean; muted: boolean; fallback?: boolean; slow?: ReturnType<typeof setTimeout> };
type Dependencies = { read: (mode: NoticeMode) => Promise<NoticeReply>; checkWithProgress?: (checkId: number, progress: (signal:NoticeProgress)=>void, patch:(reply:NoticeReply)=>void) => Promise<NoticeReply>; now: () => number; storage: NoticeStorage; platform?: DesktopPlatform };

export function createTrialNotice({ read, checkWithProgress, now, storage, platform = desktop.platform }: Dependencies) {
  let state: NoticeSnapshot = {
    supported: false, configured: false, ready: false, auto: true, busy: false,
    currentVersion: '', lastCheckedAt: null, message: '', ...EMPTY,
  };
  let scope: ReturnType<typeof openNoticeStorage> | null = null;
  let initialAuto: boolean | undefined;
  let sequence = 0;
  let waitingForPatch: Intent | null = null;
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
    waitingForPatch = null;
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
      waitingForPatch = null;
      scope = openNoticeStorage(storage, key, identity, now());
      if (initialAuto !== undefined) scope.save({ auto: initialAuto });
      initialAuto = undefined;
      clearResult({ ready: true, supported: true, configured: true, currentVersion: reply.currentVersion,
        auto: scope.prefs.auto, lastCheckedAt: scope.prefs.lastCheckedAt });
    }
    return scope;
  }

  function announce(active: ReturnType<typeof openNoticeStorage>, intent: Intent, r: NoticeRelease) {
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
      waitingForPatch = null;
      checking = true;
      clearResult({ lastCheckedAt: at, busy: true });
      const reply = await (checkWithProgress ? checkWithProgress(intent.id, signal => {
        if (flight?.intent !== intent || signal.checkId !== intent.id || signal.fallbackActive !== true) return;
        intent.fallback = true;
        if (intent.manual) publish({waiting:FALLBACK});
      }, update => {
        if (waitingForPatch !== intent || scope !== active || update.checkId !== intent.id ||
            update.status !== 'available' || update.partial || (!intent.manual && intent.muted) ||
            noticeKey({ ...update, platform }) !== active.key) return;
        const release = reviewRelease(update.release, { ...update, platform });
        if (!release || (state.release && !newerForReview(release.version, state.release.version))) return;
        waitingForPatch = null;
        announce(active, intent, release);
        active.flush();
      }) : read('check'));
      if (reply.checkId !== undefined && reply.checkId !== intent.id) {
        clearResult({message:'未能确认新版信息，请稍后重试。'});
        return;
      }
      if (unavailable(reply)) return;
      if (noticeKey({ ...reply, currentVersion:reply.status === 'current' && !reply.currentVersion ? state.currentVersion : reply.currentVersion, platform }) !== active.key) {
        clearConfig('更新来源或本机版本已变化，请重新检查。');
        return;
      }
      if (!intent.manual && intent.muted) return;
      if (reply.status === 'missing') {
        stamp(now());
        publish({ ...EMPTY, message: '近期发布中未找到本机可用的安装包，可点「查看全部发布」查看。' });
        return;
      }
      if (reply.partial && reply.checkId === intent.id &&
          (reply.status === 'current' || reply.status === 'available')) waitingForPatch = intent;
      if (reply.status === 'current') {
        stamp(now());
        publish({ ...EMPTY, message: currentNotice(reply) });
        return;
      }
      const r = reply.release;
      if (reply.status !== 'available' || !r || ![r.version, r.date, r.summary].every(v => typeof v === 'string' && v.trim())) {
        clearResult({ message: '未能确认新版信息，请稍后重试。' });
        return;
      }

      announce(active, intent, r);
    } catch (reason) {
      waitingForPatch = null;
      if (!checking) clearConfig('暂时无法读取更新设置，请稍后重试。');
      else if (intent.manual || !intent.muted) clearResult({ message: checkError(reason) });
    } finally {
      // 手动检查不依赖存储可写；若入场清旧记录时写失败，收尾时补写最终状态，不重试网络。
      if (before !== touched) before?.flush();
      const saved = touched?.flush();
      clearTimeout(intent.slow);
      flight = null;
      const warn = saved === false && intent.manual && state.configured;
      publish({ busy: false, waiting:undefined, ...(warn && { message: state.message + '未能保存本次检查记录。' }) });
    }
  }

  function request(manual: boolean) {
    if (!flight) {
      const intent = { id: ++sequence, manual, muted: false };
      flight = { intent, done: Promise.resolve().then(() => run(intent)) };
    }
    if (manual) {
      waitingForPatch = null;
      const {intent} = flight;
      intent.manual = true;
      if (intent.slow === undefined) {
        const waiting = intent.fallback ? FALLBACK : WAITING;
        if (historical) clearResult({busy:true, waiting});
        else publish({busy:true, waiting});
        intent.slow = setTimeout(() => {
          if (flight?.intent === intent && !intent.fallback) publish({waiting:SLOW});
        }, 4000);
      }
    }
    return flight.done;
  }

  function setAuto(auto: boolean) {
    if (!auto && flight) flight.intent.muted = true;
    if (!auto && waitingForPatch) waitingForPatch.muted = true;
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
