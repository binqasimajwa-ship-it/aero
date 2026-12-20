import type { ModelOption } from "../types/domain";

interface ModelSelectProps {
  id: string;
  value: string;
  options: ModelOption[];
  onChange: (value: string) => void;
  invalid?: boolean;
  describedBy?: string;
  className?: string;
  disabled?: boolean;
}

/**
 * Shared model selector. Chat models come first, previous models are grouped
 * separately for existing saved connections, and real-time voice models are
 * shown in their own disabled group so they can never be chosen as the
 * default text-task model.
 */
export function ModelSelect({
  id,
  value,
  options,
  onChange,
  invalid = false,
  describedBy,
  className = "",
  disabled = false,
}: ModelSelectProps) {
  const chatModels = options.filter((option) => (option.category ?? "chat") === "chat" && !option.legacy);
  const legacyModels = options.filter((option) => option.legacy && (option.category ?? "chat") === "chat");
  const realtimeModels = options.filter((option) => option.category === "realtime-voice");

  return (
    <select
      id={id}
      value={value}
      onChange={(event) => onChange(event.target.value)}
      disabled={disabled}
      aria-invalid={invalid}
      aria-describedby={describedBy}
      className={className}
    >
      <optgroup label="Chat models">
        {chatModels.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </optgroup>
      {legacyModels.length > 0 ? (
        <optgroup label="Previous models (existing connections)">
          {legacyModels.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </optgroup>
      ) : null}
      {realtimeModels.length > 0 ? (
        <optgroup label="Real-time voice - not for text tasks">
          {realtimeModels.map((option) => (
            <option key={option.value} value={option.value} disabled>
              {option.label}
            </option>
          ))}
        </optgroup>
      ) : null}
    </select>
  );
}
