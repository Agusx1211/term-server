# Changelog

## 0.27.0 - 2027-01-01

- **Interactive artifacts.** Compare before and after images, review a batch with notes, fill out forms and follow live charts. Open a panel next to its terminal, in a tab or from the inbox. The new `term-server panel` command publishes JSON and can wait for a single response to that exact version.
- **Inbox.** Open the tray in Workspaces or the mobile toolbar, or press Ctrl/Cmd + Shift + period. Search across terminals, handle Access requests and panel reviews, jump to questions and check running jobs. Marking finished work read leaves failures and unanswered requests in place.
- **Program status.** Scripts and tools can report progress, questions, failures and results with `term-server report` or OSC 7501. Independent subtasks share a terminal. Program messages are display text and cannot grant access or enter commands.
- **Upgrade.** Reload the browser after updating. Existing sessions stay open. Start a new terminal for program reports and the new CLI commands. Managed artifact skills follow the upgrade. No broker restart or data migration is needed.

## 0.26.1 - 2026-12-14

- **Codex image redraws.** Fixed gray checkerboards and leftover image fragments covering terminal text. Codex can move a Kitty image without sending its pixels again. Removing or replacing an image clears its old position.
- **Sidebar previews.** Hovering over a visible terminal now shows its inline images when the preview and live pane are synchronized at the bottom of the terminal.
- **Upgrade.** Reload the page after updating. Running sessions stay open. No broker restart or data migration is required. Images already missing from a restored text snapshot may need to be sent again.

## 0.26.0 - 2026-12-13

- **Inline terminal images.** View Sixel graphics, Kitty direct uploads (including Codex image previews) and iTerm2 inline images. Each pane limits image size and cache usage. Text terminals remain usable when WebAssembly is disabled.
- **Installed app recovery.** The app now fetches fresh startup files after updates, retries a missing entry bundle once, and offers a reload link if it still cannot start. A temporary network error no longer sends you back to the password screen. Blocked or full browser storage falls back to in-memory settings.
- **Mobile terminals.** Fixed blank or cropped output when a high-DPI screen reports the wrong WebGL drawing size. Returning to the app rechecks the viewport and terminal connection. A silent socket can reconnect without waiting for the old network to acknowledge the close.
- **Maintenance.** Updated browser build and test dependencies and fixed browser tab identification on plain HTTP. The browser policy allows WebAssembly for local image decoding and blob URLs for images.
- **Upgrade.** Automatic installation needs no data migration or broker restart. Reload the page and open a new terminal for graphics detection. Its `TERM_PROGRAM` is now `term-server-kitty`. Existing shells keep their environment and running sessions stay open. Old image pixels can be lost when a pane is rebuilt from a text snapshot.

## 0.25.1 - 2026-11-19

- Markdown comments appear beside the passages they refer to. Select text to start a comment, or select a highlighted passage to see its feedback. On narrow screens, comments open in a bottom sheet.
- Switch to **Read** to hide comments and return to **Review** to continue an unfinished draft. Wide screens show a table of contents, and wide tables scroll within the page.

## 0.25.0 - 2026-11-19

- Markdown files now open in a rendered preview from terminal file links, Files, and artifact tabs. Choose **Edit source** to use the existing editor.
- Select a passage and add a comment. Comments persist separately from the source and keep the quoted text and revision. Use **Copy review path** to give a terminal collaborator the stored feedback.
- Existing installations can update automatically. No broker restart or data migration is required.

## 0.24.0 - 2026-10-21

Share every terminal with controlling terminals at once.

### Added

- **Default for all terminals.** The Terminal control section of any Access panel has a **Default for all terminals** setting (Off, Read, or Read & write) that applies to every terminal without a setting of its own, including terminals opened later. Each terminal's own choice still wins; its sharing control gains a **Default** option to follow the default again. Sidebar and pane badges show inherited sharing, and their tooltips say when it comes from the default.

### Upgrade notes

- Safe for automatic installation over `0.23.0`; no broker restart is required. The default starts at Off, so nothing new is shared until you change it. Settings saved by 0.23.0 are migrated: a terminal left at Off now follows the default, and terminals you shared keep their choice.

## 0.23.0 - 2026-10-21

Any terminal can now be allowed to control the terminals you share with it, replacing the singleton Supervisor terminal.

### Changed

- **Per-terminal control access replaces the Supervisor terminal.** Each terminal's Access panel has a **Terminal control** section with two settings, both off by default: **Share with controlling terminals** (Off, Read, or Read & write) and **Control other terminals**. Any terminal can be allowed to control others, so an agent you already run (a personal assistant, an orchestrator) can watch what is running, read agent transcripts, and open new terminals to hand work off, without a special terminal or managed directory.
- **One CLI for access.** Controlling agents use `"$TERM_SERVER_EXECUTABLE" access terminals` (`list`, `screen`, `scrollback`, `transcript`, `processes`, `send`, `rename`, `create`, `kill`, `terminate`, `tabs`, `close-tab`), documented in the bundled `term-server-access` skill. Refusals exit `126`, like rejected access requests.
- **Always-visible roles and an audit trail.** Sidebar rows and pane headers show a badge for every role a terminal holds. A shared terminal's Access panel shows when it was last read and by which agent, and lists each write with a short preview of the input.

### Removed

- The singleton Supervisor terminal, its crown action, its managed directory and skill, the `term-server-supervisor` command, and `POST /api/supervisor`.

### Security

- Control requests are authorized from the caller's kernel-reported process id, which must be a live descendant of the terminal it claims, replacing the Supervisor's environment token. Hidden terminals are indistinguishable from missing ones, read-only terminals refuse every write, and terminals opened by a controlling agent never inherit control.

### Upgrade notes

- Safe for automatic installation over `0.22.0`; no broker restart is required. Nothing is shared after upgrading: every terminal, including a running former Supervisor, starts with control off and hidden. Turn on **Control other terminals** where your agent runs and share the terminals it should see. The former Supervisor's credentials are deleted on startup; its terminal keeps running as an ordinary terminal, and `term-server-supervisor` there prints how to switch. Start a new agent session after repairing **Settings → Live agent activity** so it loads the updated `term-server-access` skill.

## 0.22.0 - 2026-10-14

### Added

- **Google Antigravity CLI (`agy`).** Settings can install, repair, and remove a native Antigravity plugin that reports model invocations, commands, file edits, searches, subagent work, questions, and turn completion. Quiet commands stay Working until the turn ends; approval dialogs and questions show Needs you. Antigravity sessions also support the existing elapsed timer, completion notifications, and Closed state.
- **Antigravity broker access and skills.** The native plugin supplies `term-server-access` for terminal-scoped secrets and sudo approvals. Artifact skill management includes Antigravity's global skills directory. Run `agy` in the Supervisor terminal to use the existing scoped control CLI and project-local Supervisor skill.
- **Safe plugin management.** Antigravity installation checks both staged and installed files, re-enables disabled managed plugins on repair, and refuses to overwrite or remove another installation's plugin with the same name.

### Upgrade notes

- Safe for automatic installation over `0.21.0`, with no data migration or changes to existing approval rules. Existing terminals remain available on their original brokers. Install the Google Antigravity integration under Settings → Live agent activity, install its artifact skill under Settings → Artifact skill, and create a new terminal running `agy` to load the plugin and updated broker detection.
- Antigravity's native plugin does not grant access to other terminals. Supervisor controls remain available only inside the dedicated Supervisor terminal.

## 0.21.0 - 2026-10-05

Record a voice note from any terminal and its file path is typed straight into that terminal.

### Added

- **Voice notes.** Every terminal header has a microphone button (always visible on phones, no menu needed). Tap it to start recording; the button becomes a red timer. Tap the timer to stop: the note is uploaded to `/tmp/temp-server/files` on the host as `voice-note-YYYY-MM-DD-HH-MM-SS.<ext>` and its path is typed into the terminal it was recorded from, the same way the "Upload & paste into temp" drop zone does. The cross next to the timer discards the note without uploading anything. The microphone is released as soon as recording stops, so the browser's recording indicator goes away.
- Notes are recorded with the browser's own encoder: WebM/Opus in Chromium and Firefox, WebM or M4A in Safari depending on its version. Browsers without `MediaRecorder` (older iOS, some embedded web views) fall back to an uncompressed WAV. If the microphone is unplugged or revoked mid-note, what was recorded so far is still sent.

### Upgrade notes

- Safe for automatic installation over `0.20.0`; no data migration and no broker restart required. The button appears when the page reloads.
- Browsers only allow microphone access over HTTPS or on localhost, so a server opened over plain HTTP from another machine shows a message instead of recording. The default HTTPS setup works.

## 0.20.0 - 2026-10-01

Audio and video now open in built-in players, and media paths in the terminal are recognised however they are written: with spaces, quoted, shell-escaped, or wrapped over several rows.

### Added

- **Audio and video players.** Ctrl/Cmd+click a path to an MP3, WAV, Ogg/Opus, FLAC, M4A, AAC, MP4, WebM, MOV, M4V, MKV or Ogv file to open it in a built-in player tab with the browser's native controls. Seeking works on large files, and a tab pauses its player when you switch away. Files the browser cannot decode (AVI, WMV, and codecs it lacks) show a message with the Download button instead of a dead player.
- **Hover previews for video and audio.** Hovering a media path in the terminal shows the first frame and length of a video, or a card with the length of an audio file, next to the existing image preview.
- **Audio and video everywhere files appear.** The file explorer shows them with their own icons and opens them in the players, and the agent artifact sidebar plays them inline. They are no longer opened as text in the editor.
- **`POST /api/files/probe`.** Reports which of up to 64 paths exist, in one request, with `null` for the ones that do not (no 404s). The terminal uses it to check guessed names.

### Fixed

- **Media paths with spaces.** `/home/me/My Videos/clip one.mp4`, quoted names (`"clip one.mp4"`), and shell-escaped names (`clip\ one.mp4`) are now links, and previews work on them. A name that has to be guessed from unquoted text is only underlined once term-server finds that file on disk.
- **Media paths broken over several rows.** Paths wrapped by the terminal, and paths wrapped with real newlines by a program such as an agent's interface, are joined back together, including a break that falls inside a word, exactly on a directory boundary, or before an indented continuation row. Hovering any row of the path previews it.
- **Link positions on lines with double-width characters.** Link ranges now come from the terminal's cell buffer, so CJK text or emoji earlier on a line no longer shifts the underline.

### Upgrade notes

- Safe for automatic installation over `0.19.2`; no data migration and no broker restart required. Existing terminals keep working and pick up the new links and players when the page reloads.
- Playback uses the browser's own decoders, so what plays depends on the browser (for example, H.264 needs a browser build that includes it).

## 0.19.2 - 2026-09-27

### Fixed

- **False Codex completion notifications.** Long commands, reasoning, and subagent work no longer become completed tasks when a lifecycle hook is more than 15 seconds old. Codex lifecycle reports stay authoritative until the next event, a process change, or an explicit newer Ready/progress-end signal. Thread-title generation after completion no longer creates another completion notification.
- **Current Codex activity detection.** Recognize changing activity labels, extra detail and queued-message rows, and word-based Working/Thinking/Waiting titles. A thread-title generation spinner is no longer mistaken for the activity spinner.
- **Codex cancellation reporting.** The integration now reports Codex's `Interrupt` event so cancelling a turn with Esc clears its working state.
- **Supervisor tab closing.** Accept generated tab IDs that begin with `-` instead of interpreting them as command-line options.
- **Fullscreen Codex scrolling after resize or reload.** Preserve mouse reporting, application cursor/keypad, and bracketed-paste modes when terminal state is resized and replayed. The new Codex TUI continues receiving wheel events instead of arrow keys.

### Upgrade notes

- Safe for automatic installation over `0.19.1`; no data migration or forced broker restart required. Existing terminals remain on their original session broker. After updating, create a new term-server terminal and resume Codex there to use the notification and scrolling fixes; restarting Codex inside an old terminal does not update its broker.
- To enable cancellation reporting, repair the Codex integration in Settings, start Codex in the new terminal, and review the updated hooks in `/hooks` when prompted. Existing sessions are left running; without the new hook, cancelling a turn may leave it marked working until its next lifecycle event or exit.
- Resuming Codex in a new terminal also re-enables mouse modes lost by already-affected tabs. Keep the new fullscreen TUI; no `--no-alt-screen` workaround is needed. Active sessions are not restarted by this release.

## 0.19.1 - 2026-09-26

Claude Code and Codex tabs now take the conversation title the agent itself generated, like omp tabs already did.

### Fixed

- **Agent-native tab titles for Claude Code and Codex.** The hook integration reads Claude Code's generated title (or the name set with `/rename`) from the session transcript, and Codex's thread name from `$CODEX_HOME/session_index.jsonl`. The tab adopts it and fili leaves it alone; later renames in the agent carry over. Previously only omp forwarded its title, so Claude Code and Codex tabs fell back to fili's generated title or the program name.

### Upgrade notes

- Safe for automatic installation over `0.19.0`; no data migration and no broker restart required. Already-open Claude Code and Codex sessions pick up their title on their next hook event.


## 0.19.0 - 2026-09-18

Pi is gone. **Fili**, a built-in labelling agent, now titles your agent tabs and writes a short summary when a task finishes.

### Added

- **Fili, the built-in labelling agent.** An in-process model loop watches the terminal roster: it gives every agent tab a concise title for the current task and posts a one-sentence outcome summary when the task completes. Settings shows a live activity stream of fili's decisions.
- **Conversation journal.** Every model round — including the model's thinking blocks when the provider emits them — is appended to `<data-dir>/fili/conversations.jsonl` (owner-only permissions), for reviewing or tuning fili's behavior later.
- **Server-side label guards.** Names set by hand or by the agent itself are never overwritten; titles apply once per task; summaries must match the agent revision they were written for and are never rewritten. A plain shell tab is never labelled.

### Changed

- **Titles and summaries default to on** but stay completely idle until a model is selected: nothing leaves the machine until you pick a model on the Fili card.

### Removed

- **The Pi subprocess auto-labelling feature.** `pi` is no longer spawned for titles and summaries.

### Upgrade notes

- Safe for automatic installation over `0.18.x`. Stored Pi choices migrate on first boot: opting out of Pi (or either half of it) stays opted out in fili. Pi's saved model id is *not* migrated — pick a model on the Fili settings card once (`~/.pi/agent/models.json` providers are discovered automatically). Reload open browser tabs after updating.
- `fili/conversations.jsonl` in the data directory contains excerpts of terminal output and prompts; treat that file like terminal scrollback when sharing backups.


## 0.18.2 - 2026-09-16

Two user-facing features land: a mobile keyboard toggle and one-time agent secret delivery.

### Added

- **Mobile keyboard toggle.** A pinned Show/Hide keyboard button lets phone users open and dismiss the on-screen keyboard. Automatic terminal refocusing respects dismissal until the user taps the terminal or the button again.

- **One-time agent secret delivery.** Agents can generate and share secrets through the Access panel instead of printing them in terminal output. The new "Shared with you" section supports confirmation before a one-time reveal, copying, hiding, dismissal, and expiry. The access skill documents the new commands and their exit codes.

### Upgrade notes

- Safe for automatic installation over `0.18.1`; no data migration and no broker restart required. Reload open browser tabs after updating to load the mobile keyboard toggle and the new Access panel controls.

## 0.18.1 - 2026-09-01

Claude Code 2.1 terminals no longer read as idle while a command or subagent is still running.

### Fixed

- **Claude working detection.** Claude Code 2.1 cycles ◐ ◓ ◑ ◒ at the start of the window title while a turn is in flight instead of the braille spinner the manifest knew, and 2.1.257 moves the "esc to interrupt" hint from the spinner line's parentheses to the footer under the prompt box. Neither working signal matched, so as soon as hook events went stale (15 s into any tool call or subagent run) the always-visible prompt box won and the terminal flipped to idle, completing the task early and asking for a summary of work still in progress. The title rule now accepts the circle glyphs, the interrupt hint is matched anywhere in the bottom lines (permission dialogs still outrank it), and the live spinner line (`✢ Transmuting… (3m 4s · ↓ 12.6k tokens)`) is recognized on its own for builds that draw no hint, while the past-tense line after a turn is not. Validated against live 2.1.257 screens.

### Upgrade notes

- Manifest-only change; no data migration and no browser reload required. Safe for automatic installation over `0.18.0`.

## 0.18.0 - 2026-09-01

A reliability release from a full bug-hunting pass over the server and the browser client: 38 verified defects fixed across the terminal core, session broker, HTTP API, agent integrations, updater, and client, nearly all with a regression test.

### Fixed

- **Terminal core.** A lock-order inversion between scrollback reads and summary generation could deadlock the whole API; the exit of a shell is now taken from the child instead of pty EOF, so a background job no longer leaves a zombie "Running" terminal that cannot be deleted; a submitted line no longer walks all of `/proc` under the input lock, and process sampling runs off the runtime thread; an unterminated OSC (an `imgcat` image, a truncated title) is bounded instead of growing and being rescanned per chunk; exited terminals retire their agent status instead of showing it frozen; browser checkpoints no longer walk the whole replay ring under the output lock, and the ring charges per-chunk overhead so byte-at-a-time output cannot blow past its budget.
- **Scrollback text for Supervisor agents.** The control-free text cleaner treated UTF-8 continuation bytes as C1 controls, so any `❯` prompt, emoji, Cyrillic, or box-drawing character silently swallowed the output that followed; it also leaked the final byte of `ESC ( B` and friends. Both cleaners are UTF-8 aware, handle intermediate escapes and DCS/PM/APC strings, and scrollback pages and the summary tail now start and end on parser-safe boundaries so an escape or wide character is never split across pages.
- **Browser panes.** About eight seconds without a server (laptop wake, wifi-to-LTE hop, slow restart) permanently locked every visible pane behind a misleading "client is out of date" banner; panes now keep retrying and only show that hint when the server is reachable and authenticated. A terminal that exited while mounted no longer flips to "Recovering output" thirty seconds later. Idle panes in a throttled background tab no longer reconnect every two minutes. A slow xterm write pump at reconnect no longer duplicates output or corrupts the next checkpoint: recovery snapshots and resets through the write queue. Touch drag scrolled twice on xterm 6; the pane's own scroller is gone.
- **Editor and settings.** The text editor went blank after every Save and after an artifact was rewritten on disk; the editor host now stays mounted and reloads push content into the live view. The scrollback-lines field clamped on every keystroke, made 5000 unreachable, and rebuilt every terminal per key; it now commits on blur or Enter.
- **Client polling and requests.** The 1.5 s workspace poll gave every terminal a new identity and fired an extra heartbeat each tick; unchanged terminals keep their objects. JSON API calls have a 30 s default timeout with longer explicit budgets for agent CLIs, release checks, installs, and providers, so a server restart mid-save no longer wedges the Save button. The sidebar no longer re-parses the Pushover bell map per row per render, and the client debug recording buffer is a ring instead of an O(n) splice.
- **Session broker and Supervisor.** Every server-to-broker request is bounded (5 s control, 30 s create, 20 s input, 15 s shutdown), and confirmed input to a program that is not reading its stdin fails within 5 s instead of parking the caller forever. The Supervisor control socket backs off on transient accept errors instead of dying for the life of the process. A second server started against the same data directory is refused before it can reconfigure the running broker's shell and replay size. Draining broker generations keep their exited terminals readable and retire only once empty, dead generations are dropped with their stale sockets, and stopped broker processes are reaped instead of left as zombies.
- **Debug recording.** Clearing an active recording could panic a frame recorder and abort the process; the flag now flips under the lock and a missing buffer drops the frame. With recording off, the recorder no longer base64-encodes every output frame and serializes every control message before discarding them, and the terminal and audio proxies forward frames without copying.
- **Files and login.** Uploads could overwrite a file created while the bytes streamed; they now persist with no-clobber and pick the next free name. File search has a 200k-entry / 2 s budget and is cancelled when the request is dropped, so typing no longer stacks full-tree walks. The login limiter sweeps expired windows and caps tracked clients.
- **Agent integrations.** Installing the Hermes integration corrupted a flow-style `enabled: [...]` list and replaced the whole `config.yaml` with a stub when the file could not be read; flow lists are rewritten correctly, read errors abort, and the config is written atomically with its mode preserved. Claude Code inside tmux (no window title) is no longer reported Idle while streaming. OMP install and remove now name the failing profile and reason.
- **AI summaries and updater.** Summary prompts dropped the newest terminal lines instead of the oldest. The Pi training log is created 0600 in a 0700 directory, rotates at 64 MiB, and is written off the runtime thread. The updater compares versions and reports a channel that publishes an older release as **older** instead of offering a silent downgrade, and installed files are fsynced before the swap.

### Security

- **Served files are sandboxed.** `/api/files/raw` and `/api/files/download` responses now carry `Content-Security-Policy: sandbox` (the PDF preview keeps its framing policy), so an SVG opened top-level from the file browser cannot run script against the terminal API with the session cookie.

### Changed

- Deleting a terminal hangs up every process still attached to its pty session and kills leftovers after 2 s; a plain `exit` still leaves deliberately backgrounded jobs alone.
- Supervisor `scrollback` pages end on parser-safe boundaries and may grow by less than one read to reach one; `truncated` also flags a start that was snapped forward.

### Upgrade notes

- No data migration is required. Reload open browser pages to pick up the reconnect, editor, and keepalive fixes. The release is safe for automatic installation over `0.17.0`; session brokers from earlier generations keep their terminals and are retired once their last terminal is removed.

## 0.17.0 - 2026-08-31

Browser audio can now act as a shared virtual microphone and speaker for voice-capable tools running on the terminal host.

### Added

- **Virtual microphone and speaker.** The new desktop and mobile **Audio** panel independently routes a selected browser microphone into the host's default **Term Server Microphone** and host speaker audio back to a selected browser output. Concurrent microphone inputs are averaged, speaker audio fans out to every listening tab, each direction uses a bounded 60 ms jitter buffer, and either route can remain **Off**.
- **Broker-managed audio lifecycle.** Virtual PulseAudio or PipeWire Pulse compatibility devices are created on demand, previous host defaults are restored on clean shutdown, and stale devices and defaults are repaired after a crash. The dedicated 48 kHz mono PCM WebSocket is authenticated and origin-checked; audio is never persisted or included in debug recordings.

### Upgrade notes

- No data migration is required. Virtual audio is optional and Linux-only; it requires a PulseAudio server or PipeWire Pulse compatibility service, `pactl`, `parec`, `module-pipe-source`, and `module-pipe-sink`. Missing components keep the Audio panel off without affecting terminals.
- Reload open browser pages to load the Audio panel and worklet. The release is safe for automatic installation over `0.16.2`.

## 0.16.2 - 2026-08-31

Terminal navigation and Supervisor coordination are clearer, with pending access approvals visible from the workspace.

### Added

- **Visible access requests.** Server-side terminal metadata carries pending secret and sudo request counts, showing an amber **Needs you** pill with the count in the sidebar and pane on desktop and mobile even when the pane is unmounted.

### Changed

- **Improved terminal titles.** Automatic title generation ignores agent slash commands, sends only the initial task text to the metadata model, and normalizes compact responses into readable lowercase names.
- **Settings page cleanup.** Settings are grouped into Workspace, Notifications, Agents, and System sections, with responsive navigation and a more compact terminal card that substantially reduces page scrolling.

### Fixed

- **Raw-mode Supervisor input.** `term-server-supervisor send --key` accepts single Unicode characters in addition to named keys, allowing raw-mode TUIs to receive deliberate one-keystroke input.

### Upgrade notes

- No data migration is required. Reload open browser pages to pick up the interface changes, and start a new agent session in the Supervisor to discover the updated `--key` guidance. The release is safe for automatic installation over `0.16.1`.

## 0.16.1 - 2026-08-30

Secret execution now redacts common encoded and hashed forms, and Supervisor control uses only its scoped CLI.

### Changed

- **CLI-only Supervisor controls.** The `term-server-supervisor` CLI is now the only Supervisor control interface. The JSON-RPC server, OMP and Claude MCP configuration, Codex and Claude wrappers, and Pi tool adapter have been removed; managed environment repair deletes those legacy files while preserving the shared skill and scoped CLI.

### Security

- **Encoded secret redaction.** Secret-bearing commands replace the named raw secret and bounded Base64, Base32, hexadecimal, percent-encoded, escaped, binary, SHA-256, and SHA-512 forms with `[REDACTED: NAME]`. One streaming matcher covers standard output, standard error, and chunk boundaries; derived patterns and pending output are zeroed after use.

### Upgrade notes

- No data migration is required. Starting the upgraded server repairs the managed Supervisor environment and removes legacy MCP and provider-specific adapter files.
- Start a new agent session in the Supervisor after upgrading so it discovers the CLI-only skill environment. Existing terminal Access grants remain in memory only until their owning broker restarts. The release is safe for automatic installation over `0.16.0`.

## 0.16.0 - 2026-08-30

Secret and sudo approvals now live inside each terminal, with one browser control surface and one bundled agent interface.

### Added

- **Per-terminal Access panel.** Every terminal has a shield action that shows pending secret and sudo requests, active secret grants, use metadata, recent decisions, and an attention count. The same responsive panel works as a right-side inspector on desktop and a full-width surface on mobile.
- **Proactive secret grants.** A user can add a named secret to a terminal before an agent requests it, review its purpose and use count, and revoke it at any time. Values stay in the owning session broker's memory and are never returned by the browser API or agent protocol.
- **Integrated agent access client.** The bundled `term-server-access` skill teaches Codex, Claude, Pi, OMP, and Hermes to use `"$TERM_SERVER_EXECUTABLE" access` for request/list/run/drop secret operations and exact local sudo requests. The separate `secret-requests` and `sudo-requests` control TUIs are no longer needed inside term-server sessions.
- **Reviewed sudo execution.** The Access panel shows the immutable argument vector, working directory, purpose, requester, waiter count, and fingerprint. Approval requires the user's sudo password for that command; wrong passwords leave the request pending for another attempt.

### Security

- Secret and sudo requests are bound to the originating terminal UUID, the connecting Unix peer PID, and a live Linux `pid:start_ticks` descendant identity. Agent lifecycle telemetry cannot create or approve requests.
- Sensitive browser mutations require an authenticated same-origin request over HTTPS or the configured trusted TLS reverse proxy. Decisions include the current request hash, so a stale panel cannot approve changed work.
- Secret-bearing commands use a minimal allowlisted environment, bounded output streaming, cross-stream exact-value redaction, zeroized in-process buffers, per-terminal request/grant/execution limits, and process-group cancellation when the requester or terminal goes away.
- Sudo passwords reject line injection, are delivered only on `sudo` standard input, and are best-effort zeroed immediately after delivery. The broker requires a canonical root-owned executable that is not group- or world-writable, commits its SHA-256 and filesystem identity plus the working-directory identity to the request, and rechecks them immediately before execution.

### Upgrade notes

- No data migration is required. Secret grants are intentionally in-memory and disappear when revoked, when their terminal exits, or when the owning broker stops.
- Existing terminals attached to an older broker cannot use Access controls. Recreate those terminals, or use **Settings → Restart all session brokers** if closing every open terminal is acceptable.
- Repair or reinstall **Settings → Live agent activity**, then start a new agent session so its managed integration includes the bundled `term-server-access` skill. After upgrading, standalone `secret-access` and `sudo-access` skills can be removed.
- Secret entry and sudo approval are unavailable over `--no-https` outside E2E builds. Keep built-in HTTPS enabled or configure a trusted TLS reverse proxy with secure cookies and an allowed origin.
- Reload open browser pages to pick up the Access panel. The release is safe for automatic installation over `0.15.2`.

## 0.15.2 - 2026-08-30

Supervisor coordination now has reliable PTY delivery, a pinned workspace identity, and secure retained session history.

### Added

- **Pinned Supervisor row.** The singleton Supervisor is now rendered as a special sticky row above and outside the filesystem workspace tree, without exposing its managed data-directory path.
- **Secure retained history.** The capability-checked `term-server-supervisor` CLI can page through clean raw terminal scrollback or a detected agent's retained semantic thread in text or JSONL form. Semantic history includes messages, tool activity/results, compaction markers, and status transitions; MCP intentionally does not expose these commands.

### Fixed

- **Confirmed Supervisor delivery.** `terminal_send` now reports success only after the target PTY writer accepts and flushes the input. Exited terminals and sessions owned by older brokers that cannot acknowledge delivery return explicit failures instead of silently claiming success.

### Security

- Full scrollback and semantic transcripts share the existing server-validated Supervisor capability boundary. Regular terminals receive neither the capability nor the CLI path. Retained semantic records are size-bounded but may contain prompts, command text, tool arguments/results, and model responses.

### Upgrade notes

- No data migration is required. The server creates an owner-only session-broker control token on first start.
- Existing terminals remain attached to their older draining broker, but confirmed input delivery and retained-history commands fail explicitly for those sessions. Recreate the terminal, or use **Settings → Restart all session brokers** if closing every existing terminal is acceptable.
- Repair or reinstall managed agent integrations from Settings, then start a new agent session to capture full semantic history. Reload open pages to pick up the pinned Supervisor row. The release is safe for automatic installation over `0.15.1`.

## 0.15.1 - 2026-08-30

Term-server now has a singleton supervisor shell for coordinating other terminal sessions, plus a signed beta update channel that can be selected from Settings.

### Added

- **Singleton supervisor terminal.** A compact crown action in the workspace header creates or reopens one visibly marked supervisor shell without crowding out normal terminal controls. It remains an ordinary persistent PTY with no built-in agent or provider chooser, bounds stalled creation requests, and warns when its shell leaves the managed skill-discovery directory.
- **Scoped agent controls.** Only the supervisor environment contains the embedded skill, control CLI, and invocation-local OMP, Pi, Codex, and Claude adapters. The primitives list and read terminals, send input, create/rename/kill sessions, inspect or terminate descendant processes, and list or close browser-local terminal and resource tabs.
- **Composable behavior.** Project cleanup, agent monitoring, and similar workflows are intentionally left to the selected agent. The server adds no pane arrangement, project organizer, scheduler, or job abstraction.
- **Beta release channel.** Successful `dev` pushes now publish a signed rolling GitHub prerelease under `beta` after the same browser and packaged-release gates used by `main`. **Settings → Updates** persists a `main`/`beta` toggle, immediately refreshes update state, and leaves explicit version channels pinned.

### Security

- Supervisor calls use a private Unix socket and a random per-terminal capability whose verifier is stored owner-only. Requests, responses, browser snapshots, and generated files are bounded and symlink-hardened. This separates product roles but is not an isolation boundary against hostile processes running as the same Unix user; see `SECURITY.md`.

### Upgrade notes

- No breaking changes or manual migrations are required. The supervisor creates owner-only runtime files under the existing term-server data directory, and the selected `main`/`beta` update channel is persisted there.
- Merging a regular pull request into `dev` now publishes it immediately to the signed rolling `beta` prerelease after all release gates pass. Production installation remains tied to the `dev` → `main` release merge.
- Existing compatible terminal brokers remain attached; supervisor screen and input controls fall back to the prior broker protocol for sessions created before this release.
- Reload open pages to pick up the crown control, supervisor context warning, and beta channel toggle. The release is safe for automatic installation over `0.15.0`.

## 0.15.0 - 2026-08-19

Hermes Agent (Nous Research) sessions now show their lifecycle state in the
status pill, matching Codex, Claude, Pi, and OMP.

### Added

- **Hermes Agent status.** A running `hermes` session is recognized from its
  process tree, and its state is inferred from its window title (markers for
  blocked, working, and idle) and on-screen approval and clarification prompts,
  so the status pill shows **Needs you**, **Working**, and **Idle** and the
  terminal is flagged when Hermes is waiting for input.
- **Hermes native lifecycle integration.** **Settings → Live agent activity**
  can install a small Hermes plugin that forwards Hermes's own lifecycle events
  (working, running a command, editing files, waiting for approval, idle, and
  session end) to term-server for more immediate status and activity labels.
- **Activity kinds for Hermes tools.** Hermes's terminal, file-write, and patch
  tools map to running-a-command and editing-files activity labels.

### Upgrade notes

- No breaking changes, data migrations, or configuration changes. Screen-based
  Hermes status detection works automatically for detected sessions; the
  native lifecycle plugin is opt-in from **Settings → Live agent activity**.
  The release is safe for automatic installation over `0.14.1`.
- Reload open pages to pick up the client changes.

## 0.14.1 - 2026-08-18

Large uploads now show a live progress bar and can be cancelled.

### Added

- **Upload progress.** Drag-and-drop uploads (and the toolbar upload button)
  now run over `XMLHttpRequest`, which exposes upload progress, and each
  in-flight upload is shown in a progress card at the bottom of the screen
  with a fill bar and a percentage.
- **Cancel upload.** Each progress card has a cancel button that aborts the
  request. The server already discards the temporary file when a connection is
  aborted, so cancelling never leaves a partial file behind and is silent (no
  error toast).

### Upgrade notes

- No breaking changes, data migrations, or configuration changes. The upload
  endpoint is unchanged; only the client transport and UI are new. The release
  is safe for automatic installation over `0.14.0`.
- Reload open pages to pick up the client-side progress UI.

## 0.14.0 - 2026-08-17

Files can now be dropped straight into a terminal session instead of being
shuttled through a separate file server. Uploads are streamed into a temp
file, SHA-256 hashed as they arrive, and atomically renamed into place, so a
failed or interrupted upload never leaves a half-written file behind and a
drop never overwrites an existing file (a name collision gets a ` (N)`
suffix).

### Added

- **Drag & drop upload.** Dragging any file over the app splits the screen
  into a 2×2 quadrant guide (like copyparty) with an emoji per quadrant and a
  hover highlight. The top row uploads into the active terminal's working
  directory; the bottom row uploads into `/tmp/temp-server/files`; the left
  column also pastes the uploaded path into the terminal (shell-quoted when it
  contains metacharacters); the right column uploads without touching the
  terminal (toast only). The whole surface is covered — no dead zone.
- **Upload button.** Each terminal's toolbar (and the mobile action menu) has
  an upload button that opens a file picker and uploads the chosen files into
  that terminal's directory.
- **Upload endpoint.** `POST /api/files/upload` accepts multipart uploads with
  a generous body limit independent of the JSON request limit, auto-creates
  the destination directory, and rejects unsafe file names (path separators,
  `..`).

### Upgrade notes

- No breaking changes, data migrations, or configuration changes. The new
  upload endpoint is additive; existing file endpoints are unchanged. The
  release is safe for automatic installation over `0.13.13`.
- Reload open pages to pick up the client-side drag-and-drop UI.

## 0.13.13 - 2026-08-17

Dropped terminals now resume at their live bottom instead of reopening on old
history and waiting for the server's flow-control watchdog.

### Fixed

- Snapshot reconnects atomically retire flow-control debt for output already
  incorporated into the snapshot. Output emitted between connection attach and
  snapshot publication was previously charged against the PTY, but omitted
  from the subsequent live stream. The browser had no output sequence it could
  acknowledge to release that debt, so the PTY remained parked and the pane
  appeared stuck on recovered history.
- Snapshot creation and output publication now share one synchronization
  boundary. Observer snapshots remain excluded from client flow accounting,
  while resume-mode clients continue to acknowledge replayed output normally.
- A deterministic browser regression exercises the released failure with an
  alternate-screen terminal, two clients, backpressure, disconnect, resize,
  delayed snapshot delivery, input, and live-tail convergence.

### Upgrade notes

- No breaking changes, data migrations, configuration changes, or wire
  protocol changes. The release is safe for automatic installation over
  `0.13.12`.
- Existing terminals remain on the broker generation that created them. To
  apply this server-side fix to terminals open during the upgrade, close and
  recreate those terminals. Alternatively, **Settings > Updates > Restart all
  session brokers** closes every open terminal; terminals created afterward
  use `0.13.13`.

## 0.13.12 - 2026-08-16

Terminal snapshot recovery no longer restores the wrong screen or leaves a
pane stuck on old history after switching back to a dropped terminal.

### Fixed

- Browser checkpoints are accepted only at output positions where the
  server's canonical VT parser has completed every escape and UTF-8 sequence.
  A checkpoint could previously land between bytes of a control sequence;
  recovery then restored that partial state and replayed only the suffix. An
  alternate-screen terminal could consequently reopen in the normal buffer,
  presenting old history while its current bottom was unreachable.
- PTY reads and WebSocket output coalescing now share a 60 KiB frame boundary,
  so checkpoint sequences correspond to complete server parser publishes.
  Grid-changing resizes also invalidate prior checkpoint positions.
- A deterministic browser regression checkpoints inside an alternate-screen
  escape sequence, forces the real backlog disconnect and snapshot resync,
  then verifies screen mode, bottom content, input, parser, socket, and
  sequence invariants.

### Upgrade notes

- No breaking changes, data migrations, configuration changes, or wire
  protocol changes. The release is safe for automatic installation over
  `0.13.11`.
- Existing terminals remain on the broker generation that created them. To
  apply this server-side fix to terminals open during the upgrade, close and
  recreate those terminals. Alternatively, **Settings > Updates > Restart all
  session brokers** closes every open terminal; terminals created afterward
  use `0.13.12`.

## 0.13.11 - 2026-08-16

Focusing a tab no longer parks the terminal at a middle point of its history
while it slowly replays a snapshot. Terminal parsing is now paced by an event
loop task rather than a DOM timer, so a throttled page can no longer starve
the write pump.

### Fixed

- A pane that wasn't cached-mounted replays its full checkpoint snapshot on
  focus, and xterm paced that replay one ~12ms slice per `setTimeout(0)` tick.
  A page whose timers were throttled - a backgrounded tab, an occluded
  window, an embedded webview, or a headless session, several of which still
  report `document.visibilityState` as `"visible"` - only woke that timer a
  few times per second, so a large snapshot took close to a minute to reach
  its real bottom while the viewport followed the parse frontier (measured at
  ~50s for a ~580KB replay under a ~4-5/s timer throttle). A reload looked
  like the cure only because a freshly-loaded page isn't throttled yet.
- The write pump's zero-delay scheduling is now routed through a MessagePort
  instead of `setTimeout(0)`. Port messages are ordinary event-loop tasks, so
  they keep firing at full speed in exactly the states that throttle DOM
  timers; the same replay completes in seconds regardless of the throttle.
  Pacing on a genuinely hidden page is unchanged, and the change degrades to
  upstream behaviour if xterm's internals move.

### Upgrade notes

- No breaking changes, data migrations, or configuration changes. The release
  is safe for automatic installation over `0.13.10`.

## 0.13.10 - 2026-08-16

Sustained terminal output no longer stutters: recovery checkpoints stay off
the hot path and upload as binary.

### Changed

- Recovery checkpoints forced while output is still streaming serialize a
  1,000-line scrollback slice instead of the full 10,000-line depth. The full
  pass walked the buffer cell by cell for 100-350ms on the main thread every
  five seconds - exactly when the parser and renderer were busiest - and
  surfaced as periodic hitches, delayed input, and dropped frames (diagnosed
  from a 17-minute performance trace of a real session). The idle checkpoint
  that follows a burst restores full depth within 750ms, and a rolling
  bytes-per-line estimate seeds each serialization so oversized passes are no
  longer serialized twice.
- Checkpoint uploads travel as one JSON announcement followed by raw binary
  frames - each carrying a nine-byte kind-and-sequence header - instead of
  base64 chunks inside JSON, removing the encode cost and a third of the
  upload size. The server advertises support in its ready message and still
  accepts the legacy format from older browsers.
- The checkpoint scheduler keeps a single armed timer against a moving
  deadline instead of resetting a timeout on every parsed chunk, and xterm's
  overlay scrollbar hide timer - re-armed once per scrolled line during
  output - is throttled to roughly ten timer operations per second with the
  fade behaviour within 100ms of stock. Together these remove around 700
  timer calls per second during bursts.
- Server debug recordings store binary checkpoint chunks as checkpoint
  content; the recording proxy would otherwise have logged them as terminal
  input.

### Upgrade notes

- No breaking changes, data migrations, or configuration changes. The wire
  format is negotiated per connection: older browsers keep base64 JSON
  checkpoints against the new server, and new browsers keep the legacy format
  toward brokers from older generations, because such a broker reads
  unexpected client binary frames as terminal input. Binary uploads begin for
  terminals on new broker generations; reload open pages to pick up the
  client-side improvements.
- The release is safe for automatic installation over `0.13.9`.

## 0.13.9 - 2026-08-15

Terminal panes can no longer get stuck when their socket closes mid-recovery.

### Fixed

- The 0.13.8 parser watchdog covered a wedged xterm write pump on an open
  socket, but every close-recovery path still waited for the stream to go
  quiescent — the exact wait a wedged pump leaves hanging forever. When such a
  pane's socket closed, the close handler never ran its cleanup: no reconnect
  was scheduled and the pane froze at its current bottom while still looking
  connected (confirmed from a heap dump of a fully-updated tab: stream synced,
  nothing queued in the browser's websocket internals, terminal alive on the
  server). The quiescence wait is now bounded at 3 seconds, after which
  recovery proceeds and the follow-up resynchronization supersedes anything
  still queued.
- The keepalive watchdog additionally rebuilds the stream when it finds a
  closing or closed socket still registered after two ticks, as a backstop for
  any recovery path that misses the close event entirely.

### Upgrade notes

- No breaking changes, data migrations, or configuration changes. This is a
  client-only fix: reload open pages to pick it up. Terminals living on
  pre-0.13.8 draining brokers can still park their pty on the old unbounded
  flow-control wait; a reconnect (which this release makes reliable) clears
  the debt and resumes them, and the exposure disappears entirely once those
  terminals close or the service fully restarts.
- The release is safe for automatic installation over `0.13.8`.

## 0.13.8 - 2026-08-15

Fixes the terminal freeze behind "can't scroll to the bottom" and agents that
looked idle while working.

### Fixed

- A browser pane whose xterm parser wedged (or that a background tab throttled)
  stopped acknowledging output while its socket stayed healthy. The broker's
  flow control — one counter per pty with a 100KB high watermark and an
  unbounded wait — then parked the pty read loop: every other client saw the
  terminal frozen short of its real tail, and the agent blocked on its next
  write, which is why working agents were reported idle. Reconnecting cleared
  the debt, so each reload advanced roughly 100KB — the "I have to reload many
  times for it to get to the end" behavior. A parked read loop now writes off
  the outstanding debt after 10 seconds without acknowledgement progress; any
  acknowledgement during the pause restarts the clock, so slow-but-alive
  browsers keep full backpressure and catch up through their normal
  resynchronization path.
- The client now detects a dead xterm write pump (outstanding writes with no
  parse progress for 30 seconds on a visible pane) and rebuilds the stream with
  a full resync instead of freezing at its current bottom forever. The previous
  recovery path could never run for this failure because it waited on the same
  wedged message queue. Hidden and backgrounded panes are exempt: their parsers
  are throttled by design and their held streams preserve deep scrollback.

### Upgrade notes

- No breaking changes, data migrations, or configuration changes. The broker
  fix applies to terminals created on new broker generations; terminals created
  before the update keep their old broker (and the old behavior) until a full
  service restart. Reload open pages to pick up the client watchdog.
- The release is safe for automatic installation over `0.13.7`.

## 0.13.7 - 2026-08-13

The status bar now shows real usage percentages for Claude, Codex, and z.ai.

### Changed

- The provider status modules fetch live quota data instead of showing a generic
  "configured credential" placeholder:
  - **Claude**: subscription usage windows from `api.anthropic.com/api/oauth/usage`
    when the discovered credential is an OAuth access token (Claude Code / claude.ai
    login).
  - **Codex**: rate-limit windows, named model limits, and plan tier from
    `chatgpt.com/backend-api/wham/usage` when the credential is a ChatGPT OAuth
    token. The required account id is read from `auth.json` (`tokens.account_id`)
    or recovered from the token itself.
  - **z.ai**: token and tool quotas from `api.z.ai/api/monitor/usage/quota/limit`.
- Pills are more compact: they show a single worst-window percentage (for example
  `Claude 22%`) and turn yellow at 90% utilization. The popover lists every window
  with its reset countdown (`Weekly (Fable) — 22% used · resets in 6d 2h`), the plan
  tier, and the credential source.
- Plain API keys, which have no usage endpoint, keep the configured-only fallback
  with a clearer explanation.

### Upgrade notes

- There are no breaking changes, data migrations, or configuration changes. The
  quota fetchers run in the main server process, so they appear after a full
  service restart (not just a broker rollover) plus a page reload.
- The release is safe for automatic installation over `0.13.6`.

## 0.13.6 - 2026-08-13

Provider usage limits now appear in the status bar out of the box.

### Added

- The provider status modules in the bottom bar auto-configure when no `--status-config` is given:
  the server builds `claude`, `codex`, and `zai` modules and resolves their credentials on every
  refresh, first from the usual environment variables and then from the local agent stores
  (`~/.claude/.credentials.json`, `$CODEX_HOME/auth.json`, `~/.pi/agent/auth.json`, and
  `~/.omp/agent/auth.json`, following `PI_CONFIG_DIR` for the omp root). Expired OAuth tokens are
  skipped, providers without a credential stay hidden, and a re-login shows up on the next refresh
  without restarting the server. Each module popover names the non-secret source it used;
  credential values are never sent to the browser. An explicit status TOML still replaces
  auto-configuration, and `--no-status-auto` (`TERM_SERVER_NO_STATUS_AUTO=true`) disables
  discovery entirely.
- A "Status bar limits" card in settings with "Show limits in the status bar" (on by default) and
  "Also show on mobile" toggles, persisted in `status-settings.json` in the data directory and
  editable through the authenticated `GET`/`PATCH /api/config/status-modules` endpoint.

### Upgrade notes

- There are no breaking changes, data migrations, or configuration changes. Reload open pages
  after updating to see the status bar; the modules appear once the main server process picks up
  the update. Deployments that must not read local agent credential stores should set
  `--no-status-auto`.
- The release is safe for automatic installation over `0.13.5`.

## 0.13.5 - 2026-08-13

omp agents no longer show as idle while they are still working.

### Fixed

- An omp terminal flipped to idle mid-run: the runtime settles its status connector at each turn
  boundary, the reported completion expires shortly after, and the heuristic fallback then held
  the agent at idle because completion resets the input gate and an autonomous agent never
  produces a new human prompt. Long thinking stretches with no tool events — routine for slow
  local models — read as idle for minutes while the agent visibly worked.
- The server now reads the agent's own title glyphs: omp animates a busy spinner after its `π`
  prefix on every frame while running and shows a `>` marker at the prompt. A fresh self-reported
  working state outranks the input gate once the agent has completed a task, a spinner that stops
  animating goes idle within seconds, and a resumption records itself as a task so its eventual
  end still produces a completion notification. Startup banners before the first task still read
  as idle.

### Upgrade notes

- There are no breaking changes, data migrations, or configuration changes. The fix applies to
  session brokers started by this version; terminals on an existing broker keep the previous
  behavior until the broker is restarted from **Settings → Updates**, which closes its open
  terminals — let active work finish first.
- The release is safe for automatic installation over `0.13.4`.

## 0.13.4 - 2026-08-13

Completes the 0.13.3 scrollback work: terminals no longer strand the user above the bottom of the
buffer during live sessions, and reconnect snapshots no longer corrupt reflowed history.

### Fixed

- A scroll issued while the terminal's scrollbar range was stale was clamped and silently
  discarded, parking the viewport short of the bottom with follow-tail disengaged until the page
  was refreshed. The range now re-synchronizes when a backgrounded tab returns to the foreground
  and when a hidden pane becomes active again, explicit re-synchronizations are no longer silently
  ignored while an agent TUI holds a synchronized-output frame open, and the **Latest** button
  verifies it actually reached the bottom and retries once — which is what re-arms follow-tail
  after a clamped scroll.
- The canonical reconnect snapshot — served on the first reconnect after a grid change, or after
  enough output accumulated while no browser was attached — no longer merges soft-wrapped
  scrollback rows with their continuations when the grid is resized. The merge lost content,
  shortened the buffer, restored the cursor too high, and bled text attributes across rows; a
  refresh only healed it once a fresh browser checkpoint replaced the canonical model, which is
  why refreshing sometimes fixed the cut and sometimes did not.

### Upgrade notes

- There are no breaking changes, data migrations, or configuration changes. Reload open terminal
  pages after updating. The canonical snapshot fix applies to session brokers started by this
  version; existing brokers keep running and benefit from the client-side fixes immediately.
- The release is safe for automatic installation over `0.13.3`.

## 0.13.3 - 2026-08-13

Large terminals no longer lose or hide the bottom of their scrollback after a browser refresh or a
window resize.

### Fixed

- Shrinking a terminal's rows no longer deletes the buffer lines below a mid-screen cursor. Agent
  TUIs park their cursor above real content, so a browser refresh (which replays the snapshot at
  the pre-font-settle grid and then shrinks to the real one) or any window resize could cut a large
  scrollback short of its real bottom — and the damaged buffer was then checkpointed back to the
  server as the authoritative snapshot, making the loss permanent. Destructive shrinks now move
  those rows into scrollback instead.
- The terminal scrollbar's range is re-synchronized after renderer swaps (WebGL load or
  context-loss fallback), font settling, snapshot replays, server resizes, and cached panes
  returning to the screen. A stale range could end short of the buffer's bottom, leaving the last
  lines unreachable until new output arrived.

### Upgrade notes

- There are no breaking changes, data migrations, configuration changes, or session broker protocol
  changes. The fix is entirely in the browser client; reload open terminal pages after updating.
- Scrollback tails already lost to previously stored damaged checkpoints are not recovered, but
  affected terminals heal as soon as their application repaints or produces new output.
- The release is safe for automatic installation over `0.13.2`.

## 0.13.2 - 2026-08-11

### Fixed

- Reconnecting at the same terminal rows and columns with different pixel dimensions no longer
  discards the exact browser checkpoint. Redraw-heavy terminal interfaces now recover without
  duplicated or corrupted output after a browser window restart, while pixel-size terminal query
  responses still use the updated dimensions.

### Upgrade notes

- There are no breaking changes, data migrations, or configuration changes. Automatic updates
  preserve the running session broker; restart it from **Settings → Updates** to activate this fix.
  Restarting the broker closes its open terminals, so let active terminal work finish first.
- The release is safe for automatic installation over `0.13.1`.

## 0.13.1 - 2026-08-11

### Changed

- Terminal chat titles and summaries are now generated by sending a direct chat completion to the
  configured model instead of driving a full pi agent subprocess. Model endpoints and keys are
  discovered from the pi configuration (`~/.pi/agent/models.json`), and each completion is logged
  to the server data directory under `training/completions.jsonl` (system prompt, user message,
  raw response, and validated output) so the metadata model can later be fine-tuned.

## 0.13.0 - 2026-08-11

### Added

- Terminal panes can now be resized with the mouse or keyboard. The browser can also override its
  terminal scrollback under **Settings → Terminal behavior**, with a reset action that returns to
  the server default. This limit applies to the browser renderer and does not change the terminal
  process or server replay history.
- The repository now runs a comprehensive isolated end-to-end suite. Pull requests run two serial
  Chromium shards and a fallback-renderer gate; release builds run packaged smoke tests; scheduled
  workflows cover Chromium, Firefox, and WebKit at multiple device pixel ratios, plus a weekly
  Chromium soak.

### Changed

- Exited terminals remain available in workspace history after the process exits, up to a bounded
  retention of 32 sessions. The oldest exited sessions are evicted and their PTY, input-queue, and
  replay resources are released, while running sessions are never candidates for eviction.
- Initial workspace configuration now loads agent integration status lazily. The authenticated
  integration inspection runs when its settings are opened instead of delaying the first workspace
  render, and concurrent authentication transitions cancel stale requests before they can restore
  old terminal or integration state.

### Fixed

- Terminal output flow control now distinguishes ordinary PTY output from canonical snapshots. Large
  valid snapshots no longer trigger a false render-backlog reconnect, while stalled renderer memory
  remains bounded. Read-only observer panes can no longer acknowledge bytes on behalf of the
  controlling browser.
- Terminal reconnect and resize paths preserve split UTF-8 sequences, one-row wrapping, wrapped
  scrollback, cursor state, and terminal modes. Viewport election no longer chooses a disconnected
  or size-less client, and cached panes no longer override the size selected by visible panes.
- Terminal panes stop accepting input while disconnected, cached, or exited. Repeated pre-sync
  protocol failures stop retrying forever and tell the user to reload, while renderer load failures
  and WebGL context loss fall back to the built-in canvas renderer without losing terminal state.
- Pane layout now keeps the next appropriate pane active when a pane is closed, and its splitters
  expose pointer and keyboard controls with bounded ratios. The agent activity pill also treats a
  connector's own status report as authoritative, so an agent driving subagents no longer flips to
  "ready" while its connector still reports working.

### Security

- The server restart and session-expiry controls used by the E2E suite are compiled only with the
  `e2e` feature and require authenticated same-origin requests. They are absent from normal builds;
  no production credential or session format changes are introduced.

### Upgrade notes

- There are no breaking changes, database migrations, or manual upgrade steps. The scrollback
  override is browser-local; clear it under **Settings → Terminal behavior** to follow the server
  default again.

## 0.12.2 - 2026-08-10

### Fixed

- Terminal copy and paste shortcuts now stay with the browser after a full-screen TUI enables
  Kitty keyboard reporting. This restores `Ctrl+Shift+C/V`, `Ctrl/Shift+Insert`, and macOS
  `Cmd+C/V` while preserving native selection copy and bracketed paste behavior.
- OSC 52 clipboard requests now follow the browser that most recently sent terminal input, and
  clipboard permission or secure-context failures are shown instead of being silently ignored.

- OMP activity now accepts lifecycle events only from the interactive root session, distinguishes
  intermediate continuations from final settlement, keeps silent subagents active with heartbeats,
  and rejects reordered hook reports. Stale browser refreshes and terminal-stream callbacks can no
  longer replay an older completion state.

### Upgrade notes

- There are no breaking changes or data migrations. Use **Repair** under **Settings → Live agent
  activity** and start a new OMP session to load the corrected managed extension.

## 0.12.1 - 2026-08-10

### Fixed

- Terminal panes now use the active terminal theme background for the surrounding margin instead of
  rendering black, including when the theme changes at runtime.
- OMP installation and repair now apply the managed extension to every discovered profile, with
  per-profile state shown in **Settings → Live agent activity**.
- Desktop terminal copy and paste now use xterm's native browser clipboard events, preserving
  selections and bracketed-paste input without duplicate or permission-swallowed shortcuts.

## 0.12.0 - 2026-08-10

### Changed

- The bundled OMP integration now tracks subagent lifecycle events, keeping the parent session
  active until its subagents complete, fail, or abort. Duplicate and out-of-order lifecycle events
  stay inert, and the existing process and output inference remains available as a fallback.

### Added

- An optional provider-neutral status line can be enabled with `--status-config` or
  `TERM_SERVER_STATUS_CONFIG`. Version-1 TOML modules retain their configured order and expose
  authenticated `GET /api/status-modules` data for Codex/OpenAI, Anthropic/Claude, and Z.ai
  providers. Normal credentials report configured state, while explicitly opted-in OpenAI and
  Anthropic admin modules can show documented rate limits.

### Security

- Status credentials are read only from allowlisted term-server startup environment variables.
  They are never accepted from the browser, stored in the TOML file, serialized in the status API,
  or written to logs. The authenticated, no-store endpoint returns only bounded provider-neutral
  values and fixed sanitized errors; normal credentials are not used for model calls or quota
  discovery.

### Upgrade notes

- There are no breaking changes or data migrations. Status modules remain disabled unless configured.
  Existing OMP installations that report the managed package as out of date should use **Repair**
  in **Settings → Live agent activity** to install subagent tracking; process and output inference
  continues while the package is unavailable.

## 0.11.0 - 2026-08-09

### Changed

- The number of off-screen terminal renderers kept alive can now be set per browser under
  **Settings → Terminal behavior**. Clearing the override follows the server default again, while
  setting it to zero keeps only visible panes mounted.

### Fixed

- Snapshot recovery now prefers a bounded checkpoint produced by xterm.js's official serialize
  addon, followed by the exact retained PTY bytes that arrived after it. This removes the parser
  mismatch between the browser and the Rust fallback model from normal reconnects, including
  alternate-screen TUIs, while keeping the canonical snapshot as a cold-start fallback.
- Resume tokens now include a terminal-grid epoch. A reconnect that missed a resize can no longer
  append bytes to a buffer laid out at the old dimensions; the broker detects the stale epoch and
  sends a fresh snapshot instead.
- The browser terminal stack now matches code-server's pinned xterm.js builds and settings. Kitty
  keyboard reporting (including mobile modifier input), erase-to-scrollback behavior, overlapping
  glyph rescaling, a bundled Nerd Font symbols fallback, and OSC 52 clipboard reads and writes now
  work consistently in full-screen TUIs.
- Kitty keyboard flags and stacks, mutually exclusive SGR mouse encodings, and common terminal-mode
  queries now survive or accurately reflect broker recovery. The broker also answers Kitty keyboard
  and terminal-version queries while no renderer is attached, without replaying a half-finished
  synchronized-output frame that could leave a reconnected TUI frozen.

## 0.10.1 - 2026-08-07

### Changed

- Switching to another terminal and back no longer rebuilds the pane. A renderer that leaves the
  screen but stays mounted now holds its connection open and keeps parsing, so returning to it finds
  the buffer exactly as it was left. It gives up only its say in the negotiated terminal size while
  it is off screen — a pane nobody is reading must not hold the size down for the panes that are —
  and takes that back when it returns. Previously a cached pane closed its socket at once and had to
  resynchronize on the way back; whenever it could not resume, the terminal was reset and up to
  200,000 locally rendered lines were replaced with the much shallower server-side snapshot.

  A terminal keeps the broker generation that created it, so terminals started before this release
  keep closing and resynchronizing their cached panes until they are closed and reopened. The
  browser detects this from the `ready` message and does not send a message an older broker would
  reject.

- Reconnects that do still happen keep far more history. The per-terminal replay budget is now split
  evenly between the sequenced ring and the canonical model instead of giving the ring a quarter:
  resuming from the ring preserves a pane's own scrollback, while the snapshot it otherwise falls
  back to is two orders of magnitude shallower, so the ring is worth at least as much as the state
  behind it.

- The canonical model is charged the width the terminal actually has. Rows were previously billed
  against the width rounded up to a power of two and capped at 500 columns, so a 260-column terminal
  paid for 500 and kept roughly half the history its own memory allowed.

- `--replay-mb` now defaults to 64 (was 16) and `--cached-terminals` to 16 (was 6). Both are ceilings
  that grow with the output a terminal actually produces, so idle sessions are unaffected.

### Added


- Terminal output is now flow-controlled, following VS Code's terminal design. A browser
  acknowledges bytes once xterm.js has parsed them, and while a terminal has produced more
  unacknowledged output than the high watermark the server stops draining its PTY, so the program
  writing to it blocks instead. Previously nothing slowed the producer: a browser that fell behind
  could only give up, drop its socket, and redraw the whole screen from a fresh snapshot, which a
  busy agent TUI could trigger many times a second.

  As in VS Code the window is counted per terminal, not per browser. With several browsers on one
  terminal the quickest one decides when output resumes, so no browser can throttle a terminal for
  the others; a slower browser still recovers through the existing snapshot path. Preview panes
  attach as observers and are outside flow control, and a terminal nobody is watching is never
  paused, so unattended agents keep running.

  The terminal stream protocol is now version 3. Browsers left open from an older release are asked
  to reload rather than attached, because they would never acknowledge what they were sent. A
  terminal keeps the broker generation that created it, so terminals started before this release
  keep running without flow control until they are closed and reopened; the browser detects that
  and stays silent rather than sending acknowledgements an older broker would reject.

- Agents now have a **blocked** state. An agent waiting on an approval, a question, or a menu is
  marked **Needs you** in the sidebar and pane header for as long as it waits, distinct from working
  and idle. Previously a permission prompt left the agent looking busy, with no bell, no sidebar
  signal, and no notification for the one state that actually needs a person. Unlike a completion, a
  block is not dismissed by looking at the terminal, because the agent is still waiting no matter who
  looked.
- Blocked agents raise the same alerts as completions — in-app cards, desktop notifications, and
  Pushover — announced immediately rather than waiting for a Pi summary.
- Screen-based agent detection. For agents whose integration hooks do not cover the whole lifecycle,
  term-server now matches the visible agent UI on the live screen against a per-agent manifest of
  priority-ordered rules scoped to structural screen regions (the prompt box, the text below the last
  horizontal rule, the window title). Detection self-clears when the prompt does, which hooks alone
  cannot do reliably.
- Detection manifests can be replaced per agent at
  `~/.config/term-server/agent-detection/<agent>.toml`, so detection can be corrected for a new agent
  release without waiting for a term-server update. An invalid or oversized override is ignored with
  a warning and the bundled rules stay in use.
- `GET /api/terminals/{id}/agent/explain` reports the screen the detection rules ran against, the
  retained OSC title and progress, which rule decided the status, and how every rule evaluated.

### Changed

- Codex's `Action Required` window title is now read as blocked. It was previously treated as idle.
- The sidebar and pane header agent badges share one presentation helper instead of duplicating the
  label and icon logic.

### Credits

- The detection manifest format and the bundled Claude Code, Codex, and Pi rule sets are ported from
  [herdr](https://github.com/herdrdev/herdr) under the Apache License 2.0. See `NOTICE`. The
  detection engine is an independent implementation.

## 0.9.0 - 2026-08-07

### Fixed

- Terminals running full-screen TUIs no longer settle into a loop of "Catching up"
  reconnects with duplicated and stale content on screen. Programs like pi and btop repaint
  their whole history in a single burst, 1.3 MB in about 70 ms in the recording this was
  diagnosed from, and three separate limits turned that burst into a loop that fed itself. A
  capture of the stuck state shows 18 reconnects and 14 full snapshot resynchronizations in
  16 seconds.
- The browser handed xterm one websocket frame at a time and waited for the parser before
  writing the next one, which caps a pane at roughly one 4 KB frame per event loop turn.
  Measured against the recorded stream, that is 1.9 MB/s where the same frames pipelined
  reach 11 MB/s and coalesced reach 20 MB/s. Frames are now written as they arrive. Control
  messages still wait for the writes ahead of them, so a reset or a resize never lands on a
  buffer that still has unparsed output queued behind it.
- The render backlog watchdog abandoned the socket at 512 KB of pending output, and the
  reconnect pulled a full snapshot that cost more than the burst it was avoiding. It also
  measured backlog age from the last moment the backlog stood empty, so a terminal that never
  goes idle could be disconnected while keeping up perfectly well. It now dates the oldest
  unparsed frame, and its bounds leave room for a full screen repaint.
- The per terminal event channel held 256 events while a repaint produces around 320, so the
  server independently resynchronized every connected client mid burst. The channel is larger,
  and a subscriber now merges whatever output is already queued into full frames before
  sending, so a burst reaches the browser as a few dozen websocket messages instead of a few
  hundred. Frames grow only while a client is behind, and shrink back to one pty read once it
  catches up.

### Known issues

- A snapshot resynchronization still replaces the browser scrollback with the server's
  canonical terminal state, which holds 1536 rows at 211 columns against the 200000 rows the
  browser is configured to keep. Resynchronizations are rare now instead of roughly one per
  second, but scrollback is still truncated when one happens.

## 0.8.3 - 2026-08-06

### Added

- Debug recording now captures the rendered terminal state alongside the byte stream: the xterm
  viewport (buffer lines, cursor, viewport offset), a PNG screenshot of the terminal canvas, the
  active renderer (WebGL loaded, context loss, device pixel ratio), and pane visibility changes.
  This localizes a rendering bug to the client model versus the paint layer. Capture only runs while
  a recording is active.
- OMP (the agent harness) is now a first-class agent integration alongside Codex, Claude Code, and
  Pi, installable from the settings panel, with native lifecycle activity reported to the dashboard.
- OMP conversations reuse the title OMP already generates from the first message, so term-server no
  longer generates its own title for OMP sessions.

### Fixed

- The client no longer throws when reading update settings before the workspace configuration
  loads (for example in development builds), because the update-check effect now tolerates a missing
  `updates` block.

## 0.8.2 - 2026-08-06

### Fixed

- Terminals no longer render duplicated or stale content after a resize followed by a
  reconnect (switching tabs, a background pane returning, or a dropped socket). A resize
  reflows the browser terminal buffer away from the server's canonical state, so the next
  reconnect now pulls a fresh snapshot instead of resuming delta output onto a stale grid.

## 0.8.1 - 2026-08-06

### Added

- On-demand debug recording: start a recording from Settings, reproduce a terminal
  rendering problem, then stop and download a single JSON trace combining the server-side
  byte stream and the browser-side view for side-by-side comparison. Recording is off by
  default and only captures while active, so it has no steady-state cost.
- Pushover notifications: configure Pushover user and application keys and a delivery scope
  (off, select, or all). In select and all modes a per-terminal bell in the sidebar (on by
  default for all, off by default for select) controls which terminals are included. When an
  agent finishes, a Pushover alert is sent with the host, agent kind, working directory, and
  terminal title.

## 0.8.0 - 2026-08-03

Terminal rendering and interaction now remain stable across resizes, reconnects, background panes,
and demanding full-screen terminal applications.

### Added

- Browser terminals use a generated Unicode 17 width table that exactly matches the server's
  canonical terminal, including combining characters and modern emoji.
- The server answers standard terminal identity, status, cursor-position, mode, and window-size
  queries even while no browser renderer is connected.
- Development servers now start with an isolated temporary data directory and session broker by
  default, protecting the production instance on the same machine.

### Changed

- Canonical reconnect state reflows complete logical lines and preserves scroll margins, origin and
  insert modes, saved cursors and attributes, alternate-screen state, split UTF-8 input, and pending
  autowrap.
- Terminal input uses bounded asynchronous writes and raw WebSocket frames, allowing mouse reports
  and large pastes without blocking the runtime or corrupting bytes.
- Hidden cached panes detach from their terminal streams and reconnect when shown. Viewport updates
  now settle before resize and include cell-grid pixel dimensions.
- Live previews account for every framed output byte before acknowledging their backlog.
- WebSocket streams have bounded send times and liveness leases, and the container image now
  includes a UTF-8 locale and common terminal definitions.

### Fixed

- Resizing or reconnecting no longer loses, shifts, duplicates, or incorrectly unwraps text,
  including content inside scrolling regions and alternate-screen TUIs.
- Real keystrokes and paste data are no longer dropped while xterm.js is parsing output, and binary
  mouse input is forwarded without UTF-8 conversion.
- Browser and server character widths no longer drift on emoji, combining marks, or newer Unicode
  code points.
- Output and resize events can no longer be reordered, interrupted PTY reads no longer look like
  EOF, and slow PTY writes no longer block unrelated terminal work.
- Background panes no longer steal focus or accumulate stale output, and resize storms are
  coalesced.
- SGR true-color sequences containing zero-valued RGB components no longer reset terminal
  attributes, and cursor-position reports respect origin mode.

### Upgrade notes

- This release intentionally advances the session broker protocol. Updating closes existing
  terminal sessions; no configuration or data migration is required.
- Browser terminal stream compatibility also advances. Tabs opened before the update must be
  reloaded once and will disconnect cleanly instead of sending duplicate query responses.
- Automatic installation over `0.7.6` is otherwise safe. Newly opened terminals use the corrected
  rendering, input, and reconnect behavior immediately.

## 0.7.6 - 2026-08-01

Terminals reopened after the browser was closed now retain substantially more of the output produced
while no renderer was connected.

### Changed

- Canonical reconnect history is sized from the terminal's actual width in bounded buckets instead
  of reserving every row for the maximum 500-column viewport.
- Width changes rebalance retained history so typical terminals gain capacity without exceeding the
  configured reconnect-state memory budget.

### Fixed

- A fresh browser connection no longer loses most detached terminal output because of an overly
  conservative server-side row limit. With the default 16 MiB budget, a typical terminal now keeps
  about four times as many reconnect-history rows.

### Upgrade notes

- There are no breaking changes, configuration changes, data migrations, or session broker protocol
  changes.
- Automatic installation over `0.7.5` is safe. Existing terminals continue on their current broker
  generation and keep its previous history limit; newly created terminals use the expanded reconnect
  history immediately.

## 0.7.5 - 2026-07-31

Terminal pages left open across the `0.5.0` to `0.6.0` stream protocol transition now stop
cleanly instead of rendering binary frame metadata as typed characters.

### Changed

- Browser terminal and live-preview WebSockets identify support for framed terminal output.
- The `0.7.4` keypress workaround has been removed. xterm.js handles keyboard events directly
  again because the reported character interleaving came from a stale stream client, not duplicate
  Linux keyboard events.

### Fixed

- Servers reject incompatible browser clients before sending framed terminal output, preventing
  sequence bytes such as `H`, `I`, `J`, and `K` from appearing between typed characters.
- A stale browser page now receives an upgrade-required response instead of silently corrupting
  terminal output after a server update.

### Upgrade notes

- There are no configuration changes, data migrations, or session broker protocol changes.
- Automatic installation over `0.7.4` is safe and existing terminal sessions remain open.
- Browser tabs opened before the update must be reloaded once. Incompatible tabs now disconnect
  instead of rendering corrupted terminal output.

## 0.7.4 - 2026-07-31

Compatible updates now preserve existing terminal sessions, and Linux Chromium browsers no longer
duplicate or interleave typed characters.

### Added

- Terminal headers and Settings identify terminals connected to an older session broker generation.

### Changed

- Compatible session broker builds coexist during updates. Existing terminals stay on their
  original broker, new terminals use the current build, and drained brokers exit after their final
  terminal closes.
- Cloning, rename and remove operations, process inspection, WebSocket routing, Pi settings, and
  duplicate-name checks work across broker generations.
- Protocol-incompatible upgrades retain the existing forced-restart behavior.

### Fixed

- Linux Chromium keyboard event sequences no longer send both a handled `keydown` and its matching
  `keypress` to the terminal, preventing duplicated or interleaved input.

### Upgrade notes

- There are no breaking changes, configuration changes, data migrations, or broker protocol
  changes.
- Automatic installation over `0.7.3` is safe. Existing terminals continue on the previous broker
  until they close, while new terminals use `0.7.4`.
- Reload the browser client to apply the keyboard input fix.

## 0.7.3 - 2026-07-31

Codex and similar normal-screen TUIs now keep their transcript intact when a browser renderer
recovers after a resize or a period in the background.

### Changed

- Canonical terminal state now follows xterm behavior when a TUI scrolls a top-anchored region
  while keeping a composer, status bar, or footer fixed.

### Fixed

- Snapshot recovery preserves rows inserted through a partial scroll region instead of returning
  only the current viewport.
- `CSI 3J` clears saved lines in canonical state, so a TUI resize replay replaces stale history
  instead of retaining or duplicating it.
- Codex resize replay remains reconstructable when its clear sequence is split across output
  frames.

### Upgrade notes

- There are no breaking changes, configuration changes, data migrations, or broker protocol
  changes.
- Restart the session broker from Settings at a convenient time to apply the canonical terminal
  fix to existing sessions; restarting the broker closes open terminals.
- The release is safe for automatic installation over `0.7.2`.

## 0.7.2 - 2026-07-31

High-frequency TUIs no longer leave background terminal panes replaying stale redraws
indefinitely, and stream recovery is now visible in the workspace.

### Added

- Terminal pane headers show **Catching up** while the renderer loads current terminal state.
- The bottom status bar reports how many terminal streams are recovering or reconnecting. Its
  tooltip identifies the affected terminals and, when available, how much stale output was
  discarded.

### Changed

- Browser renderers bound their pending xterm.js work by bytes, age, and frame count. When a
  renderer cannot keep up, it drops obsolete queued redraws and reconnects from a fresh canonical
  snapshot.
- Server-side lag recovery now skips directly to the current canonical snapshot instead of
  replaying retained output that is already stale.

### Fixed

- Websocket messages can no longer accumulate in an unbounded browser Promise chain while xterm.js
  is throttled or parsing a redraw-heavy TUI.
- A slow terminal consumer now converges on the current screen instead of repeatedly falling
  further behind while replaying old deltas.
- Terminal stream disconnects are visible outside the pane instead of being represented only by
  the small connection dot.

### Upgrade notes

- There are no breaking changes, configuration changes, data migrations, or broker protocol
  changes.
- The browser-side recovery takes effect after the updated client loads. Restart the session broker
  from Settings at a convenient time to apply server-side snapshot recovery to existing
  installations; restarting the broker closes open terminals.
- The release is safe for automatic installation over `0.7.1`.

## 0.7.1 - 2026-07-30

Live terminal previews can now be disabled and tuned for each browser.

### Added

- Settings → Terminal behavior includes an explicit toggle for live hover previews.
- Hover delay is adjustable from immediate to one second.
- Fade-in duration is adjustable from off to 400 milliseconds, with a reset action for all preview
  controls.
- Server operators can set the mounted terminal renderer cache per browser tab with
  `--cached-terminals` or `TERM_SERVER_CACHED_TERMINALS`.

### Changed

- Preview enabled state, compact or large size, hover delay, and animation duration are stored
  together as one browser preference.
- Existing compact or large preferences are migrated automatically.

### Fixed

- Turning previews off immediately cancels pending hover timers and closes any visible preview,
  preventing new observer connections while disabled.

### Upgrade notes

- There are no breaking changes, data migrations, or broker protocol changes.
- The new renderer cache setting defaults to six terminals, matching the previous behavior, so no
  configuration change is required.
- No additional broker restart is required after `0.7.0`. If the broker has not been restarted since
  installing `0.7.0`, restart it from Settings before enabling previews.
- The release is safe for automatic installation over `0.7.0`.

## 0.7.0 - 2026-07-30

Terminals now have live hover previews, and unread agent and long-command completions stay
synchronized across browsers and machines.

### Added

- Hovering a terminal in the workspace sidebar opens a live, read-only preview after a short delay.
- Settings → Terminal behavior selects either a compact card beside the terminal row or a large
  modal-size preview over the workspace. The choice persists in the browser.
- Preview renderers receive the terminal's canonical screen, dimensions, and live output without
  attaching as interactive terminal clients.

### Changed

- Hover previews fit the terminal's existing grid by scaling their local font instead of reporting
  the preview dimensions to the PTY.
- Viewing an agent **Ready** state or completed long command advances a server-owned watermark that
  every connected browser receives on its normal terminal refresh.
- Completion watermarks are stored atomically in the term-server data directory and survive web
  process restarts while the private session broker keeps terminals running.
- Existing per-browser viewed state is migrated to the server on first load after upgrading.

### Fixed

- Opening or closing a hover preview cannot resize the original terminal or affect viewport,
  controller, and responder selection.
- A completion acknowledged on one machine no longer remains unread on every other machine.
- Stale browser requests and out-of-order terminal refreshes cannot move an acknowledgment backward
  or hide newer work.
- Starting a new agent lifecycle in the same terminal cannot inherit an unrelated viewed revision
  and suppress its next **Ready** state.
- Closing a terminal pane no longer treats later activity as viewed while the pane stays hidden.
- Interactive alternate-screen applications remain **Live** without an elapsed counter and never
  create a completed or unread watermark when they exit.

### Security

- Preview sockets use a dedicated read-only observer route. The server rejects input, resize, and
  focus messages from observers.
- Completion acknowledgment updates require authentication and a same-origin request.
- The server rejects watermarks newer than the completion currently observable in the terminal.
- The persisted activity file is written atomically with owner-only permissions.

### Upgrade notes

- There are no breaking changes, configuration changes, or manual data migrations.
- This release keeps session broker protocol 3. Updating from `0.6.0` preserves the existing broker
  and terminal processes, so synchronized completion state works immediately.
- Hover previews require the `0.7.0` broker observer route. After upgrading, restart the session
  broker from Settings when existing terminal work can be closed.
- The release is safe for automatic installation over `0.6.0`; previews remain unavailable until
  the broker is restarted.

## 0.6.0 - 2026-07-30

Terminal reconnections now resume from compact canonical state instead of replaying the entire
session history, and long foreground work is visible without treating interactive TUIs as finished
commands.

### Added

- On Linux, foreground commands that run for at least five seconds show their name and elapsed time
  in the sidebar and pane header. The browser tab count includes them alongside working agents.
- Completed long-running commands use the existing unread bell, in-app toast, and desktop
  notification preferences.
- Interactive applications that enter the terminal alternate screen are marked **Live** without an
  elapsed counter and disappear silently when they exit.

### Changed

- The session broker keeps a bounded VT model of each terminal's screen, scrollback, modes, cursor,
  and alternate-screen state together with a short sequenced output ring.
- Existing renderers resume from their last parser-committed byte. New or lagging renderers receive
  only the missing output or a compact snapshot, including recovery in place on the same WebSocket.
- Foreground activity follows process groups, so pipelines remain one command when their leading
  process exits. Agent activity continues to take precedence over ordinary commands.
- One focused browser responds to live terminal device queries when several clients are attached.

### Fixed

- Reconnecting to a long session no longer requires streaming its complete retained history.
- Full-screen TUIs restore their canonical alternate-screen state instead of depending on a raw
  output replay that can corrupt or terminate the application.
- Browser-initiated protocol and timeout closes now use valid WebSocket application close codes.
- Docker release builds include the embedded agent integrations and artifact skill required by the
  Rust build.
- A `0.5.1` in-app update now replaces its incompatible protocol-2 session broker automatically
  instead of leaving the new web process unable to start.

### Security

- Snapshot application suppresses terminal-generated replies, so historical device queries are not
  written back into the live PTY.
- Interpreted scripts are labeled from their basename without exposing script arguments or inline
  command text in command status and notifications.

### Upgrade notes

- This release upgrades the private session broker protocol from 2 to 3. Updating from `0.5.1`
  automatically restarts the broker and closes existing terminals. Let long-running terminal work
  finish before installing the update.
- There are no data migrations or configuration changes.
- The release is safe for automatic installation over `0.5.1`; an incompatible broker is replaced
  and the web process reconnects to the new broker automatically.

## 0.5.1 - 2026-07-26

Term-server now owns, updates, and reports the artifact skill used by Codex, Claude Code, and Pi.

### Added

- Settings → Artifact skill reports whether each agent uses term-server's bundled skill, a matching
  external copy, an outdated copy, a broken link, or no skill.
- Per-agent actions can install the bundled skill, adopt it in place of an external symlink, or
  remove a link managed by term-server.

### Changed

- The canonical artifact skill is embedded in the term-server binary and repaired into the installed
  release bundle on startup.
- Signed automatic updates now validate and replace the bundled `skills/` directory together with
  the browser client and binary, including rollback on installation failures.
- Artifact skill instructions now tell Codex, Claude Code, and Pi to record their own provider name
  instead of hard-coding Codex.

### Fixed

- Upgrading with the 0.5.0 automatic updater no longer leaves the original artifact helper behind.
  The 0.5.1 binary repairs that bootstrap case on its first startup.
- External artifact skill copies are identified in Settings instead of silently shadowing the
  bundled version and drifting out of sync.

### Security

- Artifact skill status requires authentication, and install, repair, and removal require both
  authentication and a same-origin request.
- Repair can replace only a symlink. Standalone files and directories are never overwritten, and
  removal refuses to touch links not owned by term-server.

### Upgrade notes

- There are no breaking changes, data migrations, or broker protocol changes.
- If Settings reports an external or outdated artifact skill, choose **Use bundled skill** and start
  a new agent session. Standalone directories must be moved aside manually before adoption.
- The separate `my-skills` repository no longer distributes `term-server-artifacts`; term-server is
  its single source of truth.
- The release is safe for automatic installation over `0.5.0`.

## 0.5.0 - 2026-07-25

Live agent activity no longer delays Codex or Claude Code when tools return large payloads or the
private session broker is slow.

### Changed

- Managed Codex and Claude Code hooks detach lifecycle event forwarding from the provider's
  synchronous hook command while continuing to consume its input.
- Broker event delivery now stops after 500 milliseconds if the private session broker does not
  respond.

### Fixed

- Oversized hook payloads are fully drained before the helper exits, preventing broken pipe errors
  after image previews and other tools with large results.
- Detached hook forwarding retains its input pipe until the provider finishes writing, so broker
  latency does not hold up the agent loop.

### Security

- The 1 MiB parsing limit remains enforced. Oversized payloads are discarded without parsing or
  forwarding prompts, tool arguments, or tool output to the session broker.

### Upgrade notes

- There are no breaking changes, data migrations, or broker protocol changes.
- After upgrading, repair installed Codex or Claude Code packages from Settings → Live agent
  activity. Codex will ask you to review the changed hook through `/hooks`; start a new agent
  session after repairing either package.
- The Pi integration is unchanged.
- The release is safe for automatic installation over `0.4.1`.

## 0.4.1 - 2026-07-24

Pi-generated terminal titles now describe the agent's initial task instead of terminal setup traffic.

### Fixed

- Prompt capture now discards OSC and other terminal control-string replies, including xterm
  foreground and background color responses, rather than sending them to Pi as the initial user
  message.

### Upgrade notes

- There are no breaking changes, data migrations, or broker protocol changes.
- Restart the session broker from Settings after upgrading so new terminals use the corrected
  prompt capture. Restarting the broker closes open terminals and requires confirmation when any
  are running.
- The release is safe for automatic installation over `0.4.0`.

## 0.4.0 - 2026-07-24

Term-server can now receive privacy-bounded lifecycle events directly from Codex, Claude Code, and
Pi while keeping its existing process, output, CPU, terminal-signal, and OSC inference.

### Added

- Settings → Live agent activity can install, repair, and remove a dedicated local plugin or
  extension for Codex, Claude Code, and Pi.
- The terminal sidebar shows transient native activity such as thinking, running a command, editing
  files, searching, waiting for approval, and compacting context.

### Changed

- Native events feed the existing working, idle, and closed state machine and completion
  notifications instead of creating a separate status system.
- Existing inference remains enabled at all times. If a native update goes stale or a hook fails,
  term-server automatically returns control to its heuristic detection.
- Managed integrations use their own package roots and local marketplaces. Install, repair, and
  removal do not edit existing provider hook files.

### Security

- Hook payloads are reduced to fixed activity categories before they reach the private session
  broker. Prompts, command text, tool arguments, and tool output are not forwarded.
- Managed hooks do nothing outside a term-server terminal, verify exact marketplace ownership, and
  refuse to claim a conflicting marketplace name.

### Upgrade notes

- There are no breaking changes, data migrations, or broker protocol changes.
- Native integrations are optional. Existing agent detection continues to work before installation,
  after removal, or when a provider is unavailable.
- Restart the session broker from Settings after upgrading so new terminals receive the native hook
  environment. Restarting the broker closes open terminals and requires confirmation when any are
  running.
- Codex requires a one-time review of the installed hooks through `/hooks`. Start a new agent session
  after installing or changing any provider package.
- The release is safe for automatic installation over `0.3.3`.

## 0.3.3 - 2026-07-24

The login page can now reset stale browser state when Safari or an installed app keeps loading an old client.

### Added

- A confirmed “Clear cache and site data” action on the login page signs out the current browser, removes saved term-server settings, deletes Cache Storage entries, unregisters service workers, and reloads from a cache-busting URL.
- The reset response asks supported browsers to clear HTTP caches and origin storage, covering storage that the client does not use directly.

### Security

- The reset endpoint is available before authentication because it only removes data from the requesting browser. Cross-origin requests are rejected, and server-side terminal sessions keep running.

### Upgrade notes

- There are no breaking changes, data migrations, or broker protocol changes.
- Clearing site data removes browser-only preferences and the current sign-in cookie. Password-manager entries and server-side terminal sessions are not removed.
- The release is safe for automatic installation over `0.3.2`.

## 0.3.2 - 2026-07-24

Session broker updates are now visible and can be activated from Settings without manually restarting the service.

### Added

- Settings → Updates reports when the persistent session broker is older than the web server, including both build versions and the number of open terminals.
- An authenticated restart action activates the current broker build and reconnects the browser automatically.

### Fixed

- Broker-side fixes no longer remain silently unavailable after an in-process update preserves an older compatible broker.
- Broker restarts wait for the old Unix socket to disappear before the web process starts again, avoiding a reconnect to the broker being replaced.

### Security

- Restart requests require authentication and same-origin validation. The server requires explicit acknowledgement before it will close open terminals.

### Upgrade notes

- There are no breaking changes, data migrations, or broker protocol changes.
- Normal automatic updates still preserve running terminals. If Settings reports a broker mismatch, restarting it with open terminals requires confirmation and closes those terminals.
- The release is safe for automatic installation over `0.3.1`.

## 0.3.1 - 2026-07-24

Installed apps now stay aligned with the running server, sign-in lasts across normal browser use, and fast agent tasks reliably produce completion notifications.

### Added

- Installed apps use the server hostname in their display name, which makes multiple term-server installations easier to distinguish.
- Successful logins offer credentials to supported browser password managers.

### Fixed

- Installed PWAs no longer keep an old application shell after a server update. The replacement service worker removes the legacy Workbox cache, takes control immediately, and reloads affected installed clients once.
- Agent tasks submitted before the first 1.5-second process discovery sample now produce completion notifications, summaries, and attention state. Starting an agent without a task remains silent.

### Changed

- Successful logins create revocable 400-day sessions instead of seven-day sessions.
- Authenticated API responses are marked `no-store`; the application entry point and generated web manifest are revalidated, and install icons include the build revision.
- PWA navigation is network-only because terminals, files, and authentication already require the running daemon.

### Security

- Longer sessions remain protected by HTTP-only, SameSite cookies and are still revoked by explicit logout or password changes.
- Authenticated API responses are explicitly non-cacheable to avoid retaining session data in browser caches.

### Upgrade notes

- There are no breaking changes, data migrations, or broker protocol changes.
- Older installed PWAs automatically remove their legacy application cache and may reload once during the upgrade.
- The release is safe for automatic installation over `0.3.0`.

## 0.3.0 - 2026-07-23

Terminal and artifact management now cover the common cleanup and inspection workflows directly from the workspace, with better mobile sizing and more useful completion notifications.

### Added

- Terminal kill actions in the left sidebar, with a setting to skip confirmation when immediate termination is preferred.
- Permanent artifact deletion from the terminal sidebar and full editor, including confirmation when an open artifact has unsaved changes.
- Complete descendant process discovery with live CPU and resident-memory usage, plus confirmed process termination from the inspector.
- Mobile terminal zoom controls in the touch keybar. The selected font size is remembered in the browser and the percentage button resets it to the default.
- Notification placement and dismissal settings, including four screen corners, timed dismissal, and a keep-open option.

### Fixed

- Starting Codex, Pi, or another supported agent no longer treats terminal initialization and color queries as completed work. Empty starts do not request a Pi summary, change attention state, or send a completion notification.
- Process inspection now includes descendants that are not direct children of the terminal shell.

### Changed

- Completion notifications now default to the top-right corner and use the originating terminal color for their border, accent, icon, and surface tint.
- Artifact deletion updates open tabs, inline previews, and workspace counts immediately.

### Security

- Process termination revalidates terminal ancestry, process start time, and PID identity before sending `SIGTERM`.
- Artifact deletion remains authenticated and origin-checked, accepts only scoped artifact identifiers, and refuses to follow artifact-directory symlinks.
- Development guidance now requires an isolated `TERM_SERVER_DATA_DIR` so test servers cannot attach to or stop the production session broker.

### Upgrade notes

- There are no breaking changes, data migrations, or broker protocol changes.
- Existing notification preferences remain compatible. New placement defaults to top-right and new dismissal behavior defaults to seven seconds.
- Existing artifacts remain compatible and can be deleted after upgrading.
- The release is safe for automatic installation over `0.2.0`.

## 0.2.0 - 2026-07-23

Artifacts now stay connected to the terminal and agent that created them instead of behaving like files that must remain open.

### Added

- A per-terminal artifact sidebar with inline text, image, and PDF previews, copy and download actions, and an explicit full-editor action.
- Artifact counts in workspace rows and terminal headers, plus navigation from a full artifact editor back to its originating agent.
- Stable creation timestamps and validated producer metadata for new artifacts, so their exact origin survives later terminal reuse.

### Fixed

- Closing an artifact editor tab now remains closed. Artifact polling updates the inventory and open documents independently, so it cannot reopen a dismissed tab.
- Closing the inline sidebar remains the user's choice; only a genuinely new artifact opens it again.
- Artifact discovery now ignores incomplete staging directories and ambiguous payloads. The helper publishes a complete artifact atomically.

### Changed

- Existing artifacts are discovered as session inventory items and opened in full tabs only on request.
- The bundled `term-server-artifacts` skill records `codex` as the producer while keeping artifacts from older skill versions compatible.

### Security

- No security behavior or trust boundary changed in this release.

### Upgrade notes

- There are no breaking changes or data migrations.
- Existing temporary artifacts remain compatible. New producer metadata is added only to artifacts created after upgrading.
- The release is safe for automatic installation over `0.1.1`.

## 0.1.1 - 2026-07-23

First automated release of term-server.

### Added

- A secure browser terminal workspace with persistent PTYs, multi-pane layouts, directory-aware workspaces, file editing, process inspection, agent status, notifications, and an installable PWA.
- Signed self-updates for eligible Linux installations. Release manifests, checksums, archive size, target architecture, safe extraction paths, and the replacement binary identity are verified before installation.
- A private session broker that preserves active terminals and replay history while the HTTPS process updates and restarts.
- Session-scoped editable artifacts for handing multiline messages, prompts, snippets, and images between coding agents and the browser.
- Native PDF previews, byte-range streaming, and direct downloads for text, image, and PDF files.
- Mobile terminal scrollback, a terminal key strip, one-shot Ctrl and Alt modifiers, safe-area support, and live visual viewport sizing.
- Shared terminal sizing across connected devices, with smallest-client sizing by default and an optional focused-device controller.
- Embedded version and source commit details in the CLI, authenticated API, Settings, and status bar.

### Changed

- Mobile terminal gestures now scroll xterm history without moving the browser viewport.
- The internal session broker protocol is version 2 so terminal sizing and focus state pass through the broker consistently.
- Pi chat titles now stay anchored to the initial task instead of changing during follow-up work.

### Security

- Release manifests and checksum lists are authenticated with Ed25519 signatures from the repository release key.
- Update installation fails closed on missing or invalid signatures, unexpected platforms, size or checksum mismatches, unsafe archive entries, or mismatched binary identity.
- Update checks and installation remain authenticated, origin-checked operations.

### Upgrade notes

- There is no data migration.
- Existing `0.1.0` or earlier installations do not yet have the automatic updater. Rerun the installer to receive this release; eligible installations can use signed automatic updates afterward.
- Development builds using broker protocol 1 cannot hand active sessions to protocol 2. Stop the old term-server and its session broker before starting this release.
