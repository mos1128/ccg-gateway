<template>
  <div>
    <div v-loading="loading" class="v2-cardgrid">
      <div class="v2-addcard" @click="handleAdd">
        <svg width="22" height="22" viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg>
        <span>{{ t('prompts.addPrompt') }}</span>
      </div>
      <ConfigCard
        v-for="prompt in promptList"
        :key="prompt.id"
        icon="prompt"
        :title="prompt.name"
        :subtitle="contentPreview(prompt.content)"
        :flags="prompt.cli_flags"
        @edit="handleEdit(prompt)"
        @delete="handleDelete(prompt)"
        @toggle="(c, e) => handleCliToggle(prompt, c, e)"
      />
    </div>

    <V2Drawer v-model="showDialog" :title="editingPrompt ? t('prompts.editPrompt') : t('prompts.addPrompt')" @confirm="handleSave">
      <div class="v2-field">
        <label class="v2-label">{{ t('prompts.name') }} <span class="req">*</span></label>
        <input v-model="form.name" type="text" class="v2-input" :placeholder="t('prompts.namePlaceholder')">
      </div>
      <div class="v2-field">
        <label class="v2-label">{{ t('prompts.content') }} <span class="req">*</span></label>
        <V2FileEditor
          v-model="form.content"
          filename="prompt.md"
          :rows="16"
          :placeholder="t('prompts.contentPlaceholder')"
          height="344px"
          resizable
        >
          <template #meta>
            <span
              class="v2-pill"
              :class="form.write_mode === 'overwrite' ? 'v2-pill-warn' : 'v2-pill-accent'"
            >{{ t(form.write_mode === 'overwrite' ? 'prompts.writeMode.overwrite' : 'prompts.writeMode.merge') }}</span>
          </template>
        </V2FileEditor>
      </div>
      <div class="prompt-writemode-bar">
        <div class="prompt-writemode-title">
          <span>{{ t('prompts.writeModeTip.title') }}</span>
          <el-tooltip
            effect="light"
            placement="top"
            :offset="10"
            :show-after="150"
            :enterable="true"
            popper-class="v2-profile-pop v2-scope"
          >
            <template #content>
              <div class="profile-help">
                <div class="tooltip-title">{{ t('prompts.writeModeTip.title') }}</div>
                <div class="tooltip-item">
                  <strong>{{ t('prompts.writeMode.merge') }}</strong>
                  <span>{{ t('prompts.writeModeTip.mergeDesc') }}</span>
                </div>
                <div class="tooltip-item">
                  <strong>{{ t('prompts.writeMode.overwrite') }}</strong>
                  <span>{{ t('prompts.writeModeTip.overwriteDesc') }}</span>
                </div>
              </div>
            </template>
            <span class="v2-help">
              <el-icon><InfoFilled /></el-icon>
            </span>
          </el-tooltip>
        </div>
        <div class="v2-seg prompt-writemode-seg">
          <div
            class="v2-seg-slider"
            :style="{ transform: `translateX(${form.write_mode === 'merge' ? 0 : 1}00%)`, width: 'calc((100% - 8px) / 2)' }"
          ></div>
          <button
            class="v2-seg-btn"
            :class="{ active: form.write_mode === 'merge' }"
            type="button"
            @click="form.write_mode = 'merge'"
          >{{ t('prompts.writeMode.merge') }}</button>
          <button
            class="v2-seg-btn"
            :class="{ active: form.write_mode === 'overwrite' }"
            type="button"
            @click="form.write_mode = 'overwrite'"
          >{{ t('prompts.writeMode.overwrite') }}</button>
        </div>
      </div>
    </V2Drawer>
  </div>
</template>

<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import { InfoFilled } from '@element-plus/icons-vue'
import V2Drawer from '@/components/V2Drawer.vue'
import V2FileEditor from '@/components/V2FileEditor.vue'
import ConfigCard from '@/components/ConfigCard.vue'
import { confirm } from '@/utils/confirm'
import { notify } from '@/utils/notification'
import { getErrorMessage } from '@/utils/error'
import { promptsApi } from '@/api/prompts'
import type { CliType, Prompt, PromptWriteMode } from '@/types/models'

const { t } = useI18n()

const promptList = ref<Prompt[]>([])
const loading = ref(false)
const showAddDialog = ref(false)
const editingPrompt = ref<Prompt | null>(null)

const showDialog = computed({
  get: () => showAddDialog.value || !!editingPrompt.value,
  set: (val) => {
    if (!val) {
      showAddDialog.value = false
      editingPrompt.value = null
    }
  }
})

const form = ref<{ name: string; content: string; write_mode: PromptWriteMode }>({
  name: '',
  content: '',
  write_mode: 'merge'
})

function contentPreview(content: string): string {
  return content.replace(/\s+/g, ' ').trim().slice(0, 60)
}

async function fetchList() {
  loading.value = true
  try {
    const { data } = await promptsApi.list()
    promptList.value = data
  } finally {
    loading.value = false
  }
}

function handleAdd() {
  editingPrompt.value = null
  form.value = { name: '', content: '', write_mode: 'merge' }
  showAddDialog.value = true
}

function handleEdit(prompt: Prompt) {
  editingPrompt.value = prompt
  form.value = { name: prompt.name, content: prompt.content, write_mode: prompt.write_mode || 'overwrite' }
}

async function handleSave() {
  if (!form.value.name.trim() || !form.value.content.trim()) {
    notify(t('prompts.requiredFields'), 'error')
    return
  }
  try {
    const data = {
      name: form.value.name.trim(),
      content: form.value.content.trim(),
      write_mode: form.value.write_mode
    }
    if (editingPrompt.value) {
      await promptsApi.update(editingPrompt.value.id, data)
      notify(t('prompts.updateSuccess'))
    } else {
      await promptsApi.create(data)
      notify(t('prompts.addSuccess'))
    }
    showDialog.value = false
    form.value = { name: '', content: '', write_mode: 'merge' }
    await fetchList()
  } catch (error: any) {
    notify(getErrorMessage(error, t('common.operationFailed')), 'error')
  }
}

async function handleCliToggle(prompt: Prompt, cliType: CliType, enabled: boolean) {
  try {
    const { data } = await promptsApi.toggleCli(prompt.id, cliType, enabled)
    prompt.cli_flags = data.cli_flags
    // 提示词每个 CLI 只能启用一个：启用时关闭同 CLI 下的其它提示词
    if (enabled) {
      for (const p of promptList.value) {
        if (p.id !== prompt.id && p.cli_flags) p.cli_flags[cliType] = false
      }
    }
    notify(t('prompts.updated'))
  } catch (error: any) {
    notify(getErrorMessage(error, t('prompts.updateFailed')), 'error')
    await fetchList()
  }
}

async function handleDelete(prompt: Prompt) {
  try {
    await confirm(t('prompts.deleteConfirm', { name: prompt.name }), t('prompts.deleteConfirmTitle'))
    await promptsApi.delete(prompt.id)
    notify(t('prompts.deleted'))
    await fetchList()
  } catch (error: any) {
    if (error !== 'cancel' && error?.toString() !== 'cancel') notify(getErrorMessage(error, t('prompts.deleteFailed')), 'error')
  }
}

onMounted(fetchList)
</script>

<style scoped>
.prompt-writemode-bar {
  margin-top: 12px;
  padding: 10px 14px;
  border-radius: var(--v2-r);
  border: none;
  background: var(--v2-surface-2);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.prompt-writemode-title {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  font-size: var(--v2-fs-sm);
  font-weight: var(--v2-fw-medium);
  color: var(--v2-text-2);
}

.prompt-writemode-seg .v2-seg-btn {
  min-width: 82px;
  padding: 4px 12px;
  font-size: var(--v2-fs-xs);
}
</style>
