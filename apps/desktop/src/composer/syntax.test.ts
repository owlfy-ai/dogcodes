import { it, expect } from "vitest";
import { splitContext, withContext, parseCommand, triggerAt, marker, markers, replaceAt, rank } from "./syntax";
import { isTest } from "./runFilter";
it.each([
  "someone@example.com",
  "https://example.com/@foo",
  "file/a/b",
  "C:\\tmp\\@x",
  "npm@latest",
  "foo /diff",
  "/tmp/example",
  "1/2",
  "@a@b",
  "inline " + String.fromCharCode(96) + "@x",
  String.fromCharCode(96).repeat(3) + "js\n@foo",
])("leaves %s alone", (text) => {
  expect(triggerAt(text, text.length)).toBeNull();
});
it("recognizes Chinese without whitespace, relative paths, skills and cursor-local edits", () => {
  for (const text of ["看看@登录", "改@src/a.ts", "查$skill"]) {
    const trigger = triggerAt(text, text.length)!;
    expect(trigger.query).toBe(text.split(/[@$]/).at(-1));
    const token = marker("#2/src/a.ts");
    expect(markers(replaceAt(text + "!", trigger, token).text)).toEqual([token]);
  }
  expect(triggerAt("  /re", 5)).toEqual({ kind: "/", query: "re", start: 2, end: 5 });
  expect(rank("src/a.ts", "sat")).toBe(3);
});
it("only executes whole command names at the start", () => {
  expect(parseCommand("/review @Claude\nsecurity")).toEqual({ name: "review", args: "@Claude\nsecurity" });
  expect(parseCommand("first\n/new")).toBeNull();
  expect(parseCommand("/Users/me")).toBeNull();
  expect(parseCommand("/tmp")).toBeNull();
  expect(parseCommand("/unknown")).toMatchObject({ name: "unknown" });
});
it("filters existing tests without constructing shell commands", () => {
  const command = { id: "t", cwd: "", source: "", label: "build", command: "pnpm run build" };
  expect(isTest(command)).toBe(false);
  for (const value of ["pnpm test:unit", "pytest", "cargo test --workspace", "./gradlew check"])
    expect(isTest({ ...command, command: value })).toBe(true);
});

it("keeps sent evidence accessible without repeating it in the visible question", () => {
  const message = "inspect @changes";
  expect(splitContext(withContext(message, "src/a.ts"))).toEqual({ message, context: "src/a.ts" });
  expect(withContext(message, "")).toBe(message);
  expect(splitContext("an ordinary message")).toEqual({ message: "an ordinary message" });
});
