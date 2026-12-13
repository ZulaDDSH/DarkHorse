import type * as React from "react";

export type ThemeId = "midnight" | "sakura" | "matcha" | "lavender" | "peach" | "starlight";

export type BuiltinWallpaperId = "none" | "sakura-petals" | "starry-clouds" | "matcha-waves" | "pastel-aurora" | "cozy-dots" | "lofi-sunset";

export type WallpaperId = BuiltinWallpaperId | "custom";

export interface AppearancePrefs {
  themeId: ThemeId;
  wallpaperId: WallpaperId;
  customWallpaperUrl: string;
  wallpaperOpacity: number;
  wallpaperBlur: number;
}

export interface ThemeVariables {
  "--dh-bg": string;
  "--dh-surface": string;
  "--dh-surface-hover": string;
  "--dh-border": string;
  "--dh-accent": string;
  "--dh-accent-soft": string;
  "--dh-text": string;
  "--dh-muted": string;
}

export interface CuteTheme {
  id: ThemeId;
  name: string;
  description: string;
  swatches: string[];
  previewColors: string[];
  preview: {
    background: string;
    surface: string;
    accent: string;
    accentSoft: string;
    text: string;
    border: string;
    muted: string;
  };
  variables: ThemeVariables;
  cssVariables: ThemeVariables;
}

export interface CuteWallpaper {
  id: BuiltinWallpaperId;
  name: string;
  description: string;
  backgroundImage: string;
  backgroundSize: string;
  backgroundPosition: string;
  previewBackground: string;
}

export const APPEARANCE_STORAGE_KEY = "darkhorse.studio.appearance.v1";

export const MAX_CUSTOM_WALLPAPER_BYTES = 3 * 1024 * 1024;

export const DEFAULT_APPEARANCE_PREFS: AppearancePrefs = {
  themeId: "midnight",
  wallpaperId: "none",
  customWallpaperUrl: "",
  wallpaperOpacity: 0.32,
  wallpaperBlur: 0,
};

export function createDefaultAppearancePrefs(): AppearancePrefs {
  return { ...DEFAULT_APPEARANCE_PREFS };
}

function svgBackground(svg: string): string {
  return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
}

const SAKURA_SVG = `<svg xmlns='http://www.w3.org/2000/svg' width='1200' height='800' viewBox='0 0 1200 800'><defs><linearGradient id='g' x1='0' y1='0' x2='1' y2='1'><stop offset='0' stop-color='#331b29'/><stop offset='0.55' stop-color='#4a2238'/><stop offset='1' stop-color='#6d304e'/></linearGradient><radialGradient id='glow' cx='0.2' cy='0.15' r='0.85'><stop offset='0' stop-color='#fbcfe8' stop-opacity='0.35'/><stop offset='1' stop-color='#fbcfe8' stop-opacity='0'/></radialGradient></defs><rect width='1200' height='800' fill='url(#g)'/><rect width='1200' height='800' fill='url(#glow)'/><g fill='#f9a8d4'><ellipse cx='140' cy='150' rx='34' ry='18' opacity='0.55' transform='rotate(-28 140 150)'/><ellipse cx='340' cy='90' rx='26' ry='14' opacity='0.45' transform='rotate(22 340 90)'/><ellipse cx='560' cy='200' rx='38' ry='20' opacity='0.5' transform='rotate(-14 560 200)'/><ellipse cx='790' cy='120' rx='28' ry='15' opacity='0.55' transform='rotate(30 790 120)'/><ellipse cx='1010' cy='230' rx='36' ry='19' opacity='0.45' transform='rotate(-24 1010 230)'/><ellipse cx='220' cy='420' rx='30' ry='16' opacity='0.4' transform='rotate(18 220 420)'/><ellipse cx='480' cy='540' rx='34' ry='18' opacity='0.5' transform='rotate(-32 480 540)'/><ellipse cx='720' cy='450' rx='26' ry='14' opacity='0.4' transform='rotate(12 720 450)'/><ellipse cx='950' cy='580' rx='38' ry='20' opacity='0.5' transform='rotate(-18 950 580)'/><ellipse cx='1080' cy='430' rx='24' ry='13' opacity='0.45' transform='rotate(26 1080 430)'/></g><g fill='#ffffff'><circle cx='250' cy='270' r='3' opacity='0.6'/><circle cx='650' cy='320' r='2.5' opacity='0.5'/><circle cx='880' cy='330' r='3' opacity='0.6'/><circle cx='400' cy='650' r='2.5' opacity='0.5'/><circle cx='830' cy='690' r='3' opacity='0.55'/><circle cx='120' cy='620' r='2.5' opacity='0.45'/></g></svg>`;

const STARRY_SVG = `<svg xmlns='http://www.w3.org/2000/svg' width='1200' height='800' viewBox='0 0 1200 800'><defs><linearGradient id='g' x1='0' y1='0' x2='0.6' y2='1'><stop offset='0' stop-color='#0b1026'/><stop offset='0.55' stop-color='#1e2a52'/><stop offset='1' stop-color='#34255e'/></linearGradient></defs><rect width='1200' height='800' fill='url(#g)'/><circle cx='985' cy='135' r='46' fill='#fef9c3' opacity='0.9'/><circle cx='968' cy='122' r='40' fill='#1e2a52' opacity='0.35'/><g fill='#ffffff'><circle cx='90' cy='80' r='2.5' opacity='0.9'/><circle cx='210' cy='160' r='1.8' opacity='0.7'/><circle cx='330' cy='70' r='2.2' opacity='0.85'/><circle cx='450' cy='140' r='1.6' opacity='0.6'/><circle cx='570' cy='90' r='2.6' opacity='0.9'/><circle cx='690' cy='180' r='1.8' opacity='0.7'/><circle cx='810' cy='80' r='2' opacity='0.8'/><circle cx='150' cy='300' r='1.8' opacity='0.65'/><circle cx='380' cy='260' r='2.4' opacity='0.85'/><circle cx='620' cy='290' r='1.7' opacity='0.6'/><circle cx='860' cy='260' r='2.2' opacity='0.8'/><circle cx='1070' cy='320' r='1.8' opacity='0.65'/><circle cx='260' cy='430' r='1.6' opacity='0.55'/><circle cx='510' cy='410' r='2' opacity='0.7'/><circle cx='760' cy='450' r='1.6' opacity='0.55'/></g><g fill='#ffffff'><ellipse cx='180' cy='690' rx='220' ry='55' opacity='0.1'/><ellipse cx='300' cy='665' rx='160' ry='42' opacity='0.12'/><ellipse cx='1020' cy='705' rx='240' ry='58' opacity='0.1'/><ellipse cx='900' cy='680' rx='150' ry='40' opacity='0.12'/><ellipse cx='590' cy='730' rx='260' ry='52' opacity='0.08'/></g></svg>`;

const MATCHA_SVG = `<svg xmlns='http://www.w3.org/2000/svg' width='1200' height='800' viewBox='0 0 1200 800'><defs><linearGradient id='g' x1='0' y1='0' x2='1' y2='1'><stop offset='0' stop-color='#14261e'/><stop offset='0.55' stop-color='#224433'/><stop offset='1' stop-color='#355743'/></linearGradient><radialGradient id='glow' cx='0.82' cy='0.12' r='0.8'><stop offset='0' stop-color='#fef9c3' stop-opacity='0.22'/><stop offset='1' stop-color='#fef9c3' stop-opacity='0'/></radialGradient></defs><rect width='1200' height='800' fill='url(#g)'/><rect width='1200' height='800' fill='url(#glow)'/><g fill='none' stroke='#a7c4a0' stroke-width='3'><path d='M-20 300 Q 110 250 240 300 T 500 300 T 760 300 T 1020 300 T 1280 300' opacity='0.35'/><path d='M-20 400 Q 110 350 240 400 T 500 400 T 760 400 T 1020 400 T 1280 400' opacity='0.28'/><path d='M-20 500 Q 110 450 240 500 T 500 500 T 760 500 T 1020 500 T 1280 500' opacity='0.22'/><path d='M-20 610 Q 110 560 240 610 T 500 610 T 760 610 T 1020 610 T 1280 610' opacity='0.16'/></g><g fill='#fde68a'><circle cx='180' cy='150' r='4' opacity='0.7'/><circle cx='420' cy='110' r='3' opacity='0.55'/><circle cx='700' cy='170' r='4' opacity='0.65'/><circle cx='980' cy='120' r='3' opacity='0.5'/></g><g fill='#bbf7d0'><ellipse cx='280' cy='220' rx='22' ry='12' opacity='0.35' transform='rotate(-20 280 220)'/><ellipse cx='830' cy='250' rx='26' ry='14' opacity='0.3' transform='rotate(24 830 250)'/></g></svg>`;

const COZY_DOTS_SVG = `<svg xmlns='http://www.w3.org/2000/svg' width='1200' height='800' viewBox='0 0 1200 800'><defs><linearGradient id='g' x1='0' y1='0' x2='1' y2='1'><stop offset='0' stop-color='#2a1e1a'/><stop offset='0.6' stop-color='#3f2a22'/><stop offset='1' stop-color='#523528'/></linearGradient><radialGradient id='glow' cx='0.5' cy='0.35' r='0.75'><stop offset='0' stop-color='#fdba74' stop-opacity='0.22'/><stop offset='1' stop-color='#fdba74' stop-opacity='0'/></radialGradient></defs><rect width='1200' height='800' fill='url(#g)'/><rect width='1200' height='800' fill='url(#glow)'/><g fill='#fdba74' opacity='0.18'><circle cx='80' cy='80' r='13'/><circle cx='240' cy='80' r='13'/><circle cx='400' cy='80' r='13'/><circle cx='560' cy='80' r='13'/><circle cx='720' cy='80' r='13'/><circle cx='880' cy='80' r='13'/><circle cx='1040' cy='80' r='13'/><circle cx='1120' cy='80' r='13'/><circle cx='80' cy='240' r='13'/><circle cx='240' cy='240' r='13'/><circle cx='400' cy='240' r='13'/><circle cx='560' cy='240' r='13'/><circle cx='720' cy='240' r='13'/><circle cx='880' cy='240' r='13'/><circle cx='1040' cy='240' r='13'/><circle cx='1120' cy='240' r='13'/><circle cx='80' cy='400' r='13'/><circle cx='240' cy='400' r='13'/><circle cx='400' cy='400' r='13'/><circle cx='560' cy='400' r='13'/><circle cx='720' cy='400' r='13'/><circle cx='880' cy='400' r='13'/><circle cx='1040' cy='400' r='13'/><circle cx='1120' cy='400' r='13'/><circle cx='80' cy='560' r='13'/><circle cx='240' cy='560' r='13'/><circle cx='400' cy='560' r='13'/><circle cx='560' cy='560' r='13'/><circle cx='720' cy='560' r='13'/><circle cx='880' cy='560' r='13'/><circle cx='1040' cy='560' r='13'/><circle cx='1120' cy='560' r='13'/><circle cx='80' cy='720' r='13'/><circle cx='240' cy='720' r='13'/><circle cx='400' cy='720' r='13'/><circle cx='560' cy='720' r='13'/><circle cx='720' cy='720' r='13'/><circle cx='880' cy='720' r='13'/><circle cx='1040' cy='720' r='13'/><circle cx='1120' cy='720' r='13'/></g><g fill='#fef3c7' opacity='0.5'><circle cx='160' cy='160' r='5'/><circle cx='480' cy='320' r='5'/><circle cx='800' cy='160' r='5'/><circle cx='320' cy='480' r='5'/><circle cx='640' cy='640' r='5'/><circle cx='960' cy='480' r='5'/><circle cx='160' cy='640' r='5'/><circle cx='960' cy='320' r='5'/></g></svg>`;

const PASTEL_AURORA_BG = "radial-gradient(ellipse 65% 42% at 18% 8%, rgba(110, 231, 183, 0.55), transparent 70%), radial-gradient(ellipse 60% 45% at 82% 16%, rgba(196, 181, 253, 0.5), transparent 70%), radial-gradient(ellipse 55% 40% at 55% 88%, rgba(249, 168, 212, 0.4), transparent 70%), linear-gradient(160deg, #101d33 0%, #1d2b4d 45%, #34224d 100%)";

const LOFI_SUNSET_BG = "radial-gradient(circle at 50% 68%, #fde68a 0px, #fde68a 90px, transparent 91px), linear-gradient(180deg, #2b1b4d 0%, #6d2a5e 38%, #c7516b 62%, #f59e6c 82%, #fbbf24 100%)";

const midnightVars: ThemeVariables = { "--dh-bg": "#141518", "--dh-surface": "#202329", "--dh-surface-hover": "#262b33", "--dh-border": "#2d313a", "--dh-accent": "#818cf8", "--dh-accent-soft": "rgba(129, 140, 248, 0.16)", "--dh-text": "#eceef2", "--dh-muted": "#9aa2b1" };
const sakuraVars: ThemeVariables = { "--dh-bg": "#1d1219", "--dh-surface": "#2a1a24", "--dh-surface-hover": "#352130", "--dh-border": "#4a2b3c", "--dh-accent": "#f472b6", "--dh-accent-soft": "rgba(244, 114, 182, 0.16)", "--dh-text": "#fbeaf1", "--dh-muted": "#c99cae" };
const matchaVars: ThemeVariables = { "--dh-bg": "#101914", "--dh-surface": "#1a2620", "--dh-surface-hover": "#22332a", "--dh-border": "#2f4a3a", "--dh-accent": "#a3c585", "--dh-accent-soft": "rgba(163, 197, 133, 0.16)", "--dh-text": "#eef5e9", "--dh-muted": "#94a894" };
const lavenderVars: ThemeVariables = { "--dh-bg": "#171423", "--dh-surface": "#221d36", "--dh-surface-hover": "#2c2547", "--dh-border": "#3d3461", "--dh-accent": "#c4b5fd", "--dh-accent-soft": "rgba(196, 181, 253, 0.16)", "--dh-text": "#f1efff", "--dh-muted": "#a89ec7" };
const peachVars: ThemeVariables = { "--dh-bg": "#1e1411", "--dh-surface": "#2b1d18", "--dh-surface-hover": "#372620", "--dh-border": "#4f3429", "--dh-accent": "#fda27d", "--dh-accent-soft": "rgba(253, 162, 125, 0.16)", "--dh-text": "#fff1e8", "--dh-muted": "#c3a08f" };
const starlightVars: ThemeVariables = { "--dh-bg": "#0a1224", "--dh-surface": "#111c33", "--dh-surface-hover": "#182642", "--dh-border": "#24365c", "--dh-accent": "#5eead4", "--dh-accent-soft": "rgba(94, 234, 212, 0.14)", "--dh-text": "#e6fbf6", "--dh-muted": "#94a8c8" };

function makeTheme(id: ThemeId, name: string, description: string, variables: ThemeVariables): CuteTheme {
  const preview = { background: variables["--dh-bg"], surface: variables["--dh-surface"], accent: variables["--dh-accent"], accentSoft: variables["--dh-accent-soft"], text: variables["--dh-text"], border: variables["--dh-border"], muted: variables["--dh-muted"] };
  const swatches = [preview.background, preview.surface, preview.accent];
  return { id, name, description, swatches, previewColors: swatches, preview, variables, cssVariables: variables };
}

export const CUTE_THEMES: CuteTheme[] = [
  makeTheme("midnight", "DarkHorse Midnight", "Sleek charcoal with indigo accents. The default studio look.", midnightVars),
  makeTheme("sakura", "Sakura Blossom", "Warm plum charcoal with soft cherry-blossom pink accents.", sakuraVars),
  makeTheme("matcha", "Matcha Cloud", "Deep forest slate with creamy matcha sage accents.", matchaVars),
  makeTheme("lavender", "Lavender Dream", "Twilight indigo-slate with soft lilac-violet accents.", lavenderVars),
  makeTheme("peach", "Peach Sorbet", "Warm espresso dusk with cozy peach and coral accents.", peachVars),
  makeTheme("starlight", "Starlight Mint", "Cosmic navy with dreamy mint-aurora accents.", starlightVars),
];

export const CUTE_WALLPAPERS: CuteWallpaper[] = [
  { id: "none", name: "None", description: "No wallpaper. Flat theme surface only.", backgroundImage: "", backgroundSize: "cover", backgroundPosition: "center", previewBackground: "linear-gradient(135deg, transparent 46%, rgba(255, 255, 255, 0.22) 48%, rgba(255, 255, 255, 0.22) 52%, transparent 54%)" },
  { id: "sakura-petals", name: "Sakura Petals", description: "Drifting petals over plum dusk.", backgroundImage: svgBackground(SAKURA_SVG), backgroundSize: "cover", backgroundPosition: "center", previewBackground: svgBackground(SAKURA_SVG) },
  { id: "starry-clouds", name: "Starry Clouds", description: "Moonlit stars above soft night clouds.", backgroundImage: svgBackground(STARRY_SVG), backgroundSize: "cover", backgroundPosition: "center", previewBackground: svgBackground(STARRY_SVG) },
  { id: "matcha-waves", name: "Matcha Waves", description: "Calm sage waves under a soft glow.", backgroundImage: svgBackground(MATCHA_SVG), backgroundSize: "cover", backgroundPosition: "center", previewBackground: svgBackground(MATCHA_SVG) },
  { id: "pastel-aurora", name: "Pastel Aurora", description: "Mint, lilac and pink aurora ribbons.", backgroundImage: PASTEL_AURORA_BG, backgroundSize: "cover", backgroundPosition: "center", previewBackground: PASTEL_AURORA_BG },
  { id: "cozy-dots", name: "Cozy Dots", description: "Warm polka dots on toasted cocoa.", backgroundImage: svgBackground(COZY_DOTS_SVG), backgroundSize: "cover", backgroundPosition: "center", previewBackground: svgBackground(COZY_DOTS_SVG) },
  { id: "lofi-sunset", name: "Lo-fi Sunset", description: "Retro gradient sky with a low sun.", backgroundImage: LOFI_SUNSET_BG, backgroundSize: "cover", backgroundPosition: "center", previewBackground: LOFI_SUNSET_BG },
];

const THEME_IDS: ReadonlySet<string> = new Set(CUTE_THEMES.map((theme) => theme.id));
const BUILTIN_WALLPAPER_IDS: ReadonlySet<string> = new Set(CUTE_WALLPAPERS.map((wallpaper) => wallpaper.id));

function clampNumber(value: unknown, fallback: number, min: number, max: number): number {
  const parsed = typeof value === "number" ? value : Number(value);
  if (!Number.isFinite(parsed)) return fallback;
  return Math.min(max, Math.max(min, parsed));
}

export function sanitizeAppearancePrefs(raw: unknown): AppearancePrefs {
  const source = raw && typeof raw === "object" ? (raw as Partial<AppearancePrefs>) : {};
  const themeId: ThemeId = typeof source.themeId === "string" && THEME_IDS.has(source.themeId) ? (source.themeId as ThemeId) : DEFAULT_APPEARANCE_PREFS.themeId;
  const wallpaperId: WallpaperId = typeof source.wallpaperId === "string" && (BUILTIN_WALLPAPER_IDS.has(source.wallpaperId) || source.wallpaperId === "custom") ? (source.wallpaperId as WallpaperId) : DEFAULT_APPEARANCE_PREFS.wallpaperId;
  return {
    themeId,
    wallpaperId,
    customWallpaperUrl: typeof source.customWallpaperUrl === "string" ? source.customWallpaperUrl : "",
    wallpaperOpacity: clampNumber(source.wallpaperOpacity, DEFAULT_APPEARANCE_PREFS.wallpaperOpacity, 0, 0.6),
    wallpaperBlur: clampNumber(source.wallpaperBlur, DEFAULT_APPEARANCE_PREFS.wallpaperBlur, 0, 16),
  };
}

export function loadAppearancePrefs(): AppearancePrefs {
  if (typeof window === "undefined" || !window.localStorage) return createDefaultAppearancePrefs();
  try {
    const raw = window.localStorage.getItem(APPEARANCE_STORAGE_KEY);
    if (!raw) return createDefaultAppearancePrefs();
    return sanitizeAppearancePrefs(JSON.parse(raw) as unknown);
  } catch {
    return createDefaultAppearancePrefs();
  }
}

export function saveAppearancePrefs(prefs: AppearancePrefs): void {
  if (typeof window === "undefined" || !window.localStorage) return;
  try {
    window.localStorage.setItem(APPEARANCE_STORAGE_KEY, JSON.stringify(sanitizeAppearancePrefs(prefs)));
  } catch {
    return;
  }
}

export function getThemeById(id: ThemeId | string): CuteTheme {
  return CUTE_THEMES.find((theme) => theme.id === id) ?? CUTE_THEMES[0];
}

export function getWallpaperById(id: WallpaperId | string): CuteWallpaper | undefined {
  return CUTE_WALLPAPERS.find((wallpaper) => wallpaper.id === id);
}

export function applyThemeToDocument(prefs: AppearancePrefs): void {
  if (typeof document === "undefined") return;
  const clean = sanitizeAppearancePrefs(prefs);
  const theme = getThemeById(clean.themeId);
  const root = document.documentElement;
  Object.entries(theme.variables).forEach(([key, value]) => {
    root.style.setProperty(key, value);
  });
  root.dataset.theme = theme.id;
  root.dataset.wallpaper = clean.wallpaperId;
  const wallpaperActive =
    clean.wallpaperId !== "none" &&
    (clean.wallpaperId !== "custom" || isValidCustomWallpaperUrl(clean.customWallpaperUrl));
  root.dataset.wallpaperActive = wallpaperActive ? "true" : "false";
  root.style.colorScheme = "dark";
}

export function isValidCustomWallpaperUrl(url: string): boolean {
  const trimmed = url.trim();
  if (trimmed.startsWith("data:image/")) return true;
  if (!trimmed.startsWith("https://")) return false;
  try {
    return new URL(trimmed).protocol === "https:";
  } catch {
    return false;
  }
}

export function getCustomWallpaperUrlError(url: string): string | null {
  if (isValidCustomWallpaperUrl(url)) return null;
  if (url.trim().startsWith("data:image/")) return null;
  return "Enter a valid https:// image URL.";
}

export function validateCustomWallpaperFile(file: File): string | null {
  if (!file.type.startsWith("image/")) return "Please choose an image file.";
  if (file.size > MAX_CUSTOM_WALLPAPER_BYTES) return "Image is too large — please choose a file under 3 MiB.";
  return null;
}

export function readCustomWallpaperFile(file: File): Promise<string> {
  return new Promise<string>((resolve, reject) => {
    const validationError = validateCustomWallpaperFile(file);
    if (validationError) {
      reject(new Error(validationError));
      return;
    }
    const reader = new FileReader();
    reader.onerror = () => reject(new Error("Could not read that image. Please try again."));
    reader.onload = () => {
      if (typeof reader.result === "string" && reader.result.length > 0) {
        resolve(reader.result);
      } else {
        reject(new Error("Could not read that image. Please try again."));
      }
    };
    reader.readAsDataURL(file);
  });
}

export function getWallpaperStyle(prefs: AppearancePrefs): React.CSSProperties | null {
  const clean = sanitizeAppearancePrefs(prefs);
  if (clean.wallpaperId === "none") return null;
  let backgroundImage = "";
  let backgroundSize = "cover";
  if (clean.wallpaperId === "custom") {
    if (!isValidCustomWallpaperUrl(clean.customWallpaperUrl)) return null;
    const safeUrl = clean.customWallpaperUrl.trim().replace(/"/g, "%22").replace(/\)/g, "%29");
    backgroundImage = `url("${safeUrl}")`;
  } else {
    const wallpaper = getWallpaperById(clean.wallpaperId);
    if (!wallpaper || !wallpaper.backgroundImage) return null;
    backgroundImage = wallpaper.backgroundImage;
    backgroundSize = wallpaper.backgroundSize;
  }
  const blur = clean.wallpaperBlur;
  const style: React.CSSProperties = {
    backgroundImage,
    backgroundSize,
    backgroundPosition: "center",
    backgroundRepeat: "no-repeat",
    opacity: clean.wallpaperOpacity,
  };
  if (blur > 0) {
    style.filter = `blur(${blur}px)`;
    style.transform = `scale(${1 + blur / 32})`;
  }
  return style;
}
