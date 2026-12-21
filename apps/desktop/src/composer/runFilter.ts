import type { ProjectRunCommand } from "../projectRunClient";

export const isTest = (command: ProjectRunCommand) =>
  /(?:\b(?:tests?|testing|vitest|jest|pytest|ctest|unittest|mocha|playwright|cypress|rspec|check|verify|lint)\b|测试|測試)/i.test(
    command.label + " " + command.command
  );
