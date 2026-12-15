"""Tests for scripts/bump_version.py and scripts/release_notes.py. Run: python -m unittest discover -s scripts/tests"""

from __future__ import annotations

import contextlib
import io
import os
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import bump_version as bv  # noqa: E402
import release_notes as rn  # noqa: E402


class NextVersion(unittest.TestCase):
    def test_patch_minor_major(self):
        self.assertEqual(bv.next_version("1.2.3", "patch"), "1.2.4")
        self.assertEqual(bv.next_version("1.2.3", "minor"), "1.3.0")
        self.assertEqual(bv.next_version("1.2.3", "major"), "2.0.0")

    def test_patch_on_a_prerelease_releases_it(self):
        self.assertEqual(bv.next_version("0.5.1-rc1", "patch"), "0.5.1")
        self.assertEqual(bv.next_version("0.6.0-rc3", "patch"), "0.6.0")
        self.assertEqual(bv.next_version("1.2.3-beta.2", "patch"), "1.2.3")

    def test_minor_on_a_minor_candidate_releases_it(self):
        # The bug: 0.6.0-rc4 + minor used to give 0.7.0, skipping 0.6.0 for good.
        self.assertEqual(bv.next_version("0.6.0-rc4", "minor"), "0.6.0")
        self.assertEqual(bv.next_version("1.2.0-rc1", "minor"), "1.2.0")

    def test_major_on_a_major_candidate_releases_it(self):
        self.assertEqual(bv.next_version("1.0.0-rc1", "major"), "1.0.0")
        self.assertEqual(bv.next_version("1.0.0-rc1", "minor"), "1.0.0")
        self.assertEqual(bv.next_version("1.0.0-rc1", "patch"), "1.0.0")

    def test_a_bigger_bump_than_the_candidate_bumps_from_its_base(self):
        self.assertEqual(bv.next_version("0.5.1-rc1", "minor"), "0.6.0")
        self.assertEqual(bv.next_version("0.5.1-rc1", "major"), "1.0.0")
        self.assertEqual(bv.next_version("0.6.0-rc4", "major"), "1.0.0")
        self.assertEqual(bv.next_version("1.2.0-rc1", "major"), "2.0.0")

    def test_bad_input_is_refused(self):
        with self.assertRaises(ValueError):
            bv.next_version("1.2", "patch")
        with self.assertRaises(ValueError):
            bv.next_version("1.2.3", "huge")

    def test_semver_pattern(self):
        for ok in ("0.0.1", "1.2.3", "1.2.3-rc1", "1.2.3-beta.2"):
            self.assertTrue(bv.SEMVER.match(ok), ok)
        for bad in ("1.2", "v1.2.3", "1.2.3.4", "1.2.x", ""):
            self.assertFalse(bv.SEMVER.match(bad), bad)

    def test_the_repo_files_agree_with_each_other(self):
        versions = set(bv.read_versions().values())
        self.assertEqual(len(versions), 1, versions)


class AndroidVersionCode(unittest.TestCase):
    def test_a_final_release_beats_its_candidates_and_the_next_candidate_beats_it(self):
        codes = [bv.android_version_code(v) for v in ("0.9.7-rc1", "0.9.7-rc2", "0.9.7", "0.9.8-rc1", "0.10.0-rc1", "1.0.0-rc1", "1.0.0")]
        self.assertEqual(codes, sorted(codes))
        self.assertEqual(len(set(codes)), len(codes))

    def test_known_values(self):
        self.assertEqual(bv.android_version_code("0.9.7-rc1"), 90701)
        self.assertEqual(bv.android_version_code("0.9.7"), 90799)
        self.assertEqual(bv.android_version_code("1.2.3"), 1020399)

    def test_versions_without_an_order_are_refused(self):
        for bad in ("1.2.3-beta.2", "1.2.3-rc0", "1.2.3-rc99", "1.2.3-rc", "1.0", "0.100.0", "0.0.100", "2001.0.0"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                bv.android_version_code(bad)

    def test_the_committed_file_matches_the_workspace_version(self):
        if not bv.ANDROID_VERSION.exists():
            self.skipTest("no Android app in this checkout")
        props = bv._android_properties()
        workspace = bv.read_versions()["Cargo.toml [workspace.package]"]
        self.assertEqual(props["versionName"], workspace)
        self.assertEqual(props["versionCode"], str(bv.android_version_code(workspace)))


class PkgverRegex(unittest.TestCase):
    PKGBUILD = "# Maintainer: x\npkgname=pyxee\npkgver=0.5.0\npkgrel=1\n"

    def test_only_the_pkgver_line_changes(self):
        out = bv.PKGVER.sub(lambda m: f"{m.group(1)}9.9.9", self.PKGBUILD, count=1)
        self.assertIn("\npkgver=9.9.9\n", out)
        self.assertIn("\npkgrel=1\n", out)
        self.assertEqual(bv.PKGVER.search(self.PKGBUILD).group(2), "0.5.0")

    def test_the_repo_pkgbuild_follows_a_final_release_only(self):
        versions = bv.read_versions()
        workspace = versions["Cargo.toml [workspace.package]"]
        self.assertEqual("packaging/arch/PKGBUILD pkgver" in versions, "-" not in workspace)


class ReadmeInstallerRegex(unittest.TestCase):
    README = "Download `Pyxee_0.9.1_x64-setup.exe` from the latest release, or Pyxee_0.9.1_x64-portable.zip.\n"

    def test_only_the_installer_name_changes(self):
        out = bv.README_INSTALLER.sub(lambda m: f"{m.group(1)}1.0.0{m.group(3)}", self.README)
        self.assertIn("`Pyxee_1.0.0_x64-setup.exe`", out)
        self.assertIn("Pyxee_0.9.1_x64-portable.zip", out)

    def test_a_placeholder_is_not_a_version(self):
        self.assertIsNone(bv.README_INSTALLER.search("Pyxee_x.y.z_x64-setup.exe"))

    def test_the_readme_names_the_released_installer(self):
        versions = bv.read_versions()
        workspace = versions["Cargo.toml [workspace.package]"]
        if "-" not in workspace:
            self.assertEqual(versions["README.md installer name"], workspace)


class LockfileRegex(unittest.TestCase):
    LOCK = 'name = "pyxee-core"\nversion = "0.0.1"\n\nname = "serde"\nversion = "1.0.0"\n\nname = "xtask"\nversion = "0.0.1"\n'

    def test_only_our_own_crates_change(self):
        out = bv.LOCK_ENTRY.sub(lambda m: f"{m.group(1)}9.9.9{m.group(3)}", self.LOCK)
        self.assertIn('name = "pyxee-core"\nversion = "9.9.9"', out)
        self.assertIn('name = "xtask"\nversion = "9.9.9"', out)
        self.assertIn('name = "serde"\nversion = "1.0.0"', out)


class Classify(unittest.TestCase):
    def test_words_and_prefixes(self):
        self.assertEqual(rn.classify("Add sleep timer"), ("Added", "Add sleep timer"))
        self.assertEqual(rn.classify("Fix 403 on playback")[0], "Fixed")
        self.assertEqual(rn.classify("feat(ui): themes")[0], "Added")
        self.assertEqual(rn.classify("Refactor queue")[0], "Changed")

    def test_work_package_labels_are_dropped(self):
        self.assertEqual(rn.classify("WP4: synced lyrics"), ("Changed", "Synced lyrics"))
        self.assertEqual(rn.classify("WP4 part 1: lyrics crate")[1], "Lyrics crate")

    def test_noise_and_generic_messages(self):
        self.assertIsNone(rn.classify("Release 1.2.0"))
        self.assertIsNone(rn.classify("Merge branch 'x'"))
        self.assertTrue(rn.is_generic("Update main.rs"))
        self.assertTrue(rn.is_generic("Add files via upload"))
        self.assertFalse(rn.is_generic("Fix queue reordering"))

    def test_sections_dedupe_and_skip_generic(self):
        commits = [("a1", "Fix crash"), ("b2", "Fix crash"), ("c3", "Update lib.rs"), ("d4", "Add themes")]
        sections = rn.build_sections(commits)
        self.assertEqual(sections["Fixed"], ["- Fix crash (a1)"])
        self.assertEqual(sections["Added"], ["- Add themes (d4)"])
        self.assertNotIn("Changed", sections)


class CodeAnalysis(unittest.TestCase):
    DIFF = (
        "+++ b/crates/app/src/main.rs\n+            commands::set_volume,\n"
        "+++ b/crates/shell/src/settings.rs\n+    pub close_to_tray: bool,\n"
        "+++ b/crates/audio/src/volume.rs\n+pub struct Volume {\n+pub fn gain() -> f32 {\n-pub fn old_gain() -> f32 {\n"
    )

    def test_detects_commands_settings_and_public_items(self):
        seen = rn.detect_logic(self.DIFF)
        self.assertEqual(seen["commands"]["added"], {"set_volume"})
        self.assertEqual(seen["settings"]["added"], {"close_to_tray"})
        self.assertEqual(seen["code"]["added"], {"Volume", "gain()"})
        self.assertEqual(seen["code"]["removed"], {"old_gain()"})

    def test_new_files_are_not_itemised(self):
        seen = rn.detect_logic(self.DIFF, frozenset({"crates/audio/src/volume.rs"}))
        self.assertEqual(seen["code"]["added"], set())

    def test_an_edited_signature_counts_as_neither(self):
        seen = rn.detect_logic("+++ b/a.rs\n-pub fn go(a: i32) {\n+pub fn go(a: i64) {\n")
        self.assertEqual(seen["code"], {"added": set(), "removed": set()})

    def test_areas_and_labels(self):
        self.assertEqual(rn.area_of("crates/audio/src/pipeline.rs"), "Audio engine")
        self.assertEqual(rn.area_of("crates/app/binaries/README.md"), "Documentation")
        self.assertEqual(rn.area_of("ui/src/App.test.ts"), "Tests")
        self.assertEqual(rn.area_of("somewhere/else.txt"), "Other")
        group = ["crates/app/src/main.rs", "xtask/src/main.rs", "ui/src/App.svelte"]
        self.assertNotEqual(rn._label(group[0], group), rn._label(group[1], group))
        self.assertEqual(rn._label(group[2], group), "App.svelte")

    def test_net_file_state(self):
        net, counts = rn.merge_file_states(
            [({"a": "A", "b": "M"}, {"a": (5, 0), "b": (1, 1)}), ({"a": "D", "b": "M", "c": "D"}, {"b": (2, 0)})]
        )
        self.assertEqual(net, {"b": "M", "c": "D"})
        self.assertEqual(counts["b"], (3, 1))


class AiPlumbing(unittest.TestCase):
    def test_provider_order(self):
        self.assertIsNone(rn.pick_provider({}))
        both = {"ANTHROPIC_API_KEY": "k", "AI_API_KEY": "x", "AI_BASE_URL": "https://h", "AI_MODEL": "m", "GITHUB_TOKEN": "t"}
        self.assertEqual(rn.pick_provider(both).name, "Claude")
        del both["ANTHROPIC_API_KEY"]
        self.assertEqual(rn.pick_provider(both).name, "AI")
        self.assertEqual(rn.pick_provider({"GITHUB_TOKEN": "t"}).name, "GitHub Models")

    def test_openai_compatible_needs_a_model(self):
        self.assertIsNone(rn.pick_provider({"AI_API_KEY": "x", "AI_BASE_URL": "https://h"}))

    def test_prompt_stays_in_budget_and_drops_lockfiles(self):
        diff = "diff --git a/Cargo.lock b/Cargo.lock\n+x\n" + "".join(
            f"diff --git a/ui/src/F{i}.svelte b/ui/src/F{i}.svelte\n+" + "y" * 2000 + "\n" for i in range(30)
        )
        prompt = rn.build_prompt("v1.0.0", "v0.9.0", [("a", "Add x")], "stat", diff, 10_000)
        self.assertLess(len(prompt), 10_000)
        self.assertNotIn("Cargo.lock", prompt.split("## Diff")[1].split("[files changed")[0])
        self.assertIn("files changed but not shown", prompt)

    def test_output_token_limit_is_clamped(self):
        self.assertEqual(rn._max_output_tokens({}), 3000)
        self.assertEqual(rn._max_output_tokens({"AI_MAX_OUTPUT_TOKENS": "5"}), 256)
        self.assertEqual(rn._max_output_tokens({"AI_MAX_OUTPUT_TOKENS": "999999"}), 16000)
        self.assertEqual(rn._max_output_tokens({"AI_MAX_OUTPUT_TOKENS": "abc"}), 3000)


class AskModelThatThinks(unittest.TestCase):
    """A model that thinks before it writes can use its whole output allowance before the first word."""

    PROVIDER = rn.Provider("AI", "openai", "https://h/chat/completions", "k", "m", 24_000)
    NOTES = "### Added\n- A thing"

    @staticmethod
    def reply(text, finish):
        return {"choices": [{"message": {"content": text}, "finish_reason": finish}]}

    def ask(self, replies, **env):
        """The text, the `max_tokens` of every call made, and what was raised."""
        seen, answers = [], iter(replies)

        def post(_url, _headers, payload):
            seen.append(payload["max_tokens"])
            return next(answers)

        patched = {k: v for k, v in os.environ.items() if k != "AI_MAX_OUTPUT_TOKENS"} | env
        with mock.patch.object(rn, "_post_json", post), mock.patch.dict(os.environ, patched, clear=True):
            with contextlib.redirect_stderr(io.StringIO()):
                try:
                    return rn.ask_model(self.PROVIDER, "prompt"), seen, None
                except ValueError as exc:
                    return None, seen, exc

    def test_an_answer_the_first_time_is_not_asked_for_twice(self):
        text, seen, error = self.ask([self.reply(self.NOTES, "stop")])
        self.assertEqual((text, seen, error), (self.NOTES, [3000], None))

    def test_a_model_that_thinks_away_its_allowance_is_asked_again_with_more(self):
        text, seen, error = self.ask([self.reply("", "length"), self.reply(self.NOTES, "stop")])
        self.assertEqual((text, seen, error), (self.NOTES, [3000, 12000], None))

    def test_the_retry_starts_from_the_allowance_that_was_set_and_stops_at_the_cap(self):
        _, seen, _ = self.ask([self.reply("", "length"), self.reply(self.NOTES, "stop")], AI_MAX_OUTPUT_TOKENS="8000")
        self.assertEqual(seen, [8000, 16000])

    def test_it_gives_up_after_one_retry_and_says_what_to_change(self):
        text, seen, error = self.ask([self.reply("", "length"), self.reply("", "length")])
        self.assertIsNone(text)
        self.assertEqual(seen, [3000, 12000])
        self.assertIn("AI_MAX_OUTPUT_TOKENS", str(error))

    def test_nothing_is_retried_when_the_cap_was_already_used(self):
        text, seen, error = self.ask([self.reply("", "length")], AI_MAX_OUTPUT_TOKENS="16000")
        self.assertEqual((text, seen), (None, [16000]))
        self.assertIsInstance(error, ValueError)

    def test_an_empty_answer_for_another_reason_is_not_retried(self):
        text, seen, error = self.ask([self.reply("", "content_filter")])
        self.assertEqual((text, seen, error), ("", [3000], None))


class AskClaude(unittest.TestCase):
    """Claude Sonnet 5 and later reject `temperature` with a 400 error, and count their thinking in `max_tokens`."""

    PROVIDER = rn.Provider("Claude", "anthropic", "https://h/v1/messages", "k", "claude-sonnet-5-5", 120_000)

    def ask(self, reply):
        sent = []

        def post(_url, _headers, payload):
            sent.append(payload)
            return reply

        with mock.patch.object(rn, "_post_json", post):
            try:
                return rn.ask_model(self.PROVIDER, "prompt"), sent[0], None
            except ValueError as exc:
                return None, sent[0], exc

    def test_no_sampling_setting_is_sent_and_the_allowance_leaves_room_for_thinking(self):
        text, payload, _ = self.ask({"content": [{"type": "text", "text": "### Added\n- A"}], "stop_reason": "end_turn"})
        self.assertEqual(text, "### Added\n- A")
        self.assertFalse({"temperature", "top_p", "top_k"} & payload.keys())
        self.assertGreaterEqual(payload["max_tokens"], 12_000)

    def test_an_allowance_spent_on_thinking_says_so(self):
        text, _, error = self.ask({"content": [{"type": "thinking"}], "stop_reason": "max_tokens"})
        self.assertIsNone(text)
        self.assertIn("allowance", str(error))


class Render(unittest.TestCase):
    def test_first_release(self):
        self.assertIn("First release.", rn.render("v0.1.0", None, "o/r", []))

    def test_ai_text_is_labelled(self):
        out = rn.render("v0.2.0", "v0.1.0", "o/r", [], ai_text="### Added\n- A thing")
        self.assertIn("Summarised automatically by AI", out)
        self.assertIn("compare/v0.1.0...v0.2.0", out)

    def test_empty_release(self):
        self.assertIn("Maintenance release", rn.render("v0.2.0", "v0.1.0", "", []))


if __name__ == "__main__":
    unittest.main()
