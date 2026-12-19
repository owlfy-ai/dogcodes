import { expect, it } from "vitest";
import { matchesTask } from "./taskSearch";

it("combines literal words across separate task fields", () => {
  const row = ["DogCodes", "订单统计", "Claude Code"];
  expect(matchesTask("订单  ＤＯＧ\tclaude", row)).toBe(true);
  expect(matchesTask("订单 grok", row)).toBe(false);
  expect(matchesTask(".*", row)).toBe(false);
  expect(matchesTask("  ", [])).toBe(true);
  for (const separator of ["\u0085", "\ufeff", "\u2003", "\r\n"]) {
    expect(matchesTask(separator, [])).toBe(true);
    expect(matchesTask("订单" + separator + "Dog", row)).toBe(true);
  }
  expect(matchesTask("dog￣codes", ["dog", "￣codes"])).toBe(false);
  expect(matchesTask("dog￣codes", ["dog￣codes"])).toBe(true);
  expect(matchesTask("ΚΟΣ agent", ["ΚΟΣΜΟΣ", "Agent-1"])).toBe(true);
});
