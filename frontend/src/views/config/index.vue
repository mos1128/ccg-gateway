<template>
  <div v-loading="!settingsStore.settings">
    <div class="cfg-grid">
      <!-- 左列 -->
      <div class="cfg-col">
        <!-- CLI 运行配置 -->
        <div class="v2-card v2-card-pad cfg-cli">
          <div class="cfg-head">{{ t('config.cli.title') }}</div>
          <V2CliChips v-model="activeCliTab" class="cfg-tabs" mode="select" scrollable />

          <div class="v2-field">
            <label class="v2-label">{{ t('config.cli.configDir') }}</label>
            <div class="cfg-dir">
              <input v-model="cliForm.config_dir" class="v2-input mono" :placeholder="t('config.cli.configDirPlaceholder')" @blur="saveCliConfigDir">
              <el-tooltip :content="t('config.cli.restoreDefault')" placement="top" effect="light" :show-after="250">
                <button class="v2-row-act" @click="handleRestoreDefault"><svg :class="{ 'spin-once': isRestoring }" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/></svg></button>
              </el-tooltip>
            </div>
          </div>

          <div v-if="globalPresetEnabled" class="v2-field">
            <label class="v2-label">{{ t('config.preset.title') }}</label>
            <div class="cfg-preset-card" @click="openPresetDrawer">
              <div class="cfg-preset-body">
                <pre class="cfg-preset-code mono"><code>{{ getPresetPreviewText(cliForm.default_json_config) }}</code></pre>
                <div class="cfg-preset-overlay">
                  <span class="overlay-text">
                    <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
                      <polygon points="5 3 19 12 5 21 5 3"/>
                    </svg>
                    {{ t('config.preset.clickToEdit') }}
                  </span>
                </div>
              </div>
            </div>
          </div>

        </div>

        <!-- 备份与同步 -->
        <div class="v2-card v2-card-pad">
          <div class="cfg-head">{{ t('config.backup.title') }}</div>
          <div class="cfg-backup">
            <div class="v2-seg">
              <div class="v2-seg-slider" :style="{ transform: `translateX(${activeBackupTab === 'local' ? 0 : 1}00%)`, width: 'calc((100% - 8px) / 2)' }"></div>
              <button class="v2-seg-btn" :class="{ active: activeBackupTab === 'local' }" @click="activeBackupTab = 'local'">{{ t('config.backup.local') }}</button>
              <button class="v2-seg-btn" :class="{ active: activeBackupTab === 'webdav' }" @click="activeBackupTab = 'webdav'">WebDAV</button>
            </div>
            <div class="cfg-backup-acts">
              <template v-if="activeBackupTab === 'local'">
                <el-tooltip :content="t('config.backup.export')" placement="top" effect="light" :show-after="250">
                  <button class="v2-row-act" :class="{ off: exportingLocal }" @click="!exportingLocal && handleExportLocal()"><svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="17 8 12 3 7 8"/><line x1="12" y1="3" x2="12" y2="15"/></svg></button>
                </el-tooltip>
                <el-upload :show-file-list="false" :before-upload="handleImportLocal" accept=".db" :disabled="importingLocal">
                  <el-tooltip :content="t('config.backup.import')" placement="top" effect="light" :show-after="250">
                    <button class="v2-row-act" :class="{ off: importingLocal }"><svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg></button>
                  </el-tooltip>
                </el-upload>
              </template>
              <template v-else>
                <el-tooltip :content="t('config.backup.webdavSettings')" placement="top" effect="light" :show-after="250">
                  <button class="v2-row-act" @click="webdavSettingsVisible = true"><svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg></button>
                </el-tooltip>
                <el-tooltip :content="t('config.backup.exportToWebdav')" placement="top" effect="light" :show-after="250">
                  <button class="v2-row-act" :class="{ off: exportingWebdav }" @click="!exportingWebdav && handleExportWebdav()"><svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="17 8 12 3 7 8"/><line x1="12" y1="3" x2="12" y2="15"/></svg></button>
                </el-tooltip>
                <el-tooltip :content="t('config.backup.importFromWebdav')" placement="top" effect="light" :show-after="250">
                  <button class="v2-row-act" @click="handleShowWebdavList"><svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg></button>
                </el-tooltip>
              </template>
            </div>
          </div>
        </div>

        <!-- 隐私脱敏 -->
        <div class="v2-card v2-card-pad">
          <div class="cfg-head-row">
            <div class="cfg-head" style="margin-bottom: 0">{{ t('config.redaction.title') }}</div>
            <el-switch
              :model-value="redactionConfig.enabled"
              :loading="redactionSaving"
              @change="toggleRedactionEnabled"
            />
          </div>
          <button
            type="button"
            class="cfg-toggle cfg-action-row cfg-redaction-row"
            :aria-label="t('config.redaction.manage')"
            @click="redactionDrawerVisible = true"
          >
            <span class="cfg-toggle-c">
              <span class="cfg-toggle-t">{{ redactionRuleSummary }}</span>
            </span>
            <span class="cfg-row-chevron" aria-hidden="true">
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18l6-6-6-6"/></svg>
            </span>
          </button>
        </div>
      </div>

      <!-- 右列 -->
      <div class="cfg-col">
        <!-- 请求超时 -->
        <div class="v2-card v2-card-pad">
          <div class="cfg-head">{{ t('config.timeout.title') }}</div>
          <div class="cfg-timeout-grid">
            <div class="cfg-timeout-item">
              <label class="cfg-timeout-label">{{ t('config.timeout.streamFirstByte') }}</label>
              <div class="cfg-input-wrapper">
                <input v-model.number="timeoutForm.stream_first_byte_timeout" type="number" class="v2-input cfg-tnum" @change="saveTimeouts">
                <span class="cfg-input-unit">{{ t('config.timeout.unitSeconds') }}</span>
              </div>
            </div>
            <div class="cfg-timeout-item">
              <label class="cfg-timeout-label">{{ t('config.timeout.streamIdle') }}</label>
              <div class="cfg-input-wrapper">
                <input v-model.number="timeoutForm.stream_idle_timeout" type="number" class="v2-input cfg-tnum" @change="saveTimeouts">
                <span class="cfg-input-unit">{{ t('config.timeout.unitSeconds') }}</span>
              </div>
            </div>
            <div class="cfg-timeout-item">
              <label class="cfg-timeout-label">{{ t('config.timeout.nonStream') }}</label>
              <div class="cfg-input-wrapper">
                <input v-model.number="timeoutForm.non_stream_timeout" type="number" class="v2-input cfg-tnum" @change="saveTimeouts">
                <span class="cfg-input-unit">{{ t('config.timeout.unitSeconds') }}</span>
              </div>
            </div>
          </div>
        </div>

        <!-- 基础配置 -->
        <div class="v2-card v2-card-pad">
          <div class="cfg-head">{{ t('config.basic.title') }}</div>
          <label class="cfg-toggle">
            <span class="cfg-toggle-c"><span class="cfg-toggle-t">{{ t('config.basic.launchOnStartup') }}</span></span>
            <el-switch v-model="gatewayForm.launch_on_startup" :loading="gatewaySaving" @change="saveGateway" />
          </label>
          <label class="cfg-toggle">
            <span class="cfg-toggle-c"><span class="cfg-toggle-t">{{ t('config.basic.silentStartup') }}</span></span>
            <el-switch v-model="gatewayForm.silent_startup" :loading="gatewaySaving" @change="saveGateway" />
          </label>
          <label class="cfg-toggle">
            <span class="cfg-toggle-c"><span class="cfg-toggle-t">{{ t('config.basic.minimizeToTray') }}</span></span>
            <el-switch v-model="gatewayForm.minimize_to_tray_on_close" :loading="gatewaySaving" @change="saveGateway" />
          </label>
          <button
            type="button"
            class="cfg-toggle cfg-action-row"
            :aria-label="t('config.gateway.open')"
            @click="openGatewaySettings"
          >
            <span class="cfg-toggle-c">
              <span class="cfg-toggle-t">{{ t('config.gateway.title') }}</span>
            </span>
            <span class="cfg-row-chevron" aria-hidden="true">
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18l6-6-6-6"/></svg>
            </span>
          </button>
          <label class="cfg-toggle cfg-accel-row">
            <span class="cfg-toggle-c">
              <span class="cfg-toggle-t">{{ t('config.update.accelEnabled') }}</span>
            </span>
            <el-switch
              :model-value="updaterStore.settings?.accel_enabled ?? false"
              :disabled="!updaterStore.settings || updaterSaving"
              @change="toggleUpdateAccel"
            />
          </label>
          <div v-if="updaterStore.settings?.accel_enabled" class="cfg-update-prefix">
            <div class="cfg-update-prefix-row">
              <input
                v-model="accelPrefixDraft"
                class="v2-input mono"
                :disabled="updaterSaving"
                :placeholder="DEFAULT_ACCEL_PREFIX"
                @blur="saveAccelPrefix"
                @keydown.enter.prevent="saveAccelPrefix"
              >
              <el-tooltip :content="t('config.update.resetDefault')" placement="top" effect="light" :show-after="250">
                <button
                  class="v2-row-act"
                  :class="{ off: updaterSaving }"
                  type="button"
                  :aria-label="t('config.update.resetDefault')"
                  @mousedown.prevent
                  @click="resetAccelPrefix"
                >
                  <svg :class="{ 'spin-once': accelResetting }" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/></svg>
                </button>
              </el-tooltip>
            </div>
          </div>
        </div>
      </div>
    </div>

    <V2Drawer v-model="webdavSettingsVisible" :title="t('config.backup.webdavSettings')" @confirm="handleSaveWebdav">
      <div class="v2-field"><label class="v2-label">{{ t('config.webdav.url') }}</label><input v-model="webdavForm.url" class="v2-input" placeholder="https://dav.jianguoyun.com/dav/"></div>
      <div class="v2-grid-2">
        <div class="v2-field"><label class="v2-label">{{ t('config.webdav.username') }}</label><input v-model="webdavForm.username" class="v2-input"></div>
        <div class="v2-field">
          <label class="v2-label">{{ t('config.webdav.password') }}</label>
          <div class="v2-input-wrapper">
            <input v-model="webdavForm.password" :type="showWebdavPassword ? 'text' : 'password'" class="v2-input">
            <el-tooltip :content="showWebdavPassword ? t('config.webdav.hidePassword') : t('config.webdav.showPassword')" placement="top" effect="light" :show-after="250">
              <button type="button" class="v2-input-icon-btn" @click="showWebdavPassword = !showWebdavPassword">
                <svg v-if="showWebdavPassword" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17.94 17.94A10.07 10.07 0 0 1 12 20c-7 0-11-8-11-8a18.45 18.45 0 0 1 5.06-5.94M9.9 4.24A9.12 9.12 0 0 1 12 4c7 0 11 8 11 8a18.5 18.5 0 0 1-2.16 3.19m-6.72-1.07a3 3 0 1 1-4.24-4.24"/><line x1="1" y1="1" x2="23" y2="23"/></svg>
                <svg v-else width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z"/><circle cx="12" cy="12" r="3"/></svg>
              </button>
            </el-tooltip>
          </div>
        </div>
      </div>
      <template #footer>
        <button class="v2-btn v2-btn-sm v2-btn-ghost" :disabled="testingWebdav" style="margin-right:auto" @click="handleTestWebdav">{{ testingWebdav ? t('config.webdav.testing') : t('config.webdav.testConnection') }}</button>
        <button class="v2-btn v2-btn-sm v2-btn-ghost" @click="webdavSettingsVisible = false">{{ t('common.cancel') }}</button>
        <button class="v2-btn v2-btn-sm v2-btn-primary" :disabled="savingWebdav" @click="handleSaveWebdav">{{ savingWebdav ? t('config.webdav.saving') : t('common.save') }}</button>
      </template>
    </V2Drawer>

    <V2Drawer v-model="webdavListVisible" :title="t('config.webdavList.title')" width="60%" :show-footer="false">
      <div class="webdav-toolbar">
        <span class="webdav-status">{{ webdavStatusText }}</span>
        <button class="v2-btn v2-btn-sm v2-btn-outline" :disabled="loadingWebdavList" @click="loadWebdavBackups">
          <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16"/><path d="M16 16h5v5"/></svg>
          {{ loadingWebdavList ? t('config.webdavList.refreshing') : t('common.refresh') }}
        </button>
      </div>

      <div v-loading="loadingWebdavList" class="webdav-table-card">
        <div class="webdav-table-scroll">
          <table class="v2-table">
            <thead>
              <tr>
                <th class="webdav-col-name">{{ t('config.webdavList.file') }}</th>
                <th class="webdav-col-time">{{ t('config.webdavList.modified') }}</th>
                <th class="webdav-col-size">{{ t('config.webdavList.size') }}</th>
                <th class="webdav-col-act">{{ t('config.webdavList.actions') }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="backup in webdavBackups" :key="backup.filename">
                <td class="webdav-col-name">
                  <div class="webdav-file-cell">
                    <svg class="db-icon" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                      <ellipse cx="12" cy="5" rx="9" ry="3"></ellipse>
                      <path d="M3 5V19A9 3 0 0 0 21 19V5"></path>
                      <path d="M3 12A9 3 0 0 0 21 12"></path>
                    </svg>
                    <span class="filename-text mono"><OverflowText :text="backup.filename" /></span>
                  </div>
                </td>
                <td class="webdav-col-time mono">{{ formatWebdavTime(backup.modified) }}</td>
                <td class="webdav-col-size mono">{{ formatSize(backup.size) }}</td>
                <td class="webdav-col-act">
                  <div class="webdav-row-actions">
                    <a class="webdav-link" @click="handleImportWebdav(backup.filename)">{{ t('config.webdavList.restore') }}</a>
                    <a class="webdav-link danger" @click="handleDeleteWebdav(backup.filename)">{{ t('common.delete') }}</a>
                  </div>
                </td>
              </tr>
            </tbody>
          </table>
          <div v-if="!loadingWebdavList && !webdavBackups.length" class="webdav-empty">{{ t('config.webdavList.emptyHint') }}</div>
        </div>
      </div>
    </V2Drawer>

    <!-- 全局预设编辑抽屉 -->
    <V2Drawer v-model="presetDrawerVisible" :title="t('config.preset.editTitle', { name: activeCliLabel })" @confirm="handleSavePreset">
      <div class="preset-drawer-body">
        <div class="v2-field preset-editor-field">
          <div class="v2-file-editor preset-file-editor">
            <div class="v2-file-editor-header">
              <div class="v2-file-editor-title">
                <svg class="file-icon" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                  <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/>
                  <polyline points="14 2 14 8 20 8"/>
                </svg>
                <span class="v2-file-editor-name">{{ presetFileLabel }}</span>
              </div>
              <button v-if="isJsonFormat" class="v2-file-editor-action" type="button" @click="formatPresetJson">
                <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="16 18 22 12 16 6"/><polyline points="8 6 2 12 8 18"/></svg>
                <span>{{ t('config.preset.format') }}</span>
              </button>
            </div>
            <div class="v2-file-editor-body preset-editor-body">
              <V2CodeEditor
                v-model="presetTempConfig"
                class="cfg-preset-editor"
                :placeholder="placeholder"
                @blur="validatePresetConfig"
              />
            </div>
          </div>
          <div v-if="globalPresetFeature?.format === 'cordis_yaml'" class="v2-hint">{{ t('config.preset.cordisHint') }}</div>
          <div v-if="presetValidationError" class="json-err" style="color: var(--v2-danger); font-size: var(--v2-fs-xs); margin-top: 6px;">{{ presetValidationError }}</div>
        </div>

        <div class="cfg-writemode-section">
          <div class="cfg-writemode-row">
            <div class="v2-seg" style="max-width: 200px;">
              <div class="v2-seg-slider" :style="{ transform: `translateX(${presetTempWriteMode === 'merge' ? 0 : 1}00%)`, width: 'calc((100% - 8px) / 2)' }"></div>
              <button class="v2-seg-btn" :class="{ active: presetTempWriteMode === 'merge' }" type="button" @click="presetTempWriteMode = 'merge'">{{ t('config.preset.writeMode.merge') }}</button>
              <button class="v2-seg-btn" :class="{ active: presetTempWriteMode === 'overwrite' }" type="button" @click="presetTempWriteMode = 'overwrite'">{{ t('config.preset.writeMode.overwrite') }}</button>
            </div>
            <el-tooltip
              effect="light"
              placement="top"
              :offset="10"
              :show-after="150"
              :enterable="true"
              popper-class="v2-profile-pop v2-scope"
            >
              <template #content>
                <div class="write-mode-help-content">
                  <div class="tooltip-title">{{ t('config.preset.writeModeTip.title') }}</div>
                  <div class="tooltip-item">
                    <strong>{{ t('config.preset.writeMode.merge') }}</strong>
                    <span>{{ t('config.preset.writeModeTip.mergeDesc') }}</span>
                  </div>
                  <div class="tooltip-item">
                    <strong>{{ t('config.preset.writeMode.overwrite') }}</strong>
                    <span>{{ t('config.preset.writeModeTip.overwriteDesc') }}</span>
                  </div>
                </div>
              </template>
              <span class="v2-help">
                <el-icon><InfoFilled /></el-icon>
              </span>
            </el-tooltip>
          </div>
        </div>
      </div>
    </V2Drawer>

    <RedactionDrawer
      v-model="redactionDrawerVisible"
      :config="redactionConfig"
      @updated="redactionConfig = $event"
    />
  </div>
</template>

<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import V2Drawer from '@/components/V2Drawer.vue'
import V2CodeEditor from '@/components/V2CodeEditor.vue'
import V2CliChips from '@/components/V2CliChips.vue'
import OverflowText from '@/components/OverflowText.vue'
import RedactionDrawer from './components/RedactionDrawer.vue'
import { redactionApi } from '@/api/redaction'
import type { RedactionConfig } from '@/types/models'
import { confirm } from '@/utils/confirm'
import { notify } from '@/utils/notification'
import { getErrorMessage } from '@/utils/error'
import { useSettingsStore } from '@/stores/settings'
import { useUiStore } from '@/stores/ui'
import { useUpdaterStore } from '@/stores/updater'
import { useAgentStore } from '@/stores/agents'
import type { UpdateSettingsPatch } from '@/api/updater'
import { agentsApi } from '@/api/agents'
import { validateJson, formatJson as formatJsonUtil } from '@/utils/json'
import { InfoFilled } from '@element-plus/icons-vue'
import * as backupApi from '@/api/backup'
import type { WebdavSettings, WebdavBackup } from '@/api/backup'
import type { CliType } from '@/types/models'

const settingsStore = useSettingsStore()
const uiStore = useUiStore()
const updaterStore = useUpdaterStore()
const agentStore = useAgentStore()
const { t } = useI18n()

const activeCliTab = computed<CliType>({
  get: () => uiStore.configActiveCliTab,
  set: (v) => uiStore.setConfigActiveCliTab(v)
})
const activeBackupTab = computed({
  get: () => uiStore.configActiveBackupTab,
  set: (v) => uiStore.setConfigActiveBackupTab(v as 'local' | 'webdav')
})

// ===== CLI 运行配置 =====
const cliForm = ref({ config_dir: '', default_json_config: '', config_write_mode: 'merge' as 'overwrite' | 'merge' })
const defaultConfigDir = ref('')
const validationError = ref('')
const isRestoring = ref(false)

const presetDrawerVisible = ref(false)
const presetTempConfig = ref('')
const presetTempWriteMode = ref<'overwrite' | 'merge'>('merge')
const presetValidationError = ref('')

const activeCliLabel = computed(() => agentStore.get(activeCliTab.value)?.name || activeCliTab.value)
const globalPresetFeature = computed(() => agentStore.get(activeCliTab.value)?.features.global_preset)
const globalPresetEnabled = computed(() => globalPresetFeature.value?.enabled === true)
const isJsonFormat = computed(() => globalPresetFeature.value?.format === 'json')
const presetFileLabel = computed(() => {
  switch (globalPresetFeature.value?.format) {
    case 'json':
    case 'jsonc':
      return 'settings.json'
    case 'yaml':
      return 'models.yml'
    case 'cordis_yaml':
      return 'cordis.patch.yml'
    case 'toml':
      return 'config.toml'
    default:
      return 'config'
  }
})

function getPresetPreviewText(config: string): string {
  if (!config) return ''
  const trimmed = config.trim()
  if (!trimmed) return ''

  let formatted = trimmed
  if (isJsonFormat.value) {
    try {
      formatted = JSON.stringify(JSON.parse(trimmed), null, 2)
    } catch {
      // fallback
    }
  }

  const lines = formatted.split('\n')
  if (lines.length > 8) {
    return lines.slice(0, 7).join('\n') + '\n...'
  }
  return lines.join('\n')
}

function openPresetDrawer() {
  presetTempConfig.value = cliForm.value.default_json_config
  presetTempWriteMode.value = cliForm.value.config_write_mode || 'merge'
  presetValidationError.value = ''
  presetDrawerVisible.value = true
}

async function validatePresetConfig(): Promise<boolean> {
  presetValidationError.value = ''
  const config = presetTempConfig.value.trim()
  if (!config) return true
  if (isJsonFormat.value) {
    presetValidationError.value = validateJson(config)
    return !presetValidationError.value
  }
  const format = globalPresetFeature.value?.format
  if (format === 'jsonc' || format === 'toml' || format === 'yaml' || format === 'cordis_yaml') {
    try {
      await agentsApi.validateConfigContent(format, config)
    } catch (error) {
      presetValidationError.value = getErrorMessage(
        error,
        format === 'jsonc'
          ? t('config.msg.jsonInvalid')
          : format === 'toml'
            ? t('config.msg.tomlInvalid')
            : t('config.msg.yamlInvalid'),
      )
      return false
    }
  }
  return true
}

function formatPresetJson() {
  const result = formatJsonUtil(presetTempConfig.value)
  if (result === presetTempConfig.value) {
    presetValidationError.value = validateJson(presetTempConfig.value)
  } else {
    presetTempConfig.value = result
    presetValidationError.value = ''
  }
}

async function handleSavePreset() {
  if (!await validatePresetConfig()) {
    notify(t('config.msg.presetInvalid'), 'error')
    return
  }
  try {
    cliForm.value.default_json_config = presetTempConfig.value
    cliForm.value.config_write_mode = presetTempWriteMode.value
    await settingsStore.updateCli(activeCliTab.value, { ...cliForm.value })
    notify(t('config.msg.presetSaved'))
    presetDrawerVisible.value = false
  } catch (e: any) {
    notify(getErrorMessage(e, t('config.msg.saveFailed')), 'error')
  }
}

const placeholder = ''

function loadCliForm() {
  const s = settingsStore.settings?.cli_settings?.[activeCliTab.value]
  if (s) {
    cliForm.value = { config_dir: s.config_dir, default_json_config: s.default_json_config, config_write_mode: s.config_write_mode || 'merge' }
    defaultConfigDir.value = s.default_config_dir
    validationError.value = ''
  }
}
watch([() => settingsStore.settings, activeCliTab], loadCliForm, { immediate: true })

async function saveCliConfigDir() {
  const s = settingsStore.settings?.cli_settings?.[activeCliTab.value]
  if (s && s.config_dir === cliForm.value.config_dir) {
    return
  }
  try {
    await settingsStore.updateCli(activeCliTab.value, { ...cliForm.value })
    notify(t('config.msg.configDirUpdated'))
  } catch (e: any) {
    notify(getErrorMessage(e, t('config.msg.updateFailed')), 'error')
  }
}

async function handleRestoreDefault() {
  if (isRestoring.value) return
  isRestoring.value = true
  if (cliForm.value.config_dir !== defaultConfigDir.value) {
    cliForm.value.config_dir = defaultConfigDir.value
    await saveCliConfigDir()
  }
  setTimeout(() => {
    isRestoring.value = false
  }, 600)
}

// ===== 超时 / 基础配置 =====
const timeoutForm = ref({ stream_first_byte_timeout: 30, stream_idle_timeout: 60, non_stream_timeout: 120 })
const gatewayForm = ref({ launch_on_startup: false, silent_startup: false, minimize_to_tray_on_close: true })
const gatewaySaving = ref(false)

watch(() => settingsStore.settings, (settings) => {
  if (settings) {
    timeoutForm.value = { ...settings.timeouts }
    gatewayForm.value = {
      launch_on_startup: settings.gateway.launch_on_startup,
      silent_startup: settings.gateway.silent_startup,
      minimize_to_tray_on_close: settings.gateway.minimize_to_tray_on_close,
    }
  }
}, { immediate: true })

async function saveTimeouts() {
  try {
    await settingsStore.updateTimeouts(timeoutForm.value)
    notify(t('config.msg.timeoutsSaved'))
  } catch (e: any) {
    notify(getErrorMessage(e, t('config.msg.saveFailed')), 'error')
  }
}
async function saveGateway() {
  gatewaySaving.value = true
  try {
    await settingsStore.updateGateway(gatewayForm.value)
    notify(t('config.msg.basicSaved'))
  } catch (e: any) {
    notify(getErrorMessage(e, t('config.msg.saveFailed')), 'error')
  } finally {
    gatewaySaving.value = false
  }
}

// ===== 软件更新 =====
const DEFAULT_ACCEL_PREFIX = 'https://gh-proxy.com/'
const accelPrefixDraft = ref('')
const updaterSaving = ref(false)
const accelResetting = ref(false)

watch(() => updaterStore.settings?.accel_prefix, (value) => {
  accelPrefixDraft.value = value ?? ''
}, { immediate: true })

function openGatewaySettings() {
  uiStore.requestGatewaySettings()
}

async function saveUpdateSettings(patch: UpdateSettingsPatch) {
  updaterSaving.value = true
  try {
    await updaterStore.saveSettings(patch)
    notify(t('config.msg.updateSaved'))
  } catch {
    // updater store 已提示错误
  } finally {
    updaterSaving.value = false
  }
}

async function toggleUpdateAccel(value: string | number | boolean) {
  const enabled = Boolean(value)
  if (enabled && !accelPrefixDraft.value.trim()) {
    accelPrefixDraft.value = DEFAULT_ACCEL_PREFIX
    await saveUpdateSettings({ accel_enabled: true, accel_prefix: DEFAULT_ACCEL_PREFIX })
    return
  }
  await saveUpdateSettings({ accel_enabled: enabled })
}

async function saveAccelPrefix() {
  if (!updaterStore.settings || updaterSaving.value) return
  const value = accelPrefixDraft.value.trim()
  if (value === updaterStore.settings.accel_prefix) return
  updaterSaving.value = true
  try {
    await updaterStore.saveSettings({ accel_prefix: value })
    notify(t('config.msg.updateSaved'))
  } catch {
    accelPrefixDraft.value = updaterStore.settings.accel_prefix
  } finally {
    updaterSaving.value = false
  }
}

async function resetAccelPrefix() {
  if (accelResetting.value) return
  accelResetting.value = true
  accelPrefixDraft.value = DEFAULT_ACCEL_PREFIX
  try {
    await saveAccelPrefix()
  } finally {
    setTimeout(() => {
      accelResetting.value = false
    }, 600)
  }
}

// ===== 备份 =====
const webdavForm = ref<WebdavSettings>({ url: '', username: '', password: '' })
const showWebdavPassword = ref(false)

const exportingLocal = ref(false)
const importingLocal = ref(false)
const testingWebdav = ref(false)
const savingWebdav = ref(false)
const exportingWebdav = ref(false)
const loadingWebdavList = ref(false)
const webdavListVisible = ref(false)
const webdavSettingsVisible = ref(false)
const webdavBackups = ref<WebdavBackup[]>([])
const webdavStatusText = computed(() => {
  if (loadingWebdavList.value) return t('config.webdavList.loading')
  const count = webdavBackups.value.length
  return count ? t('config.webdavList.count', { count }, count) : t('config.webdavList.empty')
})

watch(webdavSettingsVisible, (open) => {
  if (open) {
    showWebdavPassword.value = false
  }
})

async function loadWebdavSettings() {
  try {
    const { data } = await backupApi.getWebdavSettings()
    webdavForm.value = data
  } catch { /* ignore */ }
}
async function handleExportLocal() {
  exportingLocal.value = true
  try {
    const success = await backupApi.exportToLocalWithDialog()
    if (success) notify(t('config.msg.exportSuccess'))
  } catch (error: any) {
    notify(getErrorMessage(error, t('config.msg.exportFailed')), 'error')
  } finally {
    exportingLocal.value = false
  }
}
async function handleImportLocal(file: File) {
  try {
    await confirm(t('config.msg.importConfirm'), t('common.notify.warning'))
    importingLocal.value = true
    await backupApi.importFromLocal(file)
    notify(t('config.msg.importSuccess'))
  } catch { /* cancel */ } finally {
    importingLocal.value = false
  }
  return false
}
async function handleTestWebdav() {
  testingWebdav.value = true
  try {
    const { data } = await backupApi.testWebdavConnection(webdavForm.value)
    notify(data.success ? t('config.msg.connectSuccess') : t('config.msg.connectFailed'), data.success ? 'success' : 'error')
  } catch (error: any) {
    notify(getErrorMessage(error, t('config.msg.connectFailed')), 'error')
  } finally {
    testingWebdav.value = false
  }
}
async function handleSaveWebdav() {
  savingWebdav.value = true
  try {
    await backupApi.updateWebdavSettings(webdavForm.value)
    notify(t('config.msg.webdavSaved'))
    webdavSettingsVisible.value = false
  } catch (error: any) {
    notify(getErrorMessage(error, t('config.msg.saveFailed')), 'error')
  } finally {
    savingWebdav.value = false
  }
}
async function handleExportWebdav() {
  exportingWebdav.value = true
  try {
    const { data } = await backupApi.exportToWebdav()
    notify(t('config.msg.syncSuccess', { filename: data.filename }))
  } catch (error: any) {
    notify(getErrorMessage(error, t('config.msg.syncFailed')), 'error')
  } finally {
    exportingWebdav.value = false
  }
}
async function handleShowWebdavList() {
  webdavListVisible.value = true
  await loadWebdavBackups()
}
async function loadWebdavBackups() {
  loadingWebdavList.value = true
  try {
    const { data } = await backupApi.listWebdavBackups()
    webdavBackups.value = data.backups
  } catch (error: any) {
    notify(getErrorMessage(error, t('config.msg.listFailed')), 'error')
  } finally {
    loadingWebdavList.value = false
  }
}
async function handleImportWebdav(filename: string) {
  try {
    await confirm(t('config.msg.importConfirm'), t('common.notify.warning'))
    await backupApi.importFromWebdav(filename)
    notify(t('config.msg.importSuccess'))
    webdavListVisible.value = false
  } catch (error: any) {
    if (error !== 'cancel') notify(getErrorMessage(error, t('config.msg.importFailed')), 'error')
  }
}
async function handleDeleteWebdav(filename: string) {
  try {
    await confirm(t('config.msg.deleteConfirm', { filename }), t('common.notify.warning'))
    await backupApi.deleteWebdavBackup(filename)
    notify(t('config.msg.deleted'))
    await loadWebdavBackups()
  } catch (error: any) {
    if (error !== 'cancel') notify(getErrorMessage(error, t('config.msg.deleteFailed')), 'error')
  }
}
function formatSize(bytes: number) {
  if (bytes < 1024) return bytes + ' B'
  if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(1) + ' KB'
  return (bytes / 1024 / 1024).toFixed(1) + ' MB'
}
// WebDAV 返回的是服务器原始的 getlastmodified（RFC 1123），个别服务器可能不给
function formatWebdavTime(value: string) {
  if (!value) return '—'
  const time = new Date(value)
  return Number.isNaN(time.getTime()) ? value : time.toLocaleString()
}

onMounted(async () => {
  await Promise.all([
    agentStore.agents.length ? Promise.resolve() : agentStore.fetchAgents(),
    settingsStore.fetchSettings(),
    loadRedactionConfig(),
  ])
  if (!agentStore.isVisible(activeCliTab.value) && agentStore.visibleAgents.length) {
    activeCliTab.value = agentStore.visibleAgents[0].id
  }
  if (!updaterStore.settings) void updaterStore.loadSettings()
  loadWebdavSettings()
})

// ===== 隐私脱敏 =====
const redactionDrawerVisible = ref(false)
const redactionSaving = ref(false)
const redactionConfig = ref<RedactionConfig>({ enabled: false, custom_rules_text: '', rules: [] })
const enabledRedactionRuleCount = computed(() => redactionConfig.value.rules.filter((rule) => rule.enabled).length)
const redactionRuleSummary = computed(() => {
  const count = enabledRedactionRuleCount.value
  return count ? t('config.redaction.enabledRules', { count }, count) : t('config.redaction.noEnabledRules')
})

async function loadRedactionConfig() {
  try {
    redactionConfig.value = await redactionApi.getConfig()
  } catch (error) {
    notify(getErrorMessage(error, t('config.redaction.msg.loadFailed')), 'error')
  }
}

async function toggleRedactionEnabled(value: string | number | boolean) {
  const enabled = Boolean(value)
  redactionSaving.value = true
  try {
    await redactionApi.setEnabled(enabled)
    redactionConfig.value = { ...redactionConfig.value, enabled }
    notify(enabled ? t('config.redaction.msg.enabled') : t('config.redaction.msg.disabled'))
  } catch (error) {
    notify(getErrorMessage(error, t('config.msg.updateFailed')), 'error')
  } finally {
    redactionSaving.value = false
  }
}
</script>

<style scoped>
.cfg-grid { display: grid; grid-template-columns: 1.3fr 1fr; gap: 16px; align-items: stretch; }
@media (max-width: 940px) { .cfg-grid { grid-template-columns: 1fr; } }
.cfg-col { display: flex; flex-direction: column; gap: 16px; min-width: 0; }
.cfg-cli { display: flex; flex-direction: column; }



.cfg-head { font-size: var(--v2-fs-base); font-weight: var(--v2-fw-semibold); color: var(--v2-text); margin-bottom: 16px; }
.cfg-head-row { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-bottom: 8px; }
.cfg-redaction-row { padding-bottom: 0; border-bottom: none; }
.cfg-tabs { margin-bottom: 18px; }

.cfg-dir { position: relative; display: flex; align-items: center; }
.cfg-dir .v2-input { flex: 1; padding-right: 36px; }
.cfg-dir .v2-row-act { position: absolute; right: 4px; border: none; flex-shrink: 0; }
.cfg-dir .v2-row-act svg { fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }

.cfg-preset-card {
  background: var(--v2-bg-base);
  border: 1px solid transparent;
  border-radius: 6px;
  cursor: pointer;
  transition: all 0.2s ease;
  overflow: hidden;
  position: relative;
  display: flex;
  flex-direction: column;
}
.cfg-preset-card:hover {
  border-color: transparent;
}
.cfg-preset-body {
  position: relative;
  padding: 12px 14px;
  min-height: 44px;
  background: var(--v2-bg-base);
  transition: background-color 0.2s;
}
.cfg-preset-card:hover .cfg-preset-body {
  background: var(--v2-bg-base);
}
.cfg-preset-code {
  margin: 0;
  height: 144px;
  font-size: 12px;
  line-height: 18px;
  white-space: pre;
  overflow: hidden;
}

.cfg-preset-overlay {
  position: absolute;
  top: 0;
  left: 0;
  width: 100%;
  height: 100%;
  background: var(--v2-bg-base);
  display: flex;
  align-items: center;
  justify-content: center;
  opacity: 0;
  transition: opacity 0.2s ease;
  pointer-events: none;
}
.cfg-preset-card:hover .cfg-preset-overlay {
  opacity: 0.95;
}
.overlay-text {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  background: var(--v2-surface);
  border: 1px solid var(--v2-surface-3);
  padding: 6px 12px;
  border-radius: 6px;
  font-size: 12px;
  font-weight: var(--v2-fw-medium);
  color: var(--v2-text);
}
.cfg-preset-editor {
  min-height: 320px;
}

.cfg-writemode-section {
  margin-top: 20px;
  padding-top: 16px;
}
.cfg-writemode-row {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: 12px;
}
.editor-info-tip {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 12px 14px;
  border-radius: var(--v2-r);
  background: var(--v2-selected-bg);
  border: 1px solid var(--v2-surface-3);
  color: var(--v2-text-2);
  font-size: var(--v2-fs-xs);
  line-height: 1.5;
}
.editor-info-tip svg {
  color: var(--v2-accent);
  margin-top: 2px;
  flex-shrink: 0;
}
.tip-content {
  display: flex;
  flex-direction: column;
  gap: 3px;
}
.tip-title {
  font-weight: var(--v2-fw-semibold);
  color: var(--v2-text);
}
.tip-desc {
  color: var(--v2-text-3);
  font-size: 11px;
}

.cfg-backup { display: flex; align-items: center; justify-content: space-between; gap: 16px; }
.cfg-backup-acts { display: flex; gap: 4px; align-items: center; }
.cfg-backup-acts .v2-row-act { border: 1px solid var(--v2-surface-2); }
.cfg-backup-acts .v2-row-act svg { fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }

.cfg-toggle { display: flex; align-items: center; justify-content: space-between; gap: 20px; padding: 12px 0; border-bottom: 1px solid var(--v2-surface-2); }
.cfg-toggle:last-child { border-bottom: none; }
.cfg-toggle-c { min-width: 0; }
.cfg-toggle-t { display: block; font-size: var(--v2-fs-sm); font-weight: var(--v2-fw-medium); color: var(--v2-text); }

.cfg-timeout-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 12px;
}
.cfg-timeout-item {
  min-width: 0;
}
.cfg-timeout-label {
  display: block;
  min-height: 34px;
  margin-bottom: 7px;
  font-size: var(--v2-fs-xs);
  line-height: 1.4;
  color: var(--v2-text-2);
}
.cfg-timeout-item .cfg-input-wrapper {
  display: flex;
  width: 100%;
}
.cfg-timeout-item .cfg-tnum {
  width: 100%;
}
@media (max-width: 560px) {
  .cfg-timeout-grid { grid-template-columns: 1fr; }
}

.cfg-input-wrapper {
  position: relative;
  display: inline-flex;
  align-items: center;
}
.cfg-input-unit {
  position: absolute;
  right: 12px;
  font-size: var(--v2-fs-xs);
  color: var(--v2-text-3);
  pointer-events: none;
}
.cfg-tnum {
  width: 100px;
  text-align: left;
  padding-right: 32px;
}

.cfg-action-row {
  position: relative;
  width: calc(100% + 20px);
  margin: 0 -10px;
  padding: 10px 10px;
  background: transparent;
  border: none;
  border-bottom: none;
  border-radius: var(--v2-r-sm);
  text-align: left;
  cursor: pointer;
  transition: background 0.15s;
}
.cfg-action-row:not(.cfg-redaction-row)::after {
  content: '';
  position: absolute;
  left: 10px;
  right: 10px;
  bottom: 0;
  height: 1px;
  background: var(--v2-surface-2);
  transition: opacity 0.15s;
}
.cfg-action-row:hover {
  background: var(--v2-surface-2);
}
.cfg-action-row:not(.cfg-redaction-row):hover::after {
  opacity: 0;
}
.cfg-action-row.cfg-redaction-row {
  padding: 10px 10px;
  margin-top: 2px;
  border-bottom: none;
}
.cfg-row-chevron {
  width: 30px;
  height: 30px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--v2-text-3);
  transition: color 0.15s;
}
.cfg-action-row:hover .cfg-row-chevron {
  color: var(--v2-text);
}

.cfg-accel-row {
  padding-bottom: 0;
  border-bottom: none;
}
.cfg-update-prefix {
  padding-top: 10px;
}
.cfg-update-prefix-row {
  position: relative;
  display: flex;
  align-items: center;
}
.cfg-update-prefix-row .v2-input {
  flex: 1;
  min-width: 0;
  padding-right: 36px;
}
.cfg-update-prefix-row .v2-row-act {
  position: absolute;
  right: 4px;
  border: none;
  flex-shrink: 0;
}
.cfg-update-prefix-row .v2-row-act svg {
  fill: none;
  stroke: currentColor;
  stroke-width: 2;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.cfg-link { color: var(--v2-accent); cursor: pointer; margin-left: 12px; font-size: var(--v2-fs-sm); }
.cfg-link.danger { color: var(--v2-danger); }

.spin-once {
  animation: spin-once 0.6s cubic-bezier(0.4, 0, 0.2, 1);
}
@keyframes spin-once {
  from { transform: rotate(0deg); }
  to { transform: rotate(360deg); }
}

.webdav-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 14px;
}
.webdav-status {
  font-size: var(--v2-fs-sm);
  color: var(--v2-text-2);
}
.webdav-table-card {
  flex: 1;
  min-height: 120px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  border: 1px solid var(--v2-surface-3);
  border-radius: var(--v2-r);
}
.webdav-table-scroll { flex: 1; overflow: auto; }
.webdav-table-scroll .v2-table { table-layout: fixed; }
.webdav-table-scroll thead th { position: sticky; top: 0; z-index: 1; }
.webdav-table-scroll .v2-table th,
.webdav-table-scroll .v2-table td { padding: 12px 14px; text-align: center; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.webdav-table-scroll .v2-table .webdav-col-time { width: 172px; }
.webdav-table-scroll .v2-table .webdav-col-size { width: 96px; }
.webdav-table-scroll .v2-table .webdav-col-act { width: 140px; }
.webdav-empty { padding: 28px 0; text-align: center; font-size: var(--v2-fs-sm); color: var(--v2-text-3); }
.webdav-file-cell {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-width: 0;
}
.db-icon {
  color: var(--v2-text-3);
  flex-shrink: 0;
}
.filename-text {
  min-width: 0;
  color: var(--v2-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.webdav-row-actions {
  display: inline-flex;
  align-items: center;
  gap: 10px;
}
.webdav-link {
  color: var(--v2-accent);
  cursor: pointer;
  font-size: var(--v2-fs-sm);
}
.webdav-link.danger {
  color: var(--v2-danger);
}

.write-mode-help-content {
  width: 280px;
}
.write-mode-help-content .tooltip-title {
  font-size: var(--v2-fs-sm);
  font-weight: var(--v2-fw-semibold);
  color: var(--v2-text);
  margin-bottom: 10px;
}
.write-mode-help-content .tooltip-item {
  margin-bottom: 12px;
}
.write-mode-help-content .tooltip-item:last-child {
  margin-bottom: 0;
}
.write-mode-help-content .tooltip-item strong {
  display: block;
  font-size: var(--v2-fs-xs);
  font-weight: var(--v2-fw-semibold);
  color: var(--v2-text-2);
  margin-bottom: 4px;
}
.write-mode-help-content .tooltip-item span {
  display: block;
  font-size: var(--v2-fs-xs);
  line-height: 1.5;
  color: var(--v2-text-3);
}
.v2-input-wrapper {
  position: relative;
  display: flex;
  align-items: center;
}
.v2-input-wrapper .v2-input {
  padding-right: 36px;
}
.v2-input-icon-btn {
  position: absolute;
  right: 10px;
  background: transparent;
  border: none;
  color: var(--v2-text-3);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  transition: color 0.15s;
}
.v2-input-icon-btn:hover {
  color: var(--v2-text);
}

.preset-drawer-body {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
}
.preset-editor-field {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-height: 0;
  margin-bottom: 16px;
}
.preset-file-editor {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-height: 0;
}
.preset-editor-body {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-height: 0;
}
.cfg-preset-editor {
  flex: 1;
  height: 100%;
}
.cfg-writemode-section {
  flex-shrink: 0;
  margin-top: auto;
}
</style>
