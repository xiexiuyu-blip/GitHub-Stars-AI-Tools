import tempfile
from pathlib import Path
import unittest

from offline_runtime import darwin_ort_env


class OfflineRuntimeTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.cargo = self.root / "cargo"
        self.cache = self.root / "dfbin"
        self.lock = self.root / "Cargo.lock"
        self.lock.write_text('[[package]]\nname = "ort-sys"\nversion = "2.0.0-test"\n')
        self.digest = "a" * 64
        dist = self.cargo / "registry/src/local/ort-sys-2.0.0-test/build/download/dist.txt"
        dist.parent.mkdir(parents=True)
        dist.write_text("none\taarch64-apple-darwin\tunused\t" + self.digest + "\n"
                        + "wgpu\taarch64-apple-darwin\tunused\t" + "b"*64 + "\n")
        self.cpu = self.cache / "aarch64-apple-darwin" / self.digest

    def select(self, env):
        return darwin_ort_env(env, self.lock, self.cargo, self.cache, "aarch64-apple-darwin")

    def test_uses_only_locked_cpu_distribution(self):
        for name in (self.digest, "b"*64):
            lib = self.cpu.parent / name / "libonnxruntime.a"
            lib.parent.mkdir(parents=True)
            lib.write_bytes(b"fixture")
        self.assertEqual(self.select({})["ORT_LIB_PATH"], str(self.cpu))

    def test_missing_cache_stops_before_build_and_explicit_location_wins(self):
        with self.assertRaisesRegex(ValueError, "ORT_LIB_PATH"):
            self.select({})
        lib = self.root / "explicit"
        lib.mkdir()
        (lib/"libonnxruntime.a").write_bytes(b"fixture")
        self.assertEqual(self.select({"ORT_LIB_LOCATION": str(lib)})["ORT_LIB_PATH"], str(lib))
        with self.assertRaisesRegex(ValueError, "ORT_LIB_PATH"):
            self.select({"ORT_LIB_PATH": str(self.root/"missing"), "ORT_LIB_LOCATION": str(lib)})
