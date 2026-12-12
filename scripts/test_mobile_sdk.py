import plistlib
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import mobile_sdk as sdk


class MobileSdkTests(unittest.TestCase):
    build = "Load command 11\n cmd LC_BUILD_VERSION\n platform IOS\n minos 15.0\n sdk 27.2\n"

    def test_warned_sdk_is_rejected_even_if_store_listing_lags(self):
        with self.assertRaisesRegex(ValueError, "ITMS-90725"):
            sdk.require_current("26.6", "26.5", "26.6")

    def test_tracks_current_stable_xcode(self):
        sdk.require_current("27.2", "27.2", "27.2.0")
        sdk.require_current("28.0", "28.0", "28")
        for selected in ("27.1", "27.3"):
            with self.assertRaisesRegex(ValueError, "App Store"):
                sdk.require_current(selected, "27.2", "27.2")

    def test_device_sdk_is_separate_from_minimum_ios(self):
        sdk.check_binary(self.build, "27.2", "15.0")
        for invalid in ("", self.build * 2, self.build.replace("IOS", "IOSSIMULATOR"),
                        self.build.replace("27.2", "26.5"), self.build.replace("15.0", "27.2")):
            with self.assertRaises(ValueError):
                sdk.check_binary(invalid, "27.2", "15.0")

    @patch("mobile_sdk.toolchain", return_value=("27.2", {"DTPlatformVersion": "27.2"}))
    @patch("mobile_sdk.output", return_value=build)
    def test_device_plist_preserves_export_compliance(self, *_):
        source = Path(__file__).resolve().parents[1] / "crates/bruhs-mobile/ios/Info.plist"
        with tempfile.TemporaryDirectory() as directory:
            bundle = Path(directory)
            plist = bundle / "Info.plist"
            plist.write_bytes(source.read_bytes())
            sdk.stamp_device(bundle)
            info = plistlib.loads(plist.read_bytes())
            self.assertIs(info.get("ITSAppUsesNonExemptEncryption"), False)

    @patch("mobile_sdk.output", return_value=build)
    @patch("mobile_sdk.check_release", return_value={"DTPlatformVersion": "27.2", "DTXcodeBuild": "A"})
    def test_export_checks_the_build_and_recorded_toolchain(self, release, output):
        info = dict(release.return_value, CFBundleExecutable="test", MinimumOSVersion="15.0")
        sdk.verify_archive(Path("test.app"), info)
        with self.assertRaisesRegex(ValueError, "Archive toolchain"):
            sdk.verify_archive(Path("test.app"), dict(info, DTXcodeBuild="B"))
        output.return_value = self.build.replace("27.2", "26.5")
        with self.assertRaisesRegex(ValueError, "Executable SDK"):
            sdk.verify_archive(Path("test.app"), info)

    @patch("mobile_sdk.toolchain", return_value=("27.2", {"DTPlatformVersion": "27.2"}))
    @patch("mobile_sdk.urlopen", side_effect=OSError("offline"))
    def test_unverified_toolchain_cannot_ship(self, *_):
        with self.assertRaisesRegex(ValueError, "Retry online"):
            sdk.check_release()


if __name__ == "__main__":
    unittest.main()
