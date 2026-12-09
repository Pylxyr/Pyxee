"""scripts/check_docs.py: dead relative links and maintainer docs coming back to main."""
import importlib.util
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("check_docs", ROOT / "scripts/check_docs.py")
cd = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cd)


class CheckDocs(unittest.TestCase):
    def test_the_repository_passes(self):
        self.assertEqual(cd.problems(), [])

    def test_finds_links_of_every_kind(self):
        text = '[a](docs/x.md#part) <img src="p.webp" /> <source srcset="d.webp 1x, e.webp 2x">\n[r]: ref.md\n`[not](code.md)`\n```\n[no](fence.md)\n```'
        self.assertEqual(cd.targets(text), ["docs/x.md#part", "p.webp", "d.webp", "e.webp", "ref.md"])

    def test_reports_dead_links_moved_docs_and_their_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "docs").mkdir()
            (root / "docs/ok.md").write_text("fine", encoding="utf-8")
            (root / "docs/engine.md").write_text("back again", encoding="utf-8")
            (root / "README.md").write_text(
                "[ok](docs/ok.md) [web](https://example.com) [here](#top) [gone](docs/missing.md) [moved](docs/engine.md)",
                encoding="utf-8",
            )
            found = cd.problems(root, ["README.md"])
        self.assertIn("docs/engine.md: maintainer doc is back on main (it lives on the dev branch)", found)
        self.assertIn("README.md: dead link docs/missing.md", found)
        self.assertIn("README.md: links docs/engine.md, which lives on the dev branch", found)
        self.assertEqual(len(found), 3)


if __name__ == "__main__":
    unittest.main()
