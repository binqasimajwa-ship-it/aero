import type { ReactNode } from "react";
import type { PermissionDef, PermissionId } from "../types/domain";
import { Badge } from "./Badge";
import { Button } from "./Button";
import { MaterialIcon } from "./MaterialIcon";

interface PermissionCardProps {
  permission: PermissionDef;
  /** Stitch illustration. Omit when supplying `illustration` instead. */
  image?: string;
  /** Custom illustration (Microphone card) drawn in the same visual language. */
  illustration?: ReactNode;
  enabled: boolean;
  onToggle: (id: PermissionId) => void;
}

/**
 * Permission card from `Onboarding 3/code.html`.
 * Disabled: Required (warning) for required cards, Recommended (info) for the
 * optional microphone, Not Enabled (neutral) for Windows Accessibility.
 * Enabled: success badge + success button.
 */
export function PermissionCard({ permission, image, illustration, enabled, onToggle }: PermissionCardProps) {
  const badgeVariant = enabled
    ? "success"
    : permission.required
      ? "warning"
      : permission.recommended
        ? "info"
        : "neutral";
  const badgeLabel = enabled
    ? "Enabled"
    : permission.required
      ? "Required"
      : permission.recommended
        ? "Recommended"
        : "Not Enabled";
  const cardState = enabled ? "border-baby-sky bg-surface" : "border-outline-variant bg-surface-container-lowest";

  return (
    <article
      data-permission={permission.id}
      className={`permission-card h-full border rounded-md p-lg flex flex-col justify-between gap-md transition-colors duration-state-change ${cardState}`}
    >
      <div className="flex flex-col gap-md">
        <div className="flex items-center justify-between gap-sm">
          <div className="w-10 h-10 rounded bg-surface border border-outline-variant flex items-center justify-center text-primary">
            <MaterialIcon name={permission.icon} className="text-[20px]" />
          </div>
          <Badge variant={badgeVariant}>{badgeLabel}</Badge>
        </div>

        <div className="rounded overflow-hidden border border-outline-variant bg-surface">
          {illustration ?? (
            <img
              src={image}
              alt={permission.description}
              draggable={false}
              className="w-full h-36 object-cover object-center"
            />
          )}
        </div>

        <div className="flex flex-col gap-xs">
          <h2 className="font-body text-title-md text-on-surface" data-design-text-token="title-md">
            {permission.title}
          </h2>
          <p className="font-body text-body-md text-on-surface-variant text-pretty" data-design-text-token="body-md">
            {permission.description}
          </p>
        </div>
      </div>

      <footer className="pt-xs">
        {enabled ? (
          <Button
            variant="success"
            block
            iconLeft="check_circle"
            aria-pressed={true}
            aria-label={`${permission.title} enabled. Click to disable.`}
            onClick={() => onToggle(permission.id)}
          >
            Enabled
          </Button>
        ) : (
          <Button
            variant="secondary"
            block
            iconLeft={permission.buttonIcon}
            aria-pressed={false}
            aria-label={permission.enableLabel}
            onClick={() => onToggle(permission.id)}
          >
            {permission.enableLabel}
          </Button>
        )}
      </footer>
    </article>
  );
}
