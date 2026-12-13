import { useCallback, useEffect, useState } from "react";
import { applyModelChange } from "../lib/pendingModel";

export function usePendingModel(initialModel: string, isStreaming: boolean) {
  const [selectedModel, setSelectedModel] = useState(initialModel);
  const [pendingModel, setPendingModel] = useState<string | null>(null);

  const handleModelChange = useCallback(
    (nextModel: string) => {
      const next = applyModelChange(
        { selectedModel, pendingModel },
        nextModel,
        isStreaming,
      );
      setSelectedModel(next.selectedModel);
      setPendingModel(next.pendingModel);
    },
    [isStreaming, pendingModel, selectedModel],
  );

  useEffect(() => {
    if (!isStreaming && pendingModel) {
      setSelectedModel(pendingModel);
      setPendingModel(null);
    }
  }, [isStreaming, pendingModel]);

  return { selectedModel, setSelectedModel, pendingModel, setPendingModel, handleModelChange };
}
