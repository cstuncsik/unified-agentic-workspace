export type ThemeMode = "system" | "light" | "dark";

const STORAGE_KEY = "uaw.v1.theme";

// Exactly one of these classes is present on <html> at any time.
const THEME_CLASS: Record<ThemeMode, string> = {
  system: "theme-renascent",
  light: "theme-renascent-light",
  dark: "theme-renascent-dark",
};

export function getStoredTheme(): ThemeMode {
  let value: string | null;
  try {
    value = localStorage.getItem(STORAGE_KEY);
  } catch {
    return "dark";
  }
  return value === "light" || value === "dark" || value === "system" ? value : "dark";
}

/** Apply a theme mode to the document root and persist the choice. */
export function applyTheme(mode: ThemeMode): void {
  // Renascent's OS media query also targets :root and wins over explicit dark
  // on a light system. Apply the same class below it for the actual surfaces.
  for (const element of [document.documentElement, document.body]) {
    element.classList.remove(...Object.values(THEME_CLASS));
    element.classList.add(THEME_CLASS[mode]);
  }
  try {
    localStorage.setItem(STORAGE_KEY, mode);
  } catch {
    // A restricted webview can still apply appearance for the current window.
  }
}
