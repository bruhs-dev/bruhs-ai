"""Keep Bruhs distribution builds on the current stable Xcode and its device SDK."""
import json
from pathlib import Path
import plistlib
import re
import subprocess
import sys
from urllib.request import urlopen

# ITMS-90725, April 2027. This is independent of the oldest supported phone OS.
MIN_SDK = 27
XCODE_LOOKUP = "https://itunes.apple.com/lookup?id=497799835&country=us"


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def version(value):
    if not re.fullmatch(r"\d+(?:\.\d+){0,2}", value):
        raise ValueError(f"Invalid version {value!r}")
    parts = tuple(map(int, value.split(".")))
    return parts + (0,) * (3 - len(parts))


def require_current(xcode, sdk, latest):
    if version(xcode)[0] < MIN_SDK or version(sdk)[0] < MIN_SDK:
        raise ValueError(f"ITMS-90725: selected Xcode {xcode} with iOS SDK {sdk}. "
                         f"Install current stable Xcode {latest} or later (iOS SDK {MIN_SDK}+), then select it with DEVELOPER_DIR.")
    if version(xcode) != version(latest):
        raise ValueError(f"Selected Xcode {xcode}. Select the current App Store release {latest} "
                         "with DEVELOPER_DIR and rebuild the archive.")
    if version(sdk)[0] != version(xcode)[0]:
        raise ValueError(f"iOS SDK {sdk} does not match Xcode {xcode}. Check the selected toolchain.")


def toolchain():
    version_line, build_line = output("xcodebuild", "-version").splitlines()
    xcode = version_line.removeprefix("Xcode ")
    sdk = output("xcrun", "--sdk", "iphoneos", "--show-sdk-version")
    sdk_build = output("xcrun", "--sdk", "iphoneos", "--show-sdk-build-version")
    major, minor, patch = version(xcode)
    return xcode, dict(DTPlatformName="iphoneos", DTPlatformBuild=sdk_build,
                       DTPlatformVersion=sdk, DTSDKBuild=sdk_build, DTSDKName="iphoneos" + sdk,
                       DTXcode=f"{major:02}{minor}{patch}", DTXcodeBuild=build_line.split()[-1])


def check_release():
    xcode, metadata = toolchain()
    try:
        with urlopen(XCODE_LOOKUP, timeout=15) as response:
            listing, = json.load(response)["results"]
        if listing["bundleId"] != "com.apple.dt.Xcode":
            raise ValueError("Unexpected App Store listing")
        latest = listing["version"]
    except (OSError, KeyError, TypeError, ValueError) as error:
        raise ValueError(f"Could not verify the latest Xcode with Apple. Retry online. {error}") from error
    try:
        require_current(xcode, metadata["DTPlatformVersion"], latest)
    except ValueError as error:
        minimum = listing.get("minimumOsVersion")
        if minimum:
            raise ValueError(f"{error} Xcode {latest} requires macOS {minimum} or later.") from error
        raise
    return metadata


def check_binary(build, sdk, minimum):
    def field(key):
        values = re.findall(rf"^\s*{key}\s+(\S+)", build, re.M)
        if len(values) != 1:
            raise ValueError(f"Expected one {key} in the arm64 executable")
        return values[0]

    if field("platform") != "IOS":
        raise ValueError("Expected a device executable built for iOS")
    if version(field("sdk")) != version(sdk) or version(field("minos")) != version(minimum):
        raise ValueError(f"Executable SDK or deployment target differs from SDK {sdk}, minimum "
                         f"iOS {minimum}. Rebuild the archive with the selected Xcode.")


def verify_bundle(bundle, info, metadata):
    build = output("xcrun", "vtool", "-show-build", bundle / info["CFBundleExecutable"])
    check_binary(build, metadata["DTPlatformVersion"], info["MinimumOSVersion"])


def verify_archive(bundle, info):
    metadata = check_release()
    verify_bundle(bundle, info, metadata)
    if any(info.get(key) != value for key, value in metadata.items()):
        raise ValueError("Archive toolchain differs from the selected Xcode. Rebuild before export.")


def stamp_device(bundle):
    path = bundle / "Info.plist"
    info = plistlib.loads(path.read_bytes())
    _, metadata = toolchain()
    verify_bundle(bundle, info, metadata)
    info.update(metadata, CFBundleSupportedPlatforms=["iPhoneOS"],
                BuildMachineOSBuild=output("sw_vers", "-buildVersion"))
    path.write_bytes(plistlib.dumps(info))


if __name__ == "__main__":
    try:
        if sys.argv[1:] == ["check"]:
            check_release()
        elif len(sys.argv) == 3 and sys.argv[1] == "stamp":
            stamp_device(Path(sys.argv[2]))
        else:
            sys.exit("usage: mobile_sdk.py check | stamp <device.app>")
    except ValueError as error:
        sys.exit(str(error))
