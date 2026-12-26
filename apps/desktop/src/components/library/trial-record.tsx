import { invoke } from '@tauri-apps/api/core';
import { useTrialDraft } from './trial-drafts';
import { useId, useLayoutEffect, useRef, useState } from 'react';
import { Button, Tag, useToast } from '@/components/kit';
import { Icon } from '@/components/ui/icon';
import { describeInvokeError, getLibraryDetail } from '@/lib/api';
import type { LibraryDetail, TrialSnapshot } from '@/lib/contracts';

function Conclusion({ text }: { text: string }) {
  const ref = useRef<HTMLParagraphElement>(null);
  const [long, setLong] = useState(false);
  const [open, expand] = useState(false);
  useLayoutEffect(() => {
    const p = ref.current;
    if (!p) return;
    const observer = new ResizeObserver(() => setLong(p.scrollHeight > 4 * parseFloat(getComputedStyle(p).lineHeight) + 1));
    observer.observe(p);
    return () => observer.disconnect();
  }, [text]);
  return <>
    <p ref={ref} className={'whitespace-pre-wrap break-words text-[0.8125rem] leading-relaxed text-foreground ' + (open ? '' : 'line-clamp-4')}>{text || '还没有写试用结论'}</p>
    {long && <Button variant="text" size="sm" aria-expanded={open} onClick={() => expand(!open)}>{open ? '收起' : '展开全部'}</Button>}
  </>;
}

type TrialScope = Pick<TrialSnapshot, 'accountId' | 'repoId' | 'connected'>;
type TrialListener = (scope: TrialScope, tagsChanged: boolean, source: object) => void;
const listeners = new Set<TrialListener>();

function sameTrial(a: TrialScope, b: TrialScope) {
  return a.accountId === b.accountId && a.repoId === b.repoId && a.connected === b.connected;
}

// 只传失效范围，不广播笔记、标签或可能过时的保存快照。
export function onTrialSaved(listener: TrialListener) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

export function TrialRecord({ initial }: { initial: TrialSnapshot }) {
  const [latest, setLatest] = useState(initial);
  const generation = useRef(0);
  const {store, draft, previousFailed} = useTrialDraft(initial, generation);
  const original = draft?.baseline ?? latest;
  const [discarding, askDiscard] = useState<number | null>(null);
  const noteRef = useRef<HTMLTextAreaElement>(null);
  const suffix = useId();
  const {tag = '', saving = false, error = ''} = draft ?? {};
  function warn(message: string) {
    if (draft) store.edit(draft, {error:message});
  }
  const toast = useToast();
  useLayoutEffect(() => {
    let revision = 0;
    const stop = onTrialSaved((scope, _, source) => {
      if (!sameTrial(scope, initial)) return;
      const ticket = ++revision;
      if (source === generation) return;
      void getLibraryDetail(scope.repoId).then(({ id, trial }) => {
        if (ticket === revision && id === scope.repoId && trial && sameTrial(scope, trial)) setLatest(trial);
      }).catch(() => { /* 只读刷新失败时保留原内容和草稿。 */ });
    });
    return () => { generation.current++; revision++; stop(); };
  }, [initial.accountId, initial.repoId, initial.connected, store]);
  const filled = original.note || original.tags.length;
  const changed = draft && draft.note !== original.note;
  const retagged = draft && JSON.stringify(original.tags) !== JSON.stringify(draft.tags);
  const canSave = !saving && !tag.trim() && !!(changed || retagged);

  function cancel() {
    if (draft) store.discard(draft);
    askDiscard(null);
  }
  function resume() {
    askDiscard(null);
    noteRef.current?.focus();
  }
  function add() {
    const name = tag.trim();
    if (!name || !draft) return;
    if ([...name].length > 24) return warn('单个标签最多 24 个字');
    if (draft.tags.some(t => t.trim().toLowerCase() === name.toLowerCase())) return warn('这个标签已经加上了');
    if (draft.tags.length >= 12) return warn('单个工具最多加 12 个个人标签');
    store.edit(draft, {tags: [...draft.tags, name], tag:''});
  }
  async function save() {
    if (!draft || !canSave) return;
    if (changed && [...draft.note].length > 2000) return warn('试用结论最多 2000 个字，请精简后再保存');
    const request = {original, note: changed ? draft.note : undefined, tags: retagged ? draft.tags : undefined};
    const finish = store.saving(draft, generation);
    if (!finish) return;
    const serial = ++generation.current;
    try {
      const result = await invoke<TrialSnapshot>('save_trial_record', {request});
      if (!sameTrial(result, original)) {
        finish('这次操作的项目或账号已变化，刚才写的内容还留着。');
        return;
      }
      if (!finish()) return;
      const { accountId, repoId, connected } = result;
      // 阅读窗可能先关闭。已提交的变更仍需通知当前视图，旧编辑器不能再改界面。
      for (const notify of listeners) notify({ accountId, repoId, connected }, !!retagged, generation);
      if (serial !== generation.current) return;
      setLatest(result);
      toast.show({title: changed && !result.note && !result.tags.length ? '已清空试用结论（收集备注与推荐出处不受影响）' : '已保存试用记录'});
    } catch (reason) {
      finish('没能保存试用记录：' + describeInvokeError(reason) + '。刚才写的内容还留着，请再试一次。');
    }
  }
  return <section aria-label="我的试用记录" className={draft || filled ? 'mt-2.5 space-y-2 rounded-lg border border-card-border bg-card p-3 text-[0.8125rem] shadow-xs' : 'mt-2.5 rounded-lg border border-dashed border-input bg-surface-container-low px-3 py-1.5 text-[0.8125rem]'}
    onKeyDown={event => {
      if (event.key !== 'Escape' || !draft) return;
      event.stopPropagation();
      event.preventDefault();
      if (event.nativeEvent.isComposing || event.keyCode === 229 || event.repeat || saving) return;
      if (discarding === draft.generation) resume();
      else if (changed || retagged || tag) askDiscard(draft.generation);
      else cancel();
    }}>
    {!draft && !filled ? (
      <div className="flex min-h-7 flex-wrap items-center gap-2">
        <button type="button" onClick={() => store.begin(original, generation)} className="inline-flex min-h-7 items-center gap-1.5 text-left text-xs font-medium text-on-surface-variant hover:text-foreground">
          <Icon name="rate_review" size={15} />
          <span>记试用结论 / 加标签</span>
        </button>
        <span className="ml-auto text-xs text-subtle">同步与 AI 重写不会覆盖</span>
      </div>
    ) : (
      <header className="flex flex-wrap items-center gap-1.5">
        <Icon name="rate_review" size={16} /><strong>我的试用记录</strong>
        <span className="ml-auto text-xs text-on-surface-variant">同步与 AI 重写不会覆盖</span>
        {!draft && !!filled && <Button size="sm" variant="text" className="min-h-7" onClick={() => store.begin(original, generation)}>编辑</Button>}
      </header>
    )}
    {previousFailed && <p role="alert" className="text-destructive">先前的试用记录没能保存，原稿已保留。保存或取消当前修改后可以继续编辑原稿。</p>}
    {!draft ? filled ? <>
      <Conclusion text={original.note} />
      <div className="flex flex-wrap gap-1">{original.tags.map(t => <Tag key={t} tone="gray">{t}</Tag>)}</div>
    </> : null : <fieldset className="min-w-0 space-y-2" disabled={saving}>
      <div className="flex flex-wrap items-center justify-between">
        <label htmlFor={'trial-note'+suffix}>我的试用结论</label>
        {draft.note && <Button size="sm" variant="text" className="min-h-7" onClick={() => store.edit(draft,{note:''})}>清空结论</Button>}
      </div>
      <textarea ref={noteRef} rows={2} id={'trial-note'+suffix} autoFocus={draft.owner===generation} aria-label="我的试用结论" value={draft.note} onChange={e => store.edit(draft,{note:e.target.value})}
        onKeyDown={e => {
          if ((e.metaKey || e.ctrlKey) && e.key === 'Enter' && !e.nativeEvent.isComposing && e.keyCode !== 229) {
            e.preventDefault();
            void save();
          }
        }}
        placeholder="记一句真实试用结果，比如：Mac 版导出中文正常，但需要自备密钥（⌘/Ctrl+Enter 保存）"
        className="w-full min-h-[72px] resize-y rounded-md border border-input bg-surface-container-low px-2.5 py-2 text-[0.8125rem] leading-relaxed text-foreground focus-visible:outline-2 focus-visible:outline-ring" />
      <label htmlFor={'trial-tag'+suffix}>个人标签</label>
      <p className="text-xs text-on-surface-variant">仅在本机查找和筛选时使用，不会发给 AI 服务</p>
      <div className="flex flex-wrap gap-1">
        {draft.tags.map(t => <span key={t} className="inline-flex h-7 max-w-full items-center gap-1 rounded-sm border border-border bg-surface-container-low pl-2 pr-0.5 text-xs text-foreground">
          <span className="truncate">{t}</span>
          <button type="button" className="grid size-6 shrink-0 place-items-center rounded hover:bg-surface-container" aria-label={'移除标签 ' + t} title="从当前工具移除（不影响其他工具上的同名标签）" onClick={() => store.edit(draft,{tags:draft.tags.filter(x => x !== t)})}>×</button>
        </span>)}
      </div>
      <div className="flex items-center gap-2">
        <input id={'trial-tag'+suffix} aria-label="添加个人标签" placeholder="输入标签名，按回车添加" value={tag} className="min-w-0 flex-1 rounded-md border border-input bg-card p-2"
          onChange={e => store.edit(draft,{tag:e.target.value})} onKeyDown={e => {
            if (e.key === 'Enter' && !e.nativeEvent.isComposing && e.keyCode !== 229) { e.preventDefault(); add(); }
          }} />
        <Button size="sm" disabled={!tag.trim()} onClick={add}>添加</Button>
      </div>
      {!!tag.trim() && <p className="text-xs text-on-surface-variant">请先添加或清空输入框里的标签，再保存试用记录。</p>}
      {error && <p role="alert" className="text-destructive">{error}</p>}
      {discarding === draft.generation ? (
        <div className="flex flex-wrap items-center justify-end gap-2" role="group" aria-label="放弃这次修改">
          <span>放弃还没保存的修改？</span>
          <Button size="sm" onClick={resume} autoFocus>继续编辑</Button>
          <Button size="sm" onClick={cancel}>放弃修改</Button>
        </div>
      ) : <div className="flex justify-end gap-2">
        <Button size="sm" onClick={cancel}>取消</Button>
        <Button size="sm" variant="primary" disabled={!canSave} onClick={() => void save()}>{saving ? '保存中…' : '保存'}</Button>
      </div>}
    </fieldset>}
  </section>;
}

export function LocalSources({ detail, open }: { detail: LibraryDetail; open?: (id:string) => void }) {
  if (!detail.localCaptureSources?.length) return null;
  return <section className="rounded-md border border-border bg-surface-container-low p-3 space-y-2 text-[0.8125rem]">
    <strong>本机收集记录</strong>
    {detail.localCaptureSources.map(s => <div key={s.captureId} className="break-all">
      {s.matchBasis === 'github_id' && <>
        <p>{s.title} {s.skillPath}</p>
        <p>{s.sourceUrl}</p>
        <p className="whitespace-pre-wrap">{s.note}</p>
        {s.originalUrls.map(url => <p key={url} className="text-xs text-on-surface-variant">{url}</p>)}
      </>}
      {open ? <Button size="sm" variant="text" onClick={() => open(s.captureId)}>{s.matchBasis === 'url_hint' ? '本机有相同链接，查看原帖' : '查看原帖'}</Button>
        : s.matchBasis === 'url_hint' && <p>本机收集过相同链接，项目身份尚未核实。</p>}
    </div>)}
  </section>;
}
