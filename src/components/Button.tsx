import type { ButtonHTMLAttributes } from "react";
import { MaterialIcon } from "./MaterialIcon";

type ButtonVariant = "primary" | "secondary" | "outline" | "success" | "small" | "danger" | "destructive";
type ButtonSize = "compact" | "regular";

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  iconLeft?: string;
  iconRight?: string;
  iconFilled?: boolean;
  /** Shows a spinning progress icon and disables the button. */
  loading?: boolean;
  block?: boolean;
}

const BASE =
  "inline-flex items-center justify-center rounded font-body text-label-lg transition-colors duration-state-change focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary disabled:cursor-not-allowed disabled:opacity-50 disabled:shadow-none";

const VARIANTS: Record<ButtonVariant, string> = {
  primary:
    "bg-primary text-on-primary hover:bg-primary-container disabled:hover:bg-primary shadow-sm gap-sm",
  secondary:
    "bg-cloud-tint text-on-cloud-tint border border-outline-variant hover:bg-secondary-container disabled:hover:bg-cloud-tint gap-sm",
  outline:
    "bg-surface-container-lowest text-on-surface border border-outline-variant hover:bg-surface-container-low disabled:hover:bg-surface-container-lowest gap-sm",
  success:
    "bg-success-container text-on-success-container border border-outline-variant gap-sm",
  // Outlined text-danger button for non-destructive-to-open confirmations.
  danger:
    "bg-surface-container-lowest text-error border border-outline-variant hover:bg-error-container disabled:hover:bg-surface-container-lowest gap-sm",
  // Solid error button reserved for the final destructive confirmation.
  destructive:
    "bg-error text-on-error hover:bg-error/90 disabled:hover:bg-error gap-sm",
  // The compact Back button on the final screen uses the small design variant.
  small:
    "bg-surface-container-lowest text-on-surface-variant border border-outline-variant font-body text-body-sm hover:bg-surface-container-low hover:text-on-surface gap-xs",
};

const SIZES: Record<ButtonSize, string> = {
  compact: "px-2xl py-sm",
  regular: "px-2xl py-md",
};

export function Button({
  variant = "primary",
  size = "regular",
  iconLeft,
  iconRight,
  iconFilled = false,
  loading = false,
  block = false,
  className = "",
  children,
  disabled,
  type = "button",
  ...rest
}: ButtonProps) {
  const sizeClass =
    variant === "small"
      ? "px-md py-xs"
      : variant === "secondary" || variant === "outline" || variant === "danger" || variant === "destructive"
        ? "px-lg py-sm"
        : size === "compact"
          ? SIZES.compact
          : SIZES.regular;
  const variantClass = variant === "small" ? VARIANTS.small : VARIANTS[variant];
  const iconSize = variant === "small" ? "text-[16px]" : "text-[18px]";
  return (
    <button
      type={type}
      disabled={disabled || loading}
      className={`${BASE} ${variantClass} ${sizeClass}${block ? " w-full" : ""}${className ? ` ${className}` : ""}`}
      {...rest}
    >
      {loading ? (
        <MaterialIcon name="progress_activity" className={`${iconSize} aero-spin`} />
      ) : iconLeft ? (
        <MaterialIcon name={iconLeft} className={iconSize} filled={iconFilled} />
      ) : null}
      {children}
      {iconRight ? <MaterialIcon name={iconRight} className={iconSize} /> : null}
    </button>
  );
}
