import { useEffect, useRef, useState, type ChangeEvent } from "react";
import { Check, ImagePlus, RotateCcw, Upload, X } from "lucide-react";
import { CUTE_THEMES, CUTE_WALLPAPERS, createDefaultAppearancePrefs, getCustomWallpaperUrlError, getThemeById, isValidCustomWallpaperUrl, readCustomWallpaperFile, validateCustomWallpaperFile, type AppearancePrefs, type WallpaperId } from "../lib/themes";

export interface AppearanceSettingsPanelProps {
  prefs: AppearancePrefs;
  onChange: (next: AppearancePrefs) => void;
}

export default function AppearanceSettingsPanel({ prefs, onChange }: AppearanceSettingsPanelProps) {
  const activeTheme = getThemeById(prefs.themeId);
  const accent = activeTheme.variables["--dh-accent"];
  const [urlInput, setUrlInput] = useState(prefs.customWallpaperUrl.startsWith("https://") ? prefs.customWallpaperUrl : "");
  const [error, setError] = useState<string | null>(null);
  const [isReadingFile, setIsReadingFile] = useState(false);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const hasActiveWallpaper = prefs.wallpaperId !== "none";
  const hasCustomWallpaper = isValidCustomWallpaperUrl(prefs.customWallpaperUrl);
  const isCustomSelected = prefs.wallpaperId === "custom";

  useEffect(() => {
    setUrlInput(prefs.customWallpaperUrl.startsWith("https://") ? prefs.customWallpaperUrl : "");
  }, [prefs.customWallpaperUrl]);

  function handleFileChange(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    const validationError = validateCustomWallpaperFile(file);
    if (validationError) {
      setError(validationError);
      return;
    }
    setIsReadingFile(true);
    setError(null);
    readCustomWallpaperFile(file)
      .then((dataUrl) => {
        onChange({ ...prefs, wallpaperId: "custom", customWallpaperUrl: dataUrl });
        setUrlInput("");
      })
      .catch((caught: unknown) => {
        setError(caught instanceof Error ? caught.message : "Could not read that image. Please try again.");
      })
      .finally(() => setIsReadingFile(false));
  }

  function handleApplyUrl() {
    const trimmed = urlInput.trim();
    const urlError = getCustomWallpaperUrlError(trimmed);
    if (urlError) {
      setError(urlError);
      return;
    }
    setError(null);
    onChange({ ...prefs, wallpaperId: "custom", customWallpaperUrl: trimmed });
  }

  function handleClearCustom() {
    setError(null);
    setUrlInput("");
    onChange({
      ...prefs,
      wallpaperId: prefs.wallpaperId === "custom" ? "none" : prefs.wallpaperId,
      customWallpaperUrl: "",
    });
  }

  function handleSelectWallpaper(id: WallpaperId) {
    if (id === "custom" && !hasCustomWallpaper) {
      fileInputRef.current?.click();
      return;
    }
    setError(null);
    onChange({ ...prefs, wallpaperId: id });
  }

  function handleReset() {
    setError(null);
    setUrlInput("");
    onChange(createDefaultAppearancePrefs());
  }

  const customPreviewStyle = hasCustomWallpaper
    ? { backgroundImage: `url("${prefs.customWallpaperUrl.trim().replace(/"/g, "%22")}")` }
    : { backgroundImage: "linear-gradient(135deg, rgba(255, 255, 255, 0.14), rgba(255, 255, 255, 0.04))" };

  return (
    <div className="w-full overflow-hidden rounded-xl border text-[var(--dh-text)]" style={{ borderColor: activeTheme.variables["--dh-border"], backgroundColor: activeTheme.variables["--dh-surface"] }}>
      <div className="px-4 py-4 sm:px-5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="min-w-0">
            <h3 className="text-sm font-semibold">Theme</h3>
            <p className="mt-0.5 text-xs leading-relaxed text-[var(--dh-muted)]">Pick a color palette for surfaces, accents, and text.</p>
          </div>
          <span className="rounded-full px-2.5 py-1 text-[11px] font-medium" style={{ backgroundColor: activeTheme.variables["--dh-accent-soft"], color: accent }}>{activeTheme.name}</span>
        </div>
        <div className="mt-3 grid grid-cols-2 gap-2 md:grid-cols-3 xl:grid-cols-6" role="radiogroup" aria-label="Theme">
          {CUTE_THEMES.map((theme) => {
            const isActive = theme.id === prefs.themeId;
            return (
              <button key={theme.id} type="button" role="radio" aria-checked={isActive} title={theme.description} onClick={() => onChange({ ...prefs, themeId: theme.id })} className="group flex min-w-0 items-center gap-2.5 rounded-lg border px-3 py-2.5 text-left transition hover:brightness-125 focus:outline-none" style={{ borderColor: isActive ? theme.variables["--dh-accent"] : theme.variables["--dh-border"], backgroundColor: isActive ? theme.variables["--dh-accent-soft"] : theme.variables["--dh-bg"] }}>
                <span className="flex shrink-0 -space-x-1.5" aria-hidden="true">
                  {theme.swatches.map((color) => (
                    <span key={color} className="h-4 w-4 rounded-full border border-black/30" style={{ backgroundColor: color }} />
                  ))}
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-xs font-medium">{theme.name}</span>
                  <span className="mt-0.5 block truncate text-[10px] text-[var(--dh-muted)]">{isActive ? "Active" : theme.description}</span>
                </span>
                {isActive && <Check className="h-3.5 w-3.5 shrink-0" style={{ color: theme.variables["--dh-accent"] }} aria-hidden="true" />}
              </button>
            );
          })}
        </div>
      </div>

      <div className="border-t px-4 py-4 sm:px-5" style={{ borderColor: activeTheme.variables["--dh-border"] }}>
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="min-w-0">
            <h3 className="text-sm font-semibold">Wallpaper</h3>
            <p className="mt-0.5 text-xs leading-relaxed text-[var(--dh-muted)]">Built-in artwork works fully offline. You can also upload an image or link a secure image URL.</p>
          </div>
          {hasCustomWallpaper && (
            <button type="button" onClick={handleClearCustom} className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] font-medium transition hover:brightness-125" style={{ borderColor: activeTheme.variables["--dh-border"], color: activeTheme.variables["--dh-muted"] }}>
              <X className="h-3 w-3" aria-hidden="true" /> Clear custom
            </button>
          )}
        </div>

        <div className="mt-3 grid grid-cols-3 gap-2 sm:grid-cols-4" role="radiogroup" aria-label="Wallpaper">
          {CUTE_WALLPAPERS.map((wallpaper) => {
            const isActive = prefs.wallpaperId === wallpaper.id;
            return (
              <button key={wallpaper.id} type="button" role="radio" aria-checked={isActive} title={wallpaper.description} onClick={() => handleSelectWallpaper(wallpaper.id)} className="group min-w-0 text-left focus:outline-none">
                <span className="relative block aspect-[16/10] w-full overflow-hidden rounded-lg border bg-cover bg-center transition group-hover:brightness-110" style={{ backgroundImage: wallpaper.previewBackground, borderColor: isActive ? accent : activeTheme.variables["--dh-border"], boxShadow: isActive ? `0 0 0 1px ${accent}` : undefined }}>
                  {wallpaper.id === "none" && <span className="absolute inset-0 grid place-items-center text-[10px] font-medium uppercase tracking-wider text-[var(--dh-muted)]">None</span>}
                  {isActive && (
                    <span className="absolute right-1.5 top-1.5 grid h-5 w-5 place-items-center rounded-full text-black" style={{ backgroundColor: accent }}>
                      <Check className="h-3 w-3" aria-hidden="true" />
                    </span>
                  )}
                </span>
                <span className="mt-1.5 block truncate text-[11px] font-medium">{wallpaper.name}</span>
              </button>
            );
          })}

          <button type="button" role="radio" aria-checked={isCustomSelected} title="Custom wallpaper" onClick={() => handleSelectWallpaper("custom")} className="group min-w-0 text-left focus:outline-none">
            <span className="relative block aspect-[16/10] w-full overflow-hidden rounded-lg border bg-cover bg-center transition group-hover:brightness-110" style={{ ...customPreviewStyle, borderColor: isCustomSelected ? accent : activeTheme.variables["--dh-border"], boxShadow: isCustomSelected ? `0 0 0 1px ${accent}` : undefined }}>
              {!hasCustomWallpaper && (
                <span className="absolute inset-0 flex flex-col items-center justify-center gap-1 text-[var(--dh-muted)]">
                  <ImagePlus className="h-4 w-4" aria-hidden="true" />
                  <span className="text-[10px] font-medium">Upload</span>
                </span>
              )}
              {hasCustomWallpaper && isCustomSelected && (
                <span className="absolute right-1.5 top-1.5 grid h-5 w-5 place-items-center rounded-full text-black" style={{ backgroundColor: accent }}>
                  <Check className="h-3 w-3" aria-hidden="true" />
                </span>
              )}
            </span>
            <span className="mt-1.5 block truncate text-[11px] font-medium">Custom</span>
          </button>
        </div>

        <div className="mt-4 flex flex-col gap-2 sm:flex-row sm:items-center">
          <input ref={fileInputRef} type="file" accept=".png,.jpg,.jpeg,.gif,.webp,.avif,.svg,.bmp" className="sr-only" aria-label="Upload custom wallpaper" onChange={handleFileChange} />
          <button type="button" disabled={isReadingFile} onClick={() => fileInputRef.current?.click()} className="inline-flex shrink-0 items-center justify-center gap-2 rounded-lg px-3 py-2 text-xs font-semibold text-black transition hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-60" style={{ backgroundColor: accent }}>
            <Upload className="h-3.5 w-3.5" aria-hidden="true" /> {isReadingFile ? "Reading…" : "Upload image"}
          </button>
          <form className="flex min-w-0 flex-1 gap-2" onSubmit={(event) => { event.preventDefault(); handleApplyUrl(); }}>
            <input type="url" value={urlInput} onChange={(event) => { setUrlInput(event.target.value); if (error) setError(null); }} placeholder="https://example.com/wallpaper.jpg" aria-label="Custom wallpaper image URL" className="min-w-0 flex-1 rounded-lg border px-3 py-2 text-xs text-[var(--dh-text)] outline-none placeholder:text-[var(--dh-muted)] focus:ring-1" style={{ borderColor: activeTheme.variables["--dh-border"], backgroundColor: activeTheme.variables["--dh-bg"], caretColor: accent }} />
            <button type="submit" className="shrink-0 rounded-lg border px-3 py-2 text-xs font-medium transition hover:brightness-125" style={{ borderColor: activeTheme.variables["--dh-border"] }}>Apply URL</button>
          </form>
        </div>
        <p className="mt-2 text-[11px] leading-relaxed text-[var(--dh-muted)]">Uploads stay on this device and are capped at 3 MiB. URL wallpapers must use https://.</p>
        {error && <p role="alert" className="mt-2 text-xs font-medium text-rose-300">{error}</p>}
      </div>

      <div className="border-t px-4 py-4 sm:px-5" style={{ borderColor: activeTheme.variables["--dh-border"] }}>
        <h3 className="text-sm font-semibold">Wallpaper effects</h3>
        <p className="mt-0.5 text-xs leading-relaxed text-[var(--dh-muted)]">{hasActiveWallpaper ? "Tune how strongly the wallpaper shows through, and soften it with blur." : "Choose a wallpaper above to adjust its opacity and blur."}</p>
        <div className="mt-4 grid gap-4 sm:grid-cols-2">
          <label className={`block ${hasActiveWallpaper ? "" : "opacity-50"}`}>
            <span className="flex items-center justify-between gap-3">
              <span className="text-xs font-medium">Opacity</span>
              <span className="rounded-md px-2 py-0.5 font-mono text-[11px]" style={{ backgroundColor: activeTheme.variables["--dh-accent-soft"], color: accent }}>{Math.round(prefs.wallpaperOpacity * 100)}%</span>
            </span>
            <input type="range" min={0} max={0.6} step={0.01} value={prefs.wallpaperOpacity} disabled={!hasActiveWallpaper} onChange={(event) => onChange({ ...prefs, wallpaperOpacity: Number(event.target.value) })} className="mt-2 w-full cursor-pointer disabled:cursor-not-allowed" style={{ accentColor: accent }} aria-label="Wallpaper opacity" />
            <span className="mt-1 flex justify-between text-[10px] text-[var(--dh-muted)]"><span>Hidden</span><span>Subtle</span></span>
          </label>
          <label className={`block ${hasActiveWallpaper ? "" : "opacity-50"}`}>
            <span className="flex items-center justify-between gap-3">
              <span className="text-xs font-medium">Blur</span>
              <span className="rounded-md px-2 py-0.5 font-mono text-[11px]" style={{ backgroundColor: activeTheme.variables["--dh-accent-soft"], color: accent }}>{Math.round(prefs.wallpaperBlur)}px</span>
            </span>
            <input type="range" min={0} max={16} step={1} value={prefs.wallpaperBlur} disabled={!hasActiveWallpaper} onChange={(event) => onChange({ ...prefs, wallpaperBlur: Number(event.target.value) })} className="mt-2 w-full cursor-pointer disabled:cursor-not-allowed" style={{ accentColor: accent }} aria-label="Wallpaper blur" />
            <span className="mt-1 flex justify-between text-[10px] text-[var(--dh-muted)]"><span>Sharp</span><span>Soft</span></span>
          </label>
        </div>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-3 border-t px-4 py-3.5 sm:px-5" style={{ borderColor: activeTheme.variables["--dh-border"] }}>
        <p className="text-[11px] text-[var(--dh-muted)]">Changes apply immediately and are saved on this device.</p>
        <button type="button" onClick={handleReset} className="inline-flex items-center gap-1.5 rounded-lg border px-3 py-2 text-xs font-medium transition hover:brightness-125 focus:outline-none" style={{ borderColor: activeTheme.variables["--dh-border"] }}>
          <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" /> Reset appearance
        </button>
      </div>
    </div>
  );
}
