"""不用签名材料，隔离核对正式候选与验证包的身份、版本和文件集合。"""
from pathlib import Path
import tempfile
import unittest

import mac_trial as mac


class MacTrialTest(unittest.TestCase):
    def test_identity_cannot_be_swapped_or_renamed(self):
        version = mac.check_config()
        self.assertEqual(mac.filename(True), f'Fox-Stars-Lab_{version}_aarch64.dmg')
        self.assertNotEqual(mac.filename(False), mac.filename(True))
        info = dict(CFBundleShortVersionString=version, CFBundleVersion=version,
                    LSMinimumSystemVersion='14.0', CFBundleExecutable='gsat-desktop')
        for candidate in (False, True):
            info['CFBundleIdentifier'] = mac.identity(candidate)
            mac.check_info(info, candidate)
            with self.assertRaises(AssertionError):
                mac.check_info(info, not candidate)
        for key in ('CFBundleVersion','CFBundleShortVersionString','LSMinimumSystemVersion'):
            with self.assertRaises(AssertionError):
                mac.check_info({**info,key:'0.0.1'}, True)

    def test_reject_private_paths_extra_files_and_symlinks(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            for name in mac.FILES:
                p = root/name
                p.parent.mkdir(parents=True, exist_ok=True)
                p.touch()
            binary = root/'Contents/MacOS/gsat-desktop'
            binary.write_bytes(b'/Users/'+b'runner/work/ort-artifacts/src')
            mac.check_files(root)
            for marker in ('/Users/'+'synthetic/private','/home/'+'synthetic/file',str(Path.home())):
                binary.write_text(marker)
                with self.assertRaises(AssertionError):
                    mac.check_files(root)
            binary.write_bytes(b'')
            secret = root/'Contents/Resources/.env.fixture'
            secret.touch()
            with self.assertRaises(AssertionError):
                mac.check_files(root)
            secret.unlink()
            binary.unlink()
            binary.symlink_to(root/'Contents/Info.plist')
            with self.assertRaises(AssertionError):
                mac.check_files(root)
