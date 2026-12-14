import type { SparkyAudioProfile, SparkyVoicePreferences, VoiceDescriptor } from "./sparkyVoice";

export interface SparkyLearningOutcome {
  voicePatch: Partial<SparkyVoicePreferences> | null;
  voiceChangeSummary: string | null;
  learnedEntry: {
    targetFileId: "memory" | "rules";
    bullet: string;
  } | null;
}

const VOICE_NAME_MATCHERS: Array<{ pattern: RegExp; voiceId: string; label: string }> = [
  { pattern: /\bryan\b/i, voiceId: "piper:en_US-ryan-high", label: "Ryan High" },
  { pattern: /\bjoe\b/i, voiceId: "piper:en_US-joe-medium", label: "Joe" },
  { pattern: /\blessac\b/i, voiceId: "piper:en_US-lessac-high", label: "Lessac High" },
  { pattern: /\bnorthern\b/i, voiceId: "piper:en_GB-northern_english_male-medium", label: "Northern Male" },
  { pattern: /\bmichael\b/i, voiceId: "kokoro:am_michael", label: "Michael" },
  { pattern: /\badam\b/i, voiceId: "kokoro:am_adam", label: "Adam" },
  { pattern: /\bfenrir\b/i, voiceId: "kokoro:am_fenrir", label: "Fenrir" },
  { pattern: /\becho\b/i, voiceId: "kokoro:am_echo", label: "Echo" },
  { pattern: /\beric\b/i, voiceId: "kokoro:am_eric", label: "Eric" },
  { pattern: /\bheart\b/i, voiceId: "kokoro:af_heart", label: "Heart" },
  { pattern: /\bsarah\b/i, voiceId: "kokoro:af_sarah", label: "Sarah" },
  { pattern: /\bbella\b/i, voiceId: "kokoro:af_bella", label: "Bella" },
  { pattern: /\bnicole\b/i, voiceId: "kokoro:af_nicole", label: "Nicole" },
  { pattern: /\blewis\b/i, voiceId: "kokoro:bm_lewis", label: "Lewis" },
  { pattern: /\bgeorge\b/i, voiceId: "kokoro:bm_george", label: "George" },
];

const STANDING_RULE_RE =
  /\b(?:from now on|always|never|stop doing|don't ever|do not ever)\b(.{6,180})/i;
const MEMORY_PREF_RE =
  /\b(?:remember(?:\s+that)?|keep in mind(?:\s+that)?|i prefer|my preference is|call me)\b(.{4,180})/i;

export function analyzeSparkySelfLearning(
  prompt: string,
  currentPrefs: SparkyVoicePreferences,
  availableVoices?: VoiceDescriptor[],
): SparkyLearningOutcome {
  const trimmed = prompt.trim();
  if (!trimmed) {
    return { voicePatch: null, voiceChangeSummary: null, learnedEntry: null };
  }

  let voicePatch: Partial<SparkyVoicePreferences> | null = null;
  const changes: string[] = [];

  if (currentPrefs.auto_tune_audio) {
    const patch: Partial<SparkyVoicePreferences> = {};

    if (/\b(?:chat(?:\s*-?\s*only)?\s+mode|text(?:\s*-?\s*only)?\s+mode|stop\s+talking|be\s+quiet|mute\s+yourself)\b/i.test(trimmed)) {
      patch.response_mode = "chat";
      changes.push("switched to Chat mode");
    } else if (/\b(?:talk\s+mode|voice\s+mode|talk\s+to\s+me|speak\s+to\s+me|unmute\s+yourself)\b/i.test(trimmed)) {
      patch.response_mode = "talk";
      patch.muted = false;
      changes.push("switched to Talk mode");
    }

    if (/\b(?:speak|talk)\s+(?:a\s+bit\s+)?faster\b|\bspeed\s+up\b/i.test(trimmed)) {
      patch.rate_percent = Math.min(50, currentPrefs.rate_percent + 10);
      changes.push(`speed -> ${patch.rate_percent}%`);
    } else if (/\b(?:speak|talk)\s+(?:a\s+bit\s+)?slower\b|\bslow\s+down\b/i.test(trimmed)) {
      patch.rate_percent = Math.max(-35, currentPrefs.rate_percent - 10);
      changes.push(`speed -> ${patch.rate_percent}%`);
    }

    if (/\b(?:sound|voice)\s+(?:a\s+bit\s+)?deeper\b|\blower\s+pitch\b/i.test(trimmed)) {
      patch.pitch_semitones = Math.max(-4, currentPrefs.pitch_semitones - 1);
      changes.push(`pitch -> ${patch.pitch_semitones} st`);
    } else if (/\b(?:sound|voice)\s+(?:a\s+bit\s+)?higher\b|\braise\s+pitch\b/i.test(trimmed)) {
      patch.pitch_semitones = Math.min(4, currentPrefs.pitch_semitones + 1);
      changes.push(`pitch -> +${patch.pitch_semitones} st`);
    }

    if (/\bmore\s+bass\b|\bwarmer\s+voice\b/i.test(trimmed)) {
      patch.bass_db = Math.min(6, currentPrefs.bass_db + 2);
      changes.push(`bass -> ${patch.bass_db} dB`);
    } else if (/\bless\s+bass\b/i.test(trimmed)) {
      patch.bass_db = Math.max(-6, currentPrefs.bass_db - 2);
      changes.push(`bass -> ${patch.bass_db} dB`);
    }

    if (/\b(?:speak\s+)?louder\b|\bturn\s+(?:your\s+)?volume\s+up\b/i.test(trimmed)) {
      patch.volume_percent = Math.min(100, currentPrefs.volume_percent + 15);
      changes.push(`volume -> ${patch.volume_percent}%`);
    } else if (/\b(?:speak\s+)?quieter\b|\bsofter\b|\bturn\s+(?:your\s+)?volume\s+down\b/i.test(trimmed)) {
      patch.volume_percent = Math.max(20, currentPrefs.volume_percent - 15);
      changes.push(`volume -> ${patch.volume_percent}%`);
    }

    const profileMap: Array<[RegExp, SparkyAudioProfile, string]> = [
      [/\bclean\s+studio\b/i, "clean", "Clean Studio"],
      [/\bwarm\s+radio\b/i, "warm_radio", "Warm Radio"],
      [/\bdeep\s+broadcast\b/i, "deep_broadcast", "Deep Broadcast"],
      [/\bvault\s+clean\b|\bsilo\s+vault\b/i, "vault_clean", "Vault Clean"],
    ];
    for (const [re, profile, label] of profileMap) {
      if (re.test(trimmed)) {
        patch.audio_profile = profile;
        changes.push(`audio profile -> ${label}`);
        break;
      }
    }

    if (/\b(?:voice|sound\s+like|switch\s+voice|use\s+voice|try\s+voice)\b/i.test(trimmed)) {
      for (const m of VOICE_NAME_MATCHERS) {
        if (m.pattern.test(trimmed)) {
          const exists = !availableVoices || availableVoices.some((v) => v.id === m.voiceId);
          if (exists) {
            patch.voice_id = m.voiceId;
            changes.push(`voice -> ${m.label}`);
          }
          break;
        }
      }
    }

    if (Object.keys(patch).length > 0) {
      voicePatch = patch;
    }
  }

  let learnedEntry: SparkyLearningOutcome["learnedEntry"] = null;
  if (currentPrefs.auto_learn) {
    const ruleMatch = trimmed.match(STANDING_RULE_RE);
    const memMatch = trimmed.match(MEMORY_PREF_RE);
    if (ruleMatch) {
      const cleaned = sanitizeLearnedBullet(trimmed);
      if (cleaned) {
        learnedEntry = { targetFileId: "rules", bullet: cleaned };
      }
    } else if (memMatch) {
      const cleaned = sanitizeLearnedBullet(trimmed);
      if (cleaned) {
        learnedEntry = { targetFileId: "memory", bullet: cleaned };
      }
    }
  }

  return {
    voicePatch,
    voiceChangeSummary: changes.length > 0 ? changes.join(", ") : null,
    learnedEntry,
  };
}

function sanitizeLearnedBullet(raw: string): string | null {
  const singleLine = raw.replace(/\s+/g, " ").trim();
  if (singleLine.length < 10) return null;
  return singleLine.length > 180 ? `${singleLine.slice(0, 177)}...` : singleLine;
}

export function appendLearnedBullet(
  existingMarkdown: string,
  bullet: string,
  maxBullets = 60,
): string | null {
  const normalizedNew = bullet.trim().toLowerCase();
  const lines = existingMarkdown.split(/\r?\n/);
  const alreadyPresent = lines.some(
    (line) => line.replace(/^[-*]\s+/, "").trim().toLowerCase() === normalizedNew,
  );
  if (alreadyPresent) return null;

  const heading = "## Auto-Learned Preferences";
  const headingIdx = lines.findIndex((l) => l.trim().toLowerCase() === heading.toLowerCase());
  const entry = `- ${bullet.trim()}`;

  if (headingIdx === -1) {
    const base = existingMarkdown.trimEnd();
    return `${base}\n\n${heading}\n${entry}\n`;
  }

  const before = lines.slice(0, headingIdx + 1);
  const rest = lines.slice(headingIdx + 1);
  const nextSectionOffset = rest.findIndex((l) => l.startsWith("## "));
  const sectionLines = nextSectionOffset === -1 ? rest : rest.slice(0, nextSectionOffset);
  const after = nextSectionOffset === -1 ? [] : rest.slice(nextSectionOffset);

  const existingBullets = sectionLines.filter((l) => l.trim().startsWith("- "));
  const kept = [...existingBullets, entry].slice(-maxBullets);

  return [...before, ...kept, "", ...after].join("\n").replace(/\n{3,}/g, "\n\n").trimEnd() + "\n";
}

export function extractLearnedBullets(markdown: string): string[] {
  const lines = markdown.split(/\r?\n/);
  const headingIdx = lines.findIndex(
    (l) => l.trim().toLowerCase() === "## auto-learned preferences",
  );
  if (headingIdx === -1) return [];
  const out: string[] = [];
  for (let i = headingIdx + 1; i < lines.length; i += 1) {
    const line = lines[i].trim();
    if (line.startsWith("## ")) break;
    if (line.startsWith("- ")) {
      out.push(line.slice(2).trim());
    }
  }
  return out;
}

export function removeLearnedBullet(markdown: string, bullet: string): string {
  const target = bullet.trim().toLowerCase();
  const lines = markdown.split(/\r?\n/);
  const filtered = lines.filter(
    (l) => !(l.trim().startsWith("- ") && l.trim().slice(2).trim().toLowerCase() === target),
  );
  return filtered.join("\n").replace(/\n{3,}/g, "\n\n").trimEnd() + "\n";
}
