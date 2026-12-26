import { Choices, selection, type OpenExisting } from './selection';
import type { CaptureEditor } from '@/hooks/use-capture-draft';
import { useEffect, useState, type ReactNode } from 'react';
import { Button, useToast } from '@/components/kit';
import { emptyDraft, hasLocalInput, saveLocal, useLocalPreview, type LocalDraft } from '@/lib/local-captures';

const field = 'min-w-0 rounded-md border border-input bg-card px-2 py-1.5 text-sm text-foreground';
export function LocalCapture({ editor, open, preview, busy, setBusy, children, onSaved }: {
  open:OpenExisting; preview:ReturnType<typeof useLocalPreview>;
  editor: CaptureEditor; busy: boolean; setBusy: (v: boolean) => void;
  children: ReactNode; onSaved: () => void;
}) {
  const {draft,change,error}=editor;
  const toast = useToast();
  const active = hasLocalInput(draft);
  const linked = draft.supplement?.targets ?? [];
  const linkedIds = new Set(linked.map(target => target.id));
  const candidates = preview.rows.filter(target => !linkedIds.has(target.id));
  const [collapsed, fold] = useState(false);
  useEffect(() => {
    if(!editor.focusRequest) return;
    fold(false);
    const frame=requestAnimationFrame(()=>document.querySelector<HTMLTextAreaElement>('textarea[aria-label="粘贴内容"]')?.focus());
    return ()=>cancelAnimationFrame(frame);
  },[editor.focusRequest]);
  function update(fields: Partial<LocalDraft>) {
    change({...draft,...fields,requestId:crypto.randomUUID()});
  }
  const choices=candidates.map(t=>({...t,key:t.id,label:t.kind+' · '+t.label}));
  const modern=choices.some(t=>t.matchState);
  const {selected,stamps}=selection(choices,draft.manualPick || !modern ? draft.selected : undefined, !!draft.sourceId);
  const pickRequired=!draft.sourceId && candidates.length>0 && !selected.length;
  async function save() {
    if (busy || pickRequired || preview.loading || preview.failed || !editor.begin()) return;
    setBusy(true);
    try {
      await saveLocal({...draft,selected,previewStamps:modern ? stamps : undefined});
      if(!editor.complete())return;
      fold(false);
      onSaved();
      toast.show({title:'已保存到本机'});
    } catch (reason) { editor.fail(reason); }
    finally {setBusy(false);}
  }
  return <>
    {editor.recoverable>0 && <div className="text-sm" role="status">
      有 {editor.recoverable} 份草稿尚未确认保存。
      <Button disabled={active||!!draft.title||!!draft.note} size="sm" onClick={editor.recover}>恢复未保存的草稿</Button>
    </div>}
    {active && <div className="flex shrink-0 items-center gap-2">
      {draft.supplement && <strong role="status" className="min-w-0 flex-1 truncate rounded-md bg-accent px-3 py-2 text-sm text-accent-foreground" title={draft.supplement.name}>
        正在补充 · {draft.supplement.name}
      </strong>}
      <Button size="sm" aria-expanded={!collapsed} onClick={()=>fold(!collapsed)}>{collapsed?'展开原文':'折叠原文'}</Button>
    </div>}
    <div hidden={active && collapsed} className="shrink-0">
      {children}
      {active && <div className="mt-2 grid grid-cols-2 gap-2">
        <label className="grid min-w-0 gap-1 text-xs text-on-surface-variant">标题（可选）
          <input disabled={busy} className={field} aria-label="本机标题" value={draft.title} onChange={e=>update({title:e.target.value})}/>
        </label>
        <label className="grid min-w-0 gap-1 text-xs text-on-surface-variant">原帖链接（可选）
          <input disabled={busy} className={field} aria-label="推荐出处" value={draft.sourceUrl} onChange={e=>update({sourceUrl:e.target.value,readLater:false,manualSource:true,selected:[],manualPick:false,accountPick:undefined})}/>
        </label>
        {draft.sourceUrl && <label className="col-span-2 text-xs"><input type="checkbox" checked={draft.readLater} disabled={busy}
          onChange={e=>update({readLater:e.target.checked})}/> 将原帖列为「稍后读」候选</label>}
      </div>}
    </div>
    {active && !draft.examplePending && <div className="shrink-0 overflow-hidden rounded-lg border border-border bg-card text-sm">
      <div aria-label="本机候选" className="max-h-[min(320px,42vh)] overflow-auto">
        {linked.map(t=><label key={t.id} className="flex items-center gap-2 border-b border-border bg-surface-container-low p-2">
          <input type="checkbox" checked disabled />
          <span className="min-w-0 break-all">{t.kind} · {t.label}</span>
          <span className="shrink-0 text-xs text-accent-foreground">已关联</span>
        </label>)}
        {modern ? <Choices rows={choices} picked={selected} open={open} busy={busy} set={items=>update({selected:items,manualPick:true})} /> : candidates.map(t=><label key={t.id} className="flex items-center gap-2 border-b border-border p-2 break-all">
          <input type="checkbox" disabled={busy} checked={selected.includes(t.id)}
            onChange={e=>update({selected:e.target.checked?[...selected,t.id]:selected.filter(id=>id!==t.id)})}/>
          {t.kind} · {t.label} {selected.includes(t.id) && t.origins>0 && ' · 将追加推荐出处'}
        </label>)}
        {preview.failed && <Button size="sm" onClick={preview.retry}>核对原帖地址，重试提取</Button>}
      </div>
      <div className="sticky bottom-0 flex flex-wrap items-center gap-2 border-t border-border bg-card p-2">
        <Button variant="primary" size="sm" disabled={busy||preview.loading||preview.failed||pickRequired} onClick={()=>void save()}>
          {draft.sourceId
            ? selected.length ? '保存补充（新增 '+selected.length+' 项）' : '保存补充'
            : '保存到本机（已选 '+selected.length+' 项）'}
        </Button>
        <span className="text-xs text-on-surface-variant">{pickRequired?'勾选要保存的条目后再保存':draft.sourceId?'已关联的工具会保留':'保留原文，不上传，不调用 AI'}</span>
        {draft.sourceId && <Button size="sm" disabled={busy} onClick={()=>{change(emptyDraft());fold(false);}}>取消补充</Button>}
        {error && <span role="alert" className="text-error">{error.endsWith('。') ? error : error+'，请重试'}</span>}
      </div>
    </div>}
  </>;
}
