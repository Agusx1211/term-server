const LEGACY_CACHE_PREFIX = "workbox-precache";

self.addEventListener("install", (event) => {
  event.waitUntil(self.skipWaiting());
});

self.addEventListener("activate", (event) => {
  event.waitUntil(cleanUpLegacyWorker());
});

async function cleanUpLegacyWorker() {
  // Storage may have been evicted or denied. Always let the new worker take
  // over, and leave navigations to the browser even when this worker sleeps.
  const cacheNames = await Promise.resolve().then(() => caches.keys()).catch(() => []);
  const legacyCaches = cacheNames.filter((name) => name.startsWith(LEGACY_CACHE_PREFIX));
  await Promise.allSettled(legacyCaches.map((name) => caches.delete(name)));
  await self.clients.claim();

  if (!legacyCaches.length) return;
  const windows = await self.clients.matchAll({ type: "window" });
  for (const client of windows) {
    void client.navigate(client.url).catch(() => {
      // A client can disappear while the replacement worker activates.
    });
  }
}
