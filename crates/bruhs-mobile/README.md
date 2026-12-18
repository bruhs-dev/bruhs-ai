# Bruhs mobile

The iOS companion uses Rust and Peel by default. It connects to an existing Bruhs computer. The computer owns the agent session and runs approved work.

## Read project chats on the same network

On the Peel desktop, choose **Settings → Sharing & access → Start phone access**.
Choose **Show pairing QR** to share read-only access. To send prompts,
choose **Pair with prompts…** and review **Allow prompts**. A paired
phone with this permission can start the agent on your computer.
Scan the code with the companion, or use **Copy link** and paste it on the phone. Review the address before tapping **Pair**.
The link works once and expires after five minutes. Keep it private.
Closing the sharing section cancels an unused link.

Keep the computer awake and the app running. Only live project chats are
shared. General chats, imported history and unsent drafts stay on the
computer. For new pairings, **Inactivity** sets how long access lasts after
use. Choose 1 hour, 1 day, 7 days or 30 days. The default is 30 days, as
in the GPUI client. A change applies to future pairings only. Existing
one-day grants keep their one-day period. **Stop phone access**
stops the server and keeps the device saved. Use **Revoke access** to
remove a device. Each Peel workspace has separate pairings from GPUI.

With **Read + prompts**, send plain text to an existing project thread.
If a reply is in progress, the new message joins the queue. Desktop
drafts and attachments stay separate. A paused queue stays paused. To
change models, open the list for an idle thread and choose a model within
two minutes. Refresh the list if it expires. Make sure the project is
open and its agent is ready on the desktop. Approvals, questions and
desktop commands stay on the computer. To change access, pair again and
revoke the old device.

To review tool requests, choose **Pair with approvals…** on the desktop.
Review the access and select **Allow approvals**. Anyone with this link
can pair, read project chats, see tool inputs and authorize actions on
your computer. Commands and questions can contain private information.
Only share access with a trusted device. If you cannot see the full
request, review it on the desktop.

For questions, select **Add prompts and questions** before confirming
with **Allow both**. This also enables prompts and model changes. You
can choose options, type answers or skip. If you start answering on the desktop,
finish there. File and photo uploads to the Peel desktop
are unavailable.

To review Git changes, choose **Pair with diffs…** on the desktop and
confirm **Allow diffs**. On the phone, open a project thread and choose
**View diff**. This grants read access to project chats and changes in
their entire Git working trees. Even a project in a subfolder can reveal
changes outside that folder, including sensitive data in untracked files.
Use ordinary read-only pairing if you only want to share chats.

To see the active terminal, choose **Pair with terminal…** on the desktop.
Select **Allow viewing** to share project chats and the active terminal
screen. The phone follows tab switches, even when you hide the terminal
drawer. The screen may contain private text. For control, choose **Add
terminal input** and then **Allow input**. Anyone paired with input
access can run commands on your computer. This grant does not include
prompts or tool approvals.

To start a thread in a shared project, choose **Pair with prompts…** on
the desktop, select **Allow new threads**, then confirm **Allow both**.
This permission also allows the phone to run agents. Existing pairings
keep their original permissions. On the phone, choose **New thread**,
check the project and model, enter a prompt and tap **Send**. The computer
must have a live project chat and an agent ready for that folder. Creating
the thread leaves the desktop selection and unsent draft in place.

For a new thread without a project, cloning a repository or checking out
a pull request from the phone, run
`cargo run --locked -p bruhs-desktop --features gpui` and pair with that
desktop.

## Connect away from home

For the [Bruhs relay pilot](../../deploy/relay/README.md), start on the
same Wi-Fi. On a provisioned Mac, open **Settings → Sharing & access**.
In Peel, choose **Switch to Remote…**. Review the relay and confirm the
switch. If access is already on, **Stop and switch** disconnects the current
phones. Choose **Start remote access** to connect. The GPUI fallback uses
**Remote → Start phone access**. If the relay is unavailable, switch back
to **Same network** and start access again.

Scan a fresh pairing QR and review the connection. The relay can see network
addresses and timing. Keep each link private and check the computer’s address.
The app saves access to `relay.bruhs.ai` with this host in Keychain.
Leave the Mac awake and Bruhs running. Try reopening a thread over cellular.

Existing Same network pairings stay local. Revoke Remote access on
the Mac and remove the host on the phone to delete its saved credential.

### Private relay

For a self-managed connection, choose **Advanced → Private relay**.
Enter the HTTPS origin your operator provided, then choose **Enter relay
token**. Check the address before choosing **Save relay**. The phone
saves the token in Keychain and uses it for relay authentication. A
relay can observe network addresses and timing. **Remove relay** clears
this setting after confirmation. Remote pairings keep their own settings.

## Terminal access

Open a project chat and choose **View active terminal** in the header
or under **Thread options**. Controllers can run commands across projects.
Send text and press Enter separately. If delivery is uncertain, check the
current screen before sending more input.

The Peel companion requires Read and Terminal access to show output.
Input also requires Terminal Input access and a live session. The app
doesn’t queue or retry keystrokes. When the active session changes,
the input field clears so the previous draft can’t reach a new session.

## Remove a saved connection

Choose **Disconnect** to return to setup. Go to **Advanced → Show saved
computers → Manage connections**, then choose the saved address. You can
also get to the list after a failed reconnect.

- **Forget on this phone** removes the local credential, drafts and queued
  work. It works offline. Access on the computer stays active.
- **Revoke this pairing** asks the computer to end access first. This
  requires a reachable desktop and an unexpired pairing. If the response
  is lost, check the computer’s paired devices before trying again.

Check the address and confirm. Task hosts support local removal only.

## Connect to a task host

A task host has a separate address and access token. It can offer owner or
guest access. Keep tokens private. The desktop pairing link is for chats.

1. In the default iOS companion, choose **Advanced → Add task host**.
2. Enter the HTTPS origin without a path. Choose **Enter access token**.
3. Enter the token in the secure system sheet and choose **Review**.
4. Check the address before choosing **Connect to tasks**. Bruhs sends the
   token to that host to verify access, then saves the connection in Keychain.

Owners can create a task, send a message, inspect each tool request, approve
or deny it, stop active work, schedule a resume or bring back a child task’s
answer. **Ask side question** and **Verify work** start related tasks.
New tasks start with **Ask first** and a new worktree based on `main`.
Review the project folder, model and branch before choosing **Start on host**.
Guests can submit a proposal for the host to review.

After an interrupted request, tap **Refresh**. Check the task on the host
before tapping **I checked the host**. This clears the warning without
sending the request again. Leave it pending if you cannot verify the outcome.
You can return to the saved host under **Advanced → Show saved computers**.
The reader-only build lists desktop pairings only.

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

The desktop permission controls below refer to the GPUI fallback.
For Peel, use the [same-network instructions](#read-project-chats-on-the-same-network) above.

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

## Peel reader

The default executable and iOS package enable `peel-actions`. Both Peel
variants use the existing pairing vault and mobile transport. Use
`BRUHS_MOBILE_RENDERER=gpui scripts/mobile-ios.sh sim` for the GPUI
fallback on the simulator or `cargo run -p bruhs-mobile --features gpui`
on a desktop. To disable sends, launch the reader explicitly.

```sh
cargo run --locked -p bruhs-mobile --no-default-features --features peel-reader --bin bruhs-mobile-peel
```

On iOS, the reader checks the device vault on launch. It resumes the
previously selected desktop or the sole saved desktop, just like the shipping
companion. If the selection is ambiguous, it lists available computers.
Disconnect returns to setup and leaves the pairing intact.

**Scan QR code** opens the camera and **Paste pairing link** opens
a secure system text field. Both lead to a review of the computer address,
pinning and any relay disclosure. **Pair** consumes the one-use link, saves
the desktop in the device vault and opens the thread list. Backing out of
review sends nothing. If a submission is interrupted, check the computer's
device list before trying again. The reader never retries a submission.

**Show saved computers** lists the saved connections supported by this build. It is under
**Advanced** on iOS and on the launch screen on macOS. Choosing a computer
starts a network read. Opening or refreshing a thread checks read access and
loads the latest page. Earlier messages reads older pages with the same
checks. Disconnect clears the screen and discards late results.
The thread list supports search, project selection and folding, working
threads, and sorting by context. The Usage tab reads limits and history
when shared by the computer. It uses the same provider and environment
selection rules as the shipping companion. Settings shows granted access
and saves appearance and default model choices in the same vault.
The new-thread preview lists the computer’s projects and checks repository
links locally. Leaving the preview drops the unsent text.

When the computer sends a partial message, **Full message** reads the
original in pages with the existing thread permission. A page must match
the requested byte offset and revision. Closing the reader discards any
late response.

With permission to view project files, a conversation can display a paged
diff. Each page must match the requested offset and revision. Copy diff page
uses the original text. With prompt permission, the reader saves edits to
existing threads as local drafts. These drafts are visible to the shipping
companion on the same pairing.

On iOS, tap a message or its timestamp to expose Copy. With prompt
permission, Quote appends the original text to the current draft, prefixes
each line with `> ` and focuses the composer. Quoting never submits a
prompt. A quote that exceeds the 32 KiB limit leaves the draft intact.

Pins and saved prompts use the same per-computer workspace as the shipping
client. An open, running thread schedules a read each second after the last
read completes. Leaving the conversation cancels the next read. Idle threads
do not continuously monitor revocation.

The `peel-reader` feature cannot send messages or change models on the host.
The default `peel-actions` feature enables explicit sends and model selection.
When a tool requests approval, both builds show the tool and its input.
The actions build offers Allow and Deny with review access. An incomplete
request can only be denied on the phone. Before reserving a decision, the
client reads the pending request again and checks the thread, turn, request
ID, review hash and current permission. A changed request needs a new tap.
With prompt access, the actions build also supports follow-up questions.
Choose an option, select several checkboxes or type a custom answer where
allowed. Use Next and Previous to review multiple questions. Submit answers
sends the whole form. Skip question skips the whole request. Answer edits
stay in memory and are discarded when the request changes or the thread
closes. The reader shows the options without submission controls.

With permission to view project files, both Peel builds can open project
links in the question or its option previews. Back returns to the same
answer. Web links use the system browser on iOS.

In the iOS actions build, **Attach file** and **Attach photo** appear when
the computer accepts attachments and the question allows a custom answer.
Choosing a file immediately stages it on the paired computer. You can keep
typing while the transfer runs. Tap **Remove** to delete a staged file.
An unconfirmed upload or removal blocks submission until removal succeeds.
Swipe up on the form to dismiss the keyboard and reach the remaining controls.

The actions build can also reserve a new thread. It checks the returned thread, selected
model and existing messages before sending the first prompt. A fallback
model or existing draft requires review. Unsent new-thread text stays in
memory until a thread is selected. Avoid closing the app during creation.
After an interruption, check a pending reservation in Outbox. An accepted
receipt can reopen the linked draft or repository confirmation without
resubmitting. A missing or conflicting receipt stays pending. Text that
never reached draft storage cannot be restored. Use **Resume delivery**
to resume an unrelated queue held during this check.

If a refresh fails while a conversation is open, **Queue reply** saves
the reply in the same per-computer outbox as the shipping app. A short
reply appears above the iPhone composer when space permits. Open **Outbox**
to review a longer queue. Use **Remove from outbox** before delivery starts.
The actions build can send queued replies when it reconnects in the
foreground, including after a restart. A newer draft survives delivery.

Both apps save the command ID and sequence before posting. After a lost
response, **Check delivery** looks for a matching receipt. **Retry saved
command** is available for a reply only when the computer still expects
that sequence or has reserved that exact command. It reuses the saved
text, ID and sequence. An unconfirmed terminal result stays visible for
review. No reserved command is replayed automatically.

On iOS, tapping a web link in a follow-up question hands it to the system.
Project file links stay on the paired computer. If a repository is missing,
review the clone destination or continue without a project. After a lost
receipt, check delivery before retrying a model choice, answer or approval.
The client checks the pending request again before a retry.

With linked draft access, choose **New thread → Change project → Open pull request**.
Paste a GitHub link or a reference such as `owner/repo#42`. Review the
repository before preparing the draft and confirming checkout. Opening the
draft leaves the first message unsent. Check delivery after a lost response.

On iOS the thread composer can insert a UTF-8 document or
offline dictation into the draft. Switching threads cancels these operations.
Dictation is disabled on simulators. Verify permissions and audio routing on
hardware before relying on the recording controls.

To test without a real device, credentials or server, run the reader tests
and the [UIKit checks](../bruhs-peel/README.md#reproduce-the-evidence).

```sh
cargo test --locked -p bruhs-mobile --no-default-features --features peel-reader --bin bruhs-mobile-peel
cargo test --locked -p bruhs-mobile --no-default-features --features peel-actions --bin bruhs-mobile-peel outbox
python3 scripts/peel_ios.py
```

The tests use a fake transport with the production client. The simulator
uses synthetic callbacks and a separate bundle. The UIKit probe supplies its own pairing input.

For the real system sheet, simulator Keychain and pinned TLS transport, run
`python3 scripts/peel_ios_pair.py` with Maestro on PATH. This test creates a
new iPhone simulator and a disposable loopback host with synthetic threads.
It cancels the sheet, enters a one-use link, reviews the address and pairs.
It opens a thread, checks automatic resume, then reconnects manually. Finally
it installs the shipping client over Peel and Peel over the shipping client,
checking the thread list after each install. It uses no provider or camera.
Screenshots after each installation and the full-frame pixel counts stay
in `target/peel-ios-pair-*/`. Add `--inbox` for the multi-project fixture and
the shared portion of `ios/maestro/inbox.yaml` through opening the diff.
The test leaves the system clipboard alone and resets the fixture’s default
model. Add `--actions` to compare the same conversation in both clients,
exercise the software keyboard, pin a thread, change its model, save and
send a draft to the synthetic host, follow a reply, and check the scripted
failure on a new thread. Add `--messages` to open the same message in
both clients, check that Copy is available, quote into the draft and
clear it. The test skips the actual clipboard write. Add `--pages` to
read a partial question forward and backward in both apps, including
a page break after non-ASCII text. Each step checks that the previous
page has disappeared from the accessibility tree. Use `--approval` to
inspect the same synthetic request in both apps and deny it from Peel.
Use `--question` to compare a follow-up in both clients. Peel selects
Simulator and types a note. The fixture checks both values before
removing the pending question. Use `--question-preview` to open a synthetic
project file in both clients. Use `--question-photo` to import a screenshot
from the disposable simulator into its photo library and attach it in Peel.
The host checks the JPEG and confirms the uploaded ID in the answer.
The script shuts down the fixture and deletes the simulator on exit.

Run `python3 scripts/peel_phone.py` on a Mac with Maestro and the iOS 26.5
simulator runtime to pair the default app with a Peel desktop test host.
The test uses a disposable iPhone 17 simulator, a temporary workspace,
loopback HTTPS and a synthetic agent. It changes models, sends one prompt,
approves a synthetic file read, answers a question and checks the reply
after relaunch. The desktop verifies the model, both decisions and its
private draft. Add `--rollback` to reopen the conversation in GPUI,
type an unsent phone draft and restore it in Peel. The test works
without a provider or personal account.

Run `python3 scripts/peel_phone.py --diff` to read changes from a temporary
Git repository through the Peel desktop. The simulator checks tracked
and untracked changes, exclusion of an ignored file, and draft isolation.

Run `python3 scripts/peel_phone.py --terminal` to pair with a separate
desktop fixture, view its simulated terminal and send text, Enter and
Interrupt. The fixture records events in memory and never starts a shell.

Run `python3 scripts/peel_ios_pair.py --tasks` to exercise the owner and
guest workflows on a disposable simulator. The fixture accepts an approval
decision and interrupts the response. The check switches to GPUI and back,
reviews the remaining request, creates a synthetic task and checks that a
guest proposal leaves the owner’s task data intact.

Use `python3 scripts/peel_ios_pair.py --links --review` for ordinary launch,
cold and warm pairing links, the renderer switch, read-only terminal output
and a simulated pull request checkout. The host never clones a repository.

Run `python3 scripts/peel_ios_pair.py --links --console` to check input
against a loopback fixture. It accepts a fixed text value, Enter and an
interrupt in a replacement session. It never starts a shell. The flow
also cancels a local removal, revokes access and checks both the phone
after relaunch and the computer’s device record.

Run `python3 scripts/peel_ios_pair.py --relay` to test secure entry,
confirmation, rollback and removal on a disposable phone using a
synthetic profile. This check does not contact a relay.

For a first-launch comparison, run `python3 scripts/peel_ios_visual.py`
on an Apple silicon Mac with Xcode, the iOS simulator target and Pillow.
The script checks the embedded simulator Keychain entitlements, launches
the shipping app on a new device, then installs the reader over it with the
same bundle identifier. Each app switches from light to dark while open.
The script repeats this on a tablet. It never opens an
existing device or selects a computer. Both devices are deleted on exit.
Full-screen PNGs and a pixel comparison remain under `target/peel-ios-launch-*`.
Add `--check-controls` to run the separate synthetic UIKit probe on each
device after the comparison. Use `--require-match` only to diagnose exact
pixel differences. Check behavior, focus, accessible controls, design tokens
and performance before accepting a change.
