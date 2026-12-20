import type { ReactNode } from "react";
import { BrandLogo } from "./BrandLogo";

interface ScreenHeaderProps {
  title: string;
  subtitle: string;
  /** Logo height from the Stitch screen ("h-14" on provider and permission screens). */
  logoClass?: string;
  /** Optional badge rendered between logo and heading (summary screen). */
  badge?: ReactNode;
  children?: ReactNode;
}

/** Centered brand + display heading shared by the provider and permission screens. */
export function ScreenHeader({ title, subtitle, logoClass = "h-14", badge, children }: ScreenHeaderProps) {
  return (
    <header className="flex flex-col items-center text-center gap-md">
      <BrandLogo className={logoClass} />
      {badge}
      <div className="flex flex-col items-center gap-xs">
        <h1
          className="font-display text-display-lg-mobile md:text-display-lg text-on-surface text-balance"
          data-design-text-token="display-lg"
        >
          {title}
        </h1>
        <p
          className="font-body text-body-md text-on-surface-variant text-pretty max-w-lg"
          data-design-text-token="body-md"
        >
          {subtitle}
        </p>
      </div>
      {children}
    </header>
  );
}
