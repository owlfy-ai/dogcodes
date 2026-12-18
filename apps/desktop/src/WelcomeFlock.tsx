import type { ReactNode } from "react";
import type { supportedAgents } from "./AgentWelcome";

// Ground positions and sprite widths in the 1024 × 1536 valley illustration.
// Draw order follows the slope, independently of discovery or picker preferences.
type Pose = "grazing" | "walking" | "nibbling" | "looking";
type Placement = [x: number, y: number, width: number, pose: Pose, faceRight?: boolean];
const flock: Record<typeof supportedAgents[number]["id"], Placement> = {
  "qoder-cn":         [910,  862,  80, "grazing"],
  workbuddy:          [794,  888,  90, "walking", true],
  muse:               [571,  869,  84, "nibbling"],
  pi:                 [469,  902,  92, "looking"],
  qoder:              [947,  960, 104, "looking"],
  zcode:              [837,  992, 112, "grazing"],
  codebuddy:          [662,  966, 110, "walking", true],
  kiro:               [458, 1012, 107, "grazing"],
  "minimax-code":     [566, 1034, 113, "nibbling", true],
  opencode:           [922, 1099, 148, "nibbling", true],
  "deepseek-harness": [478, 1132, 143, "walking", true],
  kimi:               [720, 1069, 132, "looking", true],
  antigravity:        [624, 1154, 154, "grazing"],
  grok:               [801, 1213, 164, "walking"],
  codex:              [550, 1295, 195, "looking"],
  "claude-code":      [890, 1348, 211, "grazing", true],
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
          style={{
            left: `${100 * x / 1024}%`, top: `${100 * y / 1536}%`,
            width: `${100 * width / 1024}%`, zIndex: y,
            // Let the distant sheep pick up a little of the pasture's colour.
            opacity: width < 100 ? 0.86 : width < 140 ? 0.93 : 1,
          }}>
          {renderIcon(id)}
        </span>;
      })}
    </div>
  </div>;
}
