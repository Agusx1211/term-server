/** WebKit may deny the getter itself, or only reject writes when storage is full.
 * Keep preferences usable for the rest of this page without clearing site data. */
function optionalStorage(name: "localStorage" | "sessionStorage") {
  const fallback = new Map<string, string | null>();
  return {
    getItem(key: string): string | null {
      if (fallback.has(key)) return fallback.get(key) ?? null;
      try {
        return globalThis[name].getItem(key);
      } catch {
        return null;
      }
    },
    setItem(key: string, value: string): void {
      try {
        globalThis[name].setItem(key, value);
        fallback.delete(key);
      } catch {
        fallback.set(key, value);
      }
    },
    removeItem(key: string): void {
      try {
        globalThis[name].removeItem(key);
        fallback.delete(key);
      } catch {
        fallback.set(key, null);
      }
    },
  };
}

export const preferences = optionalStorage("localStorage");
export const tabStorage = optionalStorage("sessionStorage");
