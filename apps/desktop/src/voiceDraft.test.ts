import { expect, it } from "vitest";
import { spliceVoiceText } from "./voiceDraft";

it("inserts live text after a space, then rewrites it in place", () => {
  let result = spliceVoiceText("Fix", null, "the bug");
  expect(result.draft).toBe("Fix the bug");
  result = spliceVoiceText(result.draft + " now", result.span, "the build");
  expect(result.draft).toBe("Fix the build now");
  // Typing before the live text moves it; it is followed.
  result = spliceVoiceText("Please " + result.draft, result.span, "the tests");
  expect(result.draft).toBe("Please Fix the tests now");
  // Once the user edits the live text itself, it is theirs: append instead.
  result = spliceVoiceText("Please Fix the texts now", result.span, "the tests pass");
  expect(result.draft).toBe("Please Fix the texts now the tests pass");
});

it("appends when the live text appears twice and cannot be told apart", () => {
  const first = spliceVoiceText("ok", null, "yes");
  expect(spliceVoiceText("ok yes yes", { ...first.span!, start: 1 }, "no").draft).toBe("ok yes yes no");
});

it("adds no separator to an empty or space-ended draft and removes the text it inserted", () => {
  let result = spliceVoiceText("", null, "你好");
  expect(result.draft).toBe("你好");
  result = spliceVoiceText("a\n", null, "b");
  expect(result.draft).toBe("a\nb");
  result = spliceVoiceText("Check", null, "hello");
  result = spliceVoiceText(result.draft, result.span, "");
  expect(result).toEqual({ draft: "Check", span: null });
  expect(spliceVoiceText("Check", null, "")).toEqual({ draft: "Check", span: null });
});
