import { Button, Tag } from '@/components/kit';
import type { CaptureMatch, CapturePreviewRow } from '@/lib/contracts';
import { plainBlockedReason, rowLabel } from '@/lib/capture-view';

export type Choice = CaptureMatch & {key:string; normalizedUrl?:string; label:string; kind:string; blockedReason?:string|null; linked?:boolean};
export type OpenExisting = (row: CaptureMatch) => void;

export function accountChoices(rows: CapturePreviewRow[]): Choice[] {
  return rows.map(row => ({...row, key:row.normalizedUrl, label:rowLabel(row)}));
}

// 没有三态的旧宿主保持空选。手选过（包括清空）就不再用默认集合替换。
export function selection(rows: Choice[], manual?: string[], editing = false) {
  const eligible = rows.filter(r => !r.linked && r.matchState !== 'blocked' && r.matchState !== 'same_origin');
  const fresh = eligible.filter(r => r.matchState === 'new').map(r => r.key);
  const selected = manual ? eligible.filter(r => manual.includes(r.key)).map(r => r.key) : editing ? [] : fresh;
  const stamps = Object.fromEntries(eligible.filter(r => selected.includes(r.key) && r.identityKey)
    .map(r => [r.key, r.matchState + ':' + r.identityKey]));
  return {eligible, fresh, selected, stamps};
}

export function Choices({rows, picked, set, busy, open}: {
  rows:Choice[]; picked: string[]; set:(value:string[])=>void; busy:boolean; open:OpenExisting;
}) {
  const {eligible, fresh} = selection(rows);
  const blocked = rows.filter(r => r.matchState === 'blocked').length;
  const appendable = eligible.length - fresh.length;
  const same = rows.length - eligible.length - blocked;
  const all = eligible.length === picked.length;
  return <div className="min-w-0 space-y-2 p-2 text-sm">
    <div className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-border bg-surface-container-low px-3 py-2">
      <span aria-live="polite" className="text-xs">
        共识别 {rows.length} 项：新项目 {fresh.length} · 可补新出处 {appendable} · 已收同出处 {same}{blocked ? ' · 不会放进收集箱 '+blocked : ''}
      </span>
      <div className="flex flex-wrap gap-1">
        <Button size="sm" disabled={busy || !fresh.length} onClick={() => set(fresh)}>只选新项目（{fresh.length}）</Button>
        {appendable > 0 && eligible.length > 1 &&
          <Button variant="text" size="sm" disabled={busy} onClick={() => set(all ? [] : eligible.map(r => r.key))}>
            {all ? '清空选择' : '全选可存项（'+eligible.length+'）'}
          </Button>}
      </div>
    </div>
    {!fresh.length && rows.length > blocked && <p className="text-xs text-on-surface-variant">
      {appendable ? '这篇里的项目都收过了；想留住这次的新推荐出处，可手动勾选「可补新出处」的条目。' : '这篇里的项目和推荐出处都已保存过，无需重复保存。'}
    </p>}
    {rows.map(row => {
      const checked = !!row.linked || picked.includes(row.key);
      const state = row.matchState;
      const project = ['项目','Skill','github_repo','github_skill'].includes(row.kind);
      const badge = row.linked ? '已关联' : state === 'blocked' ? '不会放进收集箱' : state === 'new' ? (project ? '新项目' : '新链接')
        : state === 'same_origin' ? '已收同出处' : row.libraryId ? '已在库中 · 可补新出处' : '已收集 · 可补新出处';
      return <div key={row.key} className="flex min-w-0 flex-wrap items-center gap-1.5 border-t border-border py-1.5">
        <label className="flex min-w-0 basis-44 grow items-start gap-2 break-all">
          <input type="checkbox" aria-label={row.label} className="mt-0.5 size-4 shrink-0 accent-primary" checked={checked}
            disabled={busy || !eligible.includes(row)} onChange={e => set(e.target.checked ? [...picked,row.key] : picked.filter(k => k !== row.key))} />
          {row.label}
        </label>
        <Tag tone={state==='blocked' ? 'red' : state==='new' ? 'blue' : 'gray'}>{badge}</Tag>
        {!row.linked && (state === 'existing_new_origin' || state === 'same_origin') &&
          <Button size="sm" variant="text" disabled={busy} onClick={() => open(row)}>查看已有记录</Button>}
        {state === 'blocked' && <span className="basis-full text-xs text-error">{plainBlockedReason(row.blockedReason || '项目身份有冲突，请核对当前地址')}</span>}
        {!row.linked && state === 'same_origin' && <span className="basis-full text-xs text-on-surface-variant">同一推荐出处已记录过，无需重复保存</span>}
        {checked && state === 'existing_new_origin' && <span className="basis-full text-xs text-on-surface-variant">将追加本次推荐出处</span>}
      </div>;
    })}
  </div>;
}
