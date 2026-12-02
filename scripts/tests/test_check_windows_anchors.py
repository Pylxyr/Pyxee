"""scripts/check-windows.ps1 names source files, tests, CSS tokens and code patterns it expects to find. CI never runs that
script (it needs Windows, MSVC and the live network), so a rename or a redesign made it fail on a real PC while every CI
job stayed green. These tests run on every push and fail the same way, in seconds, on any OS."""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PS1 = (ROOT / "scripts/check-windows.ps1").read_text(encoding="utf-8")


def text(rel: str) -> str:
    return (ROOT / rel).read_text(encoding="utf-8")


def ui_files(name: str) -> list[Path]:
    return [p for p in (ROOT / "ui/src").rglob(name) if "node_modules" not in p.parts]


class FilesTheScriptReads(unittest.TestCase):
    def test_every_file_it_reads_exists(self):
        missing = []
        for rel in re.findall(r"& \$read '([^']+)'", PS1):
            if not (ROOT / rel.replace("\\", "/")).exists():
                missing.append(rel)
        self.assertEqual(missing, [], "check-windows.ps1 reads files that are gone: update the check")


class NamedUiTests(unittest.TestCase):
    def test_every_ui_test_it_asks_for_still_exists_under_that_title(self):
        block = PS1[PS1.index("$script:UiNamedTests"):]
        block = block[: block.index("\n)\n")]
        for file_part in re.split(r"@\{ File = ", block)[1:]:
            file = re.match(r"'([^']+)'", file_part).group(1)
            sources = "\n".join(p.read_text(encoding="utf-8") for p in ui_files(file))
            self.assertTrue(sources, f"{file} not found")
            for title in re.findall(r"^\s+'((?:[^']|'')+)'[,)]*\s*$", file_part, re.M):
                title = title.replace("''", "'")
                self.assertTrue(
                    f"'{title}'" in sources or f'"{title}"' in sources or f"'{title.replace(chr(39), chr(92) + chr(39))}'" in sources,
                    f"{file}: no test titled {title!r}",
                )


class RustTestsItAsksFor(unittest.TestCase):
    def test_every_rust_test_it_runs_by_name_exists(self):
        block = PS1[PS1.index("function Test-EditedTests"):]
        block = block[: block.index("foreach ($g in $groups)")]
        names = re.findall(r"^\s+'([a-z0-9_]+)'", block, re.M) + re.findall(r"Names = @\('([a-z0-9_]+)'\)", block)
        self.assertGreater(len(names), 30)
        rust = "\n".join(p.read_text(encoding="utf-8", errors="replace") for p in (ROOT / "crates").rglob("*.rs"))
        gone = [n for n in names if not re.search(rf"\bfn {n}\b", rust)]
        self.assertEqual(gone, [])

    def test_the_audio_tests_it_runs_get_the_feature_their_test_servers_need(self):
        self.assertIn("allow-insecure-http", PS1)
        self.assertRegex(text("crates/audio/Cargo.toml"), r"(?m)^allow-insecure-http = \[\]")


class DesignRules(unittest.TestCase):
    css = text("ui/src/app.css")

    def test_the_css_tokens_it_demands_are_defined(self):
        line = re.search(r"\$tok = @\(([^)]*)\)", PS1).group(1)
        tokens = re.findall(r"'(--[a-z0-9-]+)'", line)
        self.assertGreater(len(tokens), 10)
        self.assertEqual([t for t in tokens if not re.search(re.escape(t) + ":", self.css)], [])

    def test_capitals_are_only_on_the_kicker_labels_it_allows(self):
        allowed = re.search(r"\\\.\((page-kicker[^)]*)\)", PS1).group(1).split("|")
        found = [m.group(1).strip() for m in re.finditer(r"([^{}]+)\{[^{}]*text-transform:\s*uppercase[^{}]*\}", self.css, re.S)]
        self.assertEqual([s for s in found if s.lstrip(".") not in allowed], [])

    def test_only_the_player_bars_have_a_click_handler_on_a_non_button(self):
        pattern = re.compile(r'<(div|span|li|p|section)\b(?![^>]*data-testid="player-bar")[^>]*\sonclick=')
        offenders = [str(p.relative_to(ROOT)) for p in (ROOT / "ui/src").rglob("*.svelte") if pattern.search(p.read_text(encoding="utf-8"))]
        self.assertEqual(offenders, [])


class CodePatterns(unittest.TestCase):
    def test_the_patterns_for_cancel_token_and_page_power_still_match(self):
        self.assertIn("pub fn cancel_token", text("crates/audio/src/pipeline.rs"))
        self.assertIn("pub fn open_with_hook", text("crates/audio/src/http.rs"))
        self.assertRegex(text("crates/app/src/engine.rs"), r"pipeline\.cancel_token\(\)")
        power = text("crates/app/src/shell/webview_power.rs")
        self.assertRegex(power, r"IsSuspended\(&(raw )?mut flag\)")
        self.assertIn("IsSuspended = {} after TrySuspend", power)

    def test_the_live_checks_run_yt_dlp_the_way_the_app_does(self):
        live = text("crates/spike/src/bin/livecheck.rs")
        self.assertIn("JsRuntime::from_env()", live)
        self.assertRegex(live, r"\.with_js_runtime\(JsRuntime::from_env\(\)\)")


if __name__ == "__main__":
    unittest.main()
