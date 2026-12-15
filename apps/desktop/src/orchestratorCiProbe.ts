// Synthetic draft-only type check for the orchestrator CI recovery exercise.
type Receipt = { revision: number; status: "pending" | "passed" };
export const syntheticReceipt: Receipt = { revision: "1", status: "passed" };
