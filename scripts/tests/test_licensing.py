from pathlib import Path
import unittest


class ShippingLicense(unittest.TestCase):
    def test_bundled_text_matches_repository(self):
        root = Path(__file__).resolve().parents[2]
        license_text = (root / "LICENSE").read_text(encoding="utf-8")
        self.assertIn("Version 3, 29 June 2007", license_text)
        self.assertEqual(license_text, (root / "crates/app/licenses/GPL-3.0.txt").read_text(encoding="utf-8"))
