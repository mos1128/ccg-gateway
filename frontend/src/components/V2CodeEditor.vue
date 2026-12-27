<template>
  <div class="v2-code-editor" :class="{ 'is-highlighted': isHighlighted }">
    <div ref="gutterRef" class="v2-code-editor-gutter" :style="{ width: gutterWidth }">
      <pre class="v2-code-editor-gutter-content">{{ gutterText }}</pre>
    </div>
    <div class="v2-code-editor-stage">
      <pre
        v-if="isHighlighted"
        ref="highlightRef"
        class="v2-code-editor-highlight"
        aria-hidden="true"
      ><template v-for="(lineTokens, lineIdx) in highlightedLines" :key="lineIdx"><span
          v-for="(tok, tokIdx) in lineTokens"
          :key="tokIdx"
          :class="`v2-tok-${tok.type}`"
        >{{ tok.text }}</span>{{ lineIdx < highlightedLines.length - 1 ? '\n' : '' }}</template>{{ endsWithNewline ? ' ' : '' }}</pre>
      <textarea
        ref="textareaRef"
        class="v2-code-editor-textarea"
        :class="{ 'is-highlighted': isHighlighted }"
        :value="modelValue"
        :placeholder="placeholder"
        :disabled="disabled"
        :readonly="readonly"
        :rows="rows"
        spellcheck="false"
        @input="handleInput"
        @scroll="handleScroll"
        @keydown="handleKeyDown"
        @blur="emit('blur', $event)"
        @focus="emit('focus', $event)"
      ></textarea>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, watch, nextTick, onMounted } from 'vue'
import { tokenizeCodeLine, type CodeLanguage } from '@/utils/codeHighlight'

const props = withDefaults(defineProps<{
  modelValue?: string
  placeholder?: string
  disabled?: boolean
  readonly?: boolean
  autoPair?: boolean
  rows?: number | string
  language?: CodeLanguage | null
}>(), {
  modelValue: '',
  placeholder: '',
  disabled: false,
  readonly: false,
  autoPair: true,
  language: null,
})

const emit = defineEmits<{
  (e: 'update:modelValue', value: string): void
  (e: 'blur', event: FocusEvent): void
  (e: 'focus', event: FocusEvent): void
}>()

const gutterRef = ref<HTMLDivElement | null>(null)
const highlightRef = ref<HTMLPreElement | null>(null)
const textareaRef = ref<HTMLTextAreaElement | null>(null)

const isHighlighted = computed(() => Boolean(props.language))
const highlightedLines = computed(() => {
  if (!props.language) return []
  const val = props.modelValue || ''
  return val.split('\n').map((line) => tokenizeCodeLine(line, props.language))
})
const endsWithNewline = computed(() => (props.modelValue || '').endsWith('\n'))

// Calculate line count to determine gutter content and width
const lineCount = computed(() => {
  const val = props.modelValue || ''
  return val.split('\n').length || 1
})

const gutterWidth = computed(() => {
  const digits = String(lineCount.value).length
  // 36px base for <= 2 digits, then 8px per extra digit
  return `${Math.max(36, 12 + digits * 8)}px`
})

const gutterText = computed(() => {
  let text = ''
  const count = lineCount.value
  for (let i = 1; i <= count; i++) {
    text += i + '\n'
  }
  return text
})

const handleInput = (e: Event) => {
  const target = e.target as HTMLTextAreaElement
  emit('update:modelValue', target.value)
}

const handleScroll = () => {
  const textarea = textareaRef.value
  if (!textarea) return
  if (gutterRef.value) {
    gutterRef.value.scrollTop = textarea.scrollTop
  }
  if (highlightRef.value) {
    highlightRef.value.style.transform = `translate3d(${-textarea.scrollLeft}px, ${-textarea.scrollTop}px, 0)`
  }
}

// Sync scroll when modelValue changes (e.g. content height changes)
watch(() => props.modelValue, () => {
  nextTick(handleScroll)
})

onMounted(() => {
  handleScroll()
})

const insertText = (text: string, selectionOffsetStart: number, selectionOffsetEnd: number) => {
  const textarea = textareaRef.value
  if (!textarea) return

  textarea.focus()
  const start = textarea.selectionStart
  const end = textarea.selectionEnd

  let success = false
  try {
    // Try using execCommand first to preserve undo/redo history
    success = document.execCommand('insertText', false, text)
  } catch (err) {
    success = false
  }

  if (!success) {
    // Fallback if execCommand is not supported
    const value = textarea.value
    const newValue = value.substring(0, start) + text + value.substring(end)
    textarea.value = newValue
    emit('update:modelValue', newValue)
  }

  // Restore cursor selection
  nextTick(() => {
    textarea.selectionStart = start + selectionOffsetStart
    textarea.selectionEnd = start + selectionOffsetStart + selectionOffsetEnd
  })
}

const handleKeyDown = (e: KeyboardEvent) => {
  const textarea = textareaRef.value
  if (!textarea) return

  // 1. Tab Key: Insert 2 spaces
  if (e.key === 'Tab') {
    e.preventDefault()
    insertText('  ', 2, 0)
    return
  }

  // 2. Brackets / Quotes Auto Pairing
  if (props.autoPair) {
    const pairs: Record<string, string> = {
      '{': '}',
      '[': ']',
      '(': ')',
      '"': '"',
      "'": "'",
      '`': '`'
    }

    if (pairs[e.key] !== undefined) {
      e.preventDefault()
      const char = e.key
      const closingChar = pairs[char]
      const start = textarea.selectionStart
      const end = textarea.selectionEnd
      const value = textarea.value

      if (start === end) {
        insertText(char + closingChar, 1, 0)
      } else {
        const selection = value.substring(start, end)
        insertText(char + selection + closingChar, 1, selection.length)
      }
      return
    }

    // Jump over closing bracket/quote if typed manually
    const closingChars = new Set(['}', ']', ')', '"', "'", '`'])
    if (closingChars.has(e.key)) {
      const start = textarea.selectionStart
      const end = textarea.selectionEnd
      const value = textarea.value
      if (start === end && value[start] === e.key) {
        e.preventDefault()
        textarea.selectionStart = textarea.selectionEnd = start + 1
        return
      }
    }

    // Backspace: Delete matched empty pairs together
    if (e.key === 'Backspace') {
      const start = textarea.selectionStart
      const end = textarea.selectionEnd
      const value = textarea.value
      if (start === end && start > 0) {
        const charBefore = value[start - 1]
        const charAfter = value[start]
        if (pairs[charBefore] === charAfter) {
          e.preventDefault()
          const newValue = value.substring(0, start - 1) + value.substring(start + 1)
          textarea.value = newValue
          emit('update:modelValue', newValue)
          nextTick(() => {
            textarea.selectionStart = textarea.selectionEnd = start - 1
          })
          return
        }
      }
    }
  }
}
</script>

<style scoped>
.v2-code-editor {
  display: flex;
  width: 100%;
  height: 100%;
  min-height: 0;
  background: transparent;
  border-radius: inherit;
  font-size: 13px;
  line-height: 20px;
  font-family: var(--font-mono), monospace;
  box-sizing: border-box;
}

.v2-code-editor-gutter {
  flex-shrink: 0;
  background: var(--v2-bg-base);
  overflow: hidden;
  user-select: none;
  box-sizing: border-box;
}

.v2-code-editor.is-highlighted .v2-code-editor-gutter {
  border-right: 1px solid var(--v2-surface-3);
}
html.dark .v2-code-editor.is-highlighted .v2-code-editor-gutter {
  border-right-color: rgba(255, 255, 255, 0.06);
}

.v2-code-editor-gutter-content {
  margin: 0;
  padding: 12px 8px;
  box-sizing: border-box;
  text-align: right;
  color: var(--v2-text-3);
  font-size: inherit;
  line-height: inherit;
  font-family: inherit;
  white-space: pre;
  opacity: 0.65;
}

.v2-code-editor-stage {
  position: relative;
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  overflow: hidden;
  background: var(--v2-surface);
}

.v2-code-editor.is-highlighted .v2-code-editor-stage {
  background: var(--v2-bg-base);
}

.v2-code-editor-highlight {
  position: absolute;
  top: 0;
  left: 0;
  min-width: 100%;
  min-height: 100%;
  margin: 0;
  padding: 12px 14px;
  box-sizing: border-box;
  font-size: inherit;
  font-weight: 400;
  line-height: inherit;
  font-family: inherit;
  letter-spacing: 0;
  tab-size: 2;
  white-space: pre;
  word-wrap: normal;
  color: var(--v2-text);
  pointer-events: none;
  user-select: none;
  will-change: transform;
}

.v2-tok-key { color: #1d4ed8; }
.v2-tok-string { color: #047857; }
.v2-tok-number { color: #b45309; }
.v2-tok-bool { color: #7c3aed; }
.v2-tok-section { color: #0369a1; }
.v2-tok-comment { color: var(--v2-text-3); opacity: 0.78; }
.v2-tok-punct { color: var(--v2-text-3); }

html.dark .v2-tok-key { color: #7dd3fc; }
html.dark .v2-tok-string { color: #6ee7b7; }
html.dark .v2-tok-number { color: #fcd34d; }
html.dark .v2-tok-bool { color: #c4b5fd; }
html.dark .v2-tok-section { color: #38bdf8; }

.v2-code-editor-textarea {
  position: relative;
  z-index: 1;
  flex: 1;
  width: 100%;
  height: 100%;
  margin: 0;
  padding: 12px 14px;
  box-sizing: border-box;
  background: var(--v2-surface);
  border: none;
  outline: none;
  color: var(--v2-text);
  font-size: inherit;
  font-weight: 400;
  line-height: inherit;
  font-family: inherit;
  letter-spacing: 0;
  resize: none;
  white-space: pre;
  word-wrap: normal;
  overflow: auto;
  tab-size: 2;
}

.v2-code-editor-textarea.is-highlighted {
  background: transparent;
  color: transparent;
  -webkit-text-fill-color: transparent;
  caret-color: var(--v2-text);
}

.v2-code-editor-textarea.is-highlighted::placeholder {
  color: var(--v2-text-3);
  -webkit-text-fill-color: var(--v2-text-3);
}

.v2-code-editor-textarea.is-highlighted::selection {
  background: color-mix(in srgb, var(--v2-accent) 28%, transparent);
  -webkit-text-fill-color: transparent;
}

/* Custom Scrollbar Styles for the Textarea */
.v2-code-editor-textarea::-webkit-scrollbar {
  width: 10px;
  height: 10px;
}
.v2-code-editor-textarea::-webkit-scrollbar-track {
  background: transparent;
}
.v2-code-editor-textarea::-webkit-scrollbar-thumb {
  background: color-mix(in srgb, var(--v2-surface-3) 70%, transparent);
  border-radius: 5px;
  border: 2.5px solid var(--v2-surface);
  background-clip: padding-box;
}
.v2-code-editor-textarea::-webkit-scrollbar-thumb:hover {
  background: var(--v2-text-3);
  border: 2.5px solid var(--v2-surface);
  background-clip: padding-box;
}
</style>
