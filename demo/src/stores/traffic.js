import { defineStore } from 'pinia'
import { ref, computed } from 'vue'
import { mockRecords } from '@/data/mockRecords'

export const TABS = ['Overview','Request','Response','Headers','Cookies','SSL','Timing','Notes']

export const useTrafficStore = defineStore('traffic', () => {
  const records = ref([...mockRecords])
  const mode = ref('Proxy')
  const view = ref('tree')
  const filter = ref('all')
  const query = ref('')
  const selectedId = ref('r2')
  const activeTab = ref('Overview')
  const running = ref(true)
  const settingsOpen = ref(false)
  const settingsPage = ref('General')
  const contextMenu = ref({ visible: false, x: 0, y: 0, recordId: null })
  const toasts = ref([])

  /* ---- computed ---- */
  const selectedRecord = computed(() => records.value.find(r => r.id === selectedId.value) || null)

  const filteredRecords = computed(() => {
    const q = query.value.trim().toLowerCase()
    return records.value.filter(r => {
      const mf = filter.value === 'all' ||
        (filter.value === 'https' && r.tls) ||
        String(r.status).startsWith(filter.value)
      const hs = `${r.method} ${r.host} ${r.path} ${r.status}`.toLowerCase()
      return mf && (!q || hs.includes(q))
    })
  })

  const totalSize = computed(() => filteredRecords.value.reduce((s, r) => s + r.size, 0))
  const avgDuration = computed(() => {
    const v = filteredRecords.value
    return v.length ? Math.round(v.reduce((s, r) => s + r.duration, 0) / v.length) : 0
  })

  /* ---- tree build ---- */
  const treeData = computed(() => {
    const hm = new Map()
    filteredRecords.value.forEach(r => {
      if (!hm.has(r.host)) hm.set(r.host, [])
      hm.get(r.host).push(r)
    })
    return Array.from(hm.entries()).map(([host, hrs]) => {
      const pg = new Map()
      hrs.forEach(r => {
        const f = r.path.split('/').filter(Boolean)[0] || '/'
        if (!pg.has(f)) pg.set(f, [])
        pg.get(f).push(r)
      })
      return {
        host,
        count: hrs.length,
        groups: Array.from(pg.entries()).map(([seg, sr]) => ({ segment: seg, count: sr.length, records: sr }))
      }
    })
  })

  /* ---- actions ---- */
  function select(id) { selectedId.value = id }
  function setFilter(f) { filter.value = f }
  function setView(v) { view.value = v }
  function setQuery(q) { query.value = q }
  function setMode(m) { mode.value = m }
  function setTab(t) { activeTab.value = t }
  function toggleRunning() { running.value = !running.value }
  function stop() { running.value = false }

  function clearAll() {
    records.value = []
    selectedId.value = null
    filter.value = 'all'
    query.value = ''
  }

  function showToast(msg) {
    const id = Date.now()
    toasts.value.push({ id, msg })
    setTimeout(() => { toasts.value = toasts.value.filter(t => t.id !== id) }, 2000)
  }

  function openContextMenu(recordId, x, y) {
    contextMenu.value = { visible: true, x, y, recordId }
  }
  function closeContextMenu() { contextMenu.value.visible = false }

  function focusHost(host) {
    query.value = host
    closeContextMenu()
  }

  return {
    records, mode, view, filter, query, selectedId, activeTab, running,
    settingsOpen, settingsPage, contextMenu, toasts,
    selectedRecord, filteredRecords, totalSize, avgDuration, treeData,
    select, setFilter, setView, setQuery, setMode, setTab, toggleRunning, stop,
    clearAll, showToast, openContextMenu, closeContextMenu, focusHost,
  }
})
