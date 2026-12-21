"""存储专项必须实际通过每个已挂载用例；同名但不同模块的测试不互相替代。"""
import unittest

if __package__:
    from .storage_contract_run import check_run, mounted_cases
    from .storage_contract_rust import tokens
else:
    from storage_contract_run import check_run, mounted_cases
    from storage_contract_rust import tokens


class MountedRunTests(unittest.TestCase):
    def test_file_modules_and_inline_modules_keep_their_paths(self):
        tree = {
            "storage/tests/mod.rs": list(tokens("#[test] fn parity() {}")),
            "storage/library.rs": list(tokens("mod tests { #[test] fn parity() {} }")),
        }
        expected = {"storage::tests::parity", "storage::library::tests::parity"}
        self.assertEqual(mounted_cases(tree), expected)
        lines = ["test " + name + " ... ok" for name in sorted(expected)]
        check_run(expected, lines, 0)
        for output in (lines[:1], [lines[0], lines[0]], [lines[0], lines[1].replace("ok", "ignored")]):
            with self.subTest(output=output), self.assertRaises(RuntimeError):
                check_run(expected, output, 0)
        with self.assertRaises(RuntimeError):
            check_run(expected, lines, 101)
        with self.assertRaises(RuntimeError):
            check_run(set(), [], 0)
