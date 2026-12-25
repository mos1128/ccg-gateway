<template>
  <V2Drawer v-model="visible" :title="t('config.redaction.manageTitle')" width="720px" :show-footer="false">
    <V2Tabs>
      <div
        v-for="item in tabs"
        :key="item.id"
        class="v2-tab"
        :class="{ active: activeTab === item.id }"
        @click="activeTab = item.id"
      >{{ item.label }}</div>
    </V2Tabs>

    <!-- 内置规则 -->
    <div v-show="activeTab === 'builtin'" class="rd-panel">
      <div v-for="group in builtinGroups" :key="group.category" class="rd-group-card">
        <div class="rd-group-header">
          <span class="rd-group-title">{{ group.label }}</span>
        </div>
        <div class="rd-group-body">
          <div v-for="rule in group.rules" :key="rule.id" class="rd-rule-row">
            <div class="rd-rule-info">
              <span class="rd-rule-name">{{ builtinRuleLabel(rule) }}</span>
              <span class="rd-rule-meta mono">{{ formatBuiltinPreview(rule) }}</span>
            </div>
            <el-switch
              :model-value="rule.enabled"
              :loading="togglingRuleId === rule.id"
              @change="(val: string | number | boolean) => handleToggleRule(rule, Boolean(val))"
            />
          </div>
        </div>
      </div>
    </div>

    <!-- 自定义规则（官方凭证同款多行编辑框） -->
    <div v-show="activeTab === 'custom'" class="rd-panel">
      <div class="v2-file-editor">
        <div class="v2-file-editor-header">
          <div class="v2-file-editor-title">
            <svg class="file-icon" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/>
              <polyline points="14 2 14 8 20 8"/>
            </svg>
            <span class="v2-file-editor-name">{{ t('config.redaction.custom.fileName') }}</span>
            <span class="v2-pill v2-pill-neutral">{{ t('config.redaction.custom.activeCount', { count: customRuleCount }) }}</span>
            <el-tooltip effect="light" placement="bottom-start" :show-after="150" popper-class="v2-profile-pop v2-scope">
              <template #content>
                <div class="profile-help">
                  <div class="tooltip-title">{{ t('config.redaction.custom.helpTitle') }}</div>
                  <div class="tooltip-item">
                    <strong>{{ t('config.redaction.custom.helpExactTitle') }}</strong>
                    <div class="rd-tip-code mono">orders_prod</div>
                  </div>
                  <div class="tooltip-item">
                    <strong>{{ t('config.redaction.custom.helpAliasTitle') }}</strong>
                    <div class="rd-tip-code mono">company.com => corp.example.com</div>
                  </div>
                  <div class="tooltip-item" style="border-top: 1px solid var(--v2-surface-2); padding-top: 8px; margin-top: 8px;">
                    <strong>{{ t('config.redaction.custom.helpRegexTitle') }}</strong>
                    <div class="rd-tip-code mono">{{ REGEX_HELP_EXAMPLE }}</div>
                  </div>
                </div>
              </template>
              <span class="v2-help">
                <el-icon><InfoFilled /></el-icon>
              </span>
            </el-tooltip>
          </div>
        </div>
        <div class="v2-file-editor-body">
          <V2CodeEditor
            v-model="customTextDraft"
            class="rd-code-editor"
            :auto-pair="false"
            :placeholder="t('config.redaction.custom.placeholder')"
          />
        </div>
      </div>

      <div v-if="customError" class="rd-error">{{ customError }}</div>

      <div class="rd-actions-bar">
        <button
          class="v2-btn v2-btn-sm v2-btn-primary"
          :disabled="savingCustom || !isCustomDirty"
          @click="handleSaveCustomRules"
        >{{ t('config.redaction.custom.save') }}</button>
      </div>
    </div>

    <!-- 效果测试 -->
    <div v-show="activeTab === 'test'" class="rd-panel">
      <div class="v2-file-editor">
        <div class="v2-file-editor-header">
          <div class="v2-file-editor-title">
            <svg class="file-icon" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/>
              <polyline points="14 2 14 8 20 8"/>
            </svg>
            <span class="v2-file-editor-name">sample.txt</span>
          </div>
          <div class="rd-editor-acts">
            <button class="v2-file-editor-action" type="button" @click="fillTestSample">
              <span>{{ t('config.redaction.test.fillSample') }}</span>
            </button>
            <button class="v2-file-editor-action" type="button" :disabled="testing || !testInput" @click="handleRunTest">
              <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><polygon points="5 3 19 12 5 21 5 3"/></svg>
              <span>{{ t('config.redaction.test.run') }}</span>
            </button>
          </div>
        </div>
        <div class="v2-file-editor-body">
          <V2CodeEditor
            v-model="testInput"
            class="rd-test-editor"
            :auto-pair="false"
            :placeholder="t('config.redaction.test.inputPlaceholder')"
          />
        </div>
      </div>

      <template v-if="testResult">
        <div class="rd-test-grid">
          <div class="rd-group-card rd-compact-card">
            <div class="rd-group-header">
              <span class="rd-group-title">{{ t('config.redaction.test.maskedLabel') }}</span>
            </div>
            <pre class="rd-preview-body mono">{{ testResult.masked_text }}</pre>
          </div>
          <div class="rd-group-card rd-compact-card">
            <div class="rd-group-header">
              <span class="rd-group-title">{{ t('config.redaction.test.restoredLabel') }}</span>
            </div>
            <pre class="rd-preview-body mono">{{ testResult.restored_text }}</pre>
          </div>
        </div>

        <div class="rd-group-card rd-compact-card">
          <div class="rd-group-header">
            <span class="rd-group-title">{{ t('config.redaction.test.matchesLabel', { count: testResult.matches.length }) }}</span>
          </div>
          <div v-if="!testResult.matches.length" class="rd-empty">{{ t('config.redaction.test.noMatch') }}</div>
          <div v-else class="rd-group-body">
            <div v-for="(item, idx) in testResult.matches" :key="idx" class="rd-match-row">
              <span class="rd-match-name">{{ item.rule_name }}</span>
              <span class="v2-pill v2-pill-accent mono">{{ item.placeholder }}</span>
              <span class="rd-arrow">→</span>
              <code class="rd-match-orig mono">{{ item.original }}</code>
            </div>
          </div>
        </div>
      </template>
    </div>
  </V2Drawer>
</template>

<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import { InfoFilled } from '@element-plus/icons-vue'
import V2Drawer from '@/components/V2Drawer.vue'
import V2Tabs from '@/components/V2Tabs.vue'
import V2CodeEditor from '@/components/V2CodeEditor.vue'
import { redactionApi } from '@/api/redaction'
import { notify } from '@/utils/notification'
import { getErrorMessage } from '@/utils/error'
import type { RedactionConfig, RedactionRule, RedactionTestResult } from '@/types/models'

const props = defineProps<{
  modelValue: boolean
  config: RedactionConfig
}>()

const emit = defineEmits<{
  'update:modelValue': [value: boolean]
  updated: [config: RedactionConfig]
}>()

const { t, te } = useI18n()

const visible = computed({
  get: () => props.modelValue,
  set: (v) => emit('update:modelValue', v),
})

const activeTab = ref<'builtin' | 'custom' | 'test'>('builtin')
const tabs = computed(() => [
  { id: 'builtin' as const, label: t('config.redaction.tabs.builtin') },
  { id: 'custom' as const, label: t('config.redaction.tabs.custom') },
  { id: 'test' as const, label: t('config.redaction.tabs.test') },
])

const CATEGORY_ORDER = ['ai_cloud', 'credentials', 'database', 'config_secrets', 'pii'] as const
const REGEX_HELP_EXAMPLE = 'regex:\\bCORP_[A-Z0-9]{12}\\b => CORP_{hash}'

const BUILTIN_PREVIEWS: Record<string, string> = {
  builtin_anthropic_key: 'sk-ant-... → sk-ant-ccgmask-XXXX',
  builtin_openai_key: 'sk-... → sk-ccgmask-XXXX',
  builtin_github_token: 'ghp_... → ghp_ccgmask_XXXX',
  builtin_aws_access_key: 'AKIA... → CCGMASK_AWS_XXXX',
  builtin_google_api_key: 'AIza... → AIza_ccgmask_XXXX',
  builtin_aliyun_key: 'LTAI... → LTAI_ccgmask_XXXX',
  builtin_private_key_pem: 'BEGIN ... PRIVATE KEY → CCGMASK_PRIVKEY_XXXX',
  builtin_jwt_token: 'eyJ...eyJ...sig → eyJ.CCGMASK_JWT_XXXX.sig',
  builtin_bearer_token: 'Bearer ... → Bearer CCGMASK_BEARER_XXXX',
  builtin_db_uri_password: 'postgres://u:pwd@host → postgres://u:CCGMASK_DBPWD_XXXX@host',
  builtin_kv_secret: 'PASSWORD=xxx → PASSWORD=CCGMASK_SECRET_XXXX',
  builtin_private_ipv4: '10.x.x.x → 198.18.x.y',
  builtin_email: 'a@b.com → user-XXXX@example.invalid',
  builtin_cn_phone: '13800138000 → CCGMASK_PHONE_XXXX',
  builtin_cn_id_card: '1101011990... → CCGMASK_ID_XXXX',
}

const builtinGroups = computed(() => {
  const builtins = props.config.rules.filter((rule) => rule.is_builtin)
  return CATEGORY_ORDER.map((category) => ({
    category,
    label: t(`config.redaction.categories.${category}`),
    rules: builtins.filter((rule) => rule.category === category),
  })).filter((group) => group.rules.length > 0)
})

const customRuleCount = computed(() => props.config.rules.filter((rule) => !rule.is_builtin).length)

function builtinRuleLabel(rule: RedactionRule): string {
  if (rule.rule_key) {
    const key = `config.redaction.builtinNames.${rule.rule_key}`
    if (te(key)) return t(key)
  }
  return rule.name
}

function formatBuiltinPreview(rule: RedactionRule): string {
  if (rule.rule_key && BUILTIN_PREVIEWS[rule.rule_key]) {
    return BUILTIN_PREVIEWS[rule.rule_key]
  }
  return rule.replacement.replace(/\n/g, ' ').replace(/\{hash\}/g, 'XXXX').replace(/\{ipv4\}/g, '198.18.x.y')
}

async function refreshConfig() {
  const next = await redactionApi.getConfig()
  emit('updated', next)
}

const togglingRuleId = ref<number | null>(null)
async function handleToggleRule(rule: RedactionRule, enabled: boolean) {
  togglingRuleId.value = rule.id
  try {
    await redactionApi.updateRule(rule.id, { enabled })
    await refreshConfig()
  } catch (error) {
    notify(getErrorMessage(error, t('config.msg.updateFailed')), 'error')
  } finally {
    togglingRuleId.value = null
  }
}

// ===== 自定义规则多行编辑 =====
const customTextDraft = ref('')
const savingCustom = ref(false)
const customError = ref('')
const isCustomDirty = computed(() => customTextDraft.value !== props.config.custom_rules_text)

function syncCustomDraft() {
  customTextDraft.value = props.config.custom_rules_text
  customError.value = ''
}

watch(() => props.modelValue, (open) => {
  if (open) syncCustomDraft()
})
watch(() => props.config.custom_rules_text, (text) => {
  if (!props.modelValue || !isCustomDirty.value) {
    customTextDraft.value = text
  }
})

async function handleSaveCustomRules() {
  savingCustom.value = true
  customError.value = ''
  try {
    const next = await redactionApi.saveCustomRules(customTextDraft.value)
    emit('updated', next)
    customTextDraft.value = next.custom_rules_text
    notify(t('config.redaction.custom.saved'))
  } catch (error) {
    const message = getErrorMessage(error, t('config.msg.saveFailed'))
    customError.value = message
    notify(message, 'error')
  } finally {
    savingCustom.value = false
  }
}

// ===== 效果测试 =====
const testInput = ref('')
const testing = ref(false)
const testResult = ref<RedactionTestResult | null>(null)

function fillTestSample() {
  testInput.value = t('config.redaction.test.sampleText')
  void handleRunTest()
}

async function handleRunTest() {
  if (!testInput.value) return
  testing.value = true
  try {
    testResult.value = await redactionApi.test(testInput.value)
  } catch (error) {
    notify(getErrorMessage(error, t('config.redaction.msg.testFailed')), 'error')
  } finally {
    testing.value = false
  }
}
</script>

<style scoped>
.rd-panel {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.rd-group-card {
  border: 1px solid rgba(0, 0, 0, 0.045);
  border-radius: var(--v2-r-lg);
  background: var(--v2-surface);
  overflow: hidden;
}
html.dark .rd-group-card {
  border-color: rgba(255, 255, 255, 0.04);
}
.rd-group-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 10px 16px;
  background: var(--v2-surface-2);
  border-bottom: 1px solid var(--v2-surface-3);
}
.rd-group-title {
  font-size: var(--v2-fs-sm);
  font-weight: var(--v2-fw-semibold);
  color: var(--v2-text);
}
.rd-group-body {
  display: flex;
  flex-direction: column;
}
.rd-rule-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 11px 16px;
  border-bottom: 1px solid var(--v2-surface-2);
}
.rd-rule-row:last-child {
  border-bottom: none;
}
.rd-rule-info {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}
.rd-rule-name {
  font-size: var(--v2-fs-sm);
  font-weight: var(--v2-fw-medium);
  color: var(--v2-text);
}
.rd-rule-meta {
  font-size: 11px;
  color: var(--v2-text-3);
  line-height: 1.4;
  overflow-wrap: anywhere;
}

.rd-tip-code {
  margin-top: 3px;
  font-size: 11px;
  color: var(--v2-text-3);
  overflow-wrap: anywhere;
}

.rd-code-editor {
  height: min(340px, 46vh);
  resize: vertical;
  overflow: hidden;
}
.rd-test-editor {
  height: 150px;
  resize: vertical;
  overflow: hidden;
}
.rd-editor-acts {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}
.v2-file-editor-action:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}
.rd-error {
  margin-top: -6px;
  font-size: var(--v2-fs-xs);
  color: var(--v2-danger);
  line-height: 1.5;
}
.rd-actions-bar {
  display: flex;
  justify-content: flex-end;
}

.rd-test-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 12px;
}
@media (max-width: 640px) {
  .rd-test-grid {
    grid-template-columns: 1fr;
  }
}
.rd-compact-card .rd-group-header {
  padding: 9px 14px;
}
.rd-preview-body {
  margin: 0;
  padding: 12px 14px;
  font-size: 12px;
  line-height: 1.55;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  color: var(--v2-text);
  min-height: 76px;
}
.rd-empty {
  padding: 20px 14px;
  text-align: center;
  color: var(--v2-text-3);
  font-size: var(--v2-fs-xs);
}
.rd-match-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 9px 14px;
  border-bottom: 1px solid var(--v2-surface-2);
  font-size: 12px;
  flex-wrap: wrap;
}
.rd-match-row:last-child {
  border-bottom: none;
}
.rd-match-name {
  color: var(--v2-text-2);
  font-size: var(--v2-fs-xs);
  min-width: 110px;
}
.rd-arrow {
  color: var(--v2-text-3);
}
.rd-match-orig {
  color: var(--v2-text-3);
  overflow-wrap: anywhere;
}
</style>
