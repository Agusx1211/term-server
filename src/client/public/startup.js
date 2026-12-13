// Independent of the hashed module graph. A restored document can still
// reference a bundle removed by an update. Retry once, before any user input.
(() => {
  const startup = document.getElementById("startup");
  if (!startup) return;
  const url = new URL(location.href);
  const retried = url.searchParams.has("retry");
  url.searchParams.set("retry", String(Date.now()));
  startup.querySelector("a").href = url.href;
  function recover() {
    if (!startup.isConnected) return;
    startup.querySelector("p").textContent = "Couldn’t load term-server. Check your connection.";
    if (!retried && navigator.onLine) location.replace(url.href);
  }
  window.addEventListener("online", recover, { once: true });
  window.addEventListener("DOMContentLoaded", recover, { once: true });
})();
