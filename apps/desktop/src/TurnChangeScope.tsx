import { createContext, useContext, useEffect, useState, type ReactNode } from "react";

// Each turn can have a saved artifact even when no files changed. Let the
// verified, attribution-filtered summary drive the actions without a second read.
const ChangeCount = createContext<React.Dispatch<React.SetStateAction<number>> | null>(null);

export function TurnChangeScope({ children, actions }: {
  children: ReactNode;
  actions: (hasChanges: boolean) => ReactNode;
}) {
  const [count, setCount] = useState(0);
  return <ChangeCount.Provider value={setCount}>{children}{actions(count > 0)}</ChangeCount.Provider>;
}

export function useTurnChangeSummary(hasFiles: boolean) {
  const setCount = useContext(ChangeCount);
  useEffect(() => {
    if (!hasFiles || !setCount) return;
    setCount(n => n + 1);
    return () => setCount(n => n - 1);
  }, [hasFiles, setCount]);
}
