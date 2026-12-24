# Bruhs on Peel

The standalone desktop example starts with 512 synthetic threads. It keeps drafts
in memory. It never discovers workspace files, reads credentials or contacts
providers. The two client executables use Peel by default. Both accept
`--features gpui` to run the previous UI.

The desktop client reads saved presets and selected custom theme colors
at launch. Each window resolves the surface, text and accent ramps, the
sidebar background, Settings section labels and selection, and the field,
placeholder and ring colors. On macOS the composer and ordinary inputs
use native editing with contrast checks for text, hints and the caret.
If the selected theme is invalid or lacks the active mode, the saved
preset applies.
On Mac, System uses the application appearance at startup. Other desktop
hosts use dark for System. Reopen the client to pick up changes. An
imported copy keeps its own palette. Use the GPUI fallback for theme
editing, CSS, images, other component-specific colors, manual contrast
adjustments and live system changes.

## Shared controls

Tasks and Agenda use [Bruhs controls](../bruhs-ui/src/controls.rs) for view
switches, buttons and empty states. Use `appearance::controls()` to pick up
the current window’s colors and typography. The screen supplies stable keys,
selection and actions. Peel handles keyboard navigation and native focus.
The optional GPUI controls use the same sizing tokens.

## Run the trial

On desktop, run `cargo run -p bruhs-peel`. Search for `101: café` and press Return.
Type a Markdown list item in the editor and press Return again. Clear the filter,
switch threads, then return to check the draft. Resize the window below 680 points
to switch to one pane. Use Threads to return from the detail screen.
New thread clears the search and starts a fresh in-memory draft. Previous
drafts are still available by selecting the original thread.
Moving from the first thread to the last with a shortcut keeps the sidebar
at its current scroll position. If search hides the open thread, no result
is highlighted until you navigate. Return opens the first match by default.
If the search finds nothing, the sidebar shows “No threads match.” below
the search field. Return leaves the current thread open. Escape clears
the query and restores the list.

Use Command on macOS or Control on Linux and Windows. Hold that modifier
and press B to toggle the sidebar, 1–9 to open a visible row, or Shift
and a bracket to move between threads. Option or Alt with the modifier and
Up or Down also moves between threads. The modifier with N, Shift-N or
Shift-O starts a draft in the current project. Saved bindings for these
actions use the shared Bruhs shortcut rules.

Use the **Chat** button at the bottom of the sidebar to switch to **Tasks**.
Choose **New task** to create a Backlog item. The empty column's
**Create task** button starts it in that column instead. Set the title,
description, priority, status and due date. Type a date or open the
calendar beside the field. Picking a day closes the calendar. Escape
returns to the form without changing the date. Return in the title submits.
Escape cancels. Search titles or descriptions. Open a task to edit its
title, description, priority, due date and status in place. Changes apply as
you edit. Closing the details keeps your edits. The editor stays open if
the new title stops matching a search. Use the checkbox in **List** to complete a task.
Choose **Board** to group work by status or **List**
to see every task, including canceled items. On desktop, use Left and Right
to cycle through a focused view switch, or Home and End to select its first
and last options. In the new task dialog, Tab moves between groups and
the arrows change the value. The board uses four columns
in a wide window and two rows of columns when space is tight. Change
a card's status through its details or drag its title to a column, including
an empty column's heading. Escape cancels a drag. Dropping on **Done** moves
just that occurrence of a repeating task.
**Overdue** and **Waiting on** use the shipping client's rules. Completing
a recurring task from its checkbox or details creates the next occurrence
with a new ID and clears its calendar links. In **Planning**, change the estimate, repeat rule,
cycle and who you’re waiting on. On smaller windows, open **Planning**
from the task details. Use **Dependencies** to add another task or
remove a link, including a link to a missing task. Switch back to **Chat**
to resume the draft.
Use **New project** to create a task project. Open its row to see its
tasks and the number still open. When the sidebar is hidden use **Projects**.
New tasks inherit the selected project. Choose a different project or
**No project** in the form or task details. Overdue and Waiting on span
all projects. Each launch starts on All tasks. These choices leave the
Chat folder filter unchanged.

Use **Choose project folder…** to link tasks to a saved or newly chosen
checkout without moving the current chat. Use **General** to clear the
folder. To delete a task, open it and choose **Delete task**. To delete
a personal project, open its row’s context menu and choose **Delete
project**. Empty projects are removed immediately. For a populated
project, the confirmation counts every task, including completed tasks.
Linked checkouts have no delete action here. The right panel’s background
tasks have a separate lifetime.

Choose **Agenda** in the same switcher to open Calendar. Pick a day in
the month or week grid, or move by a day, week or month. In Day or Week,
scroll through the hours with the wheel or drag the scrollbar on the
right. Click the track to jump to an hour. Click an empty hour for a one-hour event, or
drag up or down to choose a range in 15-minute steps. Escape cancels a
drag. Type a title and press Return to create the event. **More options**
opens the full form with your title and times. Click a timed event to open
it. Drag a local event to move it, or drag its bottom edge to change
its end time. The start snaps to the nearest quarter hour on a move.
Moving preserves duration. Resizing sets a minimum of 15 minutes.
The list below the grid also includes all-day events and tasks.
In windows narrower than 768 points, Day uses a full-height agenda.
It lists all-day events first, then timed events and due tasks.
With the task panel docked, drag a task title onto a day or week column
to schedule a focus block. The start snaps down to a 15-minute interval.
The block uses the task estimate and stays within the chosen day.
A click still opens the task.

The sidebar
month picker can browse independently. On wide windows, the right panel
lists up to eight open tasks without scheduled time blocks. On smaller
windows the panel button opens a temporary drawer. Closing the drawer
leaves your wide-window setting alone. Choose
**Find time** beside a task to reserve the first available slot in the next
30 days. Peel uses saved availability, local events and cached invitations.
The default estimate is one hour and the minimum is 15 minutes. A successful
booking saves the focus event and task link together. Opening the task title
takes you to its details. In **Planning**, adjust the start or end of the
first availability rule in half-hour steps, toggle focus protection or cycle
through every unscheduled task, including tasks beyond the first eight.
The live checkpoint and editable workspace copy remember the panel's
visibility and the choice of List or Board. Calendar starts in the current month.

**Ask agent to plan** replaces the current chat draft with an editable
request containing working hours, focus preferences, open tasks and
calendar events. Save any existing draft first. Review the included
context before sending. Opening the draft never starts a turn.

Use **Plan my day** on Calendar, in the command palette, or with
Command-Shift-Y on macOS and Control-Shift-Y on Windows and Linux.
Review up to six proposed focus blocks before choosing **Apply plan**.
The planner checks saved working hours, task dependencies, local events
and cached invitations again when applying. **Cancel** discards the
proposal. An applied plan and its **Undo** action survive reopening a
workspace copy or private checkpoint. **Keep** ends the undo offer
and leaves the events and task links in place. If someone edits a
planned event or links it to another task, Undo refuses the change.
The copy writer will not overwrite external edits. A failed save offers
**Retry** and keeps the pending changes in memory.

In **Scheduling links**, enter a title and a duration between 15 and
480 minutes. Open a link, enter an optional name, and pick a time to
add one local event. Availability, existing events, notice and buffers
determine the times shown. These links stay in the local workspace.
No invitation is sent. If saving fails, use **Retry** on the booking page.

A dot marks a day with events or due tasks. Open a due task to change its status in
Tasks. Local events accept a title, local start and end times, an all-day
option, color and notes. Cached invitations open read-only. Under
**Meetings**, create, search, edit or delete local notes. The desktop
sidebar shows up to three timed events in progress or starting through
tomorrow. Open one to edit a local event or read a synced invitation.
Searching notes leaves these events in place.

On desktop with a saved workspace, **All meetings** opens the saved
history, newest first. Select a meeting to read its summary. **Decisions**
lists decisions from the past two weeks and opens the corresponding
summary. **Follow ups** lists recent action items and opens the owner
in People. Use the arrow keys and Return to open a row. Escape closes
the summary and returns focus to the list. **Reload** reads the latest
saved records. The list does not start capture, access audio files or
display transcripts. **Notes** returns to the previous note search.

Use **New folder** to organize meeting notes. On narrow windows, open
**Folders** first. A new note starts in the selected folder. Check as
many folders as you like in the note editor and choose **Save**. Cancel
discards changes to the note and its filing. Select **Notes** to return
to all notes. Deleting a folder keeps its notes and recordings.

The live desktop stores events, notes and folders in its private
checkpoint. The workspace copy keeps its own edits and leaves the
original untouched. If Peel cannot read the folder format, chat and
notes remain available and folder editing is disabled. Selecting a
different app keeps the chat draft.

Open Settings with Command+Comma on macOS or Ctrl+Comma on other desktops.
Settings include Appearance, Keyboard shortcuts, Inbox, Archive and Diagnostics.
Click a section, then use Up, Down, Home or End to move between sections
and Return to open one. Press Command+F or Ctrl+F to search. Outside text
fields you can also press `/`. Use Up and Down to wrap through the results,
Return to open one and Escape to clear the query. In a narrow window, the
Search button expands navigation over the page. Use Back to return.

In **Settings → Keyboard shortcuts**, search by action, command ID,
key or condition. Select a command and use **Next shortcut** to cycle through
its bindings. **Record** accepts Command or Option on macOS and Ctrl or Alt
on Windows and Linux. Alt or Option alone leaves text fields, editors and
interactive documents in control of typing. You can also type a chord such as `mod+shift+g` and an optional
condition such as `composerFocus`. If several rules match, the last eligible
rule wins. **Add another** preserves the original key. **Remove** on the final
binding leaves the action unassigned. **Reset** restores a shipped binding
when one exists for that position.

A writable workspace copy stores edits in that copy. Live desktop edits use
the same shortcut rules as the GPUI fallback. If you have older Peel-only
shortcuts, they still take precedence for those commands. Your next shortcut
edit saves the combined list in the shared workspace. A draft or chat save
alone leaves the original lists intact.
Read-only sessions keep changes in memory. The editor can display rules
for commands that Peel cannot run yet. Plain keys have limited support
outside Calendar.

On macOS, **Settings → Environments → Shared keyboard shortcuts** links another
computer over HTTPS or a connected SSH environment, with a shortcut access token
issued there. An edit is saved on this computer after every linked computer that
allows editing confirms it. After a failure, **Retry** skips the ones that already
confirmed. Editing waits while a link is read-only. On Windows and Linux, linked
environment edits still require the GPUI fallback.

In the experimental desktop client, **Connect Google Calendar** opens
**Settings → Inbox**. Choose **Add account** for Google or Microsoft mail.
For Google, choose **Connect Calendar** on the account you want. Complete
sign-in in your browser. Use **Refresh** if the account list is out of
date. The Calendar server must be available to connect or sync calendars.

Choose a row with the mouse or press Return on it to see its controls.
Uncheck a calendar to hide it or pause the entire account. Other accounts
stay visible. **Disconnect mail** keeps Calendar connected, while
**Disconnect account** removes both connections and that account's cached
invitations. Review the confirmation before continuing. **Keep** cancels it.
Calendar events and visibility preferences are saved with the private
workspace. Offline fixtures cannot sign in.

Choose **Bruhs with access** under connected mail to review who may send
from that mailbox. Press Space on a bruh or click its checkbox to change
access immediately. **Close** returns to the account. If the service did
not answer, check the list before trying again. **Refresh** reads the
service's current grants. A bruh may still need a supported model and
permission level before it can use plugins.

Live provider sign-in and reconnect behavior still need verification.
Use the GPUI client for meeting capture, recordings and folders.

The settings button and Command-comma or Control-comma open the chat width
choices. The live desktop saves the width and work items in the chat checkpoint.
**Usage** reads this computer's local history on demand. Choose 7, 30 or 90 days
and sort by tokens or estimated cost. Imported workspaces and the synthetic
trial never read usage history. Other apps, workflow badges, project planning,
the full settings pages, limits and remote usage are still missing.

Choose **Archive thread** in the sidebar context menu to move a chat out
of search and the thread list. Finish running and queued prompts first.
Under **Settings → Archive**, open a thread to restore it or request
deletion. On macOS the buttons also appear directly on each row. Confirm
deletion to remove the conversation and draft. Cancel or Escape keeps
them. With more than five threads, filter by project and title. Restore
leaves the current conversation open. The trial never removes a checkout
or attachment file when deleting an archived conversation.

Command-Shift-P or Control-Shift-P pins or unpins the open thread, even
when a filter hides it. Pinning restores a settled thread or wakes a
snoozed thread. After unpinning, choose **Undo** in the sidebar within
five seconds to restore the previous position. The live client saves pins
in its private checkpoint.

Right-click a thread to pin or settle it without switching conversations.
A snoozed row also offers **Wake thread**. The keyboard menu command uses
the selected row. Command-Shift-S or Control-Shift-S settles or restores
the open thread, as does **Settle / unsettle thread** in the palette.
Settling clears the pin, rank and snooze. Undo restores those values.

Choose **Snooze** on any row and press Return for the first choice, or
select **Custom…**. Pick a calendar day and local time, enter a date as
`YYYY-MM-DDTHH:MM`, or specify a duration in minutes, hours or days.
A positive duration takes precedence. An offline workspace uses saved
project choices when present and otherwise uses environment choices.
Undo restores the old deadline. The live checkpoint keeps a snooze across
restarts. A single timer returns due threads to their shelves.
Run `cargo run -p bruhs-peel --example appkit -- --snooze-wake` on macOS
to watch a pinned conversation return without typing or clicking.

Choose **Rename** on a thread to edit its title without opening it.
You can also select a row with the keyboard and press F2, or double-click
the open thread. Return saves the trimmed title and returns focus to the
list. Moving focus away saves without moving it back. Escape cancels.
Blank or unchanged titles keep their old value. The title editor appears
on the card in AppKit and below the list on GTK and Win32.

A new thread takes its title from the first prompt. The desktop can refine
it with the project's title model. Choose **Regenerate title** to use the
settled conversation. A fork also includes the source conversation up to
the selected reply, even before you type in the fork. A manual rename wins
over a suggestion still in progress.

Temporary failures during automatic naming get two more attempts, after
two and four seconds. Only the window that owns the desktop workspace
can resume an interrupted automatic request. It checks the current title,
first prompt and attachments before trying again. Resuming the title
request never resends the chat. Manual regeneration runs once.

Some row actions, drag operations, quota recovery and project hooks remain
outside this trial. Opening a saved copy never launches a hook.

Press Command-K or Control-K to search commands and threads. Thread search
includes collapsed conversations, message text and `bruhs://thread/…` links
even with a sidebar filter active. Use Up and Down to wrap through results,
Return to choose and Escape to return to the previous control. The palette
supports chat, Tasks, Calendar, Meetings, new meeting note, Usage, Settings, new thread, pinning, sidebar visibility, stashing a draft, model
selection and choosing an existing project offline. Other workspace commands
remain unavailable.

Select the model under the composer or press Command-Shift-M or Control-Shift-M.
Type a name, a provider or a full provider/model ID. Use Up and Down and
Return to choose, or Command or Control with 1–9 for a visible result.
Star the current model with **Favorite**. Search includes older models even
when the older section is collapsed. Command-Shift-E or Control-Shift-E
opens the available reasoning options. Changes apply immediately. **Done**
and Escape both return to the composer. Offline windows use saved metadata
and never run discovery.

In a workspace copy, open the project filter beside Search. Press Return
to choose a project or Shift-Return to toggle several without closing the
filter. This leaves the active conversation and draft in place. With a single
project selected, the sidebar's new thread button uses it. Otherwise, when
saved paths are available, choose a project or start without one. Repository
grouping, linked hosts and adding a new folder are still missing.

With the draft focused, Command-S or Control-S saves the prompt and clears
the editor. **Saved prompts** → **Save current prompt** keeps the text in
place. Open another thread and choose a saved prompt to append it on a new
line. A prompt can be inserted more than once. To remove one, choose
**Delete…** and then the prompt. Both offline modes keep these changes
in memory unless you specify a new output path.

To open a saved workspace copy, supply its path explicitly. This example uses
the same archived test file as the shipping desktop’s compatibility tests.

```sh
cargo run --locked -p bruhs-peel -- --snapshot crates/bruhs-desktop/tests/fixtures/workspace-state-2026-10-03.json
```

The reader loads the thread list, projects, pin ranks, shelf preferences and
message text. In a new or existing conversation, use the folder in the header to choose
or clear a project from
the saved recent projects and thread locations. Search by name or path,
press Return to select, or Escape to cancel. Paths are display text only.
It parses Markdown when a conversation opens. New threads and
draft edits disappear on exit. This view never modifies the source, follows paths
from it or resumes sessions. Expand activity shows saved thought text and tool details for the
current conversation. The reader respects saved tool visibility, including
Zen mode. It shows attachment names without opening files. Individual tool
cards, interactive diffs, file previews and most non-chat views are still absent. A damaged snapshot or duplicate thread ID stops the import.

### Save changes in a separate copy

Pass `--save-copy` after `--snapshot` with a **new filename**. This example
uses the historical fixture and a fresh temporary directory.

```sh
out=$(mktemp -d)
cargo run --locked -p bruhs-peel -- --snapshot crates/bruhs-desktop/tests/fixtures/workspace-state-2026-10-03.json --save-copy "$out/copy.json"
cargo run --locked -p bruhs-peel -- --snapshot "$out/copy.json"
```

The writer saves chat width, task projects, tasks and status changes, local calendar events, meeting notes, prompt additions and deletions, favorites, model choices,
new chats, side chat links, project assignments, thread titles and shelf actions, changes to the snoozed and settled sections
and changes to the sidebar project filter. Changing effort preserves unrecognized option
fields. Switching to a different model resets its options. A selection that
includes a legacy project without a path stays in memory. Imported filters
stay untouched until you explicitly replace them. Moving a chat to another project
keeps its messages and detaches its previous session and checkout. Archive
saves the current text draft, and Restore carries it back to the thread.
Ordinary unsent edits stay in memory unless you stash them. The empty
placeholder shown after archiving the last chat stays local until you assign
it a project or use it as a side chat parent. The copy contains the
full source workspace, including private data if supplied. Keep it private.
The writer refuses an existing destination and checks for concurrent changes
before every replacement. On a busy lock, close the other writer and retry.
If the contents changed externally, retry cannot overwrite them. Copy out
any pending text before closing. Context chip records survive insertion,
editing outside their labels and saving. The native editor shows plain labels.

## Project boards

Open a project chat and choose **Apps → Whiteboard**. Pick an existing board
or create one. Drag to draw, use **Tab** to cycle through shapes, and open
**Commands** with **⌘K** on macOS or **Ctrl+K** on Windows and Linux
to rename, edit text, align, group or export.
Use **Fit** to bring the board into view. The canvas uses the board's own
colors. The surrounding controls use the current Bruhs theme.

Peel edits the same local board files as GPUI. A second writer opens
read-only. Choose **Save a copy** for a private editable board with agent
sharing off. After an error, use **Retry save** or **Save a copy**.
Wait for **Saved** before closing. Importing a file requires confirmation.
Choose a new destination for portable JSON, SVG, PNG and Mermaid exports.
PNG uses the bundled font and has a size limit. Use SVG for larger boards.

Use **Link selection** to attach a project file and line range, HTTPS pull
request, thread, task, meeting, person or document. Select the shape again
to open its links. **Check source drift** compares the board's recorded
fingerprints with local project files. It leaves the drawing intact.

Run the synthetic drawing, keyboard and focus checks with
`python3 scripts/peel_appkit.py --boards` on macOS, `scripts/peel_linux.sh`
on Linux or `cargo run --locked -p bruhs-peel --example windows -- --boards`
on Windows. Check native file panels, clipboard and assistive technology on
each system before relying on the new host.

## Desktop chat

[Intentional differences from GPUI on a Mac](docs/mac-visual-differences.md) lists
where the two chats look different on purpose, and how to compare them.

Run `cargo run --locked -p bruhs-desktop` for Peel or add `--features gpui`
to return to the previous workspace. On a normal launch with no arguments,
Peel uses the saved model of any runtime when available. If there is no
general checkpoint for that provider, it copies local conversation text,
titles, selection, pins and archive membership. Replies begin new sessions.
Imported text stays out of automatic retry and side-chat context. Files,
tool details, provider sessions, project associations and pending work stay
in the original workspace. Changes to the copy do not sync back. Explicit
launch options skip the first-run copy. Use the GPUI fallback for creating
phone threads outside shared projects and for browser profile management.
Peel can [share live project chats](../bruhs-mobile/README.md#read-project-chats-on-the-same-network)
on the same network or use [Remote](../bruhs-mobile/README.md#connect-away-from-home)
on a provisioned computer. Each mode has separate keys and devices.
Pairing is read-only by default. Choose **Inactivity** before creating a link
to set the renewal period for the new device. Choose **Pair with
prompts…** and review **Allow prompts** to let a new device send or queue
messages and change models in idle project chats. A prompt can start an
agent on this computer. To let a new device view tool inputs and approve
or deny requests, choose **Pair with approvals…**. Select **Add prompts
and questions** to grant both kinds of access and answer questions.
Existing pairings keep their original permissions.

Choose **Pair with diffs…** to let a new phone read project chats and
view Git changes. **Allow diffs** shares the entire Git working tree for
each eligible chat, even if the project is a subfolder. Untracked files
can contain secrets. This grant excludes prompts, approvals and terminal
access. A changed revision requires a fresh first page.

Choose **Pair with terminal…** to share the active terminal and project
chats. Review the sensitive output warning, then choose **Allow viewing**.
**Add terminal input** permits commands on this computer after you choose
**Allow input**. Access follows the active tab, even with the drawer hidden.
Revoke a pairing in Sharing & access when you finish.

**Settings → About** shows the build version, links to resources and
**Open source licenses**. Type part of a component name, version, bundle
or license. Use the arrow keys and Return to read a notice. Escape returns
to the same row, then clears a filter and returns to About. Reading
notices works offline. Opening a website uses the system browser.
Use the GPUI fallback for the welcome page and application update controls.

In a normal desktop launch, open the app picker and choose **Knowledge**
or **People** to browse the saved workspace. Search the text of documents
or sources, or look up a person by name or alias. Use **Refresh** to load
changes saved by the GPUI desktop. **Chat** returns to the active draft.
Explicit project launches omit the saved library.

In **Life**, choose **Finance** or **Health**, then choose an entry type.
Return advances through single-line fields and saves from the last field.
Use **CSV import** to paste local transaction rows and review the saved
transactions under **Transactions**. Select a record to see its available
actions. Habit days use UTC. **Providers** lists capabilities and privacy
notes without signing in or connecting to a provider.

**Privacy** controls Finance and Health separately. Sharing exact amounts
requires Finance access and resets when access changes. **Ask agent**
appends a draft using all enabled sections. Review the draft before sending.
Revoking access does not remove text already copied into Chat.

Unsaved form entries stay in memory while you switch sections. After a
conflicting edit, refresh and review the saved data before retrying. Peel
declines to edit unsupported Life data it cannot preserve. Life uses the
saved desktop workspace and is unavailable in explicit project launches.

In **People**, select a saved person and choose **Edit details** to update
private contact information or notes. Return moves through the single-line
fields to notes. **Activity** lets you record an interaction, commitment,
reminder or note. Choose a row to edit or remove it, or use its checkbox
to complete or reopen it. **Save** commits the changes together, including
any text still in the editor. Cancel asks before discarding changes.

These edits stay in the local desktop workspace. Finish and save before
quitting. If the same field changed in another app, copy your draft before
refreshing the contact. Use GPUI to manage identity, aliases, remote
refresh and merges.

In Knowledge choose **New document**, **New source** or **Edit** on an
existing item. Save with Command-S on Mac or Control-S elsewhere. Markdown
revisions and source metadata go to the desktop workspace shared with
GPUI. Save before quitting. Cancel asks before discarding changes. If
another window changed the same record, copy your edits before closing
the form and refreshing.

- Choose **Preview** to read the rendered Markdown. Press Escape to
  resume editing at the selection.
- Open **Citations**, search the saved sources and use the arrow keys
  and Return to add one. Activate a cited source to remove it. Save the
  changes together, or cancel to discard them.
- Open **Links** to connect another document, task, project, meeting or
  person. Search by name, choose the record with Return, then save.
  To unlink a record, activate it in the linked list and save.
- Open **History** and press Return on an earlier revision to inspect
  the saved Markdown and references. Choose **Restore version** to make
  that revision current. The save shortcut cannot trigger a restore.

- Choose **Files** to attach private copies of local files up to 10 MB
  each. A successful selection saves immediately. Choose a saved file to
  open it in the system app. The original stays separate.
- **Ask agent** adds a reference to the current chat draft for review.
  Existing text and files stay in the draft. Nothing is sent until you
  submit it. Finish active work and dictation before using this action.
- **Delete** opens a confirmation with Cancel focused. Deleting a source
  removes its citations from current documents. Earlier versions retain
  them. Deleting a document also removes its saved attachment copies.
  A workspace backup contains metadata only and cannot recover those files.

Run `python3 scripts/peel_appkit.py --library` for a native Mac check
with synthetic records. It exercises keyboard navigation, search,
selection and returning to an unsent draft without changing the source.
A second launch edits a disposable document, checks selection and undo
across resize and preview, saves with Command-S, inspects history and
discards changes to citations and links. It cancels deletion and checks the
draft handoff, revision and backup. A separate launch opens People, edits
a contact with the keyboard, resizes the notes editor, saves, and returns
to the draft. The Meetings probe checks the saved list, summary,
owner profile and draft with keyboard navigation and verifies that
the original workspace bytes are unchanged.

The `bruhs-desktop-peel` alias opens or recovers the same chat workspace
for a general chat or an explicit project. The launch model picks the
window's checkpoint; each thread runs on the runtime of its own model.
Opening a thread or changing its model or project checks whether that
runtime is enabled, then checks its installed CLI for sign-in. **Submitting a prompt
starts a real provider turn.** Codex uses the desktop read-only default.
Claude Code uses its default permission mode. Replace the model placeholder
with one you can access.

Use `--general` to start without a project. As in the shipping desktop,
the provider runs in your **home directory** with coding plugins disabled.
This is not a sandbox. **Choose a project** selects a folder for the
conversation. **Remove project** returns it to general chat. Both changes
start a fresh provider session on your next send. A window launched with
`--project` always requires a project and keeps a separate recovery file,
even if you explicitly choose your home folder.

```sh
cargo run --locked -p bruhs-desktop --no-default-features --features peel-client \
  --bin bruhs-desktop-peel -- --general --model 'codex/<model>'
cargo run --locked -p bruhs-desktop --no-default-features --features peel-client \
  --bin bruhs-desktop-peel -- --project "$PWD" --model 'codex/<model>'
cargo run --locked -p bruhs-desktop --no-default-features --features peel-client \
  --bin bruhs-desktop-peel -- --project "$PWD" --model 'claude/<model>'
```

**Thread details → New side chat** opens a separate chat in the same
project or general workspace. The parent keeps its own draft, running
turn and session. The child gets a snapshot of the conversation at the
time you branch. That text can include tool input and output. It goes
to the provider with your prompt until the child has its own session.
The private recovery file stores the pending context as plain text.
Use **Parent** and **Side chats** to move between linked threads.
An offline snapshot can display saved links but cannot start a provider.

With enough space, Thread details sits beside the conversation. Use the
toolbar button to hide or restore it for the current thread. The live
checkpoint remembers the choice. An editable workspace copy saves the
choice for threads already in that file. Narrow windows use a popover.

| Chat width | Minimum window width with sidebar | Without sidebar |
| --- | ---: | ---: |
| Comfortable (live default) | 1,608 | 1,360 |
| Wide (imported setting) | 2,024 | 1,776 |
| Full (imported setting) | Always a popover | Always a popover |

Sizes are in logical points. Peel also requires 272 points of height
for the inline card. The live client has no width preference editor yet.

In the live desktop, **Thread details → Activity → Measure resource usage**
samples the local CLI process tree on demand. It also asks the OS for
allocated checkout size on supported systems. General chat skips the
home directory. Results belong to the thread and project you measured.
The card still lacks worktree controls, handoffs, tasks and provider quotas.

**Install guide** opens the provider's instructions in your browser.
When the CLI is missing or sign-in fails, **Copy command** copies the
displayed command. You decide whether to run it in a terminal.
After installing, choose **Check again**. **Sign in** starts the CLI
login flow, which may open the browser. Switching projects or closing the
window cancels the pending check or login. Send and Retry require a ready
account. You can still edit your draft or open the model picker.
Offline windows never run account checks.

Return submits text or queues it while the thread is busy. Shift-Return
inserts a line break. An empty composer can interrupt the current response
or resume a paused queue. Open a queued message to edit it, move it earlier
or later, or remove it. Return saves the change. Save and Cancel both
restore the previous draft. If the message leaves the queue first, an
existing draft takes priority over the unfinished edit. A running turn
only consumes saved messages. Retry replaces the latest failed prompt and reply
without sending a new draft. Switching threads keeps each stream, session and
draft separate. The provider can still record its own sessions. Imported
workspaces have no access to this launcher.

Choose **Attach files** (the paperclip on macOS or **+** on GTK and
Windows) to add local files to the live desktop draft. The launcher copies
them into Bruhs attachment storage on a worker. A direct send waits for
all copies. You can remove a file or retry a failed write. A queued
follow-up uses its text and context chips and leaves files on the draft.
The next direct send can contain files alone. Check the selected files
before sending. The provider receives the names and private copy paths.

On macOS, the camera opens the system window picker. Choose a window
to add `window.png` to the draft that opened the picker. Switching threads
doesn't redirect the image. Cancelling leaves the draft unchanged.
The launcher reads the desktop's capture sound, animation and text
recognition settings when it opens. Text recognition defaults to off.
The global capture shortcut is still unavailable.

Reopening checks saved copies against the upload store. Remove and reattach
unfinished or unavailable copies. The app does not save the original
picker paths or the contents of a failed copy in the draft. Removing a
file from the draft does not delete the stored copy. The attachment list
currently shows one file at a time. The composer accepts file drops and
clipboard images.

Select an underlined file name in a sent message or a question to open it
in the side panel. Peel checks stored copies against the upload store and
project files against the trusted checkout. HTML opens as source. Switching
threads closes the attachment and discards a pending preview. The Files
panel and editor launcher use the selected thread’s checkout. Opening a
worktree file rechecks trust and the worktree’s registration in Git.

### Switch views in a streaming reply

In Peel desktop chat, choose a view as soon as the agent closes a
`bruhs-choice` fence. The first view starts selected. For example, an
agent can show a draft comparison before it finishes explaining the edits.

~~~~markdown
```bruhs-choice
Launch announcement
## Diff
− Launch Tuesday.
+ Launch Thursday.
## Original
Launch Tuesday.
## Revised
Launch Thursday.
```
~~~~

Use a top-level fence, a title of up to 80 characters and two to four
distinct `## ` labels of up to 18 characters each. Each view needs literal
text. The desktop shows controls for up to eight blocks per reply, each
up to 32 KiB. Incomplete or unsupported blocks stay readable as code.
Switching views is local. It never sends a message, executes scripts or
loads resources. The selection lasts while the conversation is in memory.
The phone companion, copied reply and export retain all views as text.
Reopening saved history selects the first view again.

### Media and HTML widgets

After a reply finishes, standalone images appear in the transcript.
On Mac, **Zoom** enlarges an image in place. Pan or pinch to inspect it,
then choose **Fit** to return to the whole picture. Both views use the
same approved bytes. Choose **Show audio**, **Show video** or **View PDF** to open a
local preview. Audio and video wait for Play. Opening a second player or
PDF closes the first. On Windows and Linux, use **Load for download**
for these files. A supplied transcript appears below its caption.

**Source** shows the address. **Preview** returns to the card. For an
external file, review the address and choose **Load external media**.
A local recording can include an external poster or captions. Review all
listed addresses before approving the card. On Mac the player accepts
one poster up to 8 MiB and up to eight WebVTT tracks of 1 MiB each.
Closing the preview or leaving the thread expires the approval. **Download** saves the approved bytes to a location you choose
even if the original has changed. The desktop host limits images to
32 MiB and other media to 50 MiB.

Malformed response blocks show the reason and the original source.
HTML appears as literal, selectable code. Published artifacts show their
title and ID even when the tool returns them without a final message.
Use **Export** to save the reply with its artifacts.

On macOS, **Open widget** runs one completed HTML block or published
artifact in the chat. The native viewer uses a private WebKit store and
an isolated frame. It permits embedded images and media and blocks
external requests and navigation. Switching threads or leaving chat
closes the viewer. Form values are saved under the same content and
reply key as the exported conversation.

**Expand** moves the same live page to a dialog. **Fullscreen** uses
the Mac window’s full screen. Closing the expanded view restores the
previous window mode. **Show source** keeps the preview running. **Reload** starts a fresh
view with the last values received from the widget. **Reset saved
values** clears them. **Save HTML** writes a standalone copy without
the values you entered. A widget can suggest text. Review it and
choose **Add to draft** or **Dismiss**. Adding text preserves your
existing draft and leaves sending to you.

Other desktop hosts retain selectable HTML and publication details.
Widget diagnostics sent back to the provider and flushing pending edits
on application quit remain open.

While a reply streams, tool activity follows the answer. When the reply
finishes, activity moves above the answer. Zen waits for completion and
shows the text after the last tool. On Mac the working indicator scrolls
with the reply and stays outside text selection, Find and copy. Other
hosts reserve space below the document for the indicator.

The live launcher reads voice preferences from the saved desktop profile
at startup. It leaves that file unchanged. Reopen Peel after changing
settings in the main desktop. **Dictation off** disables the microphone.
An unreadable profile also disables it. With no profile, the defaults
are the system input and local Whisper through the Bruhs capture service.

Check the microphone's destination before recording. A saved **Server**
or **Cloud** destination routes the recording to that service through
the capture host. Local streaming shows a read-only preview. Only
the final pass goes into your draft. With cleanup enabled, the selected
text model can receive your transcript and up to 512 characters on each
side of your selection. **Skip cleanup** keeps the original transcript.
If cleanup fails, Peel inserts the original transcript and shows a warning.

**Stop and insert** replaces the selected draft text or inserts at the
caret. Recording also ends after five minutes. **Cancel** discards the
pending result. Review the draft before sending. Dictation never submits a
chat turn.

The launcher reads desktop keyboard rules unless a recovered workspace has
its own bindings. **Start dictation** has no default shortcut. Assign one in
**Settings → Keyboard shortcuts**. With the composer
focused, use Command on macOS or Control on Windows and Linux. **Hold**
stops when you release the key or a required modifier. **Toggle** stops on
a second press. **Auto** treats a press shorter than 300 ms as a tap.
Releasing a hold while microphone access is pending cancels it. The shortcut
is window-local. Peel still lacks the voice settings editor, live settings
updates and remote environment selection.

The launcher keeps a private JSON file per launch folder and provider in
`bruhs-ai/peel` under the platform's app-data directory. It contains local
conversation text, tool inputs and outputs, drafts, saved prompts, model
settings, folder paths, queue edits and provider session IDs in plain text.
Treat this directory as private. Only one live window may own a file at a
time. The shipping desktop's state file stays separate.

Reopen with the same launch mode, folder and provider. An unfinished reply says
**Interrupted by restart**. Queued prompts stay paused until you resume or
submit a new prompt. Check pending work before resuming after an unexpected
exit. A provider could have received work after the last checkpoint.
If another checkout has moved, you can read its history and choose a valid
folder before sending. The previous session stays with its original folder.

In the desktop composer, put the caret or selection in a fenced block
and open **Code language** above the draft. If there are several blocks
and the selection is outside them, choose a block first. Search by name
or alias, move with the arrow keys and press Return to change the tag.
Escape restores the selection without changing the draft. The editor
keeps the Markdown source visible and uses one menu for the whole draft.
On macOS the tag change is a separate native undo step.

In a live desktop chat, type `@` at a word boundary or use **Cmd+P** on
macOS (**Ctrl+P** elsewhere) to append a mention. Search other chats by
title or search the current project's Git-tracked paths. A slash in a path
such as `@src/ma` lists matching directory entries, including untracked files.
Use Up and Down to choose, then Return or **Insert** to add the reference.
Escape keeps the typed text. A file reference supplies its path to the
prompt. It does not upload the file as an attachment.

Type `/` at the start of an empty draft. Keep typing
to filter, use Up and Down to select, and press Return or click a command.
Escape hides the suggestions and preserves the draft. Submitting an exact
local command still runs it locally after dismissal.

- `/help` shows the supported commands and keyboard controls.
- `/settings` opens Settings and returns focus to the composer when closed.
- `/model` opens the model picker.
- `/clear` asks before removing the current chat’s messages from Peel and
  starting fresh provider context. Finish any active reply and empty the queue
  first. The title, project, other chats and original import file stay intact.
  This does not delete provider-side records.

The launch model is the default for new conversations. The live picker
requests the selected provider’s
metadata for the current folder on a worker. If the CLI cannot list its
models, you can still enter a model ID for that provider. A disabled provider stays
unavailable. Each turn uses the conversation's model and explicit options
when it starts. A queued message picks up changes made while waiting.
Changing effort leaves an already running turn alone.

To change the current conversation’s folder, select its name in the header.
Choose a recent project or select **Browse folders** to open an existing
directory under your home folder. The picker lists non-hidden directories.
Enter a path and choose **Use folder** to select it directly. This is
unavailable during a turn or while messages are queued or being edited.
Changing folders preserves the conversation and draft. On the next send,
the launcher starts a fresh provider session with the conversation as
context. Choosing the same folder keeps the current session. Other
conversations keep their own directories and sessions.

The trial shares the shipping desktop's turn transport, cancellation and
stale-session retry. For a Claude Code tool request, review the complete JSON
in the scrollable panel above the composer. Approve sends the original
arguments. Deny refuses this request. Each choice applies once. Requests
appear in arrival order within each thread and disappear on cancellation.
For a structured Claude question, choose an option or use the number keys
outside the editors. A single choice advances after 200 ms unless you focus
the custom answer or change the page. Multiple choices wait for **Next** or
**Send answers**. Use **Back** to revise an answer or **Skip** to decline
the request. The composer keeps its own draft.

On questions with a custom answer, use **Attach files** or paste a file
or image in the answer field. Attachments stay with the question when you
go back and forth. Retry or remove a failed attachment before continuing.
Peel keeps an answer with local changes off the phone’s review screen.
A failed question delivery keeps the answers for correction while the
request is active. A failed tool decision stops the turn and pauses
queued prompts. Resuming an in-flight approval remains unavailable.

For an isolated test, run the following on macOS. The test starts its own
copy of the Workbench CLI fixture, a synthetic Claude executable and a fake
browser opener in a temporary home. The AppKit setup test uses an in-memory
account. Give `--setup` one PNG path to save the initial banner and an
optional second path for the retry state at 340 points wide. It also
checks the title at 320 points. The AppKit `--files` probe also opens a real
sheet and cancels it with an emoji selected. It then clicks the camera,
attaches a synthetic PNG and removes it without capturing your screen.
It then cancels dictation, checks a read-only preview, skips cleanup and
replaces the selected emoji with a synthetic transcript. AppKit and the GTK
and Windows `--setup-copy` checks repeat that edit using the fixture's
Command/Control–Alt–V binding with auto-repeat and release. None of the
probes opens a microphone.
The GTK `--files` probe chooses
a synthetic file and removes it. The AppKit clipboard test uses a private
pasteboard. The GTK and Windows examples' separate `--setup-copy` mode
writes to the display's clipboard. Use an isolated display for that test.
The `--permission` check uses two synthetic requests and retains the first
button to exercise a late click while the second request is visible.
The `--question` check exercises shortcuts, focus, resizing and navigation
with an isolated two-page form.

```sh
cargo test --locked -p bruhs-desktop --no-default-features --features peel-client \
  --bin bruhs-desktop-peel peel_provider_lifecycle
cargo run --locked -p bruhs-peel --example appkit -- --setup
cargo run --locked -p bruhs-peel --example appkit -- --files
scripts/check.sh -p bruhs-peel --test dictation
scripts/check.sh -p bruhs-desktop --test dictation
cargo test --locked -p bruhs-desktop --no-default-features --features peel-client \
  --bin bruhs-desktop-peel dictation
cargo test --locked -p bruhs-desktop --no-default-features --features peel-client \
  --lib capture_preferences
cargo test --locked -p bruhs-desktop --no-default-features --features peel-client \
  --lib voice_capture
scripts/check.sh -p bruhs-peel --test window_capture
cargo test --locked -p bruhs-desktop --no-default-features --features peel-client \
  --lib window_capture
scripts/check.sh -p bruhs-peel --test attachments
scripts/check.sh -p bruhs-desktop --test peel_matches_desktop_attachment_prompts
cargo run --locked -p bruhs-peel --example appkit -- --permission
cargo run --locked -p bruhs-peel --example appkit -- --question
scripts/check.sh -p bruhs-desktop --test peel_question
cargo run --locked -p bruhs-peel --example appkit -- --chat
cargo run --locked -p bruhs-peel --example appkit -- --queue
cargo run --locked -p bruhs-peel --example appkit -- --recover
scripts/check.sh -p bruhs-desktop -p bruhs-peel --test live_peel_recovery
cargo run --locked -p bruhs-peel --example appkit -- --folders
```

### Local terminal trial

In the live Peel desktop client, use **Command+J** on macOS or **Ctrl+J** on
Windows and Linux to show or hide the drawer. Opening it for the first time
starts your login shell in the active project, or at home for a general chat.
Hiding keeps the shell running. **New terminal here** uses the current tab’s
directory at launch. **New terminal** in the command palette uses the active
chat’s project. Closing a tab ends its session. Closing the window drops all
of its sessions. Offline snapshots and mobile clients have no shell launcher.

Scroll with the wheel or Shift+Page Up and Shift+Page Down. Typing returns
to the live end. A full-screen terminal program can request cursor keys for
wheel events. The trial uses native text selection over the visible grid.
Mouse reporting, IME input, matching imported terminal themes and exact
grid metrics still need work. Keep the shipping client for daily use.

The Unix integration test runs a local shell under a temporary home and
checks startup, resize, background output, scrollback and teardown. The
native examples use an echo fixture and never launch your shell.

```sh
cargo test --locked -p bruhs-desktop --no-default-features --features peel-client \
  --bin bruhs-desktop-peel peel_terminal_drawer
scripts/check.sh -p bruhs-desktop --test terminal_view
cargo run --locked -p bruhs-peel --example appkit -- --terminal
cargo run --locked -p bruhs-peel --example gtk -- --terminal
cargo run --locked -p bruhs-peel --example windows -- --terminal
```

### Local project panel

Open the right panel with **Command+Option+B** on macOS or **Ctrl+Alt+B**
on Windows and Linux. Choose a tool by clicking it or pressing its letter
while the launcher has focus. The panel remembers its last tool when closed.
Drag the left edge of a docked panel to resize it. The chat keeps at least
360 points when space permits. The preferred width returns after a temporary
window shrink and is saved in live chat recovery when you release the divider.
Below 768 points the panel overlays the conversation and has no divider.

| Key | Tool | What the trial supports |
| --- | --- | --- |
| S | Terminal | Reuse the same shells in the side panel and bottom drawer. |
| D | Diff | Review changes from a reply or the Git working tree, toggle whitespace changes and refresh. |
| T | Tasks | Expand a running job, read its log, stop it or dismiss a finished job. |
| F | Files | Browse the active project and preview text or images. |
| O | Open file | Return to a file already open in this project. |

Each reply with successful file edits has a summary below the answer.
The latest reply shows two paths by default. Click the heading to fold or
expand the list. **Show more** and **Show fewer files** keep your choice
when the next reply arrives. Click **Open diff** or a path to review that
reply, even while another reply is streaming. Zen hides these summaries.

Use the scope button to choose an earlier prompt or **Uncommitted**
for current Git changes. Until you choose a scope, the panel follows the
latest reply with successful edits. The choice stays with the current
conversation and resets when switching threads. The working tree requires
a project.

Peel rebuilds historical patches from successful Write, Edit, MultiEdit and
NotebookEdit inputs saved with the reply. These show what the tools recorded,
even if the files have since changed. Shell commands and failed or pending
edits contribute no lines. The scope list shows file counts before filtering
whitespace. The selected patch shows the filtered totals.

The two number columns show the old and new line in each hunk. You can
select and copy patch text without copying the numbers. The working tree
shows source lines with a count of unchanged lines between hunks. Choose
**Show raw patch** on a file's context menu to see Git headers and missing
newline markers. **Show changes** returns to the source lines. The choice
resets on refresh. It leaves review marks and the active search hit intact.
Mode-only changes and incomplete patches keep their Git output visible.

For a single visible file,
the list row serves as its header. Multiple files keep inline headings
so you can identify each file while scrolling.

Diff lines wrap by default. Use the wrap icon beside Refresh on macOS or
**Unwrap** on Linux and Windows to scroll sideways. Toggle it again to
wrap at the panel edge. The selection stays in the same patch and the
viewer does not request a new diff. On macOS, **¶** shows or hides
whitespace changes.

With focus inside a diff, press **Cmd+F** on macOS or **Ctrl+F** on
Linux and Windows to search file paths and changed or context lines.
Search follows the active file filter and skips Git headers. **Enter** and
**Shift+Enter** step through matches in both directions, opening folded
files without marking them viewed. **Escape** closes search and returns
focus to the review. A manual selection made during search takes precedence
over the one made before it opened.

Use **All**, **Code**, **Tests** or **Docs** to filter the file list and patch.
Click the file title or press **Enter** to fold or expand it without
changing the review mark. Click its checkbox or press **Space** to mark it
viewed and collapse it. Clear the mark to expand it again. The file's context menu offers both actions. **Collapse all** and
**Expand all** affect only visible files. With **All** selected the choice
also becomes the default for future patches.

Use **Open** to open the current file on disk in an installed editor.
With several visible files, **Open…** asks which file to open. You can
also use **Open in editor** on a file's context menu. The first successful
choice is saved in Peel's private checkpoint. **Open with…** on the context
menu lets you change it. Git patches pass the first hunk's new starting
line to launchers that support it. Recorded edits without a line number
open the file without jumping. Only existing files inside the active
project can open. Changing a review mark never launches an editor.

Live recovery saves the default fold and viewed marks in Peel's private
checkpoint. The marks are separate for each project and full prompt, with
a separate scope for the working tree. A changed hunk shows **Changed**
until reviewed again. Binary files and metadata-only changes need another
review after each reload. Truncated or unrecognized patches stay readable
as raw text without review controls.

Switching projects clears the file preview. HTML files open as source.
The trial still lacks image previews, pull requests, database and API tools. The diff viewer still needs split view. The inline summaries use
clickable text. Their appearance and keyboard and screen reader support
still need comparison with the desktop cards. The tests use temporary
data, a recording editor or a simulated launcher and no provider requests.

### Preview a web page

Choose **Preview** from the right panel, press **P** in its launcher or
use **Cmd+Shift+J** on macOS and **Ctrl+Shift+J** on Windows or Linux.
The command palette offers **Toggle preview** and **Open a local server…**.
The second command opens a selected listener in the external browser.
Enter a port such as `5173`, an HTTP or HTTPS address, or choose a local
server. Discovery uses the desktop's existing listener scan. If no results
appear, type the address directly. **Refresh** repeats the scan.

On macOS, the panel embeds a WebKit page. Closing the panel or changing
tabs keeps its current page alive. **Reload** refreshes that page. **Clear**
or closing the Preview tab discards the live page. On Windows and Linux,
choose **Open in browser** after entering an address. This button always
opens the last submitted address, even if you have started editing the field.

A Mac preview uses the saved browser profile, color scheme, viewport and
zoom from your desktop workspace. Named profiles require macOS 14 or later.
If Peel cannot verify the selected profile it leaves the page unloaded.

On Mac, use **−** and **+** to change preview zoom from 50% to 200%.
Click the percentage to reset to 100%. Click the appearance to cycle
through **System**, **Light** and **Dark**. Click **Fill** to fit the
saved viewport, or 390 × 844 if none was set. Click the dimensions to
fill the panel again. These controls keep the page open and leave your
saved settings untouched. They also apply to the next page in this window.

**Open in browser** uses the system browser's account and settings.
Edit profiles in the GPUI fallback and restart Peel to pick up changes.

The Mac check uses a temporary loopback server and a signed test window.
The GTK and Win32 probes use a recording browser service.

```sh
python3 scripts/peel_appkit.py --preview
cargo run --locked -p bruhs-peel --example windows -- --preview
scripts/peel_linux.sh
scripts/check.sh -p peel-ui -p bruhs-peel --test panel
scripts/check.sh -p bruhs-desktop --test right_panel
scripts/check.sh -p bruhs-desktop --test diff_panel
cargo test --locked -p bruhs-desktop --no-default-features --features peel-client \
  --bin bruhs-desktop-peel peel_project_panel
cargo run --locked -p bruhs-peel --example appkit -- --panel
cargo run --locked -p bruhs-peel --example appkit -- --turn-diff
```

### Check the clients without GPUI

Run each client separately. Cargo combines features when testing a workspace
that also includes the shipping clients. The architecture check inspects
normal, build and development dependencies across all target platforms.

```sh
python3 scripts/architecture.py
cargo test --locked --all-targets -p bruhs-ui --no-default-features
cargo test --locked --all-targets -p bruhs-desktop --no-default-features --features peel-client
cargo test --locked --all-targets -p bruhs-mobile --no-default-features --features peel-reader
cargo test --locked --all-targets -p bruhs-mobile --no-default-features --features peel-actions
```

These runs cover the host platform. Run the GPUI comparisons separately
with `--features gpui`. The shared UI crate tests the portable models by
default. Use `cargo test -p bruhs-ui --features gpui` to include GPUI controls.

### Live Markdown and reading position

The local AppKit checks use a synthetic provider. They assert the exact
rendered answer, tool output, focused responder and position of a selected
line of Rust across a token, tool call, result, narrower window and finish.
The follow case starts without a selection and checks the bottom after each
event. Run them in a logged-in macOS session.

```sh
cargo run --locked -p bruhs-peel --example appkit -- --reader
cargo run --locked -p bruhs-peel --example appkit -- --follow
```

Use `--reader-inline` and `--follow-inline` to start at 1,720 points wide
with the card visible and shrink to 920 during the reply. Use
`--reader-edit` and `--follow-edit` for a synthetic file edit, a second
token after the change summary appears, and a check of the native link
ranges before and after expanding the tool details. These variants check
behavior only. Set `BRUHS_REPLY_PARAGRAPHS` to 100, 1000 or 10000.

Run the GPUI debug reference separately. It starts a mouse selection in
the actual rendered code block and prints selected text, focus, follow
state and relative position after each event. This needs debug selectors.

```sh
for n in 100 1000 10000; do
  BRUHS_REPLY_PARAGRAPHS=$n cargo test --locked -p bruhs-desktop --bin bruhs-desktop --no-default-features --features gpui \
    -- --ignored --nocapture --test-threads=1 paired_reply_reader paired_reply_follow
done
```

For the matched workload, use a fresh output directory. Sample zero warms
each case. The report uses nearest-rank percentiles and keeps the range of
work counters across samples. Keep the logs alongside it.

```sh
set -e
logs=$(mktemp -d)
export BRUHS_REPLY_SAMPLES=21
# Match the optimized diagnostics. Omit these overrides for shipping settings.
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
cargo test --locked -p bruhs-desktop --bin bruhs-desktop --no-default-features --features gpui --release paired_reply_cost \
  -- --ignored --nocapture > "$logs/paired.log"
cargo build --locked --release -p bruhs-peel --example appkit
for n in 100 1000 10000; do
  export BRUHS_REPLY_PARAGRAPHS=$n
  for mode in reader follow; do
    target/release/examples/appkit --"$mode" > "$logs/$mode-$n.log"
  done
done
python3 scripts/peel_reply_report.py --matched-samples "$BRUHS_REPLY_SAMPLES" \
  "$logs"/*.log > "$logs/report.json"
```

GPUI includes the desktop chat's offscreen redraw through executor idle.
Peel Session includes the local future, model update and control placement.
The native AppKit run includes dispatch through displayIfNeeded and counts
TextKit line fragments during that interval. The AppKit-only `initial`
interval starts after generating the source and includes delivery of the
first Markdown block through display. Add `--max-tool-ms 16.67` to the
report command to check the native tool call and output p95 in both modes
at every size. This requires the initial interval in every native sample.
Deferred work may carry into a later interval. GPUI counts requests for layout of rich text segments,
including repeated requests. These counts do not measure glyph cache misses.
The parser counter covers the shared Markdown parser on the UI thread.
The timing boundaries differ, so these diagnostics cannot establish a
speedup or input-to-display latency.

On a local Apple silicon Mac, the 21-sample run after sharing frozen
answer storage recorded these completion times. The reader selected code
and scrolled up. The follow case kept the end visible without a selection.

| Paragraphs | GPUI offscreen p95 | Peel Session p95 | AppKit reader p95 | AppKit follow p95 |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 2.723 ms | 0.008 ms | 1.408 ms | 1.404 ms |
| 1,000 | 20.667 ms | 0.011 ms | 2.013 ms | 1.403 ms |
| 10,000 | 219.603 ms | 0.016 ms | 2.231 ms | 2.170 ms |

Neither path reparsed Markdown at completion. GPUI requested layout for
204, 2,004 and 20,004 unchanged segments respectively. Both AppKit modes
reported zero line fragment callbacks during completion. Only the plain
continuation avoided reparsing during text entry in Peel. A Markdown
delimiter can still invalidate the answer.

In a later native comparison, reusing style dictionaries and resolving
fallback fonts on first display reduced 10,000-paragraph reader p95 for
tool output from 20.49 and 20.04 ms to 5.33 and 5.38 ms in two runs.
First display took 68.93 and 68.30 ms p95. At 100 paragraphs reader
tool insertion rose from 3.07 and 1.99 ms to 4.49 and 4.38 ms. Production
input latency and visual parity remain open.

## Companion

Run `cargo run -p bruhs-peel --example companion` for the phone directory
with five synthetic mobile records. Open **All projects** to switch between
Recent, Active, Context and Group by project. Select **Search threads**.
Try searching for `CAFÉ approval`, opening
the result and pinning it. The directory shares the mobile client’s grouping,
search, context ordering and status precedence. Its pin changes are in memory.
Opening a thread requests a read-only snapshot on a background worker. The
transcript shares the companion’s Markdown, duration and notice rules. The
example serves synthetic messages. Going back discards late results. A snapshot
for a different thread is rejected before showing any of its messages.
Refresh requests another snapshot. If only the last streaming assistant
message grows, Peel appends its suffix without replacing the text view.
Changes to earlier messages, a shifted history window or a finished reply
replace the projection. The synthetic reader always returns the same page.
The tests supply changing pages and verify when the text buffer is reused.
When the host supplies a cursor, Earlier messages loads the preceding page
and shows its beginning. Overlapping rows keep their newer content. Refresh
preserves earlier pages. A failed earlier read can be retried in place.

The [mobile reader](../bruhs-mobile/README.md#peel-reader) connects
the same screens to the companion transport. Its offline checks use an
in-memory host and disposable simulators. On iOS, it can pair a new computer
after review. To update the UIKit images after editing the shared illustration
or icons, run `python3 scripts/peel_pairing_assets.py` with `rsvg-convert`
installed. Building the app uses the checked-in PNGs.

## Reproduce the evidence

Run these commands from the repository root.

| Command | What it checks |
| --- | --- |
| `scripts/check.sh -p bruhs-peel --test sidebar` | Archived workspace compatibility, stored reference cases, folding, draft isolation, responsive layout and structural edits |
| `scripts/check.sh -p bruhs-peel --test companion` | Working threads, filters, search, project scope, pins, empty states, message formatting and stale reads |
| `scripts/check.sh -p bruhs-peel --test pairing` | Touch targets on rotation, cancelled sheets, stale results, relay disclosure and saved computers |
| `python3 scripts/architecture.py` | GPUI dependencies in the separately resolved production tree across Cargo targets |
| `python3 scripts/peel_parity.py` | Runs the desktop native performance binary with isolated synthetic data, compares its projection to the saved reference, then replays the same actions in Peel |
| `python3 scripts/peel_visual.py --require-match` | Exact native-scale macOS diagnostics. Requires Pillow. Use the perceptual check below for visual acceptance |
| `cargo run -p bruhs-peel --example appkit -- --chrome target/peel-chrome --fullscreen` | Capture the synthetic window, resize it, toggle the sidebar and check native button positions through full screen and restore. Omit `--fullscreen` to stay windowed. |
| `cargo run -p bruhs-peel --example appkit` | Opens the native trial on macOS and exercises shortcuts, composer geometry, embedded fonts, selection, composition, Markdown, undo and draft recovery |
| `cargo run --locked --release -p bruhs-peel --example appkit -- --scroll` | Measures 256 native table steps after warmup and checks the Rust allocation count |
| `scripts/check.sh -p bruhs-desktop --test sidebar_rename` | Compares saved inactive-thread titles after Escape, blank input, Return and focus loss using the shipping workspace loader |
| `scripts/check.sh -p bruhs-desktop --test saved_prompts` | Saves from GPUI, edits the offline copy in Peel and reopens it in GPUI. Checks that stashed drafts survive, queued prompts stay paused and a delayed Peel save cannot overwrite later GPUI edits |
| `scripts/check.sh -p bruhs-desktop --test peel_matches_desktop_visible_turn_endings` | Replays stop, failure, success and empty completion in both chat views |
| `cargo run -p bruhs-peel --example appkit -- --dock` | Checks Settings, task and meeting note creation, keyboard switching, focus, emoji selection and editor identity across threads |
| `cargo run -p bruhs-peel --example appkit -- --activity` | Opens the archive, expands activity, saves and inserts a prompt with Return, then selects and clears a project |
| `cargo run -p bruhs-peel --example appkit -- --mentions` | Checks the shortcut, Escape, keyboard selection, focus and Unicode caret restoration. Append a directory to capture the picker and inserted reference in the active window. |
| `cargo run -p bruhs-peel --example appkit -- --commands target/peel-commands` | Exercises local commands, native keyboard selection and focus restoration with a synthetic chat and captures the picker, help and confirmation |
| `cargo run -p bruhs-peel --example appkit -- --save-on-quit` | Quits an isolated AppKit child after stashing two prompts and starting a chat and side chat and checks the copy after process exit |
| `cargo run -p bruhs-peel --example appkit -- --inbox` | Selects a synthetic account by keyboard, grants mailbox access, checks focus after reordering, pauses Calendar and cancels disconnection |
| `cargo run -p bruhs-peel --example appkit -- --scrollbars target/scrollbars` | Captures the sidebar thumb at rest, on hover and during drag. Checks native wheel input, filtering, selection and composer focus |
| `cargo run -p bruhs-peel --example appkit -- --stream` | Checks UTF-16 selection, scroll anchoring and following the tail while appending styled text to 10,000 paragraphs |
| `scripts/peel_linux.sh` | Checks search, folds, activation, drafts, mailbox access, permissions and questions through Xvfb and nested Weston. Requires GTK 3 development files, fontconfig, pkg-config, Xvfb, xauth, Python and Weston |
| `cargo run -p bruhs-peel --example windows` | Drives Win32 controls and checks Unicode drafts, Markdown, navigation, mailbox access, permissions, questions and window teardown |
| `python3 scripts/peel_ios_pair.py` | Pairs over pinned TLS on loopback, reads a thread, relaunches and checks the shared simulator Keychain after switching clients. Requires Maestro |
| `python3 scripts/peel_ios_pair.py --inbox` | Compares both clients with the shared multi-project fixture through opening the diff |
| `python3 scripts/peel_ios_pair.py --tablet` | Opens the same conversation on iPad, switches to an empty thread using the sidebar and returns in both clients. Saves directory, thread and empty-state screenshots and pixel differences |
| `python3 scripts/peel_ios_pair.py --pages --messages` | Checks paging in both directions, message menus and quoting in the shipping and Peel clients |
| `python3 scripts/peel_ios_pair.py --question` | Compares a follow-up question in both clients and checks the selected option and a typed answer on the synthetic host |
| `python3 scripts/peel_ios_pair.py --question-photo` | Chooses the fixture screenshot with the system picker and verifies the answer references a staged JPEG |
| `python3 scripts/peel_ios_pair.py --question-preview` | Opens the same project preview in both apps and returns to the form before answering |
| `python3 scripts/peel_ios_pair.py --approval` | Checks review text and both buttons in each client, then denies the synthetic request in Peel |
| `python3 scripts/peel_appkit.py` | Launches a temporary signed Mac app, checks the key window, opens and cancels a synthetic QR, stops hosting and checks draft focus |
| `python3 scripts/peel_appkit.py --reader` | Checks selection, reading position, focus, the working indicator, tool activity and final Markdown. Repeats while following the end. |
| `python3 scripts/peel_appkit.py --credentials` | Checks secure entry, reveal, disabled controls during submission, Tab order, accessibility grouping and scrolling to the end of long reviews in a 760 × 560 window. Uses a synthetic credential and command. |
| `cargo run -p bruhs-peel --example appkit -- --reader-choice` | Switches views with a click and Space, then checks the selection, accessibility, focus and reading position through new text, activity and completion. |
| `cargo run -p bruhs-peel --example appkit -- --widgets-fullscreen target/peel-widget` | Checks that a Mac widget survives moving in and out of fullscreen, including opening in an already-fullscreen window. |
| `python3 scripts/peel_appkit.py --media` | Checks consent, image zoom, pan and fit, Source and Preview, Find, WAV and MP4 metadata, player resizing, PDF pixels, widget isolation, saved values, source toggling, expanded view, accessibility labels, the sent file viewer, compact question controls and draft focus. All files are synthetic. |
| `python3 scripts/peel_appkit.py --branch` | Checks the branch switcher’s expanded state, paste routing and pull request suggestions in a synthetic checkout. |
| `python3 scripts/peel_appkit.py --fields target/field-pairs` | Checks a light input in a dark theme with native and drawn buttons. Captures the composer and Settings search and verifies their text, hints, caret, labels, focus, emoji selection and undo. |
| `python3 scripts/peel_appkit.py --dock [CAPTURES]` | Runs the same synthetic workspace through native and drawn buttons. Checks code language selection and undo, task modes, keyboard and draft selection, calendar scrolling and gestures, settings, archive recovery and meeting notes. Supply a directory to save composer and picker screenshots. |
| `python3 scripts/peel_appkit.py --reference target/control-pairs` | Compares native buttons, full CPU frames and drawn buttons in a Mac window. Saves six light and dark states for each path. See `report.json` for CPU frames and `drawn-report.json` for the window. Add `--require-match` to fail on differences beyond the perceptual limits. |
| `python3 scripts/peel_ios_pair.py --tasks` | Checks owner and guest task access, interrupted delivery, fallback and upgrade using a local synthetic task host |
| `python3 scripts/peel_ios_pair.py --links --review` | Tests plain and URL launches, pairing, fallback and upgrade, terminal viewing and a simulated pull request checkout |
| `python3 scripts/peel_ios_pair.py --actions` | Compares thread views, then checks the default mobile actions, keyboard, draft recovery, streaming and new-thread errors against the synthetic host |
| `python3 scripts/peel_ios_pair.py --outbox` | Suspends the loopback host and queues a reply in each client. Switches builds before reconnecting to check delivery across both upgrade and rollback |
| `python3 scripts/peel_ios.py` | Runs the sidebar, offline companion and synthetic pairing, computer selection, refresh and disconnect flows on fresh iPhone and iPad simulators, then deletes those devices |

The Mac control probe runs the same calendar controls in separate native and
drawn windows. It checks keyboard selection, focus, pointer cancellation,
resize, accessible names and actions, and rejects stale presses after remount.
Each drawn button exposes a single accessibility child. Switching one title
to Japanese exercises native fallback while adjacent buttons stay mounted.
VoiceOver and IME still need hands-on checks.

For a local experiment on macOS, run
`PEEL_RENDERER=reference cargo run -p bruhs-desktop --bin bruhs-desktop --features peel/reference-appkit`.
Only eligible styled buttons and segmented choices use the CPU path.
The default desktop build keeps native buttons.

The [mobile launch comparison](../bruhs-mobile/README.md#peel-reader)
also checks both real mobile executables on empty simulators.

The simulator harness needs Apple silicon, Xcode, the Rust simulator target and
the specified simulator runtime and devices. Use `--help` to override the IDs.
The native checks send synthetic events to real controls. The iPad checks
also inspect selection and a two-line title in the conversation sidebar.
The follow test checks the visibility of Jump to latest at 59 and 61 points
from the end and activates it before completing the reply. In the paired
reader, the fixture loads 120 earlier lines, selects an emoji and finishes
the streaming reply. The check verifies the same UTF-16 selection, text and
scroll offset within two points. A separate launch follows the end instead.
Both use local data and exercise a manual refresh.

Both comparison scripts request a copy of the **initial** workspace before
the desktop rewrites it. They verify its length and SHA-256 against the
native runner’s input record. Peel then opens that same JSON. The visual run
retains the synthetic input alongside the images.

The [saved reference](tests/fixtures/sidebar.json) covers redraw, a search hit,
a miss, clearing a search, wrapping to the previous thread and hiding and showing
the sidebar. It records the active ID, query, visibility, result count and SHA-256
of the ordered ID array serialized as compact JSON. To refresh after reviewing
an intentional behavior change, run `python3 scripts/peel_parity.py --record`
and inspect the diff. The ordinary Rust test can run without the reference binary.

## Native scrolling

The macOS scroll probe warms up both pinned and unpinned cells, then advances
the table one row at a time. It checks that the visible origin moves on every
step and the expected row is visible. It reports elapsed time through
`displayIfNeeded` and Rust allocator calls. Run in release mode for the
allocation assertion. Debug bindings perform additional checks. AppKit's own
allocations, hardware input, GPU work and presentation are outside this probe.

## Visual comparison

Run `python3 scripts/peel_visual.py` for a report without enforcing equality.
The script captures the desktop’s own GPUI scene and Peel’s own AppKit content
view. It writes both PNG sets and a JSON report under `target/peel-visual/`.
The visual build enables GPUI test support and cannot supply timing results.

For the full comparison run
`python3 scripts/peel_visual.py --general --review --composer --inline`.
Pass its capture directory to `python3 scripts/peel_perceptual.py DIRECTORY`.
Use `--ios` with a complete `peel_ios_visual.py` capture of the default
phone and tablet. This local tool also needs NumPy, SciPy and scikit-image.
It converts to sRGB and compares CIEDE2000 color distance and structural
similarity at logical point resolution. A failing 12-point square blocks
the screen even when the whole-window average passes. Coordinates in
`perceptual.json` identify the top left of the worst patch relative to
the measured region. Thresholds were calibrated on repeat captures and
deliberate defects. They still need validation with real readers. Require
behavioral, accessibility and performance evidence alongside these checks.
Use `--require-match` only to diagnose exact pixel changes.

Keep the Mac desktop available during capture. The driver allows five
seconds for its window to become key and rejects an inactive capture.
Redraw and the signed-out composer comparison start with workspace focus,
matching GPUI. Other scenarios keep the active editor and its selection.
The two planners use the same 10:15 local fixture time recorded in
`planning-ms.txt`.

`python3 scripts/peel_screens.py` compares Settings, a filled Tasks page and
Review at 1280 × 900, and Settings and Tasks again at 800 × 700. Review runs with
a 640-point and a 360-point panel. It measures 40 pairs of whole windows with the
same limits and writes `screens.json` under `target/peel-screens/`. Both apps read
the same synthetic tasks, and neither signs in. Only the GPUI window comes to the
front. While you change Peel, pass `--reuse-reference DIRECTORY` with an earlier
run to keep its GPUI images. [Mac screen differences](docs/mac-screen-differences.md)
lists what the two apps show differently.

`python3 scripts/peel_chat.py` compares the conversation in each turn state, with
every kind of opened tool card, at 1280 × 820 and 680 × 720. It writes
`chat.json` under `target/peel-chat/` with two separate sets of scores: `standard`
uses the original GPUI fixture, and `matched` gives both apps' replies the same
model name. No window comes to the front.
[Mac chat differences](docs/mac-visual-differences.md) explains the sets and what
the two apps show differently.

### How Peel's images are taken

`peel_screens.py` and `peel_chat.py` photograph the Peel window as macOS composites it,
through ScreenCaptureKit. An app may capture its own windows, so this needs no Screen
Recording permission and the window can stay behind others. It needs macOS 14.4.

- The traffic lights and the frame's top highlight are hidden for the picture. The pixels
  that the window's round corners cut off come from AppKit's in-process drawing.
- Layer animations are held at their resting value, so a pulsing status looks the same in
  every run. Focus rings show, as they do on screen.
- With `--srgb` the window itself is switched to sRGB before the scene starts, and every view
  is drawn again. A later switch leaves text drawn just before it in the display's colors.
  Views that keep what they drew for the display's space come out dithered by one level.
- Menus and tooltips that open in windows of their own are left out, as before.
- The window has to stay unchanged for a quarter of a second, so a closing menu has faded.
  The live chat states wait for two equal pictures only, because they are compared at a
  given second. A window that never settles fails the run.
- Before the pictures, the script checks that a label, a button and an editor show the same
  text with the same weight. If that fails it warns, and uses the in-process drawing for the
  whole run. `--capture window` stops instead, and `--capture drawing` asks for the older
  images. The JSON report names the method. Never compare scores across the two.

`PEEL_CAPTURE_WINDOW=1` selects this for any scene of the `appkit` example that saves its
whole window. Run it from an app bundle: plain executables share one identity in the
capture service, and two at once cut off each other's replies. Scenes that save one view, and
`peel_visual.py`, still use the drawing.

Check the capture alone after an update to macOS:

```sh
PEEL_CAPTURE_WINDOW=1 PEEL_CAPTURE_BACKGROUND=1 \
  cargo run -p bruhs-peel --example appkit -- --window-image target/window-image --srgb
```

To check the reference itself, run the full command twice on the same local
day. Then run `python3 scripts/peel_perceptual.py FIRST --repeat-reference SECOND`
with the two capture directories. This compares the 30 standard GPUI windows
and writes `reference-stability.json`. Run the normal comparison separately
for each capture to grade Peel.

Add `--review` to compare a recorded edit to `demo.rs` before and after
marking it viewed. Each fixture opens Tasks, drags the panel to 640 points
and opens the same diff. GPUI injects the recorded edit into the panel
and changes its in-memory mark. Peel delivers the edit through a synthetic
reply and uses Return in the native file list. The comparison takes the
rightmost 1,280 physical pixels of each 2x window, including the tabs.
The conversations outside the panel differ and are excluded. A capture
that shows no visible change after marking the file fails the check.
The open patch must show a number on the left of the removal and on
the right of the addition. The working-tree capture uses the same two hunks
in both clients, including a long wrapped line with an emoji. The checks
verify the edit heights and the divider between the hunks. Every pixel in
the panel stays in the comparison.

After the seven sidebar actions, both clients open Thread details. The
check requires both rows below the toolbar and an undimmed workspace.
After closing the card, both clients open Rename on the second
pinned thread and cancel it. The comparison checks that the editor appears
in the title area and leaves the timestamp and thread count visible. Both
clients then show the Snooze choices and custom form for the same thread. The GPUI fixture opens
the surfaces directly. The AppKit example asks the table for the row menu
and uses the keyboard to select Custom. Neither submits the form. These
four captures stay outside the timed workload and saved behavior fixture.
The script rejects changed behavior, missing images, blank or transparent
frames and mismatched dimensions. It counts every differing pixel and also
reports how many have an absolute channel difference above eight on a scale
of zero to 255. For the additional `srgb_over_8` count, Pillow with
LittleCMS converts tagged captures to sRGB in memory and assumes sRGB
for untagged images. The original PNGs are unchanged. The strict check
rejects even one differing raw pixel. The GPUI fixture sends a synthetic
pointer move outside its view before capture to avoid a hovered sidebar row.

On a 2x display, add `--composer` to include a live Peel draft with a
synthetic signed-out account. This opens and cancels a file sheet and uses
a synthetic window capture. The report compares the sign-in banner and
composer against the GPUI redraw. The two fixtures have different headings.
The fixed 1,472 × 350 pixel crops start at x = 792 and y = 857 (GPUI)
or 811 (Peel). The check rejects a shifted banner and keeps all eleven
full-window comparisons. The compact PNG is for manual inspection.

Add `--general` to repeat the eleven full-window comparisons with live chat
and synthetic signed-out controls. Each pass also compares the right panel
launcher, empty Tasks and the same panel after a 100-point drag. Both
clients receive local pointer events. The comparison checks the divider
position, sign-in action and composer gutters. The AppKit example measures
the sign-in labels at every whole-point chat width from 392 through 492.
These scenes use a synthetic task
registry and a shell that echoes keys without starting a process. The AppKit example seeds a private
checkpoint with the same 512 titles and ordering, then opens and cancels
the project picker before the first capture. It uses no provider executable.
The two passes exercise overlay and permanent scrollbars via process-local
AppKit preferences. The Bruhs overlay should leave the sidebar gutter at
zero under both preferences. The checks also cover the Snooze menu position.
Review both sets of images alongside the report before deciding on a switch.

Add `--inline` to capture two more full windows at 1,720 × 900 points.
The check compares the start of each title to GPUI within one point and
requires the central conversation to stay unchanged when the toolbar
button hides the card in each client.
With all three options the report includes 41 windows and one composer crop.

## Limits

These are behavior checks for the synthetic data. They cannot establish visual
parity, real keyboard or screen reader behavior, full companion navigation, live message updates,
service integration, or performance. The trial uses native controls, simplified
thread rows and a text projection of Markdown. Full cards, overlays, interactive
links, rich code and table layouts, media and live chat still need work. Keep
using the production clients for real data.
