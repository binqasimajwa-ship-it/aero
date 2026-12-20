import type { ProviderDef } from "../types/domain";
import { MaterialIcon } from "./MaterialIcon";
import { ProviderIcon } from "./ProviderIcon";

interface ProviderCardProps {
  provider: ProviderDef;
  selected: boolean;
  onSelect: (id: ProviderDef["id"]) => void;
}

/**
 * Interactive provider card, matching the Stitch `card-interactive` variant.
 * Selected: primary border, cloud-tint focus ring, surface fill, filled check.
 */
export function ProviderCard({ provider, selected, onSelect }: ProviderCardProps) {
  const span = provider.id === "custom" ? " sm:col-span-2 lg:col-span-2" : "";
  const stateClasses = selected
    ? "bg-surface border border-primary ring-2 ring-cloud-tint"
    : "bg-surface-container-lowest border border-outline-variant hover:border-baby-sky hover:bg-surface";
  const iconBoxClasses = selected
    ? "bg-surface-container-lowest border border-outline-variant text-primary"
    : "bg-surface border border-outline-variant text-on-surface";

  return (
    <button
      type="button"
      data-provider={provider.id}
      aria-pressed={selected}
      onClick={() => onSelect(provider.id)}
      className={`provider-card text-left h-full rounded-md p-lg transition-colors duration-state-change cursor-pointer flex flex-col gap-sm focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary ${stateClasses}${span}`}
    >
      <div className="flex items-center justify-between gap-sm">
        <div className={`w-9 h-9 rounded border flex items-center justify-center ${iconBoxClasses}`}>
          <ProviderIcon provider={provider.id} />
        </div>
        {selected ? (
          <MaterialIcon name="check_circle" filled className="provider-check text-[18px] text-primary" />
        ) : null}
      </div>
      <div className="flex flex-col gap-xs">
        <h2 className="font-body text-title-md text-on-surface" data-design-text-token="title-md">
          {provider.id === "custom" ? "Custom OpenAI-compatible provider" : provider.id === "ollama" ? "Ollama (Local)" : provider.name}
        </h2>
        <p className="font-body text-body-sm text-on-surface-variant" data-design-text-token="body-sm">
          {provider.cardDescription}
        </p>
      </div>
    </button>
  );
}
