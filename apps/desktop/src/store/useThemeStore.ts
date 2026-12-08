import { create } from 'zustand'
export type Theme = 'system' | 'light' | 'dark'
export const colorScheme = '(prefers-color-scheme: dark)'
const storageKey = 'opendefaults-theme'

function readTheme(): Theme {
  try {
    const value = localStorage.getItem(storageKey)
    if (value === 'light' || value === 'dark') return value
  } catch {
    // Appearance still works when storage is unavailable.
  }
  return 'system'
}

export function applyTheme(theme: Theme) {
  const dark = theme === 'dark' || (theme === 'system' && window.matchMedia(colorScheme).matches)
  document.documentElement.dataset.theme = dark ? 'dark' : 'light'
}

export const useThemeStore = create<{
  theme: Theme
  setTheme: (theme: Theme) => void
}>((set) => ({
  theme: readTheme(),
  setTheme: (theme) => {
    set({ theme })
    applyTheme(theme)
    try {
      localStorage.setItem(storageKey, theme)
    } catch {
      // Keep the selection for this session.
    }
  },
}))
