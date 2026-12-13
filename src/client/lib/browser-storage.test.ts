import { afterEach, describe, expect, it, vi } from "vitest";
import { preferences, tabStorage } from "./browser-storage";

afterEach(() => vi.unstubAllGlobals());

describe("optional browser storage", () => {
  it("keeps changes in memory across quota errors and resumes persistence when possible", () => {
    const stored = new Map([["layout", "old"]]);
    const reject = () => { throw new DOMException("Full", "QuotaExceededError"); };
    vi.stubGlobal("sessionStorage", { getItem: (key: string) => stored.get(key), setItem: reject, removeItem: reject });
    expect(tabStorage.getItem("layout")).toBe("old");
    tabStorage.setItem("layout", "current");
    expect(tabStorage.getItem("layout")).toBe("current");
    tabStorage.removeItem("layout");
    expect(tabStorage.getItem("layout")).toBeNull();
    vi.stubGlobal("sessionStorage", { getItem: stored.get.bind(stored), setItem: stored.set.bind(stored) });
    tabStorage.setItem("layout", "new");
    expect(stored.get("layout")).toBe("new");
    stored.set("layout", "changed");
    expect(tabStorage.getItem("layout")).toBe("changed");
  });

  it("keeps preferences and tab state separate when storage is disabled", () => {
    vi.stubGlobal("localStorage", undefined);
    vi.stubGlobal("sessionStorage", undefined);
    preferences.setItem("setting", "shared");
    tabStorage.setItem("setting", "tab");
    expect(preferences.getItem("setting")).toBe("shared");
    expect(tabStorage.getItem("setting")).toBe("tab");
  });
});
