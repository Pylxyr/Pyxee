"""Repository governance files and the secret flow into release.yml (text checks; no YAML library needed)."""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RELEASE = (ROOT / ".github/workflows/release.yml").read_text(encoding="utf-8")
CUT = (ROOT / ".github/workflows/cut-release.yml").read_text(encoding="utf-8")
SECRETS = ["PYXEE_DISCORD_CLIENT_ID", "PYXEE_LASTFM_API_KEY", "PYXEE_LASTFM_API_SECRET", "WINDOWS_CERT_PFX_BASE64", "WINDOWS_CERT_PASSWORD", "ANTHROPIC_API_KEY", "AI_API_KEY", "PYXEE_UPDATE_SIGNING_SEED"]
ANDROID_SECRETS = ["PYXEE_ANDROID_KEYSTORE_BASE64", "PYXEE_ANDROID_KEYSTORE_PASSWORD", "PYXEE_ANDROID_KEY_PASSWORD"]
SECRETS += ANDROID_SECRETS
ANDROID_BUILD = (ROOT / ".github/workflows/android-build.yml").read_text(encoding="utf-8")


def block(text: str, header: str) -> str:
    """The indented block that follows `header` (a line ending in a colon)."""
    lines = text.splitlines()
    start = next(i for i, l in enumerate(lines) if l.strip() == header)
    indent = len(lines[start]) - len(lines[start].lstrip())
    out = []
    for l in lines[start + 1:]:
        if l.strip() and len(l) - len(l.lstrip()) <= indent:
            break
        out.append(l)
    return "\n".join(out)


class ReleaseNotesSettings(unittest.TestCase):
    def test_the_release_notes_step_passes_on_every_setting_the_script_reads(self):
        for name in ("AI_MAX_OUTPUT_TOKENS", "AI_MAX_INPUT_CHARS", "AI_MODEL", "AI_BASE_URL", "RELEASE_NOTES_MODEL"):
            self.assertRegex(RELEASE, rf"{name}: \$\{{\{{ vars\.{name} \}}\}}", f"{name} is not passed to scripts/release_notes.py")


class Security(unittest.TestCase):
    def test_security_md_uses_private_reporting_and_invents_no_address(self):
        text = (ROOT / "SECURITY.md").read_text(encoding="utf-8")
        self.assertIn("private vulnerability reporting", text.lower())
        self.assertIn("Report a vulnerability", text)
        self.assertNotRegex(text, r"[\w.+-]+@[\w-]+\.[\w.]+", "no email address: none was provided")


class SecretFlow(unittest.TestCase):
    def test_cut_release_no_longer_inherits_everything(self):
        self.assertNotRegex(CUT, r"(?m)^\s*secrets:\s*inherit\b")

    def test_release_declares_exactly_the_secrets_it_uses(self):
        declared = block(block(RELEASE, "workflow_call:"), "secrets:")
        names = re.findall(r"(?m)^\s{6}([A-Z0-9_]+):\s*$", declared)
        self.assertEqual(sorted(names), sorted(SECRETS))
        for name in SECRETS:
            required = "true" if name == "PYXEE_UPDATE_SIGNING_SEED" else "false"
            self.assertEqual(re.findall(r"(?m)^ +required: (\w+)$", block(declared, name + ":")), [required], name)
        used = set(re.findall(r"secrets\.([A-Z0-9_]+)", RELEASE))
        self.assertEqual(used, set(SECRETS), "release.yml uses a secret that is not declared, or declares one it never uses")

    def test_official_release_requires_both_update_keys_before_signing(self):
        step = block(RELEASE, "- name: Sign the checksum list")
        self.assertIn("PYXEE_UPDATE_PUBLIC_KEY: ${{ vars.PYXEE_UPDATE_PUBLIC_KEY }}", step)
        check = 'if [ -z "$PYXEE_UPDATE_SIGNING_SEED" ] || [ -z "$PYXEE_UPDATE_PUBLIC_KEY" ]; then'
        self.assertLess(step.index(check), step.index("exit 1"))
        self.assertLess(step.index("exit 1"), step.index("cargo xtask sign-sums release/SHA256SUMS.txt"))

    def test_cut_release_passes_each_declared_secret_explicitly(self):
        passed = block(CUT, "secrets:")
        for name in SECRETS:
            self.assertRegex(passed, rf"(?m)^\s+{name}: \${{{{ secrets\.{name} }}}}\s*$")
        self.assertEqual(len(re.findall(r"(?m)^\s+[A-Z0-9_]+: \$\{\{ secrets\.", passed)), len(SECRETS))

    def test_tag_push_and_manual_runs_still_use_repository_secrets_directly(self):
        # Those triggers need no declaration: the secrets context comes from the repository.
        self.assertIn("push:", RELEASE)
        self.assertIn("workflow_dispatch:", RELEASE)
        for name in SECRETS:
            self.assertIn(f"secrets.{name}", RELEASE)


class AndroidRelease(unittest.TestCase):
    def test_the_shared_android_build_declares_the_signing_secrets_it_reads(self):
        declared = block(block(ANDROID_BUILD, "workflow_call:"), "secrets:")
        names = re.findall(r"(?m)^\s{6}([A-Z0-9_]+):\s*$", declared)
        self.assertEqual(sorted(names), sorted(ANDROID_SECRETS))
        self.assertEqual(set(re.findall(r"secrets\.([A-Z0-9_]+)", ANDROID_BUILD)), set(ANDROID_SECRETS))

    def test_a_release_has_signed_apks_or_none_and_the_desktop_release_goes_on_without_them(self):
        job = block(RELEASE, "android:")
        self.assertIn("uses: ./.github/workflows/android-build.yml", job)
        self.assertIn("require_signing: true", job)
        self.assertIn("needs.version-guard.outputs.android == 'true'", job)
        self.assertIn("run: scripts/android/release-key.sh --export", ANDROID_BUILD)
        key = (ROOT / "scripts/android/release-key.sh").read_text(encoding="utf-8")
        self.assertIn('if [ "${REQUIRE_KEY:-false}" = "true" ]; then', key)
        self.assertIn("needs: [version-guard, checks, build, android, tag]", RELEASE)
        ok = "(needs.android.result == 'success' || needs.android.result == 'skipped')"
        self.assertIn(ok, block(RELEASE, "tag:"))
        self.assertIn(ok, block(RELEASE, "publish:"))
        self.assertRegex(RELEASE, r"grep -E '\\\.\(exe\|zip\|apk\)\$'")

    def test_without_apks_the_notes_leave_out_every_android_line(self):
        header = (ROOT / ".github/release-notes-header.md").read_text(encoding="utf-8")
        kept = re.sub(r"(?ms)^<!-- android -->$.*?^<!-- /android -->$\n?", "", header)
        self.assertNotIn("Android", kept)
        self.assertNotIn(".apk", kept)
        self.assertIn("x64-setup.exe", kept)
        self.assertIn("sed -e '/<!-- android -->/,/<!-- \\/android -->/d'", RELEASE)

    def test_the_release_notes_name_every_apk(self):
        header = (ROOT / ".github/release-notes-header.md").read_text(encoding="utf-8")
        for abi in ("universal", "arm64-v8a", "armeabi-v7a"):
            self.assertIn(f"Pyxee-{{VERSION}}-{abi}.apk", header)
            self.assertIn(f"Pyxee-$version-{abi}.apk", ANDROID_BUILD)


if __name__ == "__main__":
    unittest.main()


class AndroidBuildMatchesTheNativeApp(unittest.TestCase):
    """The release build once still ran the Tauri Android project, which the native app replaced."""

    def test_the_release_build_does_not_build_a_tauri_project(self):
        for stale in ("tauri android", "gen/android", "tauri.conf.json)"):
            self.assertNotIn(stale, ANDROID_BUILD)
        self.assertIn(":app:assembleRelease", ANDROID_BUILD)

    def test_every_workflow_builds_ffmpeg_with_the_ndk_gradle_uses(self):
        toml = (ROOT / "android/gradle/libs.versions.toml").read_text(encoding="utf-8")
        gradle_ndk = re.search(r'(?m)^ndk = "([^"]+)"', toml).group(1)
        for name in ("android-build.yml", "android-dev.yml"):
            text = (ROOT / ".github/workflows" / name).read_text(encoding="utf-8")
            self.assertEqual(re.search(r'(?m)^\s*NDK_VERSION: "([^"]+)"', text).group(1), gradle_ndk, name)

    def test_the_release_build_type_is_signed_with_the_release_key_when_there_is_one(self):
        gradle = (ROOT / "android/app/build.gradle.kts").read_text(encoding="utf-8")
        release = block(block(gradle, "buildTypes {"), "release {")
        self.assertIn('signingConfigs.findByName("ci")', release)

    def test_the_apps_version_comes_from_the_file_bump_version_writes(self):
        gradle = (ROOT / "android/app/build.gradle.kts").read_text(encoding="utf-8")
        self.assertIn('versionProps.getProperty("versionName")', gradle)
        self.assertNotIn("0.0.0-proto", gradle)
