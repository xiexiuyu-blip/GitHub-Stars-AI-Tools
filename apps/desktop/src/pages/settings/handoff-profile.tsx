import { useState } from 'react';
import { profiles, readProfile, PROFILE_KEY, type Profile } from '@/lib/handoff-profile';

export function HandoffProfile() {
  const [profile, setProfile] = useState(readProfile);
  const [error, setError] = useState(false);
  function save(next: Profile) {
    try {
      localStorage.setItem(PROFILE_KEY, JSON.stringify(next));
      setProfile(next);
      setError(false);
    } catch { setError(true); }
  }
  return <div className="mt-4 space-y-2 text-sm">
    <label>复制给 AI 的介绍
      <select className="ml-3 rounded border bg-surface p-1" value={profile.mode}
        onChange={e => save({ ...profile, mode: e.target.value as Profile['mode'] })}>
        {Object.entries(profiles).map(([id, name]) => <option key={id} value={id}>{name}</option>)}
      </select>
    </label>
    <p className="text-xs text-on-surface-variant">仅存本机。所选介绍将随单个工具和交接单复制，切回通用即可停用。</p>
    {profile.mode === 'custom' && <textarea className="w-full rounded border p-2" aria-label="个人介绍" maxLength={300} value={profile.text}
      placeholder="写下希望助手了解的背景，请勿填写密钥" onChange={e => save({ ...profile, text: e.target.value })} />}
    {error && <p role="alert">偏好没有保存，请检查本机存储。</p>}
  </div>;
}
