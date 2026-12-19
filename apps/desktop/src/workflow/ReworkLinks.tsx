import { useLayoutEffect, useRef } from "react";
import type { Workflow } from "./types";

export function latestRework(flow?: Workflow) {
  const history = flow?.desk?.history.filter((entry) => entry.decision.action === "repair") ?? [];
  const latest = history.at(-1);
  if (!flow) return null;
  if (!latest || flow.delivery?.feedback.at(-1)?.startsWith("Review · ")) {
    const delivery = flow.delivery;
    const reason = delivery?.feedback.at(-1)?.replace(/^Review · [a-f0-9]+\n/, "");
    if (!reason || !delivery?.reworkOwners?.length) return null;
    return { round: delivery.round - 1, owners: delivery.reworkOwners, sources: [], reason, user: delivery.feedback.at(-1)?.startsWith("Review · ") };
  }
  const { signal } = latest.wake;
  const sources = signal.tasks ? Object.keys(signal.tasks)
    : signal.review ? flow.plan.nodes.filter((node) => node.kind === "review").map((node) => node.id)
    : [];
  return {
    user: false,
    round: Math.max(history.length, (flow.delivery?.round ?? 1) - 1),
    owners: latest.decision.owners,
    sources,
    reason: latest.decision.summary,
  };
}

// Route the latest feedback outside the forward-only dependency graph.
// Measure actual cards so wrapped rows and open reports keep their endpoints.
export function ReworkLinks({ repair }: { repair: NonNullable<ReturnType<typeof latestRework>> }) {
  const ref = useRef<SVGSVGElement>(null);
  useLayoutEffect(() => {
    const svg = ref.current;
    const map = svg?.parentElement;
    if (!svg || !map) return;
    const nodes = new Map(Array.from(map.querySelectorAll<HTMLElement>("[data-node]"), (el) => [el.dataset.node, el]));
    const draw = () => {
      const box = svg.getBoundingClientRect();
      for (const group of svg.querySelectorAll<SVGGElement>("g")) {
        const source = group.dataset.from ? nodes.get(group.dataset.from) : map.querySelector(".br-collect");
        const target = nodes.get(group.dataset.to);
        if (!source || !target) continue;
        const a = source.getBoundingClientRect();
        const b = target.getBoundingClientRect();
        // Enter from the side whenever that lane is clear. For a second
        // parallel column, cross above/below the row instead of covering text.
        const hasLeftCard = (rect: DOMRect) => [...nodes.values()].some((card) => {
          const r = card.getBoundingClientRect();
          return r.right <= rect.left && r.top < rect.bottom && rect.top < r.bottom;
        });
        const top = hasLeftCard(a);
        const bottom = hasLeftCard(b);
        const badge = target.querySelector(".br-rework summary")?.getBoundingClientRect() ?? b;
        const x = a.left - box.left + (top ? 18 : 0);
        const y = a.top - box.top + (top ? -6 : source === target ? 22 : a.height / 2);
        const u = b.left - box.left + (bottom ? 18 : 0);
        const v = bottom ? b.bottom - box.top + 6 : badge.top - box.top + badge.height / 2;
        const dy = Math.sign(v - y) * Math.min(6, Math.abs(v - y) / 2);
        const start = top ? `M${x} ${y + 6} v-6` : `M${x} ${y}`;
        const arrow = bottom ? "v-6 m-4 4 l4 -4 4 4" : "m-5 -4 l5 4 -5 4";
        group.querySelector("path")!.setAttribute("d",
          `${start} H15 Q9 ${y} 9 ${y + dy} V${v - dy} Q9 ${v} 15 ${v} H${u} ${arrow}`);
      }
    };
    draw();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(draw);
    observer.observe(map);
    for (const card of nodes.values()) observer.observe(card);
    return () => observer.disconnect();
  }, [repair]);
  return (
    <svg ref={ref} className="br-return" aria-hidden="true">
      {(repair.sources.length ? repair.sources : [""]).flatMap((from) =>
        repair.owners.map((to) => (
          <g key={from + ":" + to} data-from={from} data-to={to}><path /></g>
        ))
      )}
    </svg>
  );
}
