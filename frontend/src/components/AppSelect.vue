<template>
  <el-select
    :model-value="modelValue"
    @update:model-value="onSelectChange"
    :disabled="disabled"
    :size="size"
    :placeholder="placeholder || t('common.pleaseSelect')"
    :empty-values="[undefined, null]"
    :filterable="filterable || allowCreate"
    :allow-create="allowCreate"
    :default-first-option="allowCreate"
    :reserve-keyword="false"
    :style="{ width }"
    class="app-select-el"
  >
    <el-option
      v-for="option in options"
      :key="String(option.value)"
      :label="option.label"
      :value="option.value"
      :disabled="option.disabled"
    />
  </el-select>
</template>

<script lang="ts">
export interface AppSelectOption {
  label: string
  value: string | number
  disabled?: boolean
}
</script>

<script setup lang="ts">
import { useI18n } from 'vue-i18n'

withDefaults(defineProps<{
  modelValue?: string | number
  options: AppSelectOption[]
  width?: string
  placeholder?: string
  disabled?: boolean
  size?: 'default' | 'small'
  filterable?: boolean
  allowCreate?: boolean
}>(), {
  modelValue: '',
  width: '160px',
  disabled: false,
  size: 'default',
  filterable: false,
  allowCreate: false
})

const { t } = useI18n()

const emit = defineEmits<{
  'update:modelValue': [value: string | number]
  'change': [value: string | number]
}>()

function onSelectChange(value: string | number) {
  emit('update:modelValue', value)
  emit('change', value)
}
</script>

<style scoped>
/* Make el-select trigger box look crisp, borderless and match Morning Mist */
.app-select-el :deep(.el-select__wrapper) {
  box-shadow: var(--v2-control-shadow) !important;
  border: none !important;
  background-color: var(--v2-control-bg) !important;
  border-radius: var(--v2-r) !important;
  height: var(--v2-control-h, 32px) !important;
  min-height: var(--v2-control-h, 32px) !important;
  transition: box-shadow 0.16s ease, background-color 0.16s ease;
}

.app-select-el.el-select--small :deep(.el-select__wrapper) {
  border-radius: var(--v2-r-sm) !important;
  height: 24px !important;
  min-height: 24px !important;
}

.app-select-el :deep(.el-select__wrapper:hover) {
  box-shadow: var(--v2-control-hover-shadow) !important;
  border-color: transparent !important;
}

.app-select-el :deep(.el-select__wrapper.is-focused) {
  box-shadow: var(--v2-control-focus-shadow) !important;
  border-color: transparent !important;
}

/* Align text and style color inside the trigger to match V2 theme */
.app-select-el :deep(.el-select__placeholder),
.app-select-el :deep(.el-select__selected-item) {
  color: var(--v2-text) !important;
  font-weight: var(--v2-fw-medium) !important;
  font-size: 13px !important;
}

.app-select-el.el-select--small :deep(.el-select__placeholder),
.app-select-el.el-select--small :deep(.el-select__selected-item) {
  font-size: 12px !important;
}

/* Chevron arrow styling inside select */
.app-select-el :deep(.el-select__suffix) {
  color: var(--v2-text-3) !important;
}
</style>
