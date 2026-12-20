/**
 * Microphone permission illustration, drawn in the same frosted-glass blue
 * visual language as the three Stitch permission images.
 */
export function MicrophoneIllustration() {
  return (
    <svg
      viewBox="0 0 400 220"
      role="img"
      aria-label="Microphone with sound waves for voice commands"
      preserveAspectRatio="xMidYMid slice"
      className="w-full h-36 block"
    >
      <defs>
        <linearGradient id="aero-mic-bg" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#F8FCFF" />
          <stop offset="0.55" stopColor="#EAF6FF" />
          <stop offset="1" stopColor="#D5EDFF" />
        </linearGradient>
        <radialGradient id="aero-mic-glow" cx="50%" cy="46%" r="52%">
          <stop offset="0" stopColor="#FFFFFF" stopOpacity="0.95" />
          <stop offset="0.55" stopColor="#7ED4FD" stopOpacity="0.36" />
          <stop offset="1" stopColor="#7ED4FD" stopOpacity="0" />
        </radialGradient>
        <linearGradient id="aero-mic-body" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#4FB8E8" />
          <stop offset="1" stopColor="#006194" />
        </linearGradient>
        <filter id="aero-mic-shadow" x="-40%" y="-40%" width="180%" height="180%">
          <feGaussianBlur stdDeviation="6" />
        </filter>
      </defs>

      <rect width="400" height="220" fill="url(#aero-mic-bg)" />
      <circle cx="200" cy="100" r="122" fill="url(#aero-mic-glow)" />

      {/* Frosted glass ripples */}
      <circle cx="200" cy="100" r="88" fill="none" stroke="#FFFFFF" strokeOpacity="0.75" strokeWidth="2" />
      <circle cx="200" cy="100" r="106" fill="none" stroke="#7ED4FD" strokeOpacity="0.35" strokeWidth="1.5" strokeDasharray="10 12" />
      <circle cx="200" cy="100" r="67" fill="#FFFFFF" fillOpacity="0.5" stroke="#FFFFFF" strokeWidth="2" />

      {/* Soft ground shadow */}
      <ellipse cx="200" cy="180" rx="54" ry="8" fill="#006194" fillOpacity="0.18" filter="url(#aero-mic-shadow)" />

      {/* Waveform bars */}
      <g fill="#7ED4FD">
        <rect x="104" y="92" width="6" height="18" rx="3" opacity="0.9" />
        <rect x="118" y="82" width="6" height="38" rx="3" opacity="0.95" />
        <rect x="132" y="90" width="6" height="22" rx="3" opacity="0.8" />
        <rect x="262" y="90" width="6" height="22" rx="3" opacity="0.8" />
        <rect x="276" y="80" width="6" height="42" rx="3" opacity="0.95" />
        <rect x="290" y="92" width="6" height="18" rx="3" opacity="0.9" />
      </g>
      <g fill="#006194" fillOpacity="0.55">
        <rect x="146" y="96" width="4" height="10" rx="2" />
        <rect x="250" y="96" width="4" height="10" rx="2" />
      </g>

      {/* Microphone */}
      <rect x="180" y="56" width="40" height="66" rx="20" fill="url(#aero-mic-body)" />
      <rect x="186" y="64" width="5" height="34" rx="2.5" fill="#FFFFFF" fillOpacity="0.45" />
      <path d="M164 104 a36 36 0 0 0 72 0" fill="none" stroke="#006194" strokeWidth="6" strokeLinecap="round" />
      <line x1="200" y1="140" x2="200" y2="160" stroke="#006194" strokeWidth="6" strokeLinecap="round" />
      <line x1="178" y1="162" x2="222" y2="162" stroke="#006194" strokeWidth="6" strokeLinecap="round" />

      {/* Glass sparkles */}
      <g fill="#FFFFFF">
        <circle cx="152" cy="58" r="3" opacity="0.9" />
        <circle cx="252" cy="54" r="2.2" opacity="0.85" />
        <circle cx="246" cy="150" r="2.6" opacity="0.7" />
      </g>
      <g fill="#7ED4FD">
        <circle cx="316" cy="62" r="4" opacity="0.8" />
        <circle cx="86" cy="142" r="3" opacity="0.7" />
      </g>
    </svg>
  );
}
