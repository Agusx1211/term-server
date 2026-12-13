import { Buffer } from "node:buffer";
import { expect, test } from "../fixtures/test.js";
import { LoginPage } from "../pages/login-page.js";
import { WorkbenchPage } from "../pages/workbench-page.js";
import { expectTerminalSynchronized, waitForFontSettledViewport } from "../assertions/terminal-state.js";
import { expectTerminalNonBlank } from "../assertions/terminal-pixels.js";

test.describe("High-DPI phone display", () => {
  test.use({
    viewport: { width: 390, height: 844 },
    isMobile: async ({ browserName }, use) => use(browserName !== "firefox"),
    deviceScaleFactor: 2,
    hasTouch: true,
  });

  test("text at the top stays visible across keyboard resizes @pr @nightly", async ({ page, baseURL }, testInfo) => {
    await page.goto(baseURL);
    await new LoginPage(page).login();
    const workbench = new WorkbenchPage(page);
    await workbench.createTerminal();
    const id = await page.locator(".pane-slot").first().getAttribute("data-terminal-id");
    if (!id) throw new Error("Missing test terminal");
    const pane = workbench.terminal(id);
    await expectTerminalSynchronized(page, id);
    await waitForFontSettledViewport(page, id);
    for (const height of [844, 500, 844]) {
      await page.setViewportSize({ width: 390, height });
      await expect.poll(() => pane.xtermHost.evaluate((el) => el.clientHeight)).toBeLessThan(height);
      await expect.poll(() => pane.xtermHost.evaluate((el) => el.clientHeight)).toBeGreaterThan(height - 200);
      const marker = `PHONE TEXT AT THE TOP ${height}`;
      const bytes = Buffer.from(`\x1b[2J\x1b[H${marker}\r\n${marker}`).toString("hex");
      await pane.sendInput(`BYTES top ${bytes}`, true);
      await expect.poll(async () => (await pane.snapshot())?.xterm.text).toContain(marker);
      await expect(async () => {
        await expectTerminalNonBlank(page, pane.xtermHost, { testInfo });
      }).toPass({ timeout: 5000 });
    }
  });
});

test("a policy blocking WebAssembly leaves text terminals usable @pr @nightly", async ({ page, baseURL }) => {
  await page.addInitScript(() => Object.defineProperty(window, "WebAssembly", { value: undefined }));
  await page.goto(baseURL);
  await new LoginPage(page).login();
  const workbench = new WorkbenchPage(page);
  await workbench.createTerminal();
  const id = await page.locator(".pane-slot").first().getAttribute("data-terminal-id");
  if (!id) throw new Error("Missing test terminal");
  const pane = workbench.terminal(id);
  await expectTerminalSynchronized(page, id);
  await pane.sendInput("PRINT plain text", true);
  await expect.poll(async () => (await pane.snapshot())?.xterm.text).toContain("[E2E:PRINT:plain:text]");
});

test("Sixel, chunked Kitty PNG and iTerm2 render through a live PTY @pr @nightly @fallback", async ({ page, baseURL }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(baseURL);
  await new LoginPage(page).login();
  const workbench = new WorkbenchPage(page);
  await workbench.createTerminal();
  const id = await page.locator(".pane-slot").first().getAttribute("data-terminal-id");
  if (!id) throw new Error("Missing test terminal");
  const pane = workbench.terminal(id);
  await expectTerminalSynchronized(page, id);
  const png = await page.evaluate(() => {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 32;
    const context = canvas.getContext("2d")!;
    context.fillStyle = "red";
    context.fillRect(0, 0, 32, 32);
    return canvas.toDataURL("image/png").split(",")[1]!;
  });
  const imagePixels = () => pane.xtermHost.evaluate((host) => {
    const canvas = host.querySelector<HTMLCanvasElement>("canvas.xterm-image-layer-top");
    if (!canvas) return 0;
    const pixels = canvas.getContext("2d")!.getImageData(0, 0, canvas.width, canvas.height).data;
    let red = 0;
    for (let i = 0; i < pixels.length; i += 4) {
      if (pixels[i]! > 220 && pixels[i + 1]! < 20 && pixels[i + 2]! < 20 && pixels[i + 3]! > 220) red++;
    }
    return red;
  });
  const emit = async (label: string, bytes: string) => {
    await pane.insertText(`BYTES ${label} ${Buffer.from(bytes).toString("hex")}`);
    await page.keyboard.press("Enter");
  };
  const ST = "\x1b\\";
  const images = {
    sixel: `\x1bP0;1q#1;2;100;0;0#1!32~-!32~-!32~-!32~${ST}`,
    kitty: `\x1b_Ga=T,t=d,f=100,c=4,r=2,q=2,i=49408,m=1,C=1;${png.slice(0, 64)}${ST}`
      + `\x1b_Gm=0,q=2;${png.slice(64)}${ST}`,
    iterm: `\x1b]1337;File=inline=1;size=${Buffer.from(png, "base64").length}:${png}\x07`,
  };
  for (const [label, image] of Object.entries(images)) {
    await emit(label, `\x1b[3;1H${image}\x1b[9;1H`);
    await expect.poll(imagePixels, { message: label }).toBeGreaterThan(100);
    await emit(`clear-${label}`, "\x1b[2J\x1b[H");
    await expect.poll(imagePixels, { message: `erase ${label}` }).toBe(0);
  }
  await pane.sendInput("PRINT after graphics", true);
  await expect.poll(async () => (await pane.snapshot())?.xterm.text).toContain("[E2E:PRINT:after:graphics]");
  expect(errors).toEqual([]);
});
