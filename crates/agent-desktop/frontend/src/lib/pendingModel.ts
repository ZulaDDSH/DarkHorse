export interface ModelSelectionState {
  selectedModel: string;
  pendingModel: string | null;
}

export function hasPendingModelSwitch(
  activeModel: string,
  pendingModel: string | null,
): boolean {
  return Boolean(pendingModel && pendingModel !== activeModel);
}

export function effectiveModel(
  activeModel: string,
  pendingModel: string | null,
): string {
  return pendingModel ?? activeModel;
}

export function modelPickerValue(
  activeModel: string,
  pendingModel: string | null,
): string {
  return pendingModel || activeModel;
}

export function pendingModelTooltip(
  activeModel: string,
  pendingModel: string | null,
  label: (model: string) => string = (m) => m,
): string | undefined {
  if (!hasPendingModelSwitch(activeModel, pendingModel)) return undefined;
  return `Current turn finishes on ${label(activeModel)}. Switches to ${label(pendingModel as string)} on your next turn.`;
}

export function applyModelChange(
  state: ModelSelectionState,
  nextModel: string,
  isStreaming: boolean,
): ModelSelectionState {
  if (isStreaming) {
    return { selectedModel: state.selectedModel, pendingModel: nextModel };
  }
  return { selectedModel: nextModel, pendingModel: null };
}

export function completeTurnModelTransition(
  state: ModelSelectionState,
  isStreaming: boolean,
): ModelSelectionState {
  if (!isStreaming && state.pendingModel) {
    return { selectedModel: state.pendingModel, pendingModel: null };
  }
  return state;
}

export function resolveModelChoices(
  options: readonly { value: string; label: string }[],
  availableModels: readonly string[],
  activeModel: string,
  pendingModel: string | null,
): { value: string; label: string }[] {
  const map = new Map<string, string>();
  for (const opt of options) {
    map.set(opt.value, opt.label);
  }
  for (const m of availableModels) {
    if (m && !map.has(m)) map.set(m, m);
  }
  if (activeModel && !map.has(activeModel)) map.set(activeModel, activeModel);
  if (pendingModel && !map.has(pendingModel)) map.set(pendingModel, pendingModel);
  return Array.from(map.entries()).map(([value, label]) => ({ value, label }));
}
