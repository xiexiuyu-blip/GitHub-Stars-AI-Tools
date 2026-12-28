import { useRef } from 'react';
import { ReadLink, Description } from '@/features/reading/controls';
import type { RerankFit, ScenarioSummary, SolveHit } from '@/lib/contracts';
import { formLabel } from '@/lib/library-filters';
import { recommendable, matchBadge, RERANK_FIT_LABEL, whyLine } from '@/lib/solve-view';
import { CoverImage, RepoAvatar, ScenarioChip, StarCount, Tag } from '@/components/kit';
import { useRepoCover } from '@/hooks/use-repo-cover';
import { Icon } from '@/components/ui/icon';
import { cn } from '@/lib/utils';
import { maintenanceOf } from '@/lib/maintenance';
import { MaintenanceTag } from '@/components/library/maintenance-tag';

/**
 * 找方案结果里的一行。点这一行（名字、简介任意位置）在右边滑出详情；左边的圆圈只管「放不放进交接单」。
 * 已勾选的里排第一的是「主参考」，其余可以点「设为主参考」。
 */
export function SolveHitRow(props: {
  hit: SolveHit;
  intents: readonly string[];
  pressed: boolean;
  isMain?: boolean;
  scenarios?: ScenarioSummary[];
  onToggle: () => void;
  onOpen?: () => void;
  onMakeMain?: () => void;
  /** 有 AI 精选时才传。不传就和原来一样。 */
  ai?: { fit: RerankFit; reason: string };
}) {
  const { hit } = props;
  const opener = useRef<HTMLButtonElement>(null);
  const cover = useRepoCover(hit.id, hit.fullName);
  const badge = matchBadge(hit, props.intents);
  const oneLiner = hit.oneLiner?.trim() ?? '';
  const related = whyLine(hit);
  const form = formLabel(hit.form);
  const chips = (hit.scenarioIds ?? [])
    .map((id) => props.scenarios?.find((scenario) => scenario.id === id))
    .filter((scenario): scenario is ScenarioSummary => Boolean(scenario))
    .slice(0, 2);

  return (
    <div
      className={cn(
        'group grid grid-cols-[32px_40px_minmax(0,1fr)] items-start gap-2 border-t border-muted px-3 py-2.5 transition-colors first:border-t-0',
        cover && 'min-[1000px]:grid-cols-[32px_40px_minmax(0,1fr)_88px]',
        props.onOpen && 'cursor-pointer hover:bg-surface-container-low',
        'min-w-0 rounded-md border border-border',
        recommendable(hit) ? 'bg-card' : 'bg-surface-container-low opacity-80',
        props.ai?.fit === 'poor' && 'opacity-60',
      )}
      onClick={props.onOpen && (() => {
        opener.current?.focus({ preventScroll: true });
        props.onOpen?.();
      })}
    >
      <button
        type="button"
        className="grid size-8 shrink-0 place-items-center rounded-full focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-primary"
        aria-pressed={props.pressed}
        aria-label={props.pressed ? `从交接单移除 ${hit.fullName}` : `加入交接单 ${hit.fullName}`}
        title={props.pressed ? '从交接单移除' : '加入交接单'}
        onClick={(event) => {
          event.stopPropagation();
          props.onToggle();
        }}
      >
        <span
          className={cn(
            'grid size-[18px] place-items-center rounded-full border-[1.5px] transition-colors',
            props.pressed ? 'border-primary bg-primary text-on-primary' : 'border-input bg-card text-transparent group-hover:border-primary',
          )}
        >
          <Icon name="check" size={11} />
        </span>
      </button>
      <RepoAvatar name={hit.fullName} size="md" />
      <div className="min-w-0">
        <div className="flex min-w-0 flex-wrap items-baseline gap-2">
          <button type="button" ref={opener} disabled={!props.onOpen} className="text-left text-sm font-semibold break-words text-foreground [overflow-wrap:anywhere]">{hit.fullName}</button>
          <StarCount value={hit.starsCount} />
          {props.pressed && props.isMain ? <Tag tone="blue">主参考</Tag> : null}
          {props.pressed && props.isMain ? <span className="text-xs text-on-surface-variant">AI 助手会优先用它，其余是备选</span> : null}
          {form ? <Tag>{form}</Tag> : null}
          <ReadLink name={hit.fullName} id={hit.id}/>
          {hit.hasCard === false ? <Tag>待 AI 整理</Tag> : null}
          {hit.readingGroup === 'in_use' && <span className="inline-flex h-5.5 items-center rounded-sm border border-emerald-500/30 bg-emerald-500/10 px-2 text-[11px] font-medium text-emerald-700 dark:text-emerald-400">在用</span>}
          {hit.readingGroup === 'tried' && <span className="inline-flex h-5.5 items-center rounded-sm bg-accent px-2 text-[11px] font-medium text-accent-foreground">试过</span>}
          {hit.readingGroup === 'dropped' && <span className="inline-flex h-5.5 items-center rounded-sm border border-border bg-surface-container px-2 text-[11px] font-medium text-on-surface-variant">不要了</span>}
          {hit.archived ? <span className="inline-flex h-5.5 items-center rounded-sm border border-amber-500/35 bg-amber-500/12 px-2 text-[11px] font-medium text-amber-800 dark:text-amber-300">已归档</span> :
          <MaintenanceTag tier={maintenanceOf(hit.pushedAt, new Date(), false)} />}
          {badge ? <Tag tone={badge.tone}>{badge.text}</Tag> : null}
          {props.ai ? <Tag tone={props.ai.fit === 'best' ? 'blue' : 'gray'}>{RERANK_FIT_LABEL[props.ai.fit]}</Tag> : null}
          {chips.map((scenario) => (
            <ScenarioChip key={scenario.id} name={scenario.nameZh} scenarioKey={scenario.slug || scenario.id} />
          ))}
        </div>
        {hit.matchReason && <p className="text-xs text-on-surface-variant">{hit.matchReason}</p>}
        {hit.trialNote && <p className="mt-1 line-clamp-1 truncate rounded-r border-l-2 border-primary bg-surface-container-low px-2 py-0.5 text-xs text-foreground">{hit.trialNote}</p>}
        {oneLiner ? (
          <p className={cn('mt-0.5 mb-0 line-clamp-3 text-sm leading-relaxed', hit.hasCard === false ? 'text-on-surface-variant' : 'text-foreground')}>
            {hit.hasCard === false ? <Tag className="mr-1 align-middle">GitHub 原文</Tag> : null}
            <Description name={hit.fullName} text={oneLiner} summary={hit.hasCard===false?null:oneLiner}/>
          </p>
        ) : null}
        {props.ai?.reason ? (
          <div className="mt-0.5 text-xs leading-5 text-on-surface-variant">{props.ai.reason}</div>
        ) : null}
        {related ? (
          <div className="mt-0.5 text-xs leading-5 text-on-surface-variant">{related}</div>
        ) : null}
        {props.pressed && !props.isMain && props.onMakeMain ? (
          <button
            type="button"
            className="mt-1 text-xs text-accent-foreground hover:underline hover:underline-offset-[3px]"
            onClick={(event) => {
              event.stopPropagation();
              props.onMakeMain?.();
            }}
          >
            设为主参考
          </button>
        ) : null}
      </div>
      {cover ? (
        <CoverImage
          src={cover}
          seed={hit.fullName}
          className="hidden h-[60px] w-[88px] shrink-0 rounded-md border border-border min-[1000px]:block"
        />
      ) : null}
    </div>
  );
}
