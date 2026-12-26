import { ReadLink, Description } from '@/features/reading/controls';
import type { LibraryItem, ScenarioSummary } from '@/lib/contracts';
import { DROP_HINT, splitRepoName } from '@/lib/item-format';
import { useRepoCover } from '@/hooks/use-repo-cover';
import { CoverImage, LangDot, ScenarioChip, StarCount } from '@/components/kit';
import { Icon } from '@/components/ui/icon';
import { cn } from '@/lib/utils';
import { scenarioChipsOf, StatusTag } from './item-row';

/**
 * 「今天值得先看」的卡片：左边是项目说明里的截图（没有就是彩色渐变），右边是名字、一句话、标签。
 * 比一行文字更像「一个工具」，一眼能看出它长什么样。
 */
export function PickCard(props: {
  item: LibraryItem;
  selected?: boolean;
  why?: string | null;
  /** 为什么今天推荐给你 */
  reason?: string | null;
  scenarios?: ScenarioSummary[];
  onSelect: () => void;
  onWant: () => void;
  onDrop: () => void;
}) {
  const { owner, repo } = splitRepoName(props.item.fullName);
  const cover = useRepoCover(props.item.id, props.item.fullName);
  const chips = scenarioChipsOf(props.item, props.scenarios);
  const text = props.item.oneLiner?.trim() || props.item.description?.trim() || '';

  return (
    <div
      className={cn(
        'group relative flex cursor-pointer gap-3 border-b border-border px-3.5 py-2.5 transition-colors',
        props.selected
          ? 'bg-primary/10 before:absolute before:top-0 before:bottom-0 before:left-0 before:w-[3px] before:bg-primary'
          : 'bg-card hover:bg-surface-container-low',
      )}
      data-repo-id={props.item.id}
      onClick={props.onSelect}
      aria-current={props.selected ? 'true' : undefined}
    >
      <CoverImage src={cover} seed={props.item.fullName} className="h-[72px] w-[104px] shrink-0 rounded-md border border-border" />
      <div className="flex min-w-0 flex-1 flex-col">
        {/* 身份：名字、所有者、语言、星数 */}
        <div className="flex min-w-0 items-center gap-2">
          <b className="min-w-0 shrink truncate text-[14px] leading-[1.35] font-semibold text-foreground" title={props.item.fullName}>{repo || props.item.fullName}</b>
          <span className="ml-auto flex shrink-0 items-center gap-1">
            <StatusTag group={props.item.readingGroup} />
            <StarCount value={props.item.starsCount} />
          </span>
        </div>
        <div className="mt-0.5 flex min-w-0 items-center gap-2 text-xs text-subtle">
          {owner ? <span className="min-w-0 truncate">{owner}</span> : null}
          <LangDot language={props.item.language} />
        </div>
        {/* 内容：一句话 */}
        {text ? <div className="mt-1 line-clamp-2 text-[13px] leading-[1.5] text-foreground"><Description name={props.item.fullName} text={text} summary={props.item.oneLiner}/></div> : null}
        {/* 标签 + 非遮挡操作槽 */}
        <div className="mt-1.5 flex min-w-0 flex-wrap items-center gap-1.5">
          {chips.map((scenario) => (
            <ScenarioChip key={scenario.id} name={scenario.nameZh} scenarioKey={scenario.slug || scenario.id} />
          ))}
          <span className={cn('ml-auto items-center gap-0.5 rounded-md border border-border bg-card p-0.5 shadow-xs group-hover:flex group-focus-within:flex', props.selected ? 'flex' : 'hidden')}>
            <HoverIcon label="想试（T）" icon="bookmark_add" onClick={props.onWant} />
            <HoverIcon label="不要了（X）" title={DROP_HINT} icon="close" onClick={props.onDrop} />
          </span>
        </div>
        {props.reason || props.why ? (
          <div className="why-line mt-1 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs leading-[1.45]">
            {props.reason ? (
              <span className="inline-flex min-w-0 items-center gap-1 font-medium">
                <Icon name="lightbulb" size={13} fill className="shrink-0" />
                <span className="truncate">{props.reason}</span>
              </span>
            ) : null}
            {props.why ? <span className="min-w-0 opacity-90">{props.why}</span> : null}
          </div>
        ) : null}
      </div>
    </div>
  );
}

function HoverIcon(props: { label: string; icon: string; title?: string; onClick: () => void }) {
  return (
    <button
      type="button"
      className="inline-grid size-7 place-items-center rounded text-on-surface-variant hover:bg-surface-container-low hover:text-foreground"
      title={props.title ?? props.label}
      aria-label={props.label}
      onClick={(event) => {
        event.stopPropagation();
        props.onClick();
      }}
    >
      <Icon name={props.icon} size={16} />
    </button>
  );
}
