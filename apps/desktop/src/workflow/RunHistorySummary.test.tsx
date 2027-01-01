import { expect, it } from "vitest";
import { observedTokens } from "./RunHistorySummary";

it("distinguishes missing usage, observed request counts and settled turns", () => {
  const full = { usage: { inputTokens: 7, outputTokens: 5, completeness: "complete" } };
  expect(observedTokens([{ usage: null }], "?")).toBe("?");
  expect(observedTokens([full, full], "?")).toBe("24");
  expect(observedTokens([full, { usage: null }], "?")).toBe("≥12");
  expect(observedTokens([{ usage: { ...full.usage, partial: true } }], "?")).toBe("≥12");
});
