import { cn } from '@/lib/utils';
import { hueOf, ownerOf } from '@/lib/repo-assets';
import { splitRepoName } from '@/lib/item-format';

const SIZE_PX = { sm: 32, md: 40, lg: 56 } as const;

export function RepoAvatar(props: { name: string; size?: keyof typeof SIZE_PX; className?: string }) {
  const px = SIZE_PX[props.size ?? 'sm'];
  const hue = hueOf(ownerOf(props.name) || props.name);
  return (
    <span
      className={cn('relative inline-grid shrink-0 place-items-center overflow-hidden rounded-lg font-semibold select-none', props.className)}
      style={{
        width: px,
        height: px,
        background: `hsl(${hue} 62% 90%)`,
        color: `hsl(${hue} 45% 30%)`,
        fontSize: Math.round(px * 0.42),
      }}
      aria-hidden="true"
    >
      {splitRepoName(props.name).initial}
    </span>
  );
}
