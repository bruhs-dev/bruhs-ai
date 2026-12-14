# Bruhs mobile

The iOS companion uses Rust, GPUI and the same Bruhs widgets as the desktop. It connects to an existing Bruhs computer. The computer owns the agent session and runs approved work.

## Connect away from home

For the [Bruhs relay pilot](../../deploy/relay/README.md), start on the
same Wi-Fi. On a provisioned Mac, open **Settings → Sharing & access**.
Choose **Remote** under **Phone access**. If prompted, confirm **Stop and
switch**, then choose **Start phone access**. Scan a fresh pairing QR and review the connection.
The app saves access to `relay.bruhs.ai` with this host in Keychain.
Leave the Mac awake and Bruhs running. Try reopening a thread over cellular.

Existing Same network pairings stay local. **Advanced → Private relay**
is a separate operator setting for self-managed peer routes. Removing
that setting leaves Remote pairings intact. Revoke Remote access on
the Mac and remove the host on the phone to delete its saved credential.

Terminal viewing and shell control are separate pairing permissions. A
controller can run commands across projects. Open **Thread options → View active terminal**,
send text and press Enter separately. If delivery is
uncertain, check the current screen before sending more input.

## Run locally

From the repository root, run the following on a Mac with Xcode, its Metal toolchain and an iOS Simulator runtime installed.

```sh
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
scripts/mobile-ios.sh sim
```

Set `SIMULATOR_UDID` to choose a simulator. The script builds, installs and launches the app, then writes a screenshot in the Cargo target directory under `mobile-ios`. For a phone-sized macOS development window, run `cargo run -p bruhs-mobile`.

Simulator builds leave dictation off by default. Core Audio can terminate the simulated app during microphone startup. For manual testing with a working audio input, run `SIMCTL_CHILD_BRUHS_SIMULATOR_DICTATION=1 scripts/mobile-ios.sh sim`. Leave the variable unset for Maestro.

```sh
scripts/mobile-ios.sh archive
scripts/mobile-ios.sh device <paired-iphone-identifier>
```

For distribution, use the current stable [Xcode release](https://developer.apple.com/xcode/system-requirements) with the iOS 27 SDK or later. Run `python3 scripts/mobile_sdk.py check` to check the selected toolchain. Set `DEVELOPER_DIR` if you have several Xcode installations. Device, archive and TestFlight commands check Apple’s App Store listing online and stop if the check fails. They verify the linked SDK and minimum OS in the executable. If Xcode changes, rebuild the archive before exporting. The minimum phone OS is set separately in the app’s Info.plist and remains iOS 15. Local simulator testing can use an older toolchain.

The device build uses an installed development provisioning profile and its matching identity. Set `BRUHS_MOBILE_PROFILE` to select a particular profile. Install `cargo-about` to generate the bundled notices for the iOS dependency graph. The release archive is `target/mobile-device/Bruhs.xcarchive` by default. The archive includes a matching arm64 dSYM with Rust line tables. Keep each uploaded archive for crash symbolication. The bundled executable includes the fonts. Xcode distribution and store upload are separate operations.

## Internal TestFlight

Create an iOS app record in App Store Connect for `dev.bruhs.mobile`. Use the same Xcode toolchain that built the device archive and install librsvg (`brew install librsvg`) for the app icon. The export uses your signed-in Xcode account or the team API key specified by `ASC_KEY_PATH`, `ASC_KEY_ID` and `ASC_ISSUER_ID`.

```sh
python3 scripts/mobile-testflight.py target/mobile-device/Bruhs.xcarchive target/internal-testflight
```

The command writes a distribution-signed `Bruhs.ipa` configured for internal testing. Add `--upload` to send a build to App Store Connect. For a subsequent build, pass a new number with `--build-number`. After Apple processes it, assign the build and your tester account to an internal TestFlight group.

## Pair and test

On a new phone, **Connect to Bruhs** opens immediately. On your computer, open **Settings → Sharing & access**, click **Start phone access**. If a device is already paired, click **Pair another device**. Open **Permissions** to add access beyond reading threads. Set the inactivity period and click **Show pairing QR**. On the phone, tap **Scan QR code** and point the camera at the code until the address appears, or choose **Paste pairing link**. Paste reads the clipboard only when tapped. If iOS asks for a separate paste action, tap **Paste** above the keyboard and then **Review**. You can also enter the link manually. You can also open the link directly on the phone or choose **Advanced → Enter pairing link** without reading the clipboard. For task-only access, use **Advanced → Add task host**. Check the displayed origin, then tap **Pair**. With the desktop in **Same network** mode (the default), keep the phone on the same Wi-Fi: the QR carries the computer's key, so no certificate or proxy is needed, and iOS asks once for Local Network access. The next launch reopens your last connection. Tap the monitor in the thread list to switch computers. Tap **Settings** in the bottom bar. Choose **System**, **Light** or **Dark** under **Appearance**. The phone saves this choice locally. Open **Sharing & access** to review permissions or tap the computer name there to switch connections. Desktop pairing and durable-task connections have separate credentials and permissions. The Rust app uses its own Keychain service. Pair again when switching from Expo.

New pairings can read threads by default. To reply, turn on **Send prompts and replies** before generating the QR code. **Create threads and open linked drafts** is a separate permission. To change an existing phone’s permissions, pair again with the new permissions, then revoke the old pairing on the computer. Check for unsent drafts or queued replies first.

**Threads** lists recent conversations. Tap the computer name to switch computers. If the computer goes offline, the phone keeps trying to connect. Tap **Reconnect** to check again. Threads already loaded stay visible until you switch computers or close the app. Use **All projects** to filter the current computer, or tap Search to find threads by title, project, branch, agent, model or status. Each row shows the project and either the time since its last update or a status that needs your attention. **Working** groups running threads above the bottom bar and can be collapsed. Questions and approvals stay in the main list. Pin a thread from its header to keep it first in its section on this phone.

The three icons at the bottom open **Threads**, **Usage** and **Settings**. A pill highlights the current tab. On **New thread**, the keyboard temporarily replaces the tabs. Tap the project filter on **Threads** to choose **Recent**, **Active**, **Context** or **Group by project**. In the grouped view, tap a project to collapse its threads. **Active** shows running threads and requests for your attention.

**Usage** opens on **Limits**. Check the percentage left, pace and reset time for each provider window. **Cost** and **Tokens** show the desktop’s estimated API cost, processed tokens and provider charts. Pick **24h**, **7d**, **30d** or **90d**. Tap **Filters** to choose a provider and environment for Limits, or combine several for Cost and Tokens. Tap **Apply filters** to update the report or close the editor to cancel. **Clear** removes active filters and keeps the date range. Scroll down for totals and breakdowns by model and time. Dates use UTC. Tap refresh to fetch a new report.

Update both apps and pair with **View cost, tokens and limits** enabled to see these reports. The phone receives aggregate usage, model names, environment names and numbered account readings. Account emails, pricing controls and quota management stay on the computer. For thread context readings, choose **Threads → All projects → Context**. This works even without usage permission. Tap a thread to open it.

With **Create threads and open linked drafts** enabled, tap **New thread** beside Search. Check the computer at the top and the project and branch under “What should we build?” Tap the project name or folder to search the computer’s projects or choose **No project** for a private scratch thread. To clone a project, tap the folder and choose **Clone repository**. Enter a GitHub URL or owner/repository, then tap **Use repository**. The picker receives project names, known checkout branches and opaque identifiers.

Tap the model icon beside **Ask anything** to choose a model for this thread. When you start typing, the composer expands and shows the model name. Tap above the composer to dismiss the keyboard and bring back the tabs. **Settings → Default model** remembers your preference for new threads on this phone, separately for each computer. Choose **Computer default** to follow the computer’s selection. With **Send prompts and replies** enabled, type your first prompt and tap the arrow to start the thread. Review the draft if the computer falls back to another model or project. To start without a message, tap **+** and choose **Create empty thread**.

Tap the model beside the send controls to change it for the next message in an idle thread. This requires **Send prompts and replies** and an updated desktop app. Wait for any queued messages and pending requests to finish before switching. Open **Thread options → Saved prompts** to save a draft as a reusable prompt or insert a saved prompt. Saved prompts stay on this phone, separate for each pairing.

Tap a message to copy or quote it. You can also attach a UTF-8 text file. If a reply fails, check the notice in the conversation. Sign in to the agent on your computer or start a new thread with another agent. When disconnected, **Queue reply** saves it on the phone. Delivery resumes when the app is in the foreground with permission from the paired computer. Check **Outbox** for queued or rejected replies.

Tap **Dictate** to record on a device that supports offline speech recognition. Tap **Finish dictation** to add the transcript to your draft. Switching threads, opening the full message or diff, or putting the app in the background cancels unfinished dictation. If adding the transcript would exceed the 32 KiB reply limit, your existing draft stays intact.

For a standalone HTTPS desktop on a development simulator, use the repository's loopback fixture. The certificate is for localhost. Use a disposable simulator for this test.

```sh
SIMULATOR_UDID=<booted-simulator-id> scripts/mobile-fixture.sh
```

The script uses OpenSSL to issue a two-day localhost certificate, deletes the signing key and installs the public test CA on the selected simulator. Paste the printed one-use link into the companion. The fixture uses the desktop pairing, scope and receipt implementation with an in-memory conversation, approval, question and diff. Relaunch the fixture to get a fresh offer and conversation. The fixture also prints a loopback task address and separate, temporary owner and guest credentials. Pass `--pinned` to serve Bruhs Connect on loopback with no test CA, or `--same-network` to serve it at this Mac's `.local` name on port 7411 for a real phone on the same Wi-Fi. Pass `--multi-select` to include both a radio question and a checkbox question in the conversation. Pass `--interrupt-first-task` to apply the first task command and interrupt its response. The app should retain the draft and wait for manual review.

```sh
cargo test --locked -p bruhs-mobile-client
scripts/mobile-targets.sh
```

The target checks compile the iOS UI and the Android client and device interfaces when those Rust targets are installed. Android additionally needs an NDK compiler. Android UI and hardware acceptance are deferred.

To exercise first launch, task setup navigation, pairing, and reconnect with Maestro, use a fresh simulator at default text size. Start the loopback fixture with `cargo run --locked -p bruhs-core --example mobile_companion_host -- --pinned`. Copy only its first line to the simulator with `xcrun simctl pbcopy "$SIMULATOR_UDID"` on standard input. Run `maestro --device "$SIMULATOR_UDID" test crates/bruhs-mobile/ios/maestro/pair.yaml` while the fixture is running. Use a fresh offer for each run.

For the conversation check, start the same fixture with `--pinned --conversation`, pair the development simulator using its link, then run `maestro --device "$SIMULATOR_UDID" test crates/bruhs-mobile/ios/maestro/conversation.yaml`. This fixture simulates a streaming reply and a sign-in failure without calling a provider.

For the thread list and composer check, add `--inbox` to `--pinned --conversation`, pair the simulator and run `maestro --device "$SIMULATOR_UDID" test crates/bruhs-mobile/ios/maestro/inbox.yaml`. The additional threads illustrate different projects, branches and activity states. Use **Check phone access** to test replies. Add `--long-inbox` for a separate scrolling check with 29 threads.

To check offline recovery, stop the paired fixture, then run `maestro --device "$SIMULATOR_UDID" test crates/bruhs-mobile/ios/maestro/offline.yaml`. Keep the simulator’s pairing intact so the app tries to reach the saved computer on launch.

## Device acceptance

Keep the Expo reference through the iPhone comparison. Install each release build on the same phone, pair with the same host and use the same transcript. Record installed size, cold launch to the usable thread list, memory footprint at that list and frame times during the same scroll. Also exercise the camera, file and photo selection, offline speech, and VoiceOver with the software keyboard and large type. Simulator checks and archive bundle sizes are recorded separately from measurements on a phone.
