import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from check_tauri_free import tauri_packages  # noqa: E402


class TauriPackagesTest(unittest.TestCase):
    def test_finds_tauri_crates_at_any_depth(self):
        tree = "pyxee-runtime v0.9.4 (D:/x)\nlog v0.4.28\ntauri-utils v2.8.0\ntauri v2.9.0\ntauri v2.9.0 (*)\n"
        self.assertEqual(tauri_packages(tree), ["tauri", "tauri-utils"])

    def test_a_tree_without_tauri_is_clean(self):
        self.assertEqual(tauri_packages("pyxee-core v0.9.4\nserde v1.0.0\nnot-tauri v1.0.0\n"), [])


if __name__ == "__main__":
    unittest.main()
