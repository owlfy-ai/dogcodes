import { expect, it } from "vitest";
import { loginCommand } from "./hostAgentCommands";

it("signs WorkBuddy in to its own CLI profile on a server, leaving CodeBuddy's login alone", () => {
  expect(loginCommand("codebuddy", "/usr/local/bin/codebuddy")).toBe("/usr/local/bin/codebuddy");
  expect(loginCommand("workbuddy", "/usr/local/bin/codebuddy")).toBe(
    "env -u CODEBUDDY_API_KEY -u CODEBUDDY_AUTH_TOKEN -u ACC_PRODUCT_CONFIG_PATH -u ACC_PRODUCT_CONFIG_V2 -u ACC_PRODUCT_CONFIG "
    + 'CODEBUDDY_CONFIG_DIR="$HOME/.workbuddy-cli" CODEBUDDY_AUTH_FILE_PATH="$HOME/.workbuddy-cli/auth/workbuddy.info" '
    + `ACC_PRODUCT_CONFIG_V3='{"networkEnvironment":"internal","endpoint":"https://www.workbuddy.cn","authentication":{"attributes":{"platform":"workbuddy"}}}' `
    + "/usr/local/bin/codebuddy",
  );
});
