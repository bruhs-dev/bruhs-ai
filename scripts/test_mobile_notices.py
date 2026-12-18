"""Check the iOS release script without requiring Xcode or a signing identity."""

from pathlib import Path
import unittest


class MobileNoticeTests(unittest.TestCase):
    def setUp(self):
        root = Path(__file__).resolve().parents[1]
        script = (root / "scripts/mobile-ios.sh").read_text()
        self.lines = [line.strip() for line in script.replace("\\\n", " ").splitlines()]

    def command(self, prefix):
        command, = (line for line in self.lines if line.startswith(prefix))
        return command

    def test_build_and_notices_share_target_and_feature_selection(self):
        build = self.command("cargo build ")
        notices = self.command("cargo about generate ")
        for command in (build, notices):
            self.assertIn('"${cargo_args[@]}"', command)
        self.assertNotIn("flags[@]", notices)
        self.assertIn('--target "$triple"', self.command("cargo_args=("))
        for line in self.lines:
            if "--features" in line or "--no-default-features" in line:
                self.assertIn("cargo_args+=", line)

    def test_mobile_archive_includes_prompt_unicode_data_notice(self):
        self.assertIn("third_party/unicode/LICENSE", self.command("for license in ").split())

    def test_only_the_gpui_fallback_carries_the_gpui_ios_notice(self):
        notices = self.command("for license in ").split()
        self.assertNotIn("third_party/gpui-ios/LICENSE-APACHE", notices)
        self.assertIn('${renderer_licenses[@]+"${renderer_licenses[@]}"}', notices)
        self.assertIn("renderer_licenses+=(third_party/gpui-ios/LICENSE-APACHE)", self.lines)
