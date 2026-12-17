import type { ReactNode } from "react";
import type { supportedAgents } from "./AgentWelcome";

// Ground positions and sprite widths in the 1024 × 1536 valley illustration.
// Draw order follows the slope, independently of discovery or picker preferences.
type Pose = "grazing" | "walking" | "nibbling" | "looking";
type Placement = [x: number, y: number, width: number, pose: Pose, faceRight?: boolean];
const flock: Record<typeof supportedAgents[number]["id"], Placement> = {
  "qoder-cn":         [942, 1048,  88, "grazing"],
  workbuddy:          [852, 1067,  90, "walking", true],
  muse:               [720, 1071,  91, "nibbling"],
  pi:                 [613, 1098,  93, "looking"],
  qoder:              [956, 1127, 101, "looking"],
  zcode:              [813, 1143, 107, "grazing"],
  codebuddy:          [709, 1159, 100, "walking", true],
  kiro:               [493, 1161, 109, "grazing"],
  "minimax-code":     [601, 1172, 103, "nibbling", true],
  opencode:           [933, 1222, 139, "nibbling", true],
  "deepseek-harness": [496, 1234, 128, "walking", true],
  kimi:               [761, 1238, 129, "looking"],
  antigravity:        [649, 1255, 135, "grazing"],
  grok:               [912, 1340, 164, "walking"],
  codex:              [518, 1353, 188, "looking"],
  "claude-code":      [729, 1384, 188, "grazing", true],
};

export function WelcomeFlock({ agents, renderIcon }: {
  agents: typeof supportedAgents;
  renderIcon: (id: string) => ReactNode;
}) {
  return <div className="welcome-landscape" aria-hidden="true">
    <div className="welcome-hillside">
      {agents.map(({ id, name }) => {
        const [x, y, width, pose, faceRight] = flock[id];
        return <span key={id} data-agent={id} data-tooltip={name}
          className={`welcome-sheep ${pose}${faceRight ? " facing-right" : ""}`}
          style={{ left: `${100 * x / 1024}%`, top: `${100 * y / 1536}%`, width: `${100 * width / 1024}%`, zIndex: y }}>
          {renderIcon(id)}
        </span>;
      })}
    </div>
  </div>;
}
