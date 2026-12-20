import { describe, expect, it } from "vitest";
import {
  canEnterStep,
  createInitialState,
  onboardingReducer,
  requiredPermissionsEnabled,
  type OnboardingAction,
} from "./onboardingReducer";

function run(actions: OnboardingAction[], start = createInitialState("2026-01-01T00:00:00.000Z")) {
  return actions.reduce(onboardingReducer, start);
}

describe("onboardingReducer", () => {
  it("starts at Welcome with OpenAI pre-selected and nothing verified", () => {
    const s = createInitialState("2026-01-01T00:00:00.000Z");
    expect(s.step).toBe(0);
    expect(s.provider).toBe("openai");
    expect(s.model).toBe("gpt-6.3-astra");
    expect(s.verified).toBe(false);
    expect(s.completed).toBe(false);
    expect(s.permissions).toEqual({ screenCapture: false, mouseKeyboard: false, accessibility: false, microphone: false });
  });

  it("moves Welcome -> Providers", () => {
    const s = run([{ type: "GO_TO_STEP", step: 1 }]);
    expect(s.step).toBe(1);
    expect(s.updatedAt).not.toBe("2026-01-01T00:00:00.000Z");
  });

  it("blocks Providers -> Permissions until the connection is verified", () => {
    const blocked = run([{ type: "GO_TO_STEP", step: 1 }, { type: "GO_TO_STEP", step: 2 }]);
    expect(blocked.step).toBe(1);
    const allowed = run([
      { type: "GO_TO_STEP", step: 1 },
      { type: "SET_VERIFIED", verified: true },
      { type: "GO_TO_STEP", step: 2 },
    ]);
    expect(allowed.step).toBe(2);
  });

  it("blocks Permissions -> Summary until both required permissions are enabled", () => {
    const atPermissions = run([
      { type: "GO_TO_STEP", step: 1 },
      { type: "SET_VERIFIED", verified: true },
      { type: "GO_TO_STEP", step: 2 },
    ]);
    const none = onboardingReducer(atPermissions, { type: "GO_TO_STEP", step: 3 });
    expect(none.step).toBe(2);

    const one = onboardingReducer(atPermissions, { type: "TOGGLE_PERMISSION", permission: "screenCapture" });
    expect(onboardingReducer(one, { type: "GO_TO_STEP", step: 3 }).step).toBe(2);

    const two = onboardingReducer(one, { type: "TOGGLE_PERMISSION", permission: "mouseKeyboard" });
    expect(onboardingReducer(two, { type: "GO_TO_STEP", step: 3 }).step).toBe(3);
    expect(requiredPermissionsEnabled(two.permissions)).toBe(true);
  });

  it("treats Windows Accessibility as optional", () => {
    const s = run([
      { type: "GO_TO_STEP", step: 1 },
      { type: "SET_VERIFIED", verified: true },
      { type: "GO_TO_STEP", step: 2 },
      { type: "TOGGLE_PERMISSION", permission: "screenCapture" },
      { type: "TOGGLE_PERMISSION", permission: "mouseKeyboard" },
      { type: "GO_TO_STEP", step: 3 },
    ]);
    expect(s.step).toBe(3);
    expect(s.permissions.accessibility).toBe(false);
  });

  it("asks for the Microphone as an optional permission that never blocks Continue", () => {
    const micOnly = run([
      { type: "GO_TO_STEP", step: 1 },
      { type: "SET_VERIFIED", verified: true },
      { type: "GO_TO_STEP", step: 2 },
      { type: "TOGGLE_PERMISSION", permission: "screenCapture" },
      { type: "TOGGLE_PERMISSION", permission: "mouseKeyboard" },
      { type: "TOGGLE_PERMISSION", permission: "microphone" },
      { type: "GO_TO_STEP", step: 3 },
    ]);
    expect(micOnly.step).toBe(3);
    expect(micOnly.permissions.microphone).toBe(true);
    expect(micOnly.permissions.accessibility).toBe(false);

    // Microphone alone does not satisfy the two required permissions.
    const missingRequired = run([
      { type: "GO_TO_STEP", step: 1 },
      { type: "SET_VERIFIED", verified: true },
      { type: "GO_TO_STEP", step: 2 },
      { type: "TOGGLE_PERMISSION", permission: "microphone" },
      { type: "GO_TO_STEP", step: 3 },
    ]);
    expect(missingRequired.step).toBe(2);
    expect(missingRequired.permissions.microphone).toBe(true);
  });

  it("allows navigating backwards freely", () => {
    const s = run([
      { type: "GO_TO_STEP", step: 1 },
      { type: "SET_VERIFIED", verified: true },
      { type: "GO_TO_STEP", step: 2 },
      { type: "TOGGLE_PERMISSION", permission: "screenCapture" },
      { type: "TOGGLE_PERMISSION", permission: "mouseKeyboard" },
      { type: "GO_TO_STEP", step: 3 },
      { type: "GO_TO_STEP", step: 1 },
    ]);
    expect(s.step).toBe(1);
    expect(s.verified).toBe(true);
  });

  it("selecting a provider swaps model/base URL defaults and clears verification", () => {
    const verified = run([{ type: "SET_VERIFIED", verified: true }]);
    const s = onboardingReducer(verified, {
      type: "SELECT_PROVIDER",
      provider: "ollama",
      model: "qwen2.5:14b",
      baseUrl: "http://localhost:11434/v1",
    });
    expect(s.provider).toBe("ollama");
    expect(s.model).toBe("qwen2.5:14b");
    expect(s.baseUrl).toBe("http://localhost:11434/v1");
    expect(s.verified).toBe(false);
  });

  it("re-selecting the current provider is a no-op (keeps verification and edits)", () => {
    const state = run([
      { type: "SET_VERIFIED", verified: true },
      { type: "SET_MODEL", model: "gpt-4o" },
    ]);
    const s = onboardingReducer(state, { type: "SELECT_PROVIDER", provider: "openai", model: "gpt-4.1", baseUrl: null });
    expect(s).toBe(state);
  });

  it("editing the model or Base URL clears verification", () => {
    const verified = run([{ type: "SET_VERIFIED", verified: true }]);
    expect(onboardingReducer(verified, { type: "SET_MODEL", model: "o3-mini" }).verified).toBe(false);
    const s = onboardingReducer(verified, { type: "SET_BASE_URL", baseUrl: "https://proxy.example.com/v1" });
    expect(s.verified).toBe(false);
    expect(s.baseUrl).toBe("https://proxy.example.com/v1");
  });

  it("toggling the same permission twice restores it", () => {
    const once = run([{ type: "TOGGLE_PERMISSION", permission: "accessibility" }]);
    expect(once.permissions.accessibility).toBe(true);
    const twice = onboardingReducer(once, { type: "TOGGLE_PERMISSION", permission: "accessibility" });
    expect(twice.permissions.accessibility).toBe(false);
  });

  it("LAUNCHED adopts the backend state verbatim", () => {
    const launched = { ...createInitialState(), completed: true, launchedAt: "2026-01-02T00:00:00.000Z", step: 3 as const };
    expect(onboardingReducer(createInitialState(), { type: "LAUNCHED", state: launched })).toBe(launched);
  });

  it("REPLAY returns to Welcome, keeps choices and requires re-verification", () => {
    const finished = {
      ...run([
        { type: "GO_TO_STEP", step: 1 },
        { type: "SET_VERIFIED", verified: true },
        { type: "GO_TO_STEP", step: 2 },
        { type: "TOGGLE_PERMISSION", permission: "screenCapture" },
        { type: "TOGGLE_PERMISSION", permission: "mouseKeyboard" },
        { type: "TOGGLE_PERMISSION", permission: "accessibility" },
        { type: "GO_TO_STEP", step: 3 },
      ]),
      completed: true,
      launchedAt: "2026-01-02T00:00:00.000Z",
    };
    const s = onboardingReducer(finished, { type: "REPLAY" });
    expect(s.step).toBe(0);
    expect(s.completed).toBe(false);
    expect(s.launchedAt).toBeNull();
    expect(s.verified).toBe(false);
    expect(s.permissions).toEqual({ screenCapture: true, mouseKeyboard: true, accessibility: true, microphone: false });
  });

  it("RESET wipes everything back to a fresh state", () => {
    const s = run([{ type: "GO_TO_STEP", step: 1 }, { type: "SET_VERIFIED", verified: true }, { type: "RESET" }]);
    expect(s.step).toBe(0);
    expect(s.verified).toBe(false);
    expect(s.permissions).toEqual({ screenCapture: false, mouseKeyboard: false, accessibility: false, microphone: false });
    expect(s.provider).toBe("openai");
  });
});

describe("canEnterStep", () => {
  it("always allows Welcome and Providers", () => {
    const s = createInitialState();
    expect(canEnterStep(s, 0)).toBe(true);
    expect(canEnterStep(s, 1)).toBe(true);
    expect(canEnterStep(s, 2)).toBe(false);
    expect(canEnterStep(s, 3)).toBe(false);
  });
});
