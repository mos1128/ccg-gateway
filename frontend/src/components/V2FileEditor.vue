<template>
  <div class="v2-file-editor" :class="{ 'is-fill': fill }">
    <div class="v2-file-editor-header">
      <div class="v2-file-editor-title">
        <span class="v2-win-dots" aria-hidden="true">
          <span class="v2-win-dot is-r"></span>
          <span class="v2-win-dot is-y"></span>
          <span class="v2-win-dot is-g"></span>
        </span>
        <svg class="file-icon" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/>
          <polyline points="14 2 14 8 20 8"/>
        </svg>
        <span class="v2-file-editor-name">{{ filename }}</span>
        <slot name="meta" />
      </div>
      <div v-if="$slots.actions" class="v2-file-editor-actions">
        <slot name="actions" />
      </div>
    </div>
    <div class="v2-file-editor-body">
      <V2CodeEditor
        :class="{ 'is-resizable': resizable }"
        :style="editorStyle"
        :model-value="modelValue"
        :language="language"
        :placeholder="placeholder"
        :disabled="disabled"
        :readonly="readonly"
        :auto-pair="autoPair"
        :rows="rows"
        @update:model-value="emit('update:modelValue', $event)"
        @blur="emit('blur', $event)"
        @focus="emit('focus', $event)"
      />
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import V2CodeEditor from '@/components/V2CodeEditor.vue'
import type { CodeLanguage } from '@/utils/codeHighlight'

const props = withDefaults(defineProps<{
  modelValue?: string
  filename: string
  language?: CodeLanguage | null
  placeholder?: string
  disabled?: boolean
  readonly?: boolean
  autoPair?: boolean
  rows?: number | string
  fill?: boolean
  height?: string
  minHeight?: string
  resizable?: boolean
}>(), {
  modelValue: '',
  language: null,
  placeholder: '',
  disabled: false,
  readonly: false,
  autoPair: true,
  fill: false,
  resizable: false,
})

const emit = defineEmits<{
  (e: 'update:modelValue', value: string): void
  (e: 'blur', event: FocusEvent): void
  (e: 'focus', event: FocusEvent): void
}>()

const editorStyle = computed(() => {
  const style: Record<string, string> = {}
  if (props.height) style.height = props.height
  if (props.minHeight) style.minHeight = props.minHeight
  return style
})
</script>

<style scoped>
.v2-file-editor :deep(.v2-code-editor.is-resizable) {
  resize: vertical;
  overflow: hidden;
}
</style>
