import type { PackFormat } from '@/lib/api';
import type { FormatOption } from '@/lib/solve-view';
import { cn } from '@/lib/utils';

/**
 * 交接单的格式：竖着排的单选列表，每项一行「名字 + 一句说明」，选中的有底色。
 * 完整一句最长 27 个字，面板只有 340–460 px 宽，所以不用横排的分段按钮（按钮不换行，会撑破面板）：
 * 这里的文字会自己换行。
 *
 * 用的是真正的单选框（看不见，但键盘能用：Tab 进来，方向键换，空格选），点整行也行。
 */
export function FormatPicker(props: {
  options: readonly FormatOption[];
  value: PackFormat;
  onChange: (value: PackFormat) => void;
  /** 同一组单选框共用的 name，浏览器才会把它们当成一组（方向键才能在三项之间换） */
  name?: string;
}) {
  const name = props.name ?? 'pack-format';
  const current = props.options.find((option) => option.value === props.value);
  return (
    <div className="shrink-0 border-b border-muted px-3 py-2">
      <div role="radiogroup" aria-label="格式" className="grid grid-cols-3 gap-1 rounded-lg bg-surface-container-low p-1">
        {props.options.map((option) => {
          const selected = option.value === props.value;
          return (
            <label key={option.value} title={option.note} className="block cursor-pointer">
              <input
                type="radio"
                className="peer sr-only"
                name={name}
                value={option.value}
                aria-label={option.label}
                checked={selected}
                onChange={() => props.onChange(option.value)}
              />
              <span
                className={cn(
                  'flex h-7 items-center justify-center rounded-md px-2 text-xs font-medium break-words transition-colors',
                  'peer-focus-visible:outline peer-focus-visible:outline-2 peer-focus-visible:outline-offset-1 peer-focus-visible:outline-primary',
                  selected ? 'bg-accent font-semibold text-accent-foreground shadow-xs' : 'text-on-surface-variant hover:bg-card/70 hover:text-foreground',
                )}
              >
                {option.name}
              </span>
            </label>
          );
        })}
      </div>
      {current ? (
        <p className="mt-1 mb-0 truncate text-[11px] text-on-surface-variant" title={current.note}>
          {current.note}
        </p>
      ) : null}
    </div>
  );
}
