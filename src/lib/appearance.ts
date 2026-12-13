import type { Style, Theme } from "./types";

/** Everything that decides how the app looks. */
export interface Look {
  theme: Theme;
  style: Style;
  /** Low-resource mode: no glass. */
  low: boolean;
  /** Windows accent shades, lightest to darkest; empty when unknown. */
  accent: string[];
}

const CACHE_KEY = "vinco.look";
const darkQuery = window.matchMedia("(prefers-color-scheme: dark)");
// Follows Windows Settings → Personalization → Colors → Transparency effects.
const solidQuery = window.matchMedia("(prefers-reduced-transparency: reduce)");

export const isGlass = (s: Style) => s === "liquidGlass" || s === "frostedGlass";
export const isDark = (t: Theme) => t === "dark" || (t === "system" && darkQuery.matches);
/** Glass only shows when Windows and the device allow it. */
export const glassAllowed = (low: boolean) => !low && !solidQuery.matches;

export function onSystemLookChange(fn: () => void) {
  darkQuery.addEventListener("change", fn);
  solidQuery.addEventListener("change", fn);
  return () => {
    darkQuery.removeEventListener("change", fn);
    solidQuery.removeEventListener("change", fn);
  };
}

type Rgb = [number, number, number];
const parse = (hex: string): Rgb => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)) as Rgb;

function luminance(c: Rgb) {
  const [r, g, b] = c.map((v) => {
    const x = v / 255;
    return x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: Rgb, b: Rgb) {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/**
 * Accent colours for the current theme. Windows uses a light shade on dark and a
 * dark shade on light; a pale or very dark accent is pushed on until text in
 * that colour is readable (WCAG AA) on the app's surfaces.
 */
export function accentTokens(palette: string[], dark: boolean) {
  if (palette.length < 7) return null;
  let c = parse(palette[dark ? 1 : 4]);
  const surface: Rgb = dark ? [50, 50, 50] : [238, 238, 238];
  const target = dark ? 255 : 0;
  for (let i = 0; i < 20 && contrast(c, surface) < 4.6; i++) {
    c = c.map((v) => Math.round(v + (target - v) * 0.1)) as Rgb;
  }
  const hover = c.map((v) => Math.round(v + ((dark ? 255 : 0) - v) * 0.14)) as Rgb;
  const black: Rgb = [0, 0, 0];
  const white: Rgb = [255, 255, 255];
  const css = (v: Rgb) => `rgb(${v.join(" ")})`;
  return {
    "--app-accent": css(c),
    "--app-accent-hover": css(hover),
    "--app-accent-fg": contrast(c, white) >= contrast(c, black) ? "#ffffff" : "#000000",
    "--app-accent-soft": `rgb(${c.join(" ")} / ${dark ? 0.14 : 0.1})`,
  };
}

export function applyLook(look: Look) {
  const root = document.documentElement;
  const dark = isDark(look.theme);
  root.classList.toggle("dark", dark);
  root.dataset.style = look.style;
  root.toggleAttribute("data-solid", !glassAllowed(look.low));
  const tokens = look.style === "accent" ? accentTokens(look.accent, dark) : null;
  for (const name of ["--app-accent", "--app-accent-hover", "--app-accent-fg", "--app-accent-soft"] as const) {
    if (tokens) root.style.setProperty(name, tokens[name]);
    else root.style.removeProperty(name);
  }
  try {
    localStorage.setItem(CACHE_KEY, JSON.stringify(look));
  } catch {
    // Only a cache for the first frame.
  }
}

/** Look of the previous session, so the first frame already has the right colours. */
export function cachedLook(): Look {
  try {
    const l = JSON.parse(localStorage.getItem(CACHE_KEY) ?? "null") as Look | null;
    if (l?.theme && l.style && Array.isArray(l.accent)) return l;
  } catch {
    // Fall through to the defaults.
  }
  return { theme: "system", style: "default", low: false, accent: [] };
}
