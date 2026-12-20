import type { ProviderId } from "../types/domain";

interface ProviderIconProps {
  provider: ProviderId;
  className?: string;
}

/**
 * Provider glyphs transcribed 1:1 from the Stitch provider cards.
 * Stroke-based, 24x24 viewBox, currentColor.
 */
export function ProviderIcon({ provider, className = "w-5 h-5" }: ProviderIconProps) {
  const shared = {
    className,
    viewBox: "0 0 24 24",
    fill: "none",
    stroke: "currentColor",
    strokeWidth: 1.75,
    "aria-hidden": true,
  } as const;

  switch (provider) {
    case "openai":
      return (
        <svg {...shared}>
          <circle cx="12" cy="12" r="4" />
          <path d="M12 2v4M12 18v4M4.93 4.93l2.83 2.83M16.24 16.24l2.83 2.83M2 12h4M18 12h4M4.93 19.07l2.83-2.83M16.24 7.76l2.83-2.83" />
        </svg>
      );
    case "gemini":
      return (
        <svg {...shared}>
          <path d="M12 2L14.8 9.2L22 12L14.8 14.8L12 22L9.2 14.8L2 12L9.2 9.2L12 2Z" />
        </svg>
      );
    case "anthropic":
      return (
        <svg {...shared}>
          <path d="M7 19L12 5l5 14M9.5 13.5h5" />
        </svg>
      );
    case "openrouter":
      return (
        <svg {...shared}>
          <circle cx="5" cy="12" r="2" />
          <circle cx="19" cy="6" r="2" />
          <circle cx="19" cy="18" r="2" />
          <path d="M7 12h4l6-6M11 12l6 6" />
        </svg>
      );
    case "nvidia":
      return (
        <svg {...shared}>
          <rect x="4" y="4" width="16" height="16" rx="3" />
          <path d="M8 12h8M12 8v8" />
        </svg>
      );
    case "ollama":
      return (
        <svg {...shared}>
          <rect x="3" y="4" width="18" height="12" rx="2" />
          <path d="M8 20h8M12 16v4" />
        </svg>
      );
    case "custom":
      return (
        <svg {...shared}>
          <path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71" />
          <path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71" />
        </svg>
      );
  }
}
