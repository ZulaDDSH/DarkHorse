import { describe, expect, it } from "vitest";
import {
  applyModelChange,
  completeTurnModelTransition,
  effectiveModel,
  hasPendingModelSwitch,
  modelPickerValue,
  pendingModelTooltip,
} from "../lib/pendingModel";

describe("mid-turn model switch pending-model state", () => {
  it("detects a pending switch only when the pending model differs", () => {
    expect(hasPendingModelSwitch("model-a", "model-b")).toBe(true);
    expect(hasPendingModelSwitch("model-a", "model-a")).toBe(false);
    expect(hasPendingModelSwitch("model-a", null)).toBe(false);
  });

  it("produces no tooltip without a pending switch", () => {
    expect(pendingModelTooltip("model-a", null)).toBeUndefined();
    expect(pendingModelTooltip("model-a", "model-a")).toBeUndefined();
  });

  it("produces a tooltip naming the current and pending models", () => {
    const tooltip = pendingModelTooltip("model-a", "model-b");
    expect(tooltip).toBeDefined();
    expect(tooltip).toContain("model-a");
    expect(tooltip).toContain("model-b");
    expect(tooltip).toContain("next turn");
  });

  it("passes tooltip models through the label formatter", () => {
    const labels: Record<string, string> = { "model-a": "Model A", "model-b": "Model B" };
    const tooltip = pendingModelTooltip("model-a", "model-b", (m) => labels[m] ?? m);
    expect(tooltip).toContain("Model A");
    expect(tooltip).toContain("Model B");
  });

  it("queues the new model as pending while streaming", () => {
    const next = applyModelChange(
      { selectedModel: "model-a", pendingModel: null },
      "model-b",
      true,
    );
    expect(next.selectedModel).toBe("model-a");
    expect(next.pendingModel).toBe("model-b");
    expect(hasPendingModelSwitch(next.selectedModel, next.pendingModel)).toBe(true);
  });

  it("applies the new model immediately when not streaming", () => {
    const next = applyModelChange(
      { selectedModel: "model-a", pendingModel: "model-c" },
      "model-b",
      false,
    );
    expect(next.selectedModel).toBe("model-b");
    expect(next.pendingModel).toBeNull();
  });

  it("reports the pending model as the effective and picker value", () => {
    expect(effectiveModel("model-a", "model-b")).toBe("model-b");
    expect(effectiveModel("model-a", null)).toBe("model-a");
    expect(modelPickerValue("model-a", "model-b")).toBe("model-b");
    expect(modelPickerValue("model-a", null)).toBe("model-a");
  });

  it("keeps the pending model while the turn is still streaming", () => {
    const state = { selectedModel: "model-a", pendingModel: "model-b" };
    expect(completeTurnModelTransition(state, true)).toEqual(state);
    expect(pendingModelTooltip(state.selectedModel, state.pendingModel)).toBeDefined();
  });

  it("promotes the pending model once streaming ends", () => {
    const state = { selectedModel: "model-a", pendingModel: "model-b" };
    const next = completeTurnModelTransition(state, false);
    expect(next.selectedModel).toBe("model-b");
    expect(next.pendingModel).toBeNull();
    expect(pendingModelTooltip(next.selectedModel, next.pendingModel)).toBeUndefined();
  });

  it("walks a full mid-turn switch sequence", () => {
    let state = { selectedModel: "model-a", pendingModel: null as string | null };
    state = applyModelChange(state, "model-b", true);
    expect(state).toEqual({ selectedModel: "model-a", pendingModel: "model-b" });
    expect(effectiveModel(state.selectedModel, state.pendingModel)).toBe("model-b");
    state = completeTurnModelTransition(state, true);
    expect(state.selectedModel).toBe("model-a");
    state = completeTurnModelTransition(state, false);
    expect(state).toEqual({ selectedModel: "model-b", pendingModel: null });
  });
});
