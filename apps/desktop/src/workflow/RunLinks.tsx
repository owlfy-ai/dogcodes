import type { TaskSummary } from "@dogcodes/protocol";
import { pendingAction, type NodeInfo } from "./workflowGraph";

// X coordinates use the same 1000-unit grid in every gap and stage. A route
// can span multiple rows without measuring the height of expanded reports.
interface Port {
  info?: NodeInfo;
  depth: number;
  x: number;
  count: number;
}
interface Route {
  from: Port;
  to: Port;
  lane?: number;
  orderOnly: boolean;
}

export function routeWorkflow(stages: NodeInfo[][], output: NodeInfo[]) {
  const ports = new Map<string, Port>();
  for (const row of stages) {
    row.forEach((info, i) =>
      ports.set(info.node.id, {
        info,
        depth: info.depth,
        count: row.length,
        x: (1000 * (i + 0.5)) / row.length,
      })
    );
  }
  const gaps: Route[][] = Array.from({ length: stages.length + 1 }, () => []);
  const rails: Route[][] = stages.map(() => []);
  // Only an adjacent dependency can use a direct curve. Take longer
  // connections around the intervening cards, on the receiving side.
  function connect(from: Port, to: Port) {
    if (from.depth >= to.depth) return;
    const orderOnly = !!(from.info && to.info && !to.info.node.inputs?.includes(from.info.node.id));
    const route: Route = { from, to, orderOnly };
    if (to.depth > from.depth + 1) {
      const left = to.x === 500 ? from.x <= 500 : to.x < 500;
      const clearance = stages.slice(from.depth + 1, to.depth).every((row) => row.length === 1) ? 72 : 0;
      route.lane = left ? clearance : 1000 - clearance;
      for (let i = from.depth + 1; i < to.depth; i++) rails[i].push(route);
    }
    for (let i = from.depth + 1; i <= to.depth; i++) gaps[i].push(route);
  }
  for (const to of ports.values()) {
    if (!to.info?.dependencies.length) connect({ depth: -1, x: 500, count: 1 }, to);
    else
      for (const id of to.info.dependencies) {
        const from = ports.get(id);
        if (from) connect(from, to);
      }
  }
  for (const info of output) {
    const from = ports.get(info.node.id);
    if (from) connect(from, { depth: stages.length, x: 500, count: 1 });
  }
  return { gaps, rails };
}

export function RunLinks({
  routes,
  depth,
  live,
  tasks,
  rail = false,
}: {
  routes: Route[];
  depth: number;
  live: boolean;
  tasks?: TaskSummary[];
  rail?: boolean;
}) {
  if (!routes.length) return null;
  // Four or more cards use a wrapped grid at any width.
  const span = (route: Route) => Math.min(4, Math.max(route.from.count, route.to.count));
  const adjacent = routes.find((route) => route.lane === undefined);
  return (
    <svg
      className={rail ? "br-links br-rail" : "br-links"}
      viewBox="0 0 1000 36"
      preserveAspectRatio="none"
      aria-hidden="true"
    >
      {adjacent && <path data-span={span(adjacent)} className="br-group-arrow" d="M490 13l10 10 10-10" />}
      {routes.map((route, i) => {
        const { from, to, lane, orderOnly } = route;
        const edge = to.info ?? from.info;
        const active = live && edge?.state === "running" && !pendingAction(edge.latest, tasks);
        const done = from.info ? from.info.state === "succeeded" : to.info?.state === "succeeded";
        const enters = !rail && depth === to.depth;
        const offset = lane === undefined ? 0 : lane < 500 ? -48 : 48;
        const leaves = !rail && depth === from.depth + 1;
        const start = leaves ? from.x + offset : lane;
        const end = enters ? to.x + offset : lane ?? to.x;
        const path =
          !enters && !leaves
            ? `M${lane} 0V36`
            : `M${start} 0 V4 C${start} 24 ${end} 12 ${end} 31${enters ? "" : " V36"}`;
        return (
          <g
            key={i}
            data-span={span(route)}
            data-from={from.info?.node.id}
            data-to={to.info?.node.id}
            data-via={lane === undefined ? undefined : "side"}
            data-order={orderOnly || undefined}
            data-state={active ? "running" : done ? "succeeded" : "waiting"}
          >
            <path d={path} />
            {active && <path d={path} className="br-current" />}
            {enters && <path className="br-arrow" d={`M${end - 5} 27 l5 5 5-5`} />}
          </g>
        );
      })}
    </svg>
  );
}
