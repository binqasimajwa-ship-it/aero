import type { ReactNode } from "react";
import { MaterialIcon } from "./MaterialIcon";

interface SummaryRowProps {
  icon: string;
  title: string;
  subtitle: string;
  /** Provider rows use the mono subtitle token; permission rows use body-sm. */
  monoSubtitle?: boolean;
  badge: ReactNode;
  testId?: string;
}

/** One tile inside the "Setup Summary" panel on the final onboarding screen. */
export function SummaryRow({ icon, title, subtitle, monoSubtitle = false, badge, testId }: SummaryRowProps) {
  return (
    <div
      data-testid={testId}
      className="bg-surface-container-lowest border border-outline-variant rounded p-md flex items-center justify-between gap-md"
    >
      <div className="flex items-center gap-md min-w-0">
        <div className="w-9 h-9 rounded bg-surface border border-outline-variant flex items-center justify-center text-primary shrink-0">
          <MaterialIcon name={icon} className="text-[18px]" />
        </div>
        <div className="flex flex-col min-w-0">
          <span className="font-body text-label-lg text-on-surface" data-design-text-token="label-lg">
            {title}
          </span>
          <span
            className={`${monoSubtitle ? "font-mono text-label-sm" : "font-body text-body-sm"} text-on-surface-variant break-words`}
            data-design-text-token={monoSubtitle ? "label-sm" : "body-sm"}
          >
            {subtitle}
          </span>
        </div>
      </div>
      {badge}
    </div>
  );
}
