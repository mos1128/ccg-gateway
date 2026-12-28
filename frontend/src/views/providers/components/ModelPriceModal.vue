<template>
  <V2Drawer v-model="visible" :title="t('providers.price.title')" width="72%" :show-footer="false">
    <V2Tabs class="mp-tabs">
      <div class="v2-tab" :class="{ active: activeTab === 'catalog' }" @click="activeTab = 'catalog'">{{ t('providers.price.tabCatalog') }}</div>
      <div class="v2-tab" :class="{ active: activeTab === 'overrides' }" @click="activeTab = 'overrides'">{{ t('providers.price.tabOverrides') }}</div>
    </V2Tabs>

    <template v-if="activeTab === 'catalog'">
      <div class="mp-toolbar">
        <div class="mp-status">
          <span :class="{ error: !!syncState?.last_error }">{{ statusText }}</span>
          <span v-if="syncState?.last_success_at" class="mp-status-time">{{ new Date(syncState.last_success_at * 1000).toLocaleString() }}</span>
        </div>
        <div class="mp-actions">
          <input v-model="keyword" class="v2-input mp-search" :placeholder="t('providers.price.searchPlaceholder')">
          <button class="v2-btn v2-btn-sm v2-btn-outline" :disabled="syncLoading" @click="emit('sync')">
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16"/><path d="M16 16h5v5"/></svg>
            {{ syncLoading ? t('providers.price.syncing') : t('providers.price.sync') }}
          </button>
        </div>
      </div>

      <div class="mp-hint">{{ t('providers.price.hint') }}</div>

      <div v-loading="loading" class="mp-table-card">
        <div class="mp-table-scroll">
          <table class="v2-table">
            <thead>
              <tr>
                <th class="mp-col-name">{{ t('providers.price.colModel') }}</th>
                <th class="mp-col-src">{{ t('providers.price.colSource') }}</th>
                <th class="mp-col-tier">{{ t('providers.price.colThreshold') }}</th>
                <th class="mp-col-price">{{ t('providers.price.colInput') }}</th>
                <th class="mp-col-price">{{ t('providers.price.colOutput') }}</th>
                <th class="mp-col-price">{{ t('providers.price.colCacheRead') }}</th>
                <th class="mp-col-price">{{ t('providers.price.colCacheCreation') }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="row in rows" :key="row.entry.model_key">
                <td class="mp-col-name mono"><OverflowText :text="row.entry.model_key" /></td>
                <td><OverflowText :text="row.entry.source_provider || '—'" /></td>
                <td class="mp-col-tier">
                  <div v-for="line in row.lines" :key="line.label" class="mp-line" :class="{ 'mp-line-tier': line.tier }">{{ line.label }}</div>
                </td>
                <td class="mono">
                  <div v-for="line in row.lines" :key="line.label" class="mp-line" :class="{ 'mp-line-tier': line.tier }">{{ formatPrice(line.input) }}</div>
                </td>
                <td class="mono">
                  <div v-for="line in row.lines" :key="line.label" class="mp-line" :class="{ 'mp-line-tier': line.tier }">{{ formatPrice(line.output) }}</div>
                </td>
                <td class="mono">
                  <div v-for="line in row.lines" :key="line.label" class="mp-line" :class="{ 'mp-line-tier': line.tier }">{{ formatPrice(line.cacheRead) }}</div>
                </td>
                <td class="mono">
                  <div v-for="line in row.lines" :key="line.label" class="mp-line" :class="{ 'mp-line-tier': line.tier }">{{ formatPrice(line.cacheCreation) }}</div>
                </td>
              </tr>
            </tbody>
          </table>
          <div v-if="!loading && !entries.length" class="mp-empty">
            {{ keyword.trim() ? t('providers.price.noMatch') : t('providers.price.emptyCatalog') }}
          </div>
        </div>
      </div>
    </template>

    <template v-else>
      <div class="mp-toolbar mp-override-bar">
        <div class="mp-actions">
          <button v-if="!editing" class="v2-btn v2-btn-sm v2-btn-primary" @click="startCreate">
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><line x1="12" y1="5" x2="12" y2="19"/><line x1="5" y1="12" x2="19" y2="12"/></svg>
            {{ t('providers.price.addOverride') }}
          </button>
        </div>
      </div>

      <div v-if="editing" class="mp-editor">
        <div class="mp-editor-row">
          <input v-model="draft.model_pattern" class="v2-input mono mp-editor-pattern" :placeholder="t('providers.price.patternPlaceholder')">
          <div class="mp-seg">
            <button type="button" class="mp-seg-btn" :class="{ active: draft.mode === 'alias' }" @click="draft.mode = 'alias'">{{ t('providers.price.modeAlias') }}</button>
            <button type="button" class="mp-seg-btn" :class="{ active: draft.mode === 'fixed' }" @click="draft.mode = 'fixed'">{{ t('providers.price.modeFixed') }}</button>
          </div>
          <div class="mp-editor-actions">
            <button class="v2-btn v2-btn-sm v2-btn-primary" :disabled="savingOverride" @click="saveDraft">{{ t('providers.price.saveOverride') }}</button>
            <button class="v2-btn v2-btn-sm v2-btn-outline" :disabled="savingOverride" @click="cancelEdit">{{ t('providers.price.cancelEdit') }}</button>
          </div>
        </div>

        <div v-if="draft.mode === 'alias'" class="mp-editor-row">
          <input v-model="draft.alias_model" class="v2-input mono mp-editor-alias" :placeholder="t('providers.price.aliasPlaceholder')">
        </div>

        <div v-else class="mp-price-grid">
          <label class="mp-price-field">
            <span>{{ t('providers.price.colInput') }}</span>
            <input v-model.number="draft.input_price_per_m" type="number" min="0" step="0.01" class="v2-input mono">
          </label>
          <label class="mp-price-field">
            <span>{{ t('providers.price.colOutput') }}</span>
            <input v-model.number="draft.output_price_per_m" type="number" min="0" step="0.01" class="v2-input mono">
          </label>
          <label class="mp-price-field">
            <span>{{ t('providers.price.colCacheRead') }}</span>
            <input v-model.number="draft.cache_read_price_per_m" type="number" min="0" step="0.01" class="v2-input mono">
          </label>
          <label class="mp-price-field">
            <span>{{ t('providers.price.colCacheCreation') }}</span>
            <input v-model.number="draft.cache_creation_price_per_m" type="number" min="0" step="0.01" class="v2-input mono">
          </label>
          <label class="mp-price-field">
            <span>{{ t('providers.price.colCache1h') }}</span>
            <input v-model="draft.cache_creation_1h_price_per_m" type="number" min="0" step="0.01" class="v2-input mono" :placeholder="t('providers.price.cache1hPlaceholder')">
          </label>
        </div>
      </div>

      <div v-loading="overridesLoading" class="mp-table-card">
        <div class="mp-table-scroll">
          <table class="v2-table">
            <thead>
              <tr>
                <th class="mp-col-name">{{ t('providers.price.colPattern') }}</th>
                <th class="mp-col-mode">{{ t('providers.price.colMode') }}</th>
                <th class="mp-col-name">{{ t('providers.price.colTarget') }}</th>
                <th class="mp-col-act">{{ t('providers.price.colActions') }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="item in overrides" :key="item.id">
                <td class="mp-col-name mono"><OverflowText :text="item.model_pattern" /></td>
                <td class="mp-col-mode">
                  <span class="v2-pill" :class="item.alias_model ? 'v2-pill-info' : 'v2-pill-neutral'">
                    {{ item.alias_model ? t('providers.price.modeAlias') : t('providers.price.modeFixed') }}
                  </span>
                </td>
                <td class="mp-col-name mono">
                  <OverflowText v-if="item.alias_model" :text="item.alias_model" />
                  <span v-else class="mp-fixed-summary">
                    {{ formatFixedSummary(item) }}
                  </span>
                </td>
                <td class="mp-col-act">
                  <div class="mp-row-acts">
                    <button class="v2-row-act" :title="t('providers.price.editOverride')" @click="startEdit(item)">
                      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20h9"/><path d="M16.5 3.5a2.121 2.121 0 1 1 3 3L7 19l-4 1 1-4Z"/></svg>
                    </button>
                    <button class="v2-row-act danger" :title="t('providers.price.deleteOverride')" @click="removeOverride(item)">
                      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/></svg>
                    </button>
                  </div>
                </td>
              </tr>
            </tbody>
          </table>
          <div v-if="!overridesLoading && !overrides.length" class="mp-empty">
            {{ t('providers.price.overrideEmpty') }}
          </div>
        </div>
      </div>
    </template>
  </V2Drawer>
</template>

<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import V2Drawer from '@/components/V2Drawer.vue'
import V2Tabs from '@/components/V2Tabs.vue'
import OverflowText from '@/components/OverflowText.vue'
import { providersApi } from '@/api/providers'
import { confirm } from '@/utils/confirm'
import { notify } from '@/utils/notification'
import { getErrorMessage } from '@/utils/error'
import type { ModelPriceCatalogEntry, ModelPriceOverride, ModelPriceTier, PriceSyncState } from '@/types/models'

const { t } = useI18n()
const CATALOG_LIMIT = 4000

interface PriceLine {
  label: string
  tier: boolean
  input: number
  output: number
  cacheRead: number
  cacheCreation: number
}

interface OverrideDraft {
  id: number | null
  model_pattern: string
  mode: 'alias' | 'fixed'
  alias_model: string
  input_price_per_m: number
  output_price_per_m: number
  cache_read_price_per_m: number
  cache_creation_price_per_m: number
  cache_creation_1h_price_per_m: string
}

const props = defineProps<{
  modelValue: boolean
  syncState: PriceSyncState | null
  syncLoading?: boolean
}>()

const emit = defineEmits<{
  'update:modelValue': [value: boolean]
  sync: []
}>()

const visible = computed({
  get: () => props.modelValue,
  set: (value) => emit('update:modelValue', value)
})

const activeTab = ref<'catalog' | 'overrides'>('catalog')
const entries = ref<ModelPriceCatalogEntry[]>([])
const loading = ref(false)
const keyword = ref('')
let searchTimer: ReturnType<typeof setTimeout> | null = null
let requestVersion = 0

const overrides = ref<ModelPriceOverride[]>([])
const overridesLoading = ref(false)
const savingOverride = ref(false)
const editing = ref(false)
const draft = ref<OverrideDraft>(emptyDraft())

function emptyDraft(): OverrideDraft {
  return {
    id: null,
    model_pattern: '',
    mode: 'alias',
    alias_model: '',
    input_price_per_m: 0,
    output_price_per_m: 0,
    cache_read_price_per_m: 0,
    cache_creation_price_per_m: 0,
    cache_creation_1h_price_per_m: ''
  }
}

const statusText = computed(() => {
  if (props.syncState?.last_error) return t('providers.price.lastSyncFailed', { error: props.syncState.last_error })
  const total = props.syncState?.model_count ?? 0
  const shown = entries.value.length
  if (!total) return t('providers.price.emptyStatus')
  return shown === total
    ? t('providers.price.total', { total })
    : t('providers.price.totalShown', { total, shown })
})

const rows = computed(() => entries.value.map((entry) => {
  const tiers = parseTiers(entry.tiers)
  const lines: PriceLine[] = [{
    label: tiers.length ? t('providers.price.baseline') : '—',
    tier: false,
    input: entry.input_price_per_m,
    output: entry.output_price_per_m,
    cacheRead: entry.cache_read_price_per_m,
    cacheCreation: entry.cache_creation_price_per_m
  }]
  for (const tier of tiers) {
    lines.push({
      label: `>${formatThreshold(tier.threshold_tokens)}`,
      tier: true,
      input: tier.input_price_per_m,
      output: tier.output_price_per_m,
      cacheRead: tier.cache_read_price_per_m,
      cacheCreation: tier.cache_creation_price_per_m
    })
  }
  return { entry, lines }
}))

function parseTiers(raw: string | null): ModelPriceTier[] {
  if (!raw) return []
  try {
    const parsed = JSON.parse(raw) as ModelPriceTier[]
    return parsed.slice().sort((a, b) => a.threshold_tokens - b.threshold_tokens)
  } catch {
    return []
  }
}

function formatThreshold(tokens: number) {
  return tokens >= 1000 ? `${Math.round(tokens / 1000)}K` : String(tokens)
}

function formatPrice(value: number) {
  if (!value) return '—'
  return `$${Number(value.toFixed(4))}`
}

function formatFixedSummary(item: ModelPriceOverride) {
  const c1h = item.cache_creation_1h_price_per_m
    ? `$${Number(item.cache_creation_1h_price_per_m.toFixed(4))}`
    : t('providers.price.auto2x')
  return `${formatPrice(item.input_price_per_m)} / ${formatPrice(item.output_price_per_m)} / ${formatPrice(item.cache_read_price_per_m)} / ${formatPrice(item.cache_creation_price_per_m)} / ${c1h}`
}

async function loadCatalog() {
  const version = ++requestVersion
  loading.value = true
  try {
    const { data } = await providersApi.getPriceCatalog(keyword.value.trim(), CATALOG_LIMIT)
    if (version !== requestVersion) return
    entries.value = data
  } catch (e: any) {
    if (version === requestVersion) notify(getErrorMessage(e, t('providers.price.loadFailed')), 'error')
  } finally {
    if (version === requestVersion) loading.value = false
  }
}

async function loadOverrides() {
  overridesLoading.value = true
  try {
    const { data } = await providersApi.getPriceOverrides()
    overrides.value = data
  } catch (e: any) {
    notify(getErrorMessage(e, t('providers.price.overrideLoadFailed')), 'error')
  } finally {
    overridesLoading.value = false
  }
}

function startCreate() {
  draft.value = emptyDraft()
  editing.value = true
}

function startEdit(item: ModelPriceOverride) {
  draft.value = {
    id: item.id,
    model_pattern: item.model_pattern,
    mode: item.alias_model ? 'alias' : 'fixed',
    alias_model: item.alias_model || '',
    input_price_per_m: item.input_price_per_m,
    output_price_per_m: item.output_price_per_m,
    cache_read_price_per_m: item.cache_read_price_per_m,
    cache_creation_price_per_m: item.cache_creation_price_per_m,
    cache_creation_1h_price_per_m: item.cache_creation_1h_price_per_m ? String(item.cache_creation_1h_price_per_m) : ''
  }
  editing.value = true
}

function cancelEdit() {
  editing.value = false
  draft.value = emptyDraft()
}

async function saveDraft() {
  const pattern = draft.value.model_pattern.trim()
  if (!pattern) {
    notify(t('providers.price.overridePatternRequired'), 'error')
    return
  }
  if (draft.value.mode === 'alias' && !draft.value.alias_model.trim()) {
    notify(t('providers.price.overrideAliasRequired'), 'error')
    return
  }
  const raw1h = String(draft.value.cache_creation_1h_price_per_m ?? '').trim()
  const parsed1h = raw1h === '' ? null : Number(raw1h)
  savingOverride.value = true
  try {
    await providersApi.savePriceOverride({
      id: draft.value.id,
      model_pattern: pattern,
      alias_model: draft.value.mode === 'alias' ? draft.value.alias_model.trim() : null,
      input_price_per_m: draft.value.mode === 'fixed' ? Number(draft.value.input_price_per_m || 0) : 0,
      output_price_per_m: draft.value.mode === 'fixed' ? Number(draft.value.output_price_per_m || 0) : 0,
      cache_read_price_per_m: draft.value.mode === 'fixed' ? Number(draft.value.cache_read_price_per_m || 0) : 0,
      cache_creation_price_per_m: draft.value.mode === 'fixed' ? Number(draft.value.cache_creation_price_per_m || 0) : 0,
      cache_creation_1h_price_per_m: draft.value.mode === 'fixed' ? parsed1h : null
    })
    notify(t('providers.price.overrideSaved'))
    cancelEdit()
    await loadOverrides()
  } catch (e: any) {
    notify(getErrorMessage(e, t('providers.price.overrideSaveFailed')), 'error')
  } finally {
    savingOverride.value = false
  }
}

async function removeOverride(item: ModelPriceOverride) {
  try {
    await confirm(t('providers.price.confirmDeleteOverride', { pattern: item.model_pattern }), t('providers.confirm.title'))
  } catch {
    return
  }
  try {
    await providersApi.deletePriceOverride(item.id)
    notify(t('providers.price.overrideDeleted'))
    if (draft.value.id === item.id) cancelEdit()
    await loadOverrides()
  } catch (e: any) {
    notify(getErrorMessage(e, t('providers.price.overrideDeleteFailed')), 'error')
  }
}

watch(() => props.modelValue, (open) => {
  if (!open) return
  keyword.value = ''
  editing.value = false
  loadCatalog()
  loadOverrides()
})
watch(activeTab, (tab) => {
  if (tab === 'overrides' && props.modelValue) loadOverrides()
})
watch(keyword, () => {
  if (!props.modelValue || activeTab.value !== 'catalog') return
  if (searchTimer) clearTimeout(searchTimer)
  searchTimer = setTimeout(loadCatalog, 250)
})
watch(() => props.syncState?.updated_at, () => {
  if (props.modelValue && activeTab.value === 'catalog') loadCatalog()
})
onUnmounted(() => {
  if (searchTimer) clearTimeout(searchTimer)
})
</script>

<style scoped>
.mp-tabs { margin-bottom: 14px; }
.mp-toolbar { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
.mp-override-bar { justify-content: flex-end; margin-bottom: 12px; }
.mp-status { display: flex; flex-direction: column; gap: 2px; min-width: 0; font-size: var(--v2-fs-sm); color: var(--v2-text-2); }
.mp-status .error { color: var(--v2-danger); overflow-wrap: anywhere; }
.mp-status-time { font-size: var(--v2-fs-xs); color: var(--v2-text-3); }
.mp-actions { display: flex; align-items: center; gap: 8px; }
.mp-search { width: 200px; height: 28px; }
.mp-hint { margin: 10px 0 14px; font-size: var(--v2-fs-xs); color: var(--v2-text-3); line-height: 1.5; }
.mp-editor { display: flex; flex-direction: column; gap: 10px; padding: 14px; margin-bottom: 14px; border: none; border-radius: var(--v2-r); background: var(--v2-surface-2); }
.mp-editor-row { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.mp-editor-pattern { flex: 1; min-width: 220px; }
.mp-editor-alias { flex: 1; min-width: 240px; }
.mp-editor-actions { display: flex; align-items: center; gap: 6px; margin-left: auto; }
.mp-seg { display: inline-flex; padding: 3px; border-radius: 999px; background: var(--v2-track-bg); border: none; }
.mp-seg-btn { border: 0; background: transparent; color: var(--v2-text-2); font-size: var(--v2-fs-xs); font-weight: var(--v2-fw-medium); padding: 4px 11px; border-radius: 999px; cursor: pointer; transition: background 0.15s, color 0.15s; }
.mp-seg-btn.active { background: var(--v2-signal); color: var(--v2-on-signal); font-weight: var(--v2-fw-semibold); }
.mp-price-grid { display: grid; grid-template-columns: repeat(5, minmax(0, 1fr)); gap: 8px; }
.mp-price-field { display: flex; flex-direction: column; gap: 4px; font-size: var(--v2-fs-xs); color: var(--v2-text-2); }
.mp-table-card { flex: 1; min-height: 120px; display: flex; flex-direction: column; overflow: hidden; border: none; border-radius: var(--v2-r); background: var(--v2-surface-solid); box-shadow: 0 0 0 1px var(--v2-surface-3); }
.mp-table-scroll { flex: 1; overflow: auto; }
.mp-table-scroll .v2-table { table-layout: fixed; }
.mp-table-scroll thead th { position: sticky; top: 0; z-index: 1; background: var(--v2-table-head-bg); }
.mp-table-scroll .v2-table th,
.mp-table-scroll .v2-table td { padding: 12px 14px; text-align: center; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.mp-table-scroll .v2-table .mp-col-name { text-align: left; }
.mp-table-scroll .v2-table .mp-col-src { width: 136px; }
.mp-table-scroll .v2-table .mp-col-tier { width: 92px; }
.mp-table-scroll .v2-table .mp-col-price { width: 100px; }
.mp-table-scroll .v2-table .mp-col-mode { width: 110px; }
.mp-table-scroll .v2-table .mp-col-act { width: 96px; }
.mp-row-acts { display: inline-flex; align-items: center; gap: 4px; }
.mp-fixed-summary { font-size: var(--v2-fs-xs); color: var(--v2-text-2); }
.mp-line + .mp-line { margin-top: 4px; }
.mp-line-tier { color: var(--v2-text-3); font-size: var(--v2-fs-xs); }
.mp-empty { padding: 28px 0; text-align: center; font-size: var(--v2-fs-sm); color: var(--v2-text-3); }
</style>
