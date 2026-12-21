import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { isDevDatabase } from './dev-database.mjs';

test('旧维护入口只认固定开发库，不以祖先或相似名称认定身份', () => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'fixture.dev-')));
  try {
    const make = id => {
      const dir = join(root, 'Library', 'Application Support', id);
      mkdirSync(dir, {recursive:true});
      const file = join(dir, 'fox-stars-lab.sqlite3');
      writeFileSync(file, '');
      return file;
    };
    const dev = make('com.foxwork.fox-stars-lab.dev');
    assert.equal(isDevDatabase(dev, root, 'darwin'), true);
    assert.equal(isDevDatabase(dev, root, 'win32'), false);
    for (const id of ['com.foxwork.fox-stars-lab','com.foxwork.fox-stars-lab.dev-old','com.foxwork.fox-stars-lab.verify']) {
      assert.equal(isDevDatabase(make(id), root, 'darwin'), false);
    }
  } finally { rmSync(root, {recursive:true, force:true}); }
});
