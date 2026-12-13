import { expect, test } from "../fixtures/test.js";
import { LoginPage } from "../pages/login-page.js";
import { WorkbenchPage } from "../pages/workbench-page.js";
import { expectTerminalSynchronized, waitForFontSettledViewport } from "../assertions/terminal-state.js";

test.describe("Installed app startup @pr @nightly", () => {
  test.use({
    viewport: { width: 390, height: 844 },
    isMobile: async ({ browserName }, use) => use(browserName !== "firefox"),
    hasTouch: true,
  });

  test("recovers a stale entry bundle once without clearing preferences", async ({ page, baseURL }) => {
    let attempts = 0;
    await page.addInitScript(() => {
      if (!location.search) localStorage.setItem("term-server:theme", "dark");
    });
    await page.route(/\/assets\/index-[^/]+\.js$/, (route) => {
      attempts++;
      return attempts === 1 ? route.abort() : route.continue();
    });
    await page.goto(baseURL, { waitUntil: "commit" });
    await new LoginPage(page).expectVisible();
    expect(attempts).toBe(2);
    expect(await page.evaluate(() => localStorage.getItem("term-server:theme"))).toBe("dark");
    await expect(page.locator("#startup")).toHaveCount(0);
  });

  test("offers a working reload link after consecutive startup failures", async ({ page, baseURL }) => {
    const bundle = /\/assets\/index-[^/]+\.js$/;
    let attempts = 0;
    await page.route(bundle, (route) => {
      attempts++;
      return route.abort();
    });
    await page.goto(baseURL, { waitUntil: "commit" });
    await expect(page.getByRole("status")).toContainText("Couldn’t load");
    await expect.poll(() => attempts).toBe(2);
    await page.unroute(bundle);
    await page.getByRole("link", { name: "Reload app" }).click();
    await new LoginPage(page).expectVisible();
    expect(attempts).toBe(2);
  });

  test("keeps a valid session through a failed workspace load and unavailable storage", async ({ page, baseURL }) => {
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.addInitScript(() => {
      for (const name of ["localStorage", "sessionStorage"]) {
        Object.defineProperty(window, name, { get() { throw new DOMException("Blocked", "SecurityError"); } });
      }
    });
    await page.goto(baseURL);
    await new LoginPage(page).login();
    // WebKit can bypass Playwright's network routing on a worker-controlled reload.
    await page.addInitScript(() => {
      const request = window.fetch;
      window.fetch = (input, init) => {
        if (String(input).startsWith("/api/config?")) {
          window.fetch = request;
          return Promise.resolve(new Response("{}", { status: 503 }));
        }
        return request(input, init);
      };
    });
    await page.reload();
    await expect(page.getByRole("status")).toContainText("Can’t reach");
    await page.evaluate(() => window.dispatchEvent(new Event("online")));
    await expect(page.locator(".workbench")).toBeVisible();
    await expect(page.getByLabel("Password", { exact: true })).toHaveCount(0);
    expect(errors).toEqual([]);
  });

  test("can retry a failed session check without clearing site data", async ({ page, baseURL }) => {
    await page.route("**/api/session", (route) => route.abort(), { times: 1 });
    await page.goto(baseURL);
    await expect(page.getByRole("status")).toContainText("Can’t reach");
    await page.getByRole("button", { name: "Retry now" }).click();
    await new LoginPage(page).expectVisible();
  });

  test("reconnects an unresponsive terminal after restoring the page", async ({ page, baseURL, faultController }) => {
    await page.goto(baseURL);
    await new LoginPage(page).login();
    const workbench = new WorkbenchPage(page);
    await workbench.createTerminal();
    const terminalId = await page.locator(".pane-slot").first().getAttribute("data-terminal-id");
    if (!terminalId) throw new Error("Missing test terminal");
    await expectTerminalSynchronized(page, terminalId);
    await waitForFontSettledViewport(page, terminalId);
    const connection = await faultController.waitFor((event) =>
      event.type === "connection-open" && event.terminalId === terminalId);
    const drop = faultController.drop({ terminalId, generation: connection.generation });
    try {
      await page.evaluate(() => window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true })));
      await faultController.waitFor((event) => event.terminalId === terminalId
        && event.direction === "browser-to-server" && event.frame?.jsonType === "ping",
      { timeoutMs: 3000 });
      await faultController.waitFor((event) => event.type === "connection-open"
        && event.terminalId === terminalId && event.connectionId !== connection.connectionId,
      { timeoutMs: 12_000 });
      await expectTerminalSynchronized(page, terminalId);
    } finally {
      drop.dispose();
    }
  });
});
