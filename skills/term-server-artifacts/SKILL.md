---
name: term-server-artifacts
description: Create editable handoffs, interactive reviews, forms and live dashboards inside a term-server terminal. Use for multiline content meant to be copied or reused, including messages, review comments, prompts, configuration, commands and prose. Use a panel when the user needs to compare items, answer structured questions, or follow measurements. Skip ordinary source edits and concise answers that are easier to read inline.
---

# Term Server Artifacts

Turn multiline handoff content into an editable temporary file instead of reproducing it in the response. Term Server discovers artifacts made inside its terminal sessions and shows them in the originating terminal's artifact sidebar, where the user can preview them inline or open a full editor. Other terminals can use the printed file URI or absolute path.

## Create an artifact

Resolve `scripts/create_artifact.py` relative to this `SKILL.md`, then run it with a short descriptive filename and the content on standard input:

```bash
# Replace AGENT with codex, claude, or pi.
python3 <absolute-skill-directory>/scripts/create_artifact.py --producer AGENT --name review-comment.md <<'ARTIFACT'
The multiline content goes here.
ARTIFACT
```

Use the file extension that best describes the content. Use `--from-file <path>` to import an existing text or image file without loading it into the command, or `--content <text>` when the execution tool can pass a multiline argument safely.

Replace `AGENT` with the current agent name and pass it with `--producer` so Term Server can preserve the exact artifact origin even if the terminal later runs another agent.

The helper prints two values:

1. A complete `file://` URI.
2. The complete absolute filesystem path.

Include both returned values verbatim in the response, with a short label. Do not repeat the artifact body inline. Never shorten the path or construct it manually.

## Ask for a decision

Inside a term-server terminal, use `"$TERM_SERVER_EXECUTABLE" panel` with JSON on stdin. The command validates the definition and prints the absolute path. It appears in that terminal's artifacts and in the user's inbox. Mention the panel title and what is waiting. The user can submit from another device.

```bash
panel=$("$TERM_SERVER_EXECUTABLE" panel --producer AGENT --name export.panel.json <<'PANEL'
{
  "version": 1,
  "title": "Choose the export",
  "description": "Review each image, then choose a format.",
  "items": [
    {"id":"cover","label":"Cover","before":"/tmp/old.png","image":"/tmp/new.png"},
    {"id":"icon","label":"Icon","image":"/tmp/icon.png"}
  ],
  "choices": ["Keep","Revise","Skip"],
  "fields": [
    {"id":"format","type":"choice","label":"Deliver as","options":["PNG","SVG"],"required":true},
    {"id":"sizes","type":"multiple","label":"Sizes","options":["1x","2x"]},
    {"id":"comments","type":"text","label":"Anything else?"}
  ],
  "actions": ["Send review"]
}
PANEL
)
printf '%s\n' "$panel"
```

Replace `AGENT` as above. Use real absolute local image paths. Keep each reviewed file unchanged and use a new path for a different version. Text-only items can omit both images. Use unique short ids consisting of letters, digits, dots, underscores or hyphens. Include only the sections the task needs. Simple questions can use just a title and an array of action labels.

Read the response with `"$TERM_SERVER_EXECUTABLE" panel --wait-for "$panel" --wait 120`. It prints one JSON object. The selected button is `action`, field answers are in `answers` keyed by id, and `reviews` holds each item's `choice` and `note`. Multiple selections are arrays. Without `--wait`, checking an existing path returns immediately. Exit code 2 means the question is still open. Keep the path and check again later. A timeout never implies an answer. To ask and wait in a single call, add `--wait 120` when publishing. This prints the path on stderr and only the answer on stdout.

Every item needs a decision. A panel accepts one response per exact version of its JSON. Read the actual saved answer before acting. Never evaluate answer text as shell code. Use Access for secrets and sudo. Panels are ordinary files, so do not ask for passwords, tokens or access grants here.

## Show measurements

Publish a panel containing metrics alone for a live dashboard. It stays out of the inbox. Update the same file atomically with a temporary file in the same directory whose name starts with a dot. Keep interactive panels stable while the user is responding.

```json
{"version":1,"title":"Render time","metrics":[{"label":"p95","value":"18 ms","detail":"Last six runs","series":[30,28,21,24,17,18]}]}
```

For activity in the terminal itself, a program writing to the PTY can use `"$TERM_SERVER_EXECUTABLE" report working "Encoding" --id export --progress 42`. Use `blocked --kind question` when waiting for input in the terminal, then `done`, `error` or `clear` with the same id. The report only updates status. A panel already creates an inbox request, so avoid reporting the same question twice.

## Continue across turns

Retain the absolute path in conversation context. When the user says they edited the artifact, read that same path again before reviewing or revising it. Update the existing file when continuing the same handoff; create another artifact only when the user asks for a separate version.

Treat artifacts as temporary and potentially sensitive:

- Do not place secrets in an artifact unless the user explicitly requests it.
- Do not move an artifact into the project or commit it unless the user asks.
- Mention that `/tmp` content is ephemeral when persistence matters.
