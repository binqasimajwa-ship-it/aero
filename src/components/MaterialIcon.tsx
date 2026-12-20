interface MaterialIconProps {
  name: string;
  className?: string;
  /** Use the filled Material Symbols variant (FILL axis = 1). */
  filled?: boolean;
}

/** Material Symbols icon rendered from the bundled variable icon font. */
export function MaterialIcon({ name, className = "", filled = false }: MaterialIconProps) {
  return (
    <span
      className={`material-symbols-outlined${filled ? " icon-filled" : ""}${className ? ` ${className}` : ""}`}
      aria-hidden="true"
    >
      {name}
    </span>
  );
}
