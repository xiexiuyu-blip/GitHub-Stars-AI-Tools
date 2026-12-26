"""只使用临时文件。完整 039/040 配对由 upgrade_rehearsal.py 产生。"""
import contextlib
import hashlib
import io
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest.mock import patch

import upgrade_check as check


class OfflineCheck(unittest.TestCase):
    def test_rejects_bad_input_without_disclosing_file_or_creating_files(self):
        with tempfile.TemporaryDirectory() as directory:
            bad = Path(directory) / 'sensitive-example'
            bad.write_bytes(b'private')
            out = io.StringIO()
            with contextlib.redirect_stdout(out), patch('sys.argv', [
                    'check', '--isolated-before', str(bad), '--isolated-after', str(bad)+'-missing']):
                self.assertEqual(check.main(), 1)
            self.assertNotIn('sensitive', out.getvalue())
            self.assertNotIn('private', out.getvalue())
            self.assertEqual(list(bad.parent.iterdir()), [bad])

    def test_rejects_live_sidecars_and_production_location(self):
        with tempfile.TemporaryDirectory() as directory:
            db = Path(directory) / 'fixture.db'
            db.touch()
            for suffix in ('-wal', '-journal', '-shm'):
                sidecar = db.with_name(db.name + suffix)
                sidecar.touch()
                with self.assertRaises(ValueError):
                    check.check_path(db)
                sidecar.unlink()
            with self.assertRaises(ValueError):
                check.check_path(Path(directory)/'com.foxwork.fox-stars-lab'/'db')

    def test_read_only_and_different_content_with_equal_counts(self):
        with tempfile.TemporaryDirectory() as directory:
            paths = [Path(directory)/f'copy-{n}' for n in (1,2)]
            for i,path in enumerate(paths):
                with contextlib.closing(sqlite3.connect(path)) as db:
                    db.execute('CREATE TABLE annotations(id PRIMARY KEY,note TEXT)')
                    db.execute("INSERT INTO annotations VALUES ('stable',?)",(f'note-{i}',))
                    db.commit()
            def hashes():
                return [hashlib.sha256(p.read_bytes()).digest() for p in paths]
            before = hashes()
            with contextlib.closing(check.connect(paths[0])) as a, contextlib.closing(check.connect(paths[1])) as b:
                with self.assertRaises(sqlite3.OperationalError):
                    a.execute("DELETE FROM annotations")
                self.assertFalse(check.compare_table(a,b,"annotations"))
            self.assertEqual(hashes(),before)

    def test_same_schema_046_needs_a_strict_version_pair_and_unchanged_fields(self):
        import shutil
        with tempfile.TemporaryDirectory() as directory:
            before, after = [Path(directory) / name for name in ("before.db", "after.db")]
            with contextlib.closing(sqlite3.connect(before)) as db:
                for path in sorted((Path(__file__).resolve().parents[2] /
                                    "packages/storage/migrations/fox").glob("*.sql")):
                    db.executescript(path.read_text(encoding="utf8"))
                db.execute("INSERT INTO discover_channels VALUES ('1','local','频道',1,'github',1,'{}',1)")
                db.commit()
            shutil.copyfile(before, after)
            with self.assertRaises(ValueError):
                check.compare(before, after)
            versions = ("2.3.0", "2.3.1")
            self.assertTrue(check.compare(before, after, versions=versions)["ok"])
            for wrong in [("2.3.0","2.3.0"), ("2.3.1","2.3.0"), ("2.3.0","2.3.1-rc.1"),
                          ("2.3.0","2.03.1"), ("2.3.0","2.3.1-extra")]:
                with self.subTest(wrong=wrong), self.assertRaises(ValueError):
                    check.compare(before, after, versions=wrong)
            with contextlib.closing(sqlite3.connect(after)) as db:
                db.execute("UPDATE discover_channels SET name='改名'")
                db.commit()
            mismatch = check.compare(before, after, versions=versions)
            self.assertFalse(mismatch["ok"])
            self.assertFalse(mismatch["checks"]["discover_channels"])
