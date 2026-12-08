/** @type {import('tailwindcss').Config} */
export default {
  content: ['./index.html', './src/**/*.{ts,tsx}'],
  darkMode: 'selector',
  theme: {
    extend: {
      colors: {
        background: 'var(--background)',
        surface: 'var(--surface)',
        foreground: 'var(--text)',
        muted: 'var(--muted)',
        border: 'var(--border)',
        hover: 'var(--hover)',
        selected: 'var(--selected)',
        accent: 'var(--accent)',
        'accent-foreground': 'var(--on-accent)',
        focus: 'var(--focus)',
        success: 'var(--success)',
        warning: 'var(--warning)',
        error: 'var(--error)',
      },
    },
  },
}
