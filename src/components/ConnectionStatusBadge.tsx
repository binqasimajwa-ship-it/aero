import type { ConnectionStatus } from "../types/onboarding";
import { Badge } from "./Badge";

interface ConnectionStatusBadgeProps {
  status: ConnectionStatus;
  id?: string;
}

/** Status pill shown in provider configuration panels (onboarding and dashboard). */
export function ConnectionStatusBadge({ status, id }: ConnectionStatusBadgeProps) {
  switch (status.kind) {
    case "testing":
      return (
        <Badge id={id} variant="info" dot dotColorClass="bg-primary">
          Testing…
        </Badge>
      );
    case "success":
      return (
        <Badge id={id} variant="success" dot dotColorClass="bg-success">
          {`Connected${status.latencyMs !== null ? ` · ${status.latencyMs}ms` : ""}`}
        </Badge>
      );
    case "error":
      return (
        <Badge id={id} variant="error" dot dotColorClass="bg-error">
          {status.label}
        </Badge>
      );
    case "idle":
    default:
      return (
        <Badge id={id} variant="info" dot dotColorClass="bg-primary">
          Ready to verify
        </Badge>
      );
  }
}
