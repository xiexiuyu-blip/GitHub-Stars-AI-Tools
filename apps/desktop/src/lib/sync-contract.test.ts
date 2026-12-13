import { expect, expectTypeOf, it } from 'vitest';
import type { StarSyncCommit, StarSyncSummary, TaskProgressEvent } from '../types';
import wire from '../../../../tools/dev-ui/sync-wire.json';

type Shape<T> = { [K in keyof T]: T[K] };

it('同步契约与 Rust 序列化样本一致，旧摘要可省略账号 ID 和归类标志', () => {
  type Summary = typeof wire.summary;
  type Optional = 'accountId' | 'scenariosChanged';
  expectTypeOf<StarSyncSummary>().toEqualTypeOf<Shape<Omit<Summary, Optional> & Partial<Pick<Summary, Optional>>>>();
  expectTypeOf<StarSyncCommit>().toEqualTypeOf<typeof wire.progress.syncCommit>();
  expectTypeOf<TaskProgressEvent>().toEqualTypeOf<Shape<
    Omit<typeof wire.progress, 'syncCommit' | 'repositoryName'> & {
      syncCommit?: StarSyncCommit;
      repositoryName: string | null;
    }
  >>();
  expect(wire.progress.syncCommit.requestId).toBe(wire.args.requestId);
  expect(wire.progress.syncCommit.accountId).toBe(wire.summary.accountId);
});
