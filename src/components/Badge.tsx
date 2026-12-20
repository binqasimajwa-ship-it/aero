import type { ReactNode } from "react";
import { MaterialIcon } from "./MaterialIcon";

type BadgeVariant = "success" | "warning" | "neutral" | "info" | "error";

interface BadgeProps {
  variant: BadgeVariant;
  children: ReactNode;
  /** Leading status dot (used by the connection status badge). */
  dot?: boolean;
  dotColorClass?: string;
  icon?: string;
  iconFilled?: boolean;
  className?: string;
  id?: string;
}

const VARIANT_CLASSES: Record<BadgeVariant, string> = {
  success: "bg-success-container text-on-success-container",
  warning: "bg-warning-container text-on-warning-container",
  neutral: "bg-surface-container text-on-surface-variant",
  info: "bg-cloud-tint text-on-cloud-tint",
  error: "bg-error-container text-on-error-container",
};

/** Rounded mono status pill used across the onboarding screens. */
export function Badge({
  variant,
  children,
  dot = false,
  dotColorClass,
  icon,
  iconFilled = false,
  className = "",
  id,
}: BadgeProps) {
  return (
    <span
      id={id}
      role="status"
      className={`inline-flex items-center justify-center${dot ? " gap-xs tabular-nums" : " gap-xs"} px-md py-xs rounded-full font-mono text-label-sm shrink-0 ${VARIANT_CLASSES[variant]}${className ? ` ${className}` : ""}`}
    >
      {dot ? (
        <span
          className={`inline-block w-1.5 h-1.5 rounded-full ${dotColorClass ?? "bg-primary"}`}
          aria-hidden="true"
        />
      ) : null}
      {icon ? <MaterialIcon name={icon} className="text-[15px]" filled={iconFilled} /> : null}
      {children}
    </span>
  );
}
