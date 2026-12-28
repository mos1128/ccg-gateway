<template>
  <div
    ref="root"
    class="v2-chip-row"
    :class="{ 'is-scrollable': scrollable, 'is-overflowing': isOverflowing }"
  >
    <button
      v-if="scrollable && isOverflowing"
      class="v2-chips-arrow"
      type="button"
      :aria-label="t('common.scrollLeft')"
      :disabled="!canScrollLeft"
      @click="scrollChips(-1)"
    >
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="m15 18-6-6 6-6" />
      </svg>
    </button>

    <div ref="scroller" class="v2-chip-track" @scroll="updateState">
      <button
        v-for="c in tabs"
        :key="c.id"
        type="button"
        class="v2-chip"
        :class="{ on: isOn(c.id) }"
        :style="c.chipStyle"
        @click="handleClick(c.id)"
      >
        <span class="v2-chip-icon-wrapper" :class="{ 'is-dark-icon': c.darkIcon }">
          <CliBrandIcon :type="c.id" width="13" height="13" />
        </span>
        {{ c.label }}
      </button>
    </div>

    <button
      v-if="scrollable && isOverflowing"
      class="v2-chips-arrow"
      type="button"
      :aria-label="t('common.scrollRight')"
      :disabled="!canScrollRight"
      @click="scrollChips(1)"
    >
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="m9 18 6-6-6-6" />
      </svg>
    </button>
  </div>
</template>

<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import type { AgentFeatureName, AgentIcon, CliType, CliFlags } from '@/types/models'
import CliBrandIcon from '@/components/CliBrandIcon.vue'
import { useAgentStore } from '@/stores/agents'

function parseHexRgb(color?: string | null): [number, number, number] | null {
  if (!color || !/^#[0-9a-fA-F]{6}$/.test(color)) return null
  return [
    parseInt(color.slice(1, 3), 16),
    parseInt(color.slice(3, 5), 16),
    parseInt(color.slice(5, 7), 16),
  ]
}

function isChromaticHex(color?: string | null): color is string {
  const rgb = parseHexRgb(color)
  if (!rgb) return false
  return Math.max(rgb[0], rgb[1], rgb[2]) - Math.min(rgb[0], rgb[1], rgb[2]) >= 36
}

function rgbToHex(r: number, g: number, b: number): string {
  return `#${[r, g, b]
    .map((v) => Math.round(Math.max(0, Math.min(255, v))).toString(16).padStart(2, '0'))
    .join('')}`
}

function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  const rn = r / 255
  const gn = g / 255
  const bn = b / 255
  const max = Math.max(rn, gn, bn)
  const min = Math.min(rn, gn, bn)
  const l = (max + min) / 2
  if (max === min) return [0, 0, l]
  const d = max - min
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min)
  const h = max === rn
    ? (gn - bn) / d + (gn < bn ? 6 : 0)
    : max === gn
      ? (bn - rn) / d + 2
      : (rn - gn) / d + 4
  return [h * 60, s, l]
}

function hslToRgb(h: number, s: number, l: number): [number, number, number] {
  const c = (1 - Math.abs(2 * l - 1)) * s
  const x = c * (1 - Math.abs(((h / 60) % 2) - 1))
  const m = l - c / 2
  let r = 0
  let g = 0
  let b = 0
  if (h < 60) {
    r = c; g = x
  } else if (h < 120) {
    r = x; g = c
  } else if (h < 180) {
    g = c; b = x
  } else if (h < 240) {
    g = x; b = c
  } else if (h < 300) {
    r = x; b = c
  } else {
    r = c; b = x
  }
  return [(r + m) * 255, (g + m) * 255, (b + m) * 255]
}

function deriveChipBrandPair(hex: string): { light: string; dark: string } {
  const rgb = parseHexRgb(hex)!
  const [h, s] = rgbToHsl(...rgb)
  const brightHue = h >= 45 && h <= 190
  const lightL = brightHue ? 0.30 : 0.44
  const darkL = brightHue ? 0.54 : 0.70
  const lightS = Math.min(0.76, Math.max(0.48, s))
  const darkS = Math.min(0.84, Math.max(0.55, s))
  return {
    light: rgbToHex(...hslToRgb(h, lightS, lightL)),
    dark: rgbToHex(...hslToRgb(h, darkS, darkL)),
  }
}

function extractChipBrandStyle(icon?: AgentIcon | null): Record<string, string> | undefined {
  const gradHex = icon?.linear_gradient?.find((stop) => isChromaticHex(stop.color))?.color
  const pathHex = icon?.paths?.find((path) => isChromaticHex(path.fill))?.fill
  const hex = gradHex || pathHex
  if (!hex) return undefined
  const { light, dark } = deriveChipBrandPair(hex)
  return {
    '--v2-chip-brand-light': light,
    '--v2-chip-brand-dark': dark,
  }
}

function isDarkAgentIcon(icon?: AgentIcon | null): boolean {
  if (!icon) return true
  const rgb = parseHexRgb(icon.paths?.[0]?.fill)
  if (!rgb) return false
  return 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2] < 110
}

const props = withDefaults(defineProps<{
  flags?: CliFlags
  feature?: AgentFeatureName
  mode?: 'toggle' | 'select'
  modelValue?: CliType
  scrollable?: boolean
}>(), {
  mode: 'toggle',
  scrollable: false,
})

const emit = defineEmits<{
  toggle: [cliType: CliType, enabled: boolean]
  'update:modelValue': [cliType: CliType]
}>()

const { t } = useI18n()
const agentStore = useAgentStore()
const tabs = computed(() => (props.feature
  ? agentStore.agentsFor(props.feature)
  : agentStore.visibleAgents
).map((agent) => ({
  id: agent.id,
  label: agent.name,
  chipStyle: extractChipBrandStyle(agent.icon),
  darkIcon: isDarkAgentIcon(agent.icon),
})))

const root = ref<HTMLElement | null>(null)
const scroller = ref<HTMLElement | null>(null)
const isOverflowing = ref(false)
const canScrollLeft = ref(false)
const canScrollRight = ref(false)

let resizeObserver: ResizeObserver | null = null

function isOn(cliType: CliType) {
  return props.mode === 'select' ? props.modelValue === cliType : Boolean(props.flags?.[cliType])
}

function handleClick(cliType: CliType) {
  if (props.mode === 'select') emit('update:modelValue', cliType)
  else emit('toggle', cliType, !props.flags?.[cliType])
}

function updateState() {
  const element = scroller.value
  const container = root.value
  if (!element || !container) return

  if (!props.scrollable) {
    isOverflowing.value = false
    return
  }

  const overflowing = element.scrollWidth > element.clientWidth + 1

  if (isOverflowing.value !== overflowing) {
    isOverflowing.value = overflowing
    if (!overflowing) element.scrollLeft = 0
    nextTick(updateState)
  }

  const maxScrollLeft = Math.max(0, element.scrollWidth - element.clientWidth)
  canScrollLeft.value = overflowing && element.scrollLeft > 1
  canScrollRight.value = overflowing && element.scrollLeft < maxScrollLeft - 1
}

function scrollChips(direction: -1 | 1) {
  const element = scroller.value
  if (!element) return
  element.scrollBy({ left: direction * Math.max(160, element.clientWidth * 0.6), behavior: 'smooth' })
}

function scrollActiveChipIntoView() {
  if (props.mode !== 'select') return
  const element = scroller.value
  const activeChip = element?.querySelector<HTMLElement>('.v2-chip.on')
  if (!element || !activeChip) return

  const containerRect = element.getBoundingClientRect()
  const chipRect = activeChip.getBoundingClientRect()

  if (chipRect.left < containerRect.left) {
    element.scrollBy({ left: chipRect.left - containerRect.left, behavior: 'smooth' })
  } else if (chipRect.right > containerRect.right) {
    element.scrollBy({ left: chipRect.right - containerRect.right, behavior: 'smooth' })
  }
}

watch([tabs, () => props.modelValue], () => {
  nextTick(() => {
    updateState()
    scrollActiveChipIntoView()
  })
})

onMounted(() => {
  const element = scroller.value
  if (element) {
    resizeObserver = new ResizeObserver(() => {
      updateState()
      nextTick(scrollActiveChipIntoView)
    })
    if (root.value) resizeObserver.observe(root.value)
  }

  nextTick(() => {
    updateState()
    scrollActiveChipIntoView()
  })
})

onBeforeUnmount(() => {
  resizeObserver?.disconnect()
})
</script>

<style scoped>
.v2-chip-icon-wrapper {
  display: inline-flex;
  align-items: center;
  justify-content: center;
}
.v2-chip-track {
  display: flex;
  flex-wrap: wrap;
  flex: 1 1 auto;
  gap: 8px;
  min-width: 0;
}
.v2-chip-row.is-scrollable {
  width: 100%;
  flex-wrap: nowrap;
  align-items: center;
  gap: 4px;
}
.v2-chip-row.is-scrollable .v2-chip-track {
  flex-wrap: nowrap;
  overflow-x: auto;
  overflow-y: hidden;
  scrollbar-width: none;
}
.v2-chip-row.is-scrollable .v2-chip-track::-webkit-scrollbar {
  display: none;
}
.v2-chip-row.is-scrollable .v2-chip {
  flex: 0 0 auto;
}
.v2-chips-arrow {
  display: inline-flex;
  width: 22px;
  height: 30px;
  flex-shrink: 0;
  align-items: center;
  justify-content: center;
  padding: 0;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--v2-text-2);
  cursor: pointer;
  transition: color 0.15s, background-color 0.15s, opacity 0.15s;
}
.v2-chips-arrow:hover:not(:disabled) {
  background: var(--v2-surface-2);
  color: var(--v2-text);
}
.v2-chips-arrow:disabled {
  color: var(--v2-text-3);
  cursor: default;
  opacity: 0.35;
}
</style>
