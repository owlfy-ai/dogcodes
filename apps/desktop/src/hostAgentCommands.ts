/** Which agents a server can run, and what its shell runs to sign in to one. */

/** Packaged as a desktop application, with no CLI of its own to install. */
const NOT_ON_SERVERS = new Set(["zcode"]);
export const runsOnServers = (providerId: string) => !NOT_ON_SERVERS.has(providerId);

const LOGIN: Record<string, string[]> = {
  codex: ["login"], cursor: ["login"], grok: ["login"], muse: ["login"], kimi: ["login"], kiro: ["login"],
  "claude-code": ["auth", "login"], opencode: ["auth", "login"],
  qoder: ["login"], "qoder-cn": ["login"], "minimax-code": ["login"],
};
const quoted = (value: string) => /^[\w./:=@%+-]+$/.test(value) ? value : `'${value.replaceAll("'", "'\\''")}'`;
/** WorkBuddy signs CodeBuddy's CLI in to its own profile, leaving CodeBuddy's login alone, and on
 * WorkBuddy's own service and login page. Keep in step with `WORKBUDDY_ACCOUNT` in the runtime crate. */
const WORKBUDDY_PRODUCT = '{"networkEnvironment":"internal","endpoint":"https://www.workbuddy.cn","authentication":{"attributes":{"platform":"workbuddy"}}}';
const WORKBUDDY_PROFILE = [
  "env -u CODEBUDDY_API_KEY -u CODEBUDDY_AUTH_TOKEN -u ACC_PRODUCT_CONFIG_PATH -u ACC_PRODUCT_CONFIG_V2 -u ACC_PRODUCT_CONFIG",
  'CODEBUDDY_CONFIG_DIR="$HOME/.workbuddy-cli" CODEBUDDY_AUTH_FILE_PATH="$HOME/.workbuddy-cli/auth/workbuddy.info"',
  `ACC_PRODUCT_CONFIG_V3='${WORKBUDDY_PRODUCT}'`,
].join(" ");
/** Agents without a login command sign in from their own interface, so that's what starts. */
export const loginCommand = (providerId: string, executable: string) => [
  ...(providerId === "workbuddy" ? [WORKBUDDY_PROFILE] : []), quoted(executable), ...(LOGIN[providerId] ?? []),
].join(" ");
