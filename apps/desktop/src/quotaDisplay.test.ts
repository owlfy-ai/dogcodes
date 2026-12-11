import { afterEach, describe, expect, it } from "vitest";
import { getQuotaDisplay, setQuotaDisplay, shownDetail, shownFigure, shownPercent } from "./quotaDisplay";

describe("quota display preference", () => {
  afterEach(() => setQuotaDisplay("remaining"));

  it("shows what is left by default and what was used when chosen", () => {
    expect(getQuotaDisplay()).toBe("remaining");
    expect(shownPercent(36)).toBe(36);
    setQuotaDisplay("used");
    expect(shownPercent(36)).toBe(64);
    expect(shownFigure(36)).toBe("64");
  });

  it("never rounds a sliver left into fully remaining-empty or fully used", () => {
    expect(shownFigure(0.4, "remaining")).toBe("<1");
    expect(shownFigure(0.4, "used")).toBe(">99");
    expect(shownFigure(0, "used")).toBe("100");
    expect(shownDetail(0.05, "used")).toBe(">99.9");
    expect(shownDetail(12.5, "used")).toBe("87.5");
  });
});
