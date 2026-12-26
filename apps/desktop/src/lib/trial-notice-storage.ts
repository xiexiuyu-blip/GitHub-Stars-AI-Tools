import type { NoticeRelease, NoticeReply } from './trial-notice';
import type { DesktopPlatform } from './desktop-platform';

export type NoticeStorage = Pick<Storage, 'getItem' | 'setItem' | 'length' | 'key'>;
type Identity = Pick<NoticeReply, 'sourceKey' | 'architecture' | 'currentVersion'> & { platform: DesktopPlatform };
type Choice = 'seen' | 'later' | 'skipped';
type Cache = { lastCheckedAt: number | null; snoozedAt: number | null; release: NoticeRelease | null };

export const NOTICE_DAY = 86_400_000;
const RECORD_LIMIT = 2048;
const RECORD_PREFIX = 'fsl.trial-notice.v1:';
const AUTO_PREFIX = 'fsl.trial-notice.auto.v1:';
const MAX_COMPONENT = 18_446_744_073_709_551_615n;

// v1 仅在 Mac 提供过。沿用 Mac 的原键，保住既有关闭、暂缓和跳过选择；
// 其他系统在同一来源与 CPU 架构下也使用不同的键，绝不迁入 Mac 的历史。
function scopeParts(identity: Identity) {
  return identity.platform === 'macos'
    ? [identity.sourceKey, identity.architecture]
    : [identity.sourceKey, identity.platform, identity.architecture];
}

export function noticeKey(identity: Identity) {
  const parts = [...scopeParts(identity), identity.currentVersion];
  return parts.every(part => typeof part === 'string' && part.trim())
    ? RECORD_PREFIX + JSON.stringify(parts) : null;
}

function get(storage: NoticeStorage, key: string) {
  try { return storage.getItem(key); } catch { return undefined; }
}

function put(storage: NoticeStorage, key: string, value: string) {
  try { storage.setItem(key, value); return true; } catch { return false; }
}

function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function exactFields(record: Record<string, unknown>, fields: readonly string[]) {
  return Object.keys(record).length === fields.length && fields.every(field => Object.hasOwn(record, field));
}

function timestamp(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
}

export function freshNoticeTime(value: unknown, now: number): value is number {
  return timestamp(value) && value <= now && now - value < NOTICE_DAY;
}

// 只用于拒绝不可信的历史说明，不代替原生层对当前可领取包的判定。
function versionParts(value: string) {
  if (value.length > 64) return null;
  const [base, fox, ...extra] = value.split('-fox.');
  const parts = base.split('.');
  if (extra.length || parts.length !== 3) return null;
  if (fox !== undefined) parts.push(fox);
  if (!parts.every(part => /^(?:0|[1-9][0-9]{0,19})$/.test(part))) return null;
  const numbers = parts.map(part => BigInt(part));
  if (numbers.some(n => n > MAX_COMPONENT)) return null;
  if (fox === undefined) numbers.push(MAX_COMPONENT + 1n); // 同核心版本的正式版高于所有 fox.N。
  return numbers;
}

export function newerForReview(candidate: string, current: string) {
  const a = versionParts(candidate), b = versionParts(current);
  if (!a || !b) return false;
  const first = a.findIndex((n, i) => n !== b[i]);
  return first !== -1 && a[first] > b[first];
}

function calendarDate(value: string) {
  if (value.length !== 10 || !/^[0-9]{4}-[0-9]{2}-[0-9]{2}$/.test(value) || value.startsWith('0000')) return false;
  const day = new Date(value + 'T00:00:00Z');
  return Number.isFinite(day.getTime()) && day.toISOString().slice(0, 10) === value;
}

const UNSAFE_TEXT = /[\p{Cc}\p{Cs}<>\u061c\u200b-\u200f\u2028-\u202e\u2066-\u2069\ufeff]/u;
const HAN = /[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff\u{20000}-\u{2ebef}\u{30000}-\u{323af}]/u;
const LINK = /\/\/|https?:|www\.|mailto:|file:|data:|javascript:|\]\s*[(\[]/i;

export function reviewRelease(value: unknown, identity: Identity): NoticeRelease | null {
  if ((identity.architecture !== 'aarch64' && identity.architecture !== 'x86_64')
    || !object(value) || !exactFields(value, ['version', 'date', 'summary', ...(value.tag === undefined ? [] : ['tag'])])) return null;
  const { version, date, summary } = value;
  if (typeof version !== 'string' || !newerForReview(version, identity.currentVersion)
    || typeof date !== 'string' || !calendarDate(date)
    || typeof summary !== 'string' || summary.length > 560 || [...summary].length > 280
    || !HAN.test(summary) || UNSAFE_TEXT.test(summary) || LINK.test(summary)) return null;
  if (value.tag !== undefined && value.tag !== version && value.tag !== 'v'+version) return null;
  return { version, date, summary, ...(typeof value.tag === 'string' && {tag:value.tag}) };
}

const CACHE_FIELDS = ['scope', 'lastCheckedAt', 'snoozedAt', 'release'];

function parseRecord(raw: string | null | undefined, key: string) {
  if (!raw || raw.length > RECORD_LIMIT) return null;
  try {
    const record: unknown = JSON.parse(raw);
    if (!object(record) || (Object.hasOwn(record, 'scope') && record.scope !== key)) return null;
    if (typeof record.auto === 'boolean') return record;
    return record.scope === key && exactFields(record, CACHE_FIELDS) ? record : null;
  } catch { return null; }
}

function history(record: Record<string, unknown> | null, key: string, identity: Identity, now: number): Cache {
  const time = (v: unknown) => timestamp(v) ? Math.min(v, now) : null;
  const fields = typeof record?.auto === 'boolean' ? [...CACHE_FIELDS, 'auto'] : CACHE_FIELDS;
  const canReview = record?.scope === key && exactFields(record, fields) && freshNoticeTime(record.lastCheckedAt, now)
    && (record.snoozedAt === null || (timestamp(record.snoozedAt) && record.snoozedAt <= now));
  return { lastCheckedAt: time(record?.lastCheckedAt), snoozedAt: time(record?.snoozedAt),
    release: canReview ? reviewRelease(record.release, identity) : null };
}

// 旧版没有独立开关键。只读同源、同架构的版本记录；多份旧记录有分歧时尊重关闭。
function legacyAllowsAuto(storage: NoticeStorage, scope: string, currentKey: string) {
  const prefix = RECORD_PREFIX + scope.slice(0, -1) + ',"';
  try {
    const count = storage.length;
    if (count > 4096) return false;
    for (let i = 0; i < count; i++) {
      const key = storage.key(i);
      if (!key || key === currentKey || !key.startsWith(prefix) || !key.endsWith('"]') ||
        !versionParts(key.slice(prefix.length, -2))) continue;
      const prior = parseRecord(get(storage, key), key);
      if (!prior || prior.auto === false) return false;
    }
    return true;
  } catch { return false; }
}

// 旧 Mac 来源的两种键分别是 [来源, 架构]、[来源, 架构, 安装版]。
// 不能用子串判架构，也不能把带平台段的 Windows 记录当作旧 Mac 记录。
function oldMacSourceIsOff(storage: NoticeStorage, key: string | null, architecture: string) {
  if (!key || key.length > RECORD_LIMIT) return false;
  const auto = key.startsWith(AUTO_PREFIX);
  const prefix = auto ? AUTO_PREFIX : RECORD_PREFIX;
  if (!key.startsWith(prefix + '["friends-macos-v1:')) return false;
  let parts: unknown;
  try { parts = JSON.parse(key.slice(prefix.length)); } catch { return false; }
  if (!Array.isArray(parts) || parts.length !== (auto ? 2 : 3) || parts[1] !== architecture) return false;
  return auto ? get(storage, key) === 'off'
    : typeof parts[2] === 'string' && !!versionParts(parts[2]) && parseRecord(get(storage, key), key)?.auto === false;
}

export function openNoticeStorage(storage: NoticeStorage, key: string, identity: Identity, now: number) {
  const raw = get(storage, key), record = parseRecord(raw, key);
  let prefs = history(record, key, identity, now);
  const scope = JSON.stringify(scopeParts(identity));
  const autoKey = AUTO_PREFIX + scope;
  let savedAuto = get(storage, autoKey);
  if (savedAuto === null && identity.platform === 'macos' && identity.sourceKey === 'github-releases-v1') {
    try {
      const count = storage.length;
      if (count > 4096) savedAuto = 'off';
      else for (let i = 0; i < count; i++) {
        if (oldMacSourceIsOff(storage, storage.key(i), identity.architecture)) {
          savedAuto = 'off';
          put(storage, autoKey, 'off');
          break;
        }
      }
    } catch { savedAuto = 'off'; }
  }
  let auto = (raw === null || record !== null) && (savedAuto === 'on' ||
    (savedAuto === null && record?.auto !== false && (identity.platform !== 'macos' || legacyAllowsAuto(storage, scope, key))));
  let unsavedAuto = false;
  function saveAuto(value: boolean) {
    auto = value;
    unsavedAuto = !put(storage, autoKey, value ? 'on' : 'off');
    return !unsavedAuto;
  }
  if (savedAuto === null) saveAuto(auto);
  const choices = new Map<string, Choice>();
  const versionKey = (version: string) => key + ':' + JSON.stringify(version);

  let unsaved = false;
  function commit(patch: Partial<Cache>, requirePersistence = false) {
    const next = { ...prefs, ...patch };
    const raw = JSON.stringify({ scope: key, ...next });
    const saved = raw.length <= RECORD_LIMIT && (!unsavedAuto || saveAuto(auto)) && put(storage, key, raw);
    if (saved || !requirePersistence) {
      prefs = next;
      unsaved = !saved;
    }
    return saved;
  }

  return {
    key,
    get prefs() { return { ...prefs, auto }; },
    flush() { return (!unsavedAuto || saveAuto(auto)) && (!unsaved || commit({})); },
    save(patch: { auto: boolean } | { snoozedAt: number }) {
      return 'auto' in patch ? saveAuto(patch.auto) : commit(patch);
    },
    beginCheck(at: number, requirePersistence: boolean) {
      // 同一条记录原子替换；即使下一次检查与上次同毫秒或中途退出，旧说明也不能冒充本次结果。
      return commit({ lastCheckedAt: at, release: null }, requirePersistence);
    },
    remember(details: NoticeRelease, at: number) {
      const release = reviewRelease(details, identity);
      if (release && freshNoticeTime(prefs.lastCheckedAt, at)) commit({ release });
    },
    forgetRelease() { if (prefs.release) commit({ release: null }); },
    choice(version: string) {
      const value = choices.get(version) ?? get(storage, versionKey(version));
      return value === 'seen' || value === 'skipped' || value === 'later' ? value : null;
    },
    choose(version: string, value: Choice) {
      choices.set(version, value);
      return put(storage, versionKey(version), value);
    },
  };
}
