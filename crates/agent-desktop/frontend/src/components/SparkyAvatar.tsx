import { useEffect, useId, useRef } from "react";

export type SparkyMood = "idle" | "monitoring" | "approval" | "alert" | "done";

export type SparkyVariant =
  | "default"
  | "coordinator"
  | "violet"
  | "crimson"
  | "cobalt"
  | "cyan"
  | "emerald"
  | "retired";

interface ArmorTheme {
  headStops: [string, string, string, string];
  bodyStops: [string, string, string];
  darkStops: [string, string];
  strutStops: [string, string, string];
  bezelStops: [string, string, string];
  crown?: boolean;
  desaturated?: boolean;
  overrideSpark?: [string, string];
  overrideCore?: [string, string, string];
}

const ARMOR_THEMES: Record<SparkyVariant, ArmorTheme> = {
  default: {
    headStops: ["#6A8FAF", "#415D7A", "#263A50", "#172434"],
    bodyStops: ["#537291", "#2E445C", "#182636"],
    darkStops: ["#26384C", "#101A26"],
    strutStops: ["#9BBAD6", "#5D7D9C", "#2E455C"],
    bezelStops: ["#A6C4DF", "#4E6D8C", "#1F3042"],
  },
  coordinator: {
    headStops: ["#F6C453", "#C8841B", "#7A470A", "#3B2004"],
    bodyStops: ["#E09E2D", "#8F540D", "#422405"],
    darkStops: ["#5E3608", "#261403"],
    strutStops: ["#FFE79A", "#E6A835", "#8A530D"],
    bezelStops: ["#FFF0B8", "#D99426", "#5C3507"],
    crown: true,
    overrideSpark: ["#FFE57F", "#F59E0B"],
    overrideCore: ["#FFFCE0", "#FBBF24", "#B45309"],
  },
  violet: {
    headStops: ["#A78BFA", "#6D4BC4", "#3E2678", "#211245"],
    bodyStops: ["#8B5CF6", "#5331A3", "#261452"],
    darkStops: ["#3B2173", "#1A0D38"],
    strutStops: ["#DDD6FE", "#9061F9", "#4C2889"],
    bezelStops: ["#EDE9FE", "#7C3AED", "#3B1D73"],
    overrideSpark: ["#E879F9", "#A855F7"],
    overrideCore: ["#FAE8FF", "#C084FC", "#7E22CE"],
  },
  crimson: {
    headStops: ["#FB7185", "#BE2A4B", "#74162D", "#3B0A16"],
    bodyStops: ["#E13D5F", "#8E1C36", "#450C1A"],
    darkStops: ["#5C1124", "#290710"],
    strutStops: ["#FECDD3", "#F43F5E", "#881337"],
    bezelStops: ["#FFE4E6", "#E11D48", "#6B0F28"],
    overrideSpark: ["#FDA4AF", "#F43F5E"],
    overrideCore: ["#FFE4E6", "#FB7185", "#9F1239"],
  },
  cobalt: {
    headStops: ["#60A5FA", "#2563EB", "#1E3A8A", "#0F1E4A"],
    bodyStops: ["#3B82F6", "#1D4ED8", "#132966"],
    darkStops: ["#1E3A8A", "#0C183B"],
    strutStops: ["#BFDBFE", "#60A5FA", "#1E40AF"],
    bezelStops: ["#DBEAFE", "#3B82F6", "#172554"],
    overrideSpark: ["#93C5FD", "#3B82F6"],
    overrideCore: ["#EFF6FF", "#60A5FA", "#1D4ED8"],
  },
  cyan: {
    headStops: ["#5EEAD4", "#0D9488", "#115E59", "#07302E"],
    bodyStops: ["#2DD4BF", "#0F766E", "#0A3D3A"],
    darkStops: ["#134E4A", "#052422"],
    strutStops: ["#CCFBF1", "#2DD4BF", "#115E59"],
    bezelStops: ["#E0F2FE", "#14B8A6", "#134E4A"],
    overrideSpark: ["#67E8F9", "#06B6D4"],
    overrideCore: ["#ECFEFF", "#22D3EE", "#0E7490"],
  },
  emerald: {
    headStops: ["#6EE7B7", "#10B981", "#065F46", "#032E22"],
    bodyStops: ["#34D399", "#059669", "#044230"],
    darkStops: ["#064E3B", "#02241A"],
    strutStops: ["#D1FAE5", "#34D399", "#065F46"],
    bezelStops: ["#ECFDF5", "#10B981", "#064E3B"],
    overrideSpark: ["#6EE7B7", "#10B981"],
    overrideCore: ["#ECFDF5", "#34D399", "#047857"],
  },
  retired: {
    headStops: ["#525866", "#373C47", "#232730", "#15181E"],
    bodyStops: ["#434956", "#2A2E38", "#171A21"],
    darkStops: ["#242830", "#111318"],
    strutStops: ["#767E8F", "#4B5261", "#272B35"],
    bezelStops: ["#687080", "#3B404C", "#1B1E26"],
    desaturated: true,
    overrideSpark: ["#687080", "#4B5261"],
    overrideCore: ["#9AA2B1", "#687080", "#373C47"],
  },
};

const WORKER_PALETTE: SparkyVariant[] = ["violet", "crimson", "cobalt", "cyan", "emerald"];

export function sparkyVariantForAgent(
  name: string,
  role?: string,
  state?: string,
): SparkyVariant {
  const st = (state ?? "").toLowerCase();
  if (st === "retired" || st === "killed" || st === "stopped") {
    return "retired";
  }
  const combined = `${name} ${role ?? ""}`.toLowerCase();
  if (combined.includes("coord") || combined.includes("master") || combined.includes("director")) {
    return "coordinator";
  }
  let hash = 0;
  for (let i = 0; i < name.length; i++) {
    hash = (hash * 31 + name.charCodeAt(i)) >>> 0;
  }
  return WORKER_PALETTE[hash % WORKER_PALETTE.length];
}

interface MoodPalette {
  sparkColor: string;
  sparkGlow: string;
  coreInner: string;
  coreMid: string;
  coreOuter: string;
  ledColor: string;
  thruster: string;
}

const MOOD_PALETTES: Record<SparkyMood, MoodPalette> = {
  idle: {
    sparkColor: "#63E6FF",
    sparkGlow: "#0EA5E9",
    coreInner: "#FFF6BA",
    coreMid: "#FF9F2E",
    coreOuter: "#C84B08",
    ledColor: "#38BDF8",
    thruster: "#38BDF8",
  },
  monitoring: {
    sparkColor: "#7AF2FF",
    sparkGlow: "#00B8FF",
    coreInner: "#FFF9CE",
    coreMid: "#FFB53E",
    coreOuter: "#E05A00",
    ledColor: "#22D3EE",
    thruster: "#22D3EE",
  },
  approval: {
    sparkColor: "#FFE066",
    sparkGlow: "#F59E0B",
    coreInner: "#FFF7C2",
    coreMid: "#F59E0B",
    coreOuter: "#B45309",
    ledColor: "#FBBF24",
    thruster: "#F59E0B",
  },
  alert: {
    sparkColor: "#FF7575",
    sparkGlow: "#EF4444",
    coreInner: "#FFE2C2",
    coreMid: "#EF4444",
    coreOuter: "#991B1B",
    ledColor: "#F87171",
    thruster: "#EF4444",
  },
  done: {
    sparkColor: "#6EE7B7",
    sparkGlow: "#10B981",
    coreInner: "#FFF7BE",
    coreMid: "#34D399",
    coreOuter: "#047857",
    ledColor: "#34D399",
    thruster: "#34D399",
  },
};

export interface SparkyAvatarProps {
  mood?: SparkyMood;
  variant?: SparkyVariant;
  className?: string;
  enableGlow?: boolean;
  trackCursor?: boolean;
  showShadow?: boolean;
}

export function SparkyAvatar({
  mood = "idle",
  variant = "default",
  className = "h-12 w-12",
  enableGlow = false,
  trackCursor = false,
  showShadow = false,
}: SparkyAvatarProps) {
  const rawId = useId();
  const uid = `spk-${rawId.replace(/[^a-zA-Z0-9_-]/g, "")}`;
  const svgRef = useRef<SVGSVGElement | null>(null);
  const eyeTrackRef = useRef<SVGGElement | null>(null);
  const baseMood = MOOD_PALETTES[mood];
  const armor = ARMOR_THEMES[variant];
  const m: MoodPalette = {
    ...baseMood,
    sparkColor: armor.overrideSpark?.[0] ?? baseMood.sparkColor,
    sparkGlow: armor.overrideSpark?.[1] ?? baseMood.sparkGlow,
    coreInner: armor.overrideCore?.[0] ?? baseMood.coreInner,
    coreMid: armor.overrideCore?.[1] ?? baseMood.coreMid,
    coreOuter: armor.overrideCore?.[2] ?? baseMood.coreOuter,
    ledColor: armor.overrideSpark?.[0] ?? baseMood.ledColor,
    thruster: armor.overrideSpark?.[1] ?? baseMood.thruster,
  };

  useEffect(() => {
    if (!trackCursor) return;
    const onMove = (e: MouseEvent) => {
      const svg = svgRef.current;
      const pupil = eyeTrackRef.current;
      if (!svg || !pupil) return;
      const rect = svg.getBoundingClientRect();
      if (rect.width === 0 || rect.height === 0) return;
      const cx = rect.left + rect.width / 2;
      const cy = rect.top + rect.height * 0.37;
      const dx = (e.clientX - cx) / 160;
      const dy = (e.clientY - cy) / 160;
      const clampedX = Math.max(-5.2, Math.min(5.2, dx * 5.2));
      const clampedY = Math.max(-4.2, Math.min(4.2, dy * 4.2));
      pupil.style.transform = `translate(${clampedX.toFixed(1)}px, ${clampedY.toFixed(1)}px)`;
    };
    window.addEventListener("mousemove", onMove, { passive: true });
    return () => window.removeEventListener("mousemove", onMove);
  }, [trackCursor]);

  const glowFilter = enableGlow ? `url(#${uid}-glow)` : undefined;
  const softFilter = enableGlow ? `url(#${uid}-soft)` : undefined;

  return (
    <svg
      ref={svgRef}
      className={`sparky-root overflow-visible select-none ${className}`}
      data-mood={mood}
      viewBox="0 0 240 240"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      role="img"
      aria-label={`Sparky (${mood})`}
    >
      <defs>
        {enableGlow && (
          <>
            <filter id={`${uid}-glow`} x="-40%" y="-40%" width="180%" height="180%">
              <feGaussianBlur stdDeviation="3.2" result="blur" />
              <feMerge>
                <feMergeNode in="blur" />
                <feMergeNode in="SourceGraphic" />
              </feMerge>
            </filter>
            <filter id={`${uid}-soft`} x="-35%" y="-35%" width="170%" height="170%">
              <feGaussianBlur stdDeviation="2" result="blur" />
              <feMerge>
                <feMergeNode in="blur" />
                <feMergeNode in="SourceGraphic" />
              </feMerge>
            </filter>
          </>
        )}
        <linearGradient id={`${uid}-armor-head`} x1="0.15" y1="0" x2="0.85" y2="1">
          <stop offset="0%" stopColor={armor.headStops[0]} />
          <stop offset="32%" stopColor={armor.headStops[1]} />
          <stop offset="72%" stopColor={armor.headStops[2]} />
          <stop offset="100%" stopColor={armor.headStops[3]} />
        </linearGradient>
        <linearGradient id={`${uid}-armor-body`} x1="0.1" y1="0" x2="0.9" y2="1">
          <stop offset="0%" stopColor={armor.bodyStops[0]} />
          <stop offset="45%" stopColor={armor.bodyStops[1]} />
          <stop offset="100%" stopColor={armor.bodyStops[2]} />
        </linearGradient>
        <linearGradient id={`${uid}-armor-dark`} x1="0" y1="0" x2="1" y2="1">
          <stop offset="0%" stopColor={armor.darkStops[0]} />
          <stop offset="100%" stopColor={armor.darkStops[1]} />
        </linearGradient>
        <linearGradient id={`${uid}-strut`} x1="0" y1="0" x2="1" y2="1">
          <stop offset="0%" stopColor={armor.strutStops[0]} />
          <stop offset="45%" stopColor={armor.strutStops[1]} />
          <stop offset="100%" stopColor={armor.strutStops[2]} />
        </linearGradient>
        <linearGradient id={`${uid}-bezel`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={armor.bezelStops[0]} />
          <stop offset="50%" stopColor={armor.bezelStops[1]} />
          <stop offset="100%" stopColor={armor.bezelStops[2]} />
        </linearGradient>
        <radialGradient id={`${uid}-eye`} cx="44%" cy="40%" r="58%">
          <stop offset="0%" stopColor="#FFFBE0" />
          <stop offset="40%" stopColor="#FCD059" />
          <stop offset="78%" stopColor="#D9821E" />
          <stop offset="100%" stopColor="#6B3708" />
        </radialGradient>
        <radialGradient id={`${uid}-core`} cx="50%" cy="50%" r="50%">
          <stop offset="0%" stopColor="#FFFFFF" />
          <stop offset="28%" stopColor={m.coreInner} />
          <stop offset="68%" stopColor={m.coreMid} />
          <stop offset="100%" stopColor={m.coreOuter} />
        </radialGradient>
        <radialGradient id={`${uid}-spark-orb`} cx="50%" cy="50%" r="50%">
          <stop offset="0%" stopColor="#FFFFFF" />
          <stop offset="35%" stopColor={m.sparkColor} />
          <stop offset="100%" stopColor={m.sparkGlow} stopOpacity="0" />
        </radialGradient>
        <linearGradient id={`${uid}-thruster`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor="#FFFFFF" />
          <stop offset="35%" stopColor={m.thruster} />
          <stop offset="100%" stopColor={m.thruster} stopOpacity="0" />
        </linearGradient>
      </defs>

      {showShadow && (
        <ellipse className="bot-shadow" cx="120" cy="226" rx="48" ry="7.5" fill="#09111C" />
      )}

      <g className="bot-body">
        <path
          className="top-arc"
          d="M56 40 L84 26 L104 35 L126 20 L149 33 L169 25 L184 40"
          stroke={m.sparkColor}
          strokeWidth="2.2"
          strokeLinecap="round"
          strokeLinejoin="round"
          filter={glowFilter}
        />

        <line x1="74" y1="84" x2="44" y2="42" stroke="#131F2D" strokeWidth="7.5" strokeLinecap="round" />
        <line x1="74" y1="84" x2="44" y2="42" stroke={`url(#${uid}-strut)`} strokeWidth="4" strokeLinecap="round" />
        <circle cx="59" cy="63" r="3.2" fill="#82A4C4" stroke="#131F2D" strokeWidth="1.5" />
        <g className="spark-left" filter={glowFilter}>
          <circle cx="44" cy="42" r="20" fill={`url(#${uid}-spark-orb)`} opacity="0.7" />
          <circle cx="44" cy="42" r="6" fill="#FFFFFF" />
          <path
            d="M44 33 L39 22 L46 15 M35 39 L23 34 L18 41 M53 36 L63 27 M36 49 L25 57 M51 50 L58 61"
            stroke={m.sparkColor}
            strokeWidth="2.2"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <circle cx="24" cy="24" r="1.8" fill="#FFFFFF" />
          <circle cx="62" cy="54" r="1.5" fill={m.sparkColor} />
        </g>

        <line x1="166" y1="84" x2="196" y2="42" stroke="#131F2D" strokeWidth="7.5" strokeLinecap="round" />
        <line x1="166" y1="84" x2="196" y2="42" stroke={`url(#${uid}-strut)`} strokeWidth="4" strokeLinecap="round" />
        <circle cx="181" cy="63" r="3.2" fill="#82A4C4" stroke="#131F2D" strokeWidth="1.5" />
        <g className="spark-right" filter={glowFilter}>
          <circle cx="196" cy="42" r="20" fill={`url(#${uid}-spark-orb)`} opacity="0.7" />
          <circle cx="196" cy="42" r="6" fill="#FFFFFF" />
          <path
            d="M196 33 L201 21 L195 14 M205 39 L217 35 L222 42 M187 36 L178 27 M204 49 L215 58 M189 50 L182 61"
            stroke={m.sparkColor}
            strokeWidth="2.2"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <circle cx="216" cy="24" r="1.8" fill="#FFFFFF" />
          <circle cx="177" cy="54" r="1.5" fill={m.sparkColor} />
        </g>

        <path className="thruster-l" d="M84 209 L94 223 L104 209 Z" fill={`url(#${uid}-thruster)`} filter={softFilter} />
        <path className="thruster-r" d="M136 209 L146 223 L156 209 Z" fill={`url(#${uid}-thruster)`} filter={softFilter} />

        <rect x="87" y="182" width="16" height="14" rx="3" fill={`url(#${uid}-armor-dark)`} stroke="#0D1622" strokeWidth="2.4" />
        <rect x="137" y="182" width="16" height="14" rx="3" fill={`url(#${uid}-armor-dark)`} stroke="#0D1622" strokeWidth="2.4" />
        <path
          d="M74 207 C74 198 81 193 90 193 L106 193 C110 193 113 196 113 200 L113 209 L74 209 Z"
          fill={`url(#${uid}-armor-head)`}
          stroke="#0D1622"
          strokeWidth="2.8"
          strokeLinejoin="round"
        />
        <path d="M80 198 L106 198" stroke="#90B1CF" strokeWidth="1.6" strokeLinecap="round" opacity="0.6" />
        <path
          d="M166 207 C166 198 159 193 150 193 L134 193 C130 193 127 196 127 200 L127 209 L166 209 Z"
          fill={`url(#${uid}-armor-head)`}
          stroke="#0D1622"
          strokeWidth="2.8"
          strokeLinejoin="round"
        />
        <path d="M134 198 L160 198" stroke="#90B1CF" strokeWidth="1.6" strokeLinecap="round" opacity="0.6" />

        <g className="arm-left">
          <circle cx="72" cy="138" r="7" fill={`url(#${uid}-armor-dark)`} stroke="#0D1622" strokeWidth="2.2" />
          <path d="M72 138 C56 138 48 147 43 161" stroke="#182636" strokeWidth="11" strokeLinecap="round" />
          <path d="M72 138 C56 138 48 147 43 161" stroke="#6B8CAB" strokeWidth="5" strokeDasharray="2.5 4" strokeLinecap="round" />
          <path
            d="M35 157 L52 162 L46 184 L29 178 Z"
            fill={`url(#${uid}-armor-head)`}
            stroke="#0D1622"
            strokeWidth="2.6"
            strokeLinejoin="round"
          />
          <circle cx="42" cy="168" r="2.2" fill={m.ledColor} filter={softFilter} />
          <path
            d="M31 180 C24 186 27 196 35 197 M44 184 C48 190 45 198 38 198"
            stroke="#8AA9C7"
            strokeWidth="4.2"
            strokeLinecap="round"
          />
        </g>

        <g className="arm-right">
          <circle cx="168" cy="138" r="7" fill={`url(#${uid}-armor-dark)`} stroke="#0D1622" strokeWidth="2.2" />
          <path d="M168 138 C184 138 192 147 197 161" stroke="#182636" strokeWidth="11" strokeLinecap="round" />
          <path d="M168 138 C184 138 192 147 197 161" stroke="#6B8CAB" strokeWidth="5" strokeDasharray="2.5 4" strokeLinecap="round" />
          <path
            d="M205 157 L188 162 L194 184 L211 178 Z"
            fill={`url(#${uid}-armor-head)`}
            stroke="#0D1622"
            strokeWidth="2.6"
            strokeLinejoin="round"
          />
          <circle cx="198" cy="168" r="2.2" fill={m.ledColor} filter={softFilter} />
          <path
            d="M209 180 C216 186 213 196 205 197 M196 184 C192 190 195 198 202 198"
            stroke="#8AA9C7"
            strokeWidth="4.2"
            strokeLinecap="round"
          />
        </g>

        <path
          d="M78 121 L162 121 L169 128 L169 178 L161 185 L79 185 L71 178 L71 128 Z"
          fill={`url(#${uid}-armor-body)`}
          stroke="#0D1622"
          strokeWidth="3.2"
          strokeLinejoin="round"
        />
        <rect x="78" y="127" width="84" height="52" rx="5" fill="#131E2B" stroke="#2D4258" strokeWidth="1.5" />
        <path d="M77 126 L163 180 M163 126 L77 180" stroke="#0D1622" strokeWidth="12" strokeLinecap="round" />
        <path d="M77 126 L163 180 M163 126 L77 180" stroke={`url(#${uid}-strut)`} strokeWidth="6.5" strokeLinecap="round" />
        <circle cx="81" cy="130" r="2" fill="#9BBAD6" />
        <circle cx="159" cy="130" r="2" fill="#9BBAD6" />
        <circle cx="81" cy="176" r="2" fill="#9BBAD6" />
        <circle cx="159" cy="176" r="2" fill="#9BBAD6" />

        <circle cx="120" cy="154" r="23.5" fill="#121C29" stroke={`url(#${uid}-bezel)`} strokeWidth="3.2" />
        <circle className="core-ring" cx="120" cy="154" r="19" stroke={m.coreMid} strokeWidth="1.5" strokeDasharray="6 5" opacity="0.7" />
        <circle className="chest-glow" cx="120" cy="154" r="15.5" fill={`url(#${uid}-core)`} filter={glowFilter} />
        <path
          d="M120 134 L120 139 M120 169 L120 174 M100 154 L105 154 M135 154 L140 154"
          stroke="#162230"
          strokeWidth="2.5"
          strokeLinecap="round"
        />
        <ellipse cx="114" cy="148" rx="4.5" ry="2.8" transform="rotate(-30 114 148)" fill="#FFFFFF" opacity="0.65" />

        <rect x="85" y="114" width="70" height="10" rx="3" fill="#111B27" stroke="#2D4258" strokeWidth="1.2" />
        <line x1="96" y1="119" x2="144" y2="119" stroke="#3D5975" strokeWidth="1.5" strokeDasharray="5 4" />

        <rect x="65" y="74" width="12" height="26" rx="4" fill={`url(#${uid}-armor-dark)`} stroke="#0D1622" strokeWidth="2.5" />
        <rect x="163" y="74" width="12" height="26" rx="4" fill={`url(#${uid}-armor-dark)`} stroke="#0D1622" strokeWidth="2.5" />
        <circle cx="71" cy="87" r="2.2" fill={m.ledColor} filter={softFilter} />
        <circle cx="169" cy="87" r="2.2" fill={m.ledColor} filter={softFilter} />

        <path
          d="M84 55 L156 55 L168 70 L168 111 C168 115 165 117 161 117 L79 117 C75 117 72 115 72 111 L72 70 Z"
          fill={`url(#${uid}-armor-head)`}
          stroke="#0D1622"
          strokeWidth="3.2"
          strokeLinejoin="round"
        />
        <path
          d="M74 96 L84 96 L88 104 L88 116 M166 96 L156 96 L152 104 L152 116"
          stroke="#182534"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
        <path
          d="M97 48 L143 48 L150 55 L90 55 Z"
          fill={`url(#${uid}-strut)`}
          stroke="#0D1622"
          strokeWidth="2.5"
          strokeLinejoin="round"
        />
        {armor.crown && (
          <g>
            <path
              d="M99 48 L95 31 L109 39 L120 24 L131 39 L145 31 L141 48 Z"
              fill="#FBBF24"
              stroke="#451A03"
              strokeWidth="2.4"
              strokeLinejoin="round"
            />
            <circle cx="120" cy="23" r="2.6" fill="#FEF3C7" />
            <circle cx="95" cy="30" r="2.2" fill="#FEF3C7" />
            <circle cx="145" cy="30" r="2.2" fill="#FEF3C7" />
            <circle cx="120" cy="41" r="2.4" fill="#EF4444" />
          </g>
        )}
        <path d="M86 59 L154 59" stroke="#B6D3EE" strokeWidth="2" strokeLinecap="round" opacity="0.72" />

        <circle cx="120" cy="88" r="27" fill="#101A26" stroke={`url(#${uid}-bezel)`} strokeWidth="3.5" />
        <circle cx="120" cy="88" r="22.8" fill="#1E2C3C" stroke="#0B131E" strokeWidth="1.5" />
        <g className="eye-lid">
          <circle cx="120" cy="88" r="21" fill={`url(#${uid}-eye)`} filter={softFilter} />
          <circle className="hud-ring" cx="120" cy="88" r="18.2" stroke="#FFF4C2" strokeWidth="1.1" strokeDasharray="3 6.5" opacity="0.55" />
          <g ref={eyeTrackRef}>
            <circle cx="120" cy="88" r="12.6" fill="#3B1E05" opacity="0.94" />
            <circle cx="120" cy="88" r="10.2" stroke="#D98A2B" strokeWidth="1" opacity="0.6" />
            <path
              className="star-pupil"
              d="M120 75.5 L123 85 L132.5 88 L123 91 L120 100.5 L117 91 L107.5 88 L117 85 Z"
              fill="#FFF0B3"
              filter={softFilter}
            />
            <ellipse cx="129.5" cy="78" rx="4.6" ry="3.1" transform="rotate(32 129.5 78)" fill="#FFFFFF" opacity="0.92" />
            <circle cx="110.5" cy="95.5" r="2.2" fill="#FFFFFF" opacity="0.72" />
          </g>
        </g>
      </g>
    </svg>
  );
}
