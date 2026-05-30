import { ref, watch } from 'vue'

const DARK_VARS = {
  '--window-bg': '#17191d', '--panel': '#202329', '--panel-raised': '#262a31',
  '--panel-soft': '#2d323b', '--border': '#373c46',
  '--border-soft': 'rgba(255,255,255,0.07)', '--text': '#e5e7eb',
  '--text-muted': '#9ca3af', '--text-dim': '#6b7280',
}

const LIGHT_VARS = {
  '--window-bg': '#f8f9fa', '--panel': '#ffffff', '--panel-raised': '#f1f3f5',
  '--panel-soft': '#e9ecef', '--border': '#dee2e6',
  '--border-soft': 'rgba(0,0,0,0.04)', '--text': '#212529',
  '--text-muted': '#6c757d', '--text-dim': '#adb5bd',
}

const STORAGE_KEY = 'qianlier-theme'

export function useTheme() {
  const saved = localStorage.getItem(STORAGE_KEY)
  const dark = ref(saved !== null ? saved === 'dark' : true)

  function apply() {
    const vars = dark.value ? DARK_VARS : LIGHT_VARS
    const root = document.documentElement
    Object.entries(vars).forEach(([k, v]) => root.style.setProperty(k, v))
    root.style.setProperty('color-scheme', dark.value ? 'dark' : 'light')
  }

  function toggle() {
    dark.value = !dark.value
    localStorage.setItem(STORAGE_KEY, dark.value ? 'dark' : 'light')
    apply()
  }

  apply()

  return { dark, toggle }
}
