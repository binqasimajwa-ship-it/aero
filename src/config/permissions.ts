import type { PermissionDef, PermissionId } from "../types/domain";

/**
 * Permission cards. The first three are transcribed from
 * `Onboarding 3/code.html`; Microphone is AERO's own fourth card for voice
 * commands, built in the same visual language.
 */
export const PERMISSION_ORDER: PermissionId[] = [
  "screenCapture",
  "mouseKeyboard",
  "accessibility",
  "microphone",
];

export const PERMISSIONS: Record<PermissionId, PermissionDef> = {
  screenCapture: {
    id: "screenCapture",
    title: "Screen Capture",
    description: "Allows AERO to see and understand your screen.",
    enableLabel: "Enable Screen Capture",
    icon: "screenshot_monitor",
    buttonIcon: "visibility",
    required: true,
    summaryTitle: "Screen Capture",
    summaryHint: "Visual desktop context",
    summaryIcon: "screenshot_monitor",
  },
  mouseKeyboard: {
    id: "mouseKeyboard",
    title: "Mouse & Keyboard Control",
    description: "Allows AERO to interact with applications and perform actions.",
    enableLabel: "Enable Controls",
    icon: "mouse",
    buttonIcon: "ads_click",
    required: true,
    summaryTitle: "Mouse & Keyboard",
    summaryHint: "Input & action control",
    summaryIcon: "mouse",
  },
  accessibility: {
    id: "accessibility",
    title: "Windows Accessibility",
    description: "Allows AERO to understand application elements and interface structure.",
    enableLabel: "Enable Accessibility",
    icon: "accessibility_new",
    buttonIcon: "account_tree",
    required: false,
    summaryTitle: "Windows Accessibility",
    summaryHint: "UI element structure",
    summaryIcon: "accessibility_new",
  },
  microphone: {
    id: "microphone",
    title: "Microphone",
    description: "Allows AERO to hear your voice commands when you talk to the launcher.",
    enableLabel: "Enable Microphone",
    icon: "mic",
    buttonIcon: "mic",
    required: false,
    recommended: true,
    summaryTitle: "Microphone",
    summaryHint: "Voice commands in the launcher",
    summaryIcon: "mic",
  },
};

/** The two permissions marked "Required" in the Stitch design. */
export const REQUIRED_PERMISSIONS: PermissionId[] = PERMISSION_ORDER.filter(
  (id) => PERMISSIONS[id].required,
);

export const EMPTY_PERMISSIONS: Record<PermissionId, boolean> = {
  screenCapture: false,
  mouseKeyboard: false,
  accessibility: false,
  microphone: false,
};
