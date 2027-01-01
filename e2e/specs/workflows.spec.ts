import type { Page } from "@playwright/test";
import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "../fixtures/test.js";
import { LoginPage } from "../pages/login-page.js";
import { SidebarPage } from "../pages/sidebar-page.js";

const quote = (value: string): string => `'${value.replace(/'/g, "'\\''")}'`;

async function startShell(page: Page, url: string) {
  await page.goto(url);
  await new LoginPage(page).login();
  const id = await page.evaluate(async () => {
    const response = await fetch("/api/terminals", {
      method: "POST", headers: { "content-type": "application/json" },
      body: JSON.stringify({ shell: "/bin/sh" }),
    });
    if (!response.ok) throw new Error(`terminal creation failed: ${response.status}`);
    return (await response.json()).id as string;
  });
  await page.reload();
  const pane = await new SidebarPage(page).openTerminal({ id });
  await pane.expectConnected();
  return pane;
}

test("Interactive reviews travel from an agent to the inbox and back once @pr", async ({ page, server, baseURL }) => {
  const panel = join(server.dataDir, "review.panel.json");
  const result = join(server.dataDir, "review-result");
  const published = join(server.dataDir, "review-path");
  const replay = join(server.dataDir, "review-replay");
  const script = join(server.dataDir, "review.sh");
  const before = join(server.dataDir, "before.svg");
  const image = join(server.dataDir, "after.svg");
  for (const [file, color] of [[before, "#7086ab"], [image, "#49c594"]] as const) {
    await writeFile(file, `<svg xmlns="http://www.w3.org/2000/svg" width="240" height="140" viewBox="0 0 240 140">
      <rect width="240" height="140" fill="#141820"/>
      <path d="M56 96L94 42L133 80L157 58L190 96Z" fill="${color}"/>
      <circle cx="142" cy="40" r="13" fill="${color}"/>
    </svg>`);
  }
  await writeFile(panel, JSON.stringify({
    version: 1, title: "Export review", description: "Compare the new output before shipping.",
    metrics: [
      { label: "Render time", value: "16 ms", detail: "4 ms faster", series: [42, 35, 38, 22, 25, 16] },
      { label: "File size", value: "56 KB", detail: "12 KB smaller", series: [112, 80, 85, 72, 68, 56] },
    ],
    items: [{ id: "cover", label: "Cover", image, before }, { id: "detail", label: "Detail", image }],
    fields: [
      { id: "format", label: "Deliver as", type: "choice", options: ["SVG", "PNG"], required: true },
      { id: "notes", label: "Export notes", type: "text" },
    ],
  }));
  await writeFile(script, `#!/bin/sh
set -e
"$TERM_SERVER_EXECUTABLE" panel --name review.panel.json --wait 90 < ${quote(panel)} > ${quote(result)} 2> ${quote(published)}
"$TERM_SERVER_EXECUTABLE" panel --wait-for "$(cat ${quote(published)})" > ${quote(replay)}
`, { mode: 0o700 });
  const pane = await startShell(page, baseURL);
  await pane.sendInput(quote(script), true);
  await expect(pane.root.getByRole("heading", { name: "Export review" })).toBeVisible();
  await page.locator(".sidebar .inbox-button").click();
  const inbox = page.getByRole("dialog", { name: "Attention inbox" });
  await inbox.getByRole("button", { name: /Export review/ }).click();
  await expect(inbox.getByRole("button", { name: "Send review" })).toBeDisabled();
  await expect(inbox.getByRole("slider")).toBeVisible();
  await expect.poll(() => inbox.getByRole("img", { name: "Before · Cover" }).evaluate((el) => (el as HTMLImageElement).naturalWidth)).toBe(240);
  await inbox.getByRole("button", { name: "Approve remaining (2)" }).click();
  await inbox.getByRole("button", { name: "Undo bulk edit" }).click();
  await inbox.getByRole("button", { name: "Add note" }).click();
  await inbox.getByLabel("Note for Cover").fill("Increase contrast");
  await inbox.getByRole("region", { name: "Review items" }).press("2");
  await expect(inbox.getByRole("heading", { name: "Detail" })).toBeVisible();
  await inbox.getByRole("region", { name: "Review items" }).press("1");
  await inbox.getByRole("button", { name: "SVG", exact: true }).click();
  await inbox.getByLabel("Export notes").fill("Keep the alpha channel");
  await inbox.getByRole("button", { name: "Open tab" }).click();
  await expect(inbox).not.toBeVisible();
  const tab = page.locator(".interactive-panel:visible");
  await expect(tab.getByLabel("Export notes")).toHaveValue("Keep the alpha channel");
  await page.getByRole("button", { name: "Edit source" }).click();
  await expect(page.locator(".resource-document.active .cm-content")).toContainText("Export review");
  await page.getByRole("button", { name: "Preview", exact: true }).click();
  await expect(tab.getByLabel("Export notes")).toHaveValue("Keep the alpha channel");
  await page.setViewportSize({ width: 390, height: 844 });
  await page.locator(".mobile-toolbar .inbox-button").click();
  await inbox.getByRole("button", { name: /Export review/ }).click();
  await expect(inbox.getByRole("heading", { name: "Detail" })).toBeVisible();
  await inbox.getByRole("button", { name: "Previous item" }).click();
  await expect(inbox.getByLabel("Note for Cover")).toHaveValue("Increase contrast");
  await inbox.getByRole("button", { name: "Send review" }).click();
  await expect(inbox.getByText("Saved · Send review")).toBeVisible();
  await expect.poll(async () => readFile(replay, "utf8").catch(() => "")).toContain("Send review");
  const source = (await readFile(published, "utf8")).trim();
  const saved = JSON.parse(await readFile(result, "utf8"));
  expect(saved).toMatchObject({
    action: "Send review",
    answers: { format: "SVG", notes: "Keep the alpha channel" },
    reviews: { cover: { choice: "Revise", note: "Increase contrast" }, detail: { choice: "Approve" } },
  });
  expect(JSON.parse(await readFile(replay, "utf8"))).toEqual(saved);
  expect(await readFile(source, "utf8")).toEqual(await readFile(panel, "utf8"));
  await page.keyboard.press("Escape");
  await expect(inbox.getByText("Export review")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(inbox).not.toBeVisible();
  await expect(tab.getByText("Saved · Send review")).toBeVisible();
});

test("OSC jobs report progress, questions and failures without granting access @pr", async ({ page, server, baseURL }) => {
  const script = join(server.dataDir, "progress.sh");
  const release = join(server.dataDir, "release");
  await writeFile(script, `#!/bin/sh
report() { "$TERM_SERVER_EXECUTABLE" report "$@"; }
report working "Encoding assets" --title "Image export" --id batch/export --progress 42
report blocked "Check the staging account" --title "Publish" --id batch/login --kind auth
while [ ! -f ${quote(release)} ]; do sleep 0.1; done
report clear --id batch/login
report error "Unsupported format" --id batch/export --title "Image export"
`, { mode: 0o700 });
  const pane = await startShell(page, baseURL);
  await pane.sendInput(quote(script), true);
  await expect(pane.root.locator(".program-activity")).toContainText("Needs you");
  await page.keyboard.press("Control+Shift+Period");
  const inbox = page.getByRole("dialog", { name: "Attention inbox" });
  await expect(inbox.getByText("Check the staging account")).toBeVisible();
  await expect(inbox.getByText("Access request")).toHaveCount(0);
  await inbox.getByRole("button", { name: /Running/ }).click();
  await expect(inbox.getByText("42%")).toBeVisible();
  await expect(inbox.getByRole("progressbar")).toHaveAttribute("value", "42");
  await inbox.getByRole("button", { name: /^Inbox/ }).click();
  await writeFile(release, "continue");
  await expect(inbox.getByText("Unsupported format")).toBeVisible();
  await expect(inbox.getByText("Check the staging account")).toHaveCount(0);
  await inbox.getByLabel("Filter inbox").fill("export format");
  await expect(inbox.locator(".inbox-item")).toHaveCount(1);
  await inbox.getByRole("button", { name: "Mark Image export read" }).click();
  await expect(inbox.getByText("No matches")).toBeVisible();
  await inbox.getByRole("button", { name: "Clear inbox filter" }).click();
  await expect(inbox.getByText("All caught up")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(inbox).not.toBeVisible();
  await pane.root.getByRole("button", { name: "Inspect terminal processes" }).click();
  await expect(pane.root.getByRole("region", { name: "Program reports" })).toContainText("Unsupported format");
});

test("The inbox opens real access decisions in their original terminal scope @pr", async ({ page, server, baseURL }) => {
  const script = join(server.dataDir, "access.sh");
  const result = join(server.dataDir, "access-result");
  await writeFile(script, `#!/bin/sh
"$TERM_SERVER_EXECUTABLE" access secret request --name REVIEW_KEY --description 'Check a private preview' --agent build
printf '%s' "$?" > ${quote(result)}
`, { mode: 0o700 });
  const pane = await startShell(page, baseURL);
  await pane.sendInput(quote(script), true);
  await page.locator(".sidebar .inbox-button").click();
  const inbox = page.getByRole("dialog", { name: "Attention inbox" });
  await expect(inbox.getByText("Access request", { exact: true })).toBeVisible();
  await inbox.getByLabel("Filter inbox").fill("access");
  await inbox.getByLabel("Filter inbox").press("Enter");
  await expect(inbox.locator(".access-request")).toContainText("REVIEW_KEY");
  await expect(inbox.locator(".access-request")).toContainText("Check a private preview");
  page.once("dialog", (dialog) => void dialog.accept("No preview needed"));
  await inbox.getByRole("button", { name: "Reject" }).click();
  await expect(inbox.locator(".access-request")).toHaveCount(0);
  await expect.poll(async () => readFile(result, "utf8").catch(() => "")).toMatch(/^[1-9]\d*$/);
  await page.keyboard.press("Escape");
  await expect(inbox.getByText("No matches")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(inbox).not.toBeVisible();
});

test("Live metrics refresh in place and new definitions cannot inherit draft consent @pr", async ({ page, server, baseURL }) => {
  const script = join(server.dataDir, "metrics.sh");
  const path = join(server.dataDir, "metrics-path");
  await writeFile(script, `#!/bin/sh
"$TERM_SERVER_EXECUTABLE" panel --name benchmark.panel.json > ${quote(path)} <<'PANEL'
{"version":1,"title":"Performance","metrics":[{"label":"p95","value":"32 ms","series":[44,34,32]}]}
PANEL
`, { mode: 0o700 });
  const pane = await startShell(page, baseURL);
  await pane.sendInput(quote(script), true);
  const panel = pane.root.locator(".interactive-panel");
  await expect(panel.getByText("32 ms")).toBeVisible();
  await expect(page.locator(".sidebar .inbox-button")).toHaveAccessibleName("Open inbox");
  const source = (await readFile(path, "utf8")).trim();
  await writeFile(source, JSON.stringify({
    version: 1, title: "Performance", metrics: [{ label: "p95", value: "16 ms", series: [44, 34, 32, 16] }],
  }));
  await expect(panel.getByText("16 ms")).toBeVisible();
  const question = {
    version: 1, title: "Ready?", fields: [
      { id: "where", label: "Target", type: "choice", required: true, options: ["Stage", "Local"] },
    ],
  };
  await writeFile(source, JSON.stringify(question));
  await panel.getByRole("button", { name: "Stage" }).click();
  await expect(panel.getByRole("button", { name: "Send answers" })).toBeEnabled();
  await writeFile(source, JSON.stringify({ ...question, title: "Deploy now?" }));
  await expect(panel.getByRole("heading", { name: "Deploy now?" })).toBeVisible();
  await expect(panel.getByRole("button", { name: "Send answers" })).toBeDisabled();
  await panel.getByText("This panel changed.", { exact: false }).click();
  await expect(panel.locator("pre")).toContainText("Stage");
});
