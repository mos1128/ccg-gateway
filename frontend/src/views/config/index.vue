<template>
  <div v-loading="!settingsStore.settings">
    <div class="cfg-bento">
      <!-- Band 1: Agent 运行配置（品牌氛围光 + 命令栏 + 语法高亮代码视口） -->
      <section
        class="v2-card cfg-card cfg-hero"
        :style="{ '--agent-glow': activeAgentGlow }"
        @pointermove="onCardPointerMove"
      >
        <header class="cfg-hero-head">
          <div class="cfg-card-title-group">
            <span class="cfg-icon-badge is-agent" aria-hidden="true">
              <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                <rect x="3" y="4" width="18" height="16" rx="3" fill="currentColor" fill-opacity="0.14"/>
                <path d="m7.5 10 2.5 2-2.5 2"/>
                <path d="M12.5 14h4"/>
              </svg>
            </span>
            <h2 class="cfg-head">{{ t('config.cli.title') }}</h2>
          </div>
          <span class="cfg-hero-divider" aria-hidden="true"></span>
          <V2CliChips v-model="activeCliTab" class="cfg-tabs" mode="select" scrollable />
        </header>

        <div class="cfg-hero-body" :class="{ 'has-preset': globalPresetEnabled }">
          <!-- 左侧：一体化路径命令栏 -->
          <div class="cfg-cmd-bar">
            <div class="cfg-cmd-lead">
              <span class="cfg-agent-emblem-sm">
                <CliBrandIcon :type="activeCliTab" :width="17" :height="17" />
              </span>
              <span class="cfg-cmd-label">{{ t('config.cli.configDir') }}</span>
            </div>
            <span class="cfg-cmd-sep" aria-hidden="true"></span>
            <div class="cfg-dir">
              <span class="cfg-input-lead" aria-hidden="true">
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>
                </svg>
              </span>
              <input
                v-model="cliForm.config_dir"
                class="cfg-cmd-input mono"
                :placeholder="t('config.cli.configDirPlaceholder')"
                @blur="saveCliConfigDir"
                @keydown.enter="($event.target as HTMLInputElement).blur()"
              >
              <el-tooltip :content="t('config.cli.restoreDefault')" placement="top" effect="light" :show-after="250">
                <button
                  type="button"
                  class="v2-row-act cfg-dir-reset"
                  :aria-label="t('config.cli.restoreDefault')"
                  @click="handleRestoreDefault"
                >
                  <svg :class="{ 'spin-once': isRestoring }" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/>
                    <path d="M3 3v5h5"/>
                  </svg>
                </button>
              </el-tooltip>
            </div>
          </div>

          <!-- 右侧：全局预设入口条 -->
          <button
            v-if="globalPresetEnabled"
            type="button"
            class="cfg-preset-trigger"
            :aria-label="t('config.preset.editTitle', { name: activeCliLabel })"
            @click="openPresetDrawer"
          >
            <span class="cfg-preset-trigger-title">{{ t('config.preset.title') }}</span>
            <span class="cfg-preset-trigger-tail">
              <span class="cfg-preset-file-tag mono">{{ presetFileLabel }}</span>
              <span
                class="v2-pill"
                :class="cliForm.config_write_mode === 'overwrite' ? 'v2-pill-warn' : 'v2-pill-accent'"
              >{{ presetWriteModeLabel }}</span>
              <span class="cfg-action-chevron" aria-hidden="true">
                <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18l6-6-6-6"/></svg>
              </span>
            </span>
          </button>
        </div>
      </section>

      <!-- Band 2: 请求超时（可拖拽精密刻度仪表） -->
      <section class="v2-card cfg-card cfg-timeout-card" @pointermove="onCardPointerMove">
        <header class="cfg-card-head">
          <div class="cfg-card-title-group">
            <span class="cfg-icon-badge is-cyan" aria-hidden="true">
              <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                <circle cx="12" cy="13" r="8" fill="currentColor" fill-opacity="0.14"/>
                <path d="M10 2h4"/>
                <path d="M12 9v4l2.5 1.5"/>
              </svg>
            </span>
            <h2 class="cfg-head">{{ t('config.timeout.title') }}</h2>
          </div>
        </header>

        <div class="cfg-timeout-grid">
          <div class="cfg-timeout-tile" style="--gauge-color: var(--v2-accent)">
            <label class="cfg-timeout-top">
              <span class="cfg-timeout-label">
                <span class="cfg-timeout-label-text">{{ t('config.timeout.streamFirstByte') }}</span>
              </span>
              <span class="cfg-timeout-value">
                <input
                  v-model.number="timeoutForm.stream_first_byte_timeout"
                  type="number"
                  class="cfg-timeout-input mono"
                  @change="saveTimeouts"
                >
                <span class="cfg-timeout-unit">{{ t('config.timeout.unitSeconds') }}</span>
              </span>
            </label>
            <input
              type="range"
              class="cfg-gauge-slider"
              min="5"
              max="600"
              step="5"
              :aria-label="t('config.timeout.streamFirstByte')"
              :value="clampTimeoutSlider(timeoutForm.stream_first_byte_timeout)"
              :style="{ '--pct': `${timeoutGaugePercent(timeoutForm.stream_first_byte_timeout)}%` }"
              @input="onTimeoutSliderInput('stream_first_byte_timeout', $event)"
              @change="saveTimeouts"
            >
          </div>

          <div class="cfg-timeout-tile" style="--gauge-color: var(--v2-chart-cyan)">
            <label class="cfg-timeout-top">
              <span class="cfg-timeout-label">
                <span class="cfg-timeout-label-text">{{ t('config.timeout.streamIdle') }}</span>
              </span>
              <span class="cfg-timeout-value">
                <input
                  v-model.number="timeoutForm.stream_idle_timeout"
                  type="number"
                  class="cfg-timeout-input mono"
                  @change="saveTimeouts"
                >
                <span class="cfg-timeout-unit">{{ t('config.timeout.unitSeconds') }}</span>
              </span>
            </label>
            <input
              type="range"
              class="cfg-gauge-slider"
              min="5"
              max="600"
              step="5"
              :aria-label="t('config.timeout.streamIdle')"
              :value="clampTimeoutSlider(timeoutForm.stream_idle_timeout)"
              :style="{ '--pct': `${timeoutGaugePercent(timeoutForm.stream_idle_timeout)}%` }"
              @input="onTimeoutSliderInput('stream_idle_timeout', $event)"
              @change="saveTimeouts"
            >
          </div>

          <div class="cfg-timeout-tile" style="--gauge-color: var(--v2-chart-purple)">
            <label class="cfg-timeout-top">
              <span class="cfg-timeout-label">
                <span class="cfg-timeout-label-text">{{ t('config.timeout.nonStream') }}</span>
              </span>
              <span class="cfg-timeout-value">
                <input
                  v-model.number="timeoutForm.non_stream_timeout"
                  type="number"
                  class="cfg-timeout-input mono"
                  @change="saveTimeouts"
                >
                <span class="cfg-timeout-unit">{{ t('config.timeout.unitSeconds') }}</span>
              </span>
            </label>
            <input
              type="range"
              class="cfg-gauge-slider"
              min="5"
              max="600"
              step="5"
              :aria-label="t('config.timeout.nonStream')"
              :value="clampTimeoutSlider(timeoutForm.non_stream_timeout)"
              :style="{ '--pct': `${timeoutGaugePercent(timeoutForm.non_stream_timeout)}%` }"
              @input="onTimeoutSliderInput('non_stream_timeout', $event)"
              @change="saveTimeouts"
            >
          </div>
        </div>
      </section>

      <!-- Band 3: 左侧基础配置 + 右侧隐私脱敏与备份同步 -->
      <div class="cfg-bottom-grid">
        <section class="v2-card cfg-card cfg-basic-card" @pointermove="onCardPointerMove">
          <header class="cfg-card-head">
            <div class="cfg-card-title-group">
              <span class="cfg-icon-badge is-indigo" aria-hidden="true">
                <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M4 8h6.4M15.6 8H20M4 16h4.4M13.6 16H20"/>
                  <circle cx="13" cy="8" r="2.6" fill="currentColor" fill-opacity="0.22"/>
                  <circle cx="11" cy="16" r="2.6" fill="currentColor" fill-opacity="0.22"/>
                </svg>
              </span>
              <h2 class="cfg-head">{{ t('config.basic.title') }}</h2>
            </div>
          </header>

          <div class="cfg-basic-body">
            <!-- 启动与托盘分组设置条 -->
            <div class="cfg-toggle-group">
              <label class="cfg-toggle-row" :class="{ 'is-on': gatewayForm.launch_on_startup }">
                <span class="cfg-dock-main">
                  <span class="cfg-toggle-t">{{ t('config.basic.launchOnStartup') }}</span>
                </span>
                <el-switch v-model="gatewayForm.launch_on_startup" :loading="gatewaySaving" @change="saveGateway" />
              </label>

              <label class="cfg-toggle-row" :class="{ 'is-on': gatewayForm.silent_startup }">
                <span class="cfg-dock-main">
                  <span class="cfg-toggle-t">{{ t('config.basic.silentStartup') }}</span>
                </span>
                <el-switch v-model="gatewayForm.silent_startup" :loading="gatewaySaving" @change="saveGateway" />
              </label>

              <label class="cfg-toggle-row" :class="{ 'is-on': gatewayForm.minimize_to_tray_on_close }">
                <span class="cfg-dock-main">
                  <span class="cfg-toggle-t">{{ t('config.basic.minimizeToTray') }}</span>
                </span>
                <el-switch v-model="gatewayForm.minimize_to_tray_on_close" :loading="gatewaySaving" @change="saveGateway" />
              </label>
            </div>

            <!-- 网关遥测入口栏 -->
            <button
              type="button"
              class="cfg-dock-bar cfg-gateway-bar"
              :aria-label="t('config.gateway.open')"
              @click="openGatewaySettings"
            >
              <span class="cfg-dock-main">
                <span class="cfg-toggle-t">{{ t('config.gateway.title') }}</span>
              </span>
              <span class="cfg-dock-tail">
                <span v-if="gatewayEndpointDisplay" class="cfg-gw-pill mono" :class="gatewayStatusTone">
                  <span class="cfg-status-dot" :class="gatewayStatusTone" aria-hidden="true"></span>
                  <span>{{ gatewayEndpointDisplay }}</span>
                </span>
                <span class="cfg-action-chevron" aria-hidden="true">
                  <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18l6-6-6-6"/></svg>
                </span>
              </span>
            </button>

            <!-- 一体化 GitHub 加速模块 -->
            <div class="cfg-accel-module" :class="{ 'is-on': updaterStore.settings?.accel_enabled }">
              <label class="cfg-accel-head">
                <span class="cfg-dock-main">
                  <span class="cfg-toggle-t">{{ t('config.update.accelEnabled') }}</span>
                </span>
                <el-switch
                  :model-value="updaterStore.settings?.accel_enabled ?? false"
                  :disabled="!updaterStore.settings || updaterSaving"
                  @change="toggleUpdateAccel"
                />
              </label>

              <div v-if="updaterStore.settings?.accel_enabled" class="cfg-accel-body">
                <div class="cfg-update-prefix-row">
                  <span class="cfg-input-lead" aria-hidden="true">
                    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                      <path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/>
                      <path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/>
                    </svg>
                  </span>
                  <input
                    v-model="accelPrefixDraft"
                    class="cfg-accel-input mono"
                    :disabled="updaterSaving"
                    :placeholder="DEFAULT_ACCEL_PREFIX"
                    @blur="saveAccelPrefix"
                    @keydown.enter.prevent="saveAccelPrefix"
                  >
                  <el-tooltip :content="t('config.update.resetDefault')" placement="top" effect="light" :show-after="250">
                    <button
                      class="v2-row-act cfg-dir-reset"
                      :class="{ off: updaterSaving }"
                      type="button"
                      :aria-label="t('config.update.resetDefault')"
                      @mousedown.prevent
                      @click="resetAccelPrefix"
                    >
                      <svg :class="{ 'spin-once': accelResetting }" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                        <path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/>
                        <path d="M3 3v5h5"/>
                      </svg>
                    </button>
                  </el-tooltip>
                </div>
              </div>
            </div>
          </div>
        </section>

        <div class="cfg-side-stack">
          <!-- 隐私脱敏护盾矩阵 -->
          <section
            class="v2-card cfg-card cfg-redaction-card"
            :class="{ 'is-active': redactionConfig.enabled }"
            @pointermove="onCardPointerMove"
          >
            <header class="cfg-card-head">
              <div class="cfg-card-title-group">
                <span class="cfg-icon-badge" :class="redactionConfig.enabled ? 'is-success' : 'is-neutral'" aria-hidden="true">
                  <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M12 2.5 4.5 5.5v6c0 4.8 3.2 8.6 7.5 10 4.3-1.4 7.5-5.2 7.5-10v-6L12 2.5Z" fill="currentColor" fill-opacity="0.15"/>
                    <path v-if="redactionConfig.enabled" d="m9 12 2 2 4-4"/>
                    <circle v-else cx="12" cy="11.5" r="1.4" fill="currentColor" stroke="none"/>
                  </svg>
                </span>
                <h2 class="cfg-head">{{ t('config.redaction.title') }}</h2>
              </div>
              <el-switch
                :model-value="redactionConfig.enabled"
                :loading="redactionSaving"
                @change="toggleRedactionEnabled"
              />
            </header>

            <div class="cfg-redaction-body">
              <div class="cfg-redaction-meter">
                <div class="cfg-meter-top">
                  <div class="cfg-meter-fraction">
                    <span class="cfg-meter-num mono">{{ enabledRedactionRuleCount }}</span>
                    <span class="cfg-meter-total mono">/ {{ totalRedactionRuleCount }}</span>
                  </div>
                  <span class="cfg-meter-summary">{{ redactionRuleSummary }}</span>
                </div>

                <!-- 硬件指示灯式规则矩阵 -->
                <div
                  v-if="redactionMatrixRules.length"
                  class="cfg-rule-matrix"
                  @click="redactionDrawerVisible = true"
                >
                  <el-tooltip
                    v-for="rule in redactionMatrixRules"
                    :key="rule.id"
                    :content="redactionRuleLabel(rule)"
                    placement="top"
                    effect="light"
                    :show-after="120"
                  >
                    <span class="cfg-matrix-cell" :class="{ 'is-on': rule.enabled }"></span>
                  </el-tooltip>
                </div>
                <div v-else class="cfg-meter-track">
                  <div class="cfg-meter-fill" :style="{ width: `${redactionCoveragePercent}%` }"></div>
                </div>
              </div>

              <button
                type="button"
                class="cfg-panel-action"
                :aria-label="t('config.redaction.manage')"
                @click="redactionDrawerVisible = true"
              >
                <span class="cfg-panel-action-left">
                  <span>{{ t('config.redaction.manage') }}</span>
                </span>
                <span class="cfg-action-chevron" aria-hidden="true">
                  <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18l6-6-6-6"/></svg>
                </span>
              </button>
            </div>
          </section>

          <!-- 备份与同步双模仓 -->
          <section class="v2-card cfg-card cfg-backup-card" @pointermove="onCardPointerMove">
            <header class="cfg-card-head cfg-backup-head">
              <div class="cfg-card-title-group">
                <span class="cfg-icon-badge is-purple" aria-hidden="true">
                  <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M7 18.5h10a4.5 4.5 0 0 0 .9-8.9A6 6 0 0 0 6.3 8.2 4.2 4.2 0 0 0 7 18.5Z" fill="currentColor" fill-opacity="0.15"/>
                  </svg>
                </span>
                <h2 class="cfg-head">{{ t('config.backup.title') }}</h2>
              </div>

              <div class="v2-seg cfg-backup-seg">
                <div class="v2-seg-slider" :style="{ transform: `translateX(${activeBackupTab === 'local' ? 0 : 1}00%)`, width: 'calc((100% - 8px) / 2)' }"></div>
                <button type="button" class="v2-seg-btn" :class="{ active: activeBackupTab === 'local' }" @click="activeBackupTab = 'local'">{{ t('config.backup.local') }}</button>
                <button type="button" class="v2-seg-btn" :class="{ active: activeBackupTab === 'webdav' }" @click="activeBackupTab = 'webdav'">WebDAV</button>
              </div>
            </header>

            <div class="cfg-backup-body">
              <div v-if="activeBackupTab === 'local'" class="cfg-action-tiles">
                <button
                  type="button"
                  class="cfg-action-tile is-up"
                  :class="{ off: exportingLocal }"
                  :disabled="exportingLocal"
                  @click="!exportingLocal && handleExportLocal()"
                >
                  <span class="cfg-tile-icon" aria-hidden="true">
                    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                      <path d="M12 15V4m0 0-4 4m4-4 4 4"/>
                      <path d="M4 16v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2"/>
                    </svg>
                  </span>
                  <span class="cfg-tile-label">{{ t('config.backup.export') }}</span>
                </button>

                <el-upload
                  class="cfg-upload-tile"
                  :show-file-list="false"
                  :before-upload="handleImportLocal"
                  accept=".db"
                  :disabled="importingLocal"
                >
                  <button type="button" class="cfg-action-tile is-down" :class="{ off: importingLocal }" :disabled="importingLocal">
                    <span class="cfg-tile-icon" aria-hidden="true">
                      <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                        <path d="M12 4v11m0 0-4-4m4 4 4-4"/>
                        <path d="M4 16v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2"/>
                      </svg>
                    </span>
                    <span class="cfg-tile-label">{{ t('config.backup.import') }}</span>
                  </button>
                </el-upload>
              </div>

              <div v-else class="cfg-action-tiles is-triple">
                <el-tooltip
                  :content="webdavHostDisplay || t('config.backup.webdavSettings')"
                  placement="top"
                  effect="light"
                  :show-after="200"
                >
                  <button
                    type="button"
                    class="cfg-action-tile"
                    :aria-label="t('config.backup.webdavSettings')"
                    @click="webdavSettingsVisible = true"
                  >
                    <span class="cfg-tile-icon" aria-hidden="true">
                      <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                        <path d="M12 3 4.5 7.3v9.4L12 21l7.5-4.3V7.3L12 3Z" fill="currentColor" fill-opacity="0.14"/>
                        <circle cx="12" cy="12" r="2.8"/>
                      </svg>
                    </span>
                    <span class="cfg-tile-label">{{ t('config.backup.configure') }}</span>
                    <span v-if="webdavConfigured" class="cfg-status-dot is-on" aria-hidden="true"></span>
                  </button>
                </el-tooltip>

                <el-tooltip :content="t('config.backup.exportToWebdav')" placement="top" effect="light" :show-after="250">
                  <button
                    type="button"
                    class="cfg-action-tile is-up"
                    :class="{ off: exportingWebdav }"
                    :disabled="exportingWebdav"
                    @click="!exportingWebdav && handleExportWebdav()"
                  >
                    <span class="cfg-tile-icon" aria-hidden="true">
                      <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                        <path d="M12 15V4m0 0-4 4m4-4 4 4"/>
                        <path d="M4 16v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2"/>
                      </svg>
                    </span>
                    <span class="cfg-tile-label">{{ t('config.backup.export') }}</span>
                  </button>
                </el-tooltip>

                <el-tooltip :content="t('config.backup.importFromWebdav')" placement="top" effect="light" :show-after="250">
                  <button
                    type="button"
                    class="cfg-action-tile is-down"
                    @click="handleShowWebdavList"
                  >
                    <span class="cfg-tile-icon" aria-hidden="true">
                      <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                        <path d="M12 4v11m0 0-4-4m4 4 4-4"/>
                        <path d="M4 16v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2"/>
                      </svg>
                    </span>
                    <span class="cfg-tile-label">{{ t('config.backup.import') }}</span>
                  </button>
                </el-tooltip>
              </div>
            </div>
          </section>
        </div>
      </div>
    </div>

    <!-- WebDAV 设置抽屉 -->
    <V2Drawer v-model="webdavSettingsVisible" :title="t('config.backup.webdavSettings')" @confirm="handleSaveWebdav">
      <div class="cfg-drawer-card">
        <div class="v2-field">
          <label class="v2-label">{{ t('config.webdav.url') }}</label>
          <div class="v2-input-wrapper has-lead">
            <span class="cfg-input-lead" aria-hidden="true">
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                <circle cx="12" cy="12" r="10"/>
                <line x1="2" y1="12" x2="22" y2="12"/>
                <path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/>
              </svg>
            </span>
            <input v-model="webdavForm.url" class="v2-input mono cfg-drawer-input" placeholder="https://dav.jianguoyun.com/dav/">
          </div>
        </div>
        <div class="v2-grid-2">
          <div class="v2-field" style="margin-bottom: 0">
            <label class="v2-label">{{ t('config.webdav.username') }}</label>
            <div class="v2-input-wrapper has-lead">
              <span class="cfg-input-lead" aria-hidden="true">
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M20 21v-2a4 4 0 0 0-4-4H8a4 4 0 0 0-4 4v2"/>
                  <circle cx="12" cy="7" r="4"/>
                </svg>
              </span>
              <input v-model="webdavForm.username" class="v2-input cfg-drawer-input">
            </div>
          </div>
          <div class="v2-field" style="margin-bottom: 0">
            <label class="v2-label">{{ t('config.webdav.password') }}</label>
            <div class="v2-input-wrapper has-lead has-tail">
              <span class="cfg-input-lead" aria-hidden="true">
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                  <rect x="3" y="11" width="18" height="11" rx="2" ry="2"/>
                  <path d="M7 11V7a5 5 0 0 1 10 0v4"/>
                </svg>
              </span>
              <input v-model="webdavForm.password" :type="showWebdavPassword ? 'text' : 'password'" class="v2-input cfg-drawer-input">
              <el-tooltip :content="showWebdavPassword ? t('config.webdav.hidePassword') : t('config.webdav.showPassword')" placement="top" effect="light" :show-after="250">
                <button type="button" class="v2-input-icon-btn" @click="showWebdavPassword = !showWebdavPassword">
                  <svg v-if="showWebdavPassword" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17.94 17.94A10.07 10.07 0 0 1 12 20c-7 0-11-8-11-8a18.45 18.45 0 0 1 5.06-5.94M9.9 4.24A9.12 9.12 0 0 1 12 4c7 0 11 8 11 8a18.5 18.5 0 0 1-2.16 3.19m-6.72-1.07a3 3 0 1 1-4.24-4.24"/><line x1="1" y1="1" x2="23" y2="23"/></svg>
                  <svg v-else width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z"/><circle cx="12" cy="12" r="3"/></svg>
                </button>
              </el-tooltip>
            </div>
          </div>
        </div>
      </div>
      <template #footer>
        <button class="v2-btn v2-btn-sm v2-btn-outline" :disabled="testingWebdav" style="margin-right:auto" @click="handleTestWebdav">{{ testingWebdav ? t('config.webdav.testing') : t('config.webdav.testConnection') }}</button>
        <button class="v2-btn v2-btn-sm v2-btn-ghost" @click="webdavSettingsVisible = false">{{ t('common.cancel') }}</button>
        <button class="v2-btn v2-btn-sm v2-btn-primary" :disabled="savingWebdav" @click="handleSaveWebdav">{{ savingWebdav ? t('config.webdav.saving') : t('common.save') }}</button>
      </template>
    </V2Drawer>

    <!-- WebDAV 备份列表抽屉 -->
    <V2Drawer v-model="webdavListVisible" :title="t('config.webdavList.title')" width="60%" :show-footer="false">
      <div class="webdav-toolbar">
        <span class="v2-pill v2-pill-neutral">{{ webdavStatusText }}</span>
        <button class="v2-btn v2-btn-sm v2-btn-outline" :disabled="loadingWebdavList" @click="loadWebdavBackups">
          <svg :class="{ spin: loadingWebdavList }" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16"/><path d="M16 16h5v5"/></svg>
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
                    <svg class="db-icon" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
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
                    <button type="button" class="webdav-act-btn" @click="handleImportWebdav(backup.filename)">{{ t('config.webdavList.restore') }}</button>
                    <button type="button" class="webdav-act-btn danger" @click="handleDeleteWebdav(backup.filename)">{{ t('common.delete') }}</button>
                  </div>
                </td>
              </tr>
            </tbody>
          </table>
          <div v-if="!loadingWebdavList && !webdavBackups.length" class="webdav-empty">
            <svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <ellipse cx="12" cy="5" rx="9" ry="3"/>
              <path d="M3 5V19A9 3 0 0 0 21 19V5"/>
              <path d="M3 12A9 3 0 0 0 21 12"/>
            </svg>
            <span>{{ t('config.webdavList.emptyHint') }}</span>
          </div>
        </div>
      </div>
    </V2Drawer>

    <!-- 全局预设编辑抽屉 -->
    <V2Drawer v-model="presetDrawerVisible" :title="t('config.preset.editTitle', { name: activeCliLabel })" @confirm="handleSavePreset">
      <div class="preset-drawer-body">
        <div class="v2-field preset-editor-field">
          <div class="v2-file-editor preset-file-editor">
            <div class="v2-file-editor-header preset-file-header">
              <div class="v2-file-editor-title">
                <span class="cfg-win-dots" aria-hidden="true">
                  <span class="cfg-win-dot is-r"></span>
                  <span class="cfg-win-dot is-y"></span>
                  <span class="cfg-win-dot is-g"></span>
                </span>
                <svg class="file-icon" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                  <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/>
                  <polyline points="14 2 14 8 20 8"/>
                </svg>
                <span class="v2-file-editor-name">{{ presetFileLabel }}</span>
                <span
                  class="v2-pill"
                  :class="presetTempWriteMode === 'overwrite' ? 'v2-pill-warn' : 'v2-pill-accent'"
                >{{ t(presetTempWriteMode === 'overwrite' ? 'config.preset.writeMode.overwrite' : 'config.preset.writeMode.merge') }}</span>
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
                :language="globalPresetFeature?.format || 'json'"
                :placeholder="placeholder"
                @blur="validatePresetConfig"
              />
            </div>
          </div>
          <div v-if="globalPresetFeature?.format === 'cordis_yaml'" class="v2-hint">{{ t('config.preset.cordisHint') }}</div>
          <div v-if="presetValidationError" class="preset-err-banner">
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="12" cy="12" r="10"/>
              <line x1="12" y1="8" x2="12" y2="12"/>
              <line x1="12" y1="16" x2="12.01" y2="16"/>
            </svg>
            <span>{{ presetValidationError }}</span>
          </div>
        </div>

        <div class="cfg-writemode-bar">
          <div class="cfg-writemode-title">
            <span>{{ t('config.preset.writeModeTip.title') }}</span>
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
          <div class="v2-seg cfg-writemode-seg">
            <div class="v2-seg-slider" :style="{ transform: `translateX(${presetTempWriteMode === 'merge' ? 0 : 1}00%)`, width: 'calc((100% - 8px) / 2)' }"></div>
            <button class="v2-seg-btn" :class="{ active: presetTempWriteMode === 'merge' }" type="button" @click="presetTempWriteMode = 'merge'">{{ t('config.preset.writeMode.merge') }}</button>
            <button class="v2-seg-btn" :class="{ active: presetTempWriteMode === 'overwrite' }" type="button" @click="presetTempWriteMode = 'overwrite'">{{ t('config.preset.writeMode.overwrite') }}</button>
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
import CliBrandIcon from '@/components/CliBrandIcon.vue'
import OverflowText from '@/components/OverflowText.vue'
import RedactionDrawer from './components/RedactionDrawer.vue'
import { redactionApi } from '@/api/redaction'
import type { AgentIcon, CliType, RedactionConfig, RedactionRule } from '@/types/models'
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

const settingsStore = useSettingsStore()
const uiStore = useUiStore()
const updaterStore = useUpdaterStore()
const agentStore = useAgentStore()
const { t, te } = useI18n()

const activeCliTab = computed<CliType>({
  get: () => uiStore.configActiveCliTab,
  set: (v) => uiStore.setConfigActiveCliTab(v)
})
const activeBackupTab = computed({
  get: () => uiStore.configActiveBackupTab,
  set: (v) => uiStore.setConfigActiveBackupTab(v as 'local' | 'webdav')
})

// 卡片光标聚光灯坐标更新（直接写 CSS 变量避免 Vue 重渲染）
function onCardPointerMove(e: PointerEvent) {
  const el = e.currentTarget as HTMLElement | null
  if (!el) return
  const rect = el.getBoundingClientRect()
  el.style.setProperty('--spot-x', `${e.clientX - rect.left}px`)
  el.style.setProperty('--spot-y', `${e.clientY - rect.top}px`)
}

// ===== CLI 运行配置 =====
const cliForm = ref({ config_dir: '', default_json_config: '', config_write_mode: 'merge' as 'overwrite' | 'merge' })
const defaultConfigDir = ref('')
const validationError = ref('')
const isRestoring = ref(false)

const presetDrawerVisible = ref(false)
const presetTempConfig = ref('')
const presetTempWriteMode = ref<'overwrite' | 'merge'>('merge')
const presetValidationError = ref('')

const activeAgent = computed(() => agentStore.get(activeCliTab.value))
const activeCliLabel = computed(() => activeAgent.value?.name || activeCliTab.value)
const globalPresetFeature = computed(() => activeAgent.value?.features.global_preset)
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
const presetWriteModeLabel = computed(() =>
  t(cliForm.value.config_write_mode === 'overwrite'
    ? 'config.preset.writeMode.overwrite'
    : 'config.preset.writeMode.merge'),
)

// 提取当前 Agent 品牌色（仅采用有色相的亮色，黑白灰图标回退至主题强调色）
function isChromaticHex(color?: string | null): color is string {
  if (!color || !/^#[0-9a-fA-F]{6}$/.test(color)) return false
  const r = parseInt(color.slice(1, 3), 16)
  const g = parseInt(color.slice(3, 5), 16)
  const b = parseInt(color.slice(5, 7), 16)
  return Math.max(r, g, b) - Math.min(r, g, b) >= 36
}
function extractBrandGlow(icon?: AgentIcon | null): string {
  if (!icon) return 'var(--v2-accent)'
  const grad = icon.linear_gradient?.find((stop) => isChromaticHex(stop.color))?.color
  if (grad) return grad
  const fill = icon.paths?.find((p) => isChromaticHex(p.fill))?.fill
  return fill || 'var(--v2-accent)'
}
const activeAgentGlow = computed(() => extractBrandGlow(activeAgent.value?.icon))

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
const TIMEOUT_SLIDER_MAX = 600
const timeoutForm = ref({ stream_first_byte_timeout: 30, stream_idle_timeout: 60, non_stream_timeout: 120 })
const gatewayForm = ref({ launch_on_startup: false, silent_startup: false, minimize_to_tray_on_close: true })
const gatewaySaving = ref(false)
const gatewayStatusTone = computed(() => settingsStore.gatewayStatus?.status ?? 'starting')
const gatewayEndpointDisplay = computed(() => {
  const status = settingsStore.gatewayStatus
  if (!status) return ''
  const host = status.host.includes(':') && !status.host.startsWith('[') ? `[${status.host}]` : status.host
  return `${host}:${status.port}`
})

function clampTimeoutSlider(val: number): number {
  const num = Number(val)
  if (!Number.isFinite(num)) return 5
  return Math.min(TIMEOUT_SLIDER_MAX, Math.max(5, num))
}
function timeoutGaugePercent(val: number): number {
  const num = Number(val)
  if (!Number.isFinite(num) || num <= 0) return 0
  return Math.min(100, Math.max(0, (num / TIMEOUT_SLIDER_MAX) * 100))
}
function onTimeoutSliderInput(field: keyof typeof timeoutForm.value, e: Event) {
  const value = Number((e.target as HTMLInputElement).value)
  if (Number.isFinite(value)) timeoutForm.value[field] = value
}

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
const webdavConfigured = computed(() => Boolean(webdavForm.value.url.trim()))
const webdavHostDisplay = computed(() => {
  const raw = webdavForm.value.url.trim()
  if (!raw) return ''
  try {
    const parsed = new URL(raw)
    return parsed.host + (parsed.pathname !== '/' ? parsed.pathname : '')
  } catch {
    return raw
  }
})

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
const totalRedactionRuleCount = computed(() => redactionConfig.value.rules.length)
const redactionMatrixRules = computed(() => redactionConfig.value.rules.slice(0, 36))
const redactionCoveragePercent = computed(() =>
  totalRedactionRuleCount.value
    ? Math.round((enabledRedactionRuleCount.value / totalRedactionRuleCount.value) * 100)
    : 0,
)
const redactionRuleSummary = computed(() => {
  const count = enabledRedactionRuleCount.value
  return count ? t('config.redaction.enabledRules', { count }, count) : t('config.redaction.noEnabledRules')
})

function redactionRuleLabel(rule: RedactionRule): string {
  if (rule.rule_key) {
    const key = `config.redaction.builtinNames.${rule.rule_key}`
    if (te(key)) return t(key)
  }
  return rule.name
}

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
/* ===== Studio-Grade Bento Canvas & Spatial Lighting ===== */
.cfg-bento {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.cfg-bottom-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 16px;
  align-items: start;
}

.cfg-side-stack {
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-width: 0;
}

.cfg-side-stack > .cfg-card {
  flex: 0 0 auto;
}

/* 立体材质卡片 + 极简高光 + 光标聚光灯（遵循 V2 纯白卡片基调） */
.cfg-card {
  display: flex;
  flex-direction: column;
  min-width: 0;
  padding: 18px 20px;
  position: relative;
  overflow: hidden;
  border-radius: 14px;
  border: 1px solid rgba(0, 0, 0, 0.045);
  background: var(--v2-surface);
  box-shadow: 0 1px 2px rgba(15, 23, 42, 0.025);
  transition: border-color 0.22s ease, box-shadow 0.22s ease;
}

.cfg-card::after {
  content: '';
  position: absolute;
  inset: 0;
  border-radius: inherit;
  background: radial-gradient(
    340px circle at var(--spot-x, 50%) var(--spot-y, 50%),
    color-mix(in srgb, var(--v2-accent) 4.5%, transparent),
    transparent 65%
  );
  opacity: 0;
  pointer-events: none;
  transition: opacity 0.3s ease;
  z-index: 0;
}

.cfg-card:hover::after {
  opacity: 1;
}

.cfg-card > * {
  position: relative;
  z-index: 1;
}

.cfg-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 14px;
}

.cfg-card-title-group {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}

.cfg-head {
  margin: 0;
  font-size: var(--v2-fs-base);
  font-weight: var(--v2-fw-semibold);
  color: var(--v2-text);
  letter-spacing: -0.01em;
  white-space: nowrap;
}

/* 极简双色标题图标（去套娃方框） */
.cfg-icon-badge {
  width: 20px;
  height: 20px;
  flex-shrink: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  transition: color 0.22s ease, filter 0.22s ease;
}
.cfg-icon-badge.is-agent {
  color: var(--agent-glow, var(--v2-accent));
}
.cfg-icon-badge.is-cyan {
  color: var(--v2-chart-cyan);
}
.cfg-icon-badge.is-success {
  color: var(--v2-success);
  filter: drop-shadow(0 0 6px color-mix(in srgb, var(--v2-success) 45%, transparent));
}
.cfg-icon-badge.is-neutral {
  color: var(--v2-text-3);
}
.cfg-icon-badge.is-indigo {
  color: var(--v2-accent);
}
.cfg-icon-badge.is-purple {
  color: var(--v2-chart-purple);
}

/* ===== Band 1: Agent 运行配置（品牌动态光晕工作台） ===== */
.cfg-hero {
  padding: 0;
  background:
    radial-gradient(
      520px 220px at 10% -20%,
      color-mix(in srgb, var(--agent-glow, var(--v2-accent)) 7%, transparent),
      transparent 70%
    ),
    var(--v2-surface);
}

.cfg-hero::before {
  content: '';
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  height: 2px;
  background: linear-gradient(
    90deg,
    var(--agent-glow, var(--v2-accent)) 0%,
    color-mix(in srgb, var(--agent-glow, var(--v2-accent)) 22%, transparent) 55%,
    transparent 100%
  );
  opacity: 0.8;
  transition: background 0.35s ease;
  z-index: 2;
}

.cfg-hero::after {
  background: radial-gradient(
    380px circle at var(--spot-x, 50%) var(--spot-y, 50%),
    color-mix(in srgb, var(--agent-glow, var(--v2-accent)) 8%, transparent),
    transparent 65%
  );
}

.cfg-hero-head {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 13px 20px;
  border-bottom: 1px solid var(--v2-surface-2);
  min-width: 0;
}

.cfg-hero-divider {
  width: 1px;
  height: 18px;
  flex-shrink: 0;
  background: var(--v2-surface-3);
}

.cfg-tabs {
  flex: 1 1 auto;
  min-width: 0;
}

.cfg-hero-body {
  padding: 16px 20px;
  display: grid;
  grid-template-columns: 1fr;
  gap: 12px;
  align-items: stretch;
}

.cfg-hero-body.has-preset {
  grid-template-columns: repeat(2, minmax(0, 1fr));
}

/* 一体化精工命令路径条 */
.cfg-cmd-bar {
  display: flex;
  align-items: center;
  gap: 12px;
  height: 44px;
  padding: 0 6px 0 8px;
  border-radius: 10px;
  border: 1px solid rgba(15, 23, 42, 0.055);
  background: var(--v2-surface-2);
  min-width: 0;
  transition: border-color 0.18s ease, box-shadow 0.18s ease, background-color 0.18s ease;
}

.cfg-cmd-bar:hover {
  border-color: color-mix(in srgb, var(--v2-text-3) 38%, transparent);
}

.cfg-cmd-bar:focus-within {
  border-color: color-mix(in srgb, var(--agent-glow, var(--v2-accent)) 65%, transparent);
  background: var(--v2-surface);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--agent-glow, var(--v2-accent)) 13%, transparent);
}

.cfg-cmd-lead {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.cfg-agent-emblem-sm {
  width: 28px;
  height: 28px;
  border-radius: 7px;
  background: var(--v2-surface);
  border: 1px solid var(--v2-surface-3);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
}

.cfg-cmd-label {
  font-size: var(--v2-fs-xs);
  font-weight: var(--v2-fw-semibold);
  color: var(--v2-text-2);
  white-space: nowrap;
}

.cfg-cmd-sep {
  width: 1px;
  height: 16px;
  flex-shrink: 0;
  background: var(--v2-surface-3);
}

.cfg-dir {
  position: relative;
  display: flex;
  align-items: center;
  flex: 1;
  min-width: 0;
}

.cfg-input-lead {
  position: absolute;
  left: 4px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--v2-text-3);
  pointer-events: none;
  z-index: 1;
}

.cfg-cmd-input {
  width: 100%;
  height: 36px;
  padding: 0 34px 0 26px;
  border: none;
  outline: none;
  background: transparent;
  color: var(--v2-text);
  font-size: 13px;
  font-weight: var(--v2-fw-medium);
}

.cfg-cmd-input::placeholder {
  color: var(--v2-text-3);
}

.cfg-dir-reset {
  position: absolute;
  right: 0;
  width: 28px;
  height: 28px;
  border: none;
  border-radius: 7px;
  flex-shrink: 0;
}

/* 右侧全局预设紧凑入口条 */
.cfg-preset-trigger {
  height: 44px;
  padding: 0 12px 0 14px;
  border-radius: 10px;
  border: 1px solid rgba(15, 23, 42, 0.055);
  background: var(--v2-surface-2);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-width: 0;
  cursor: pointer;
  transition: border-color 0.18s ease, background-color 0.18s ease, box-shadow 0.18s ease;
}

.cfg-preset-trigger:hover,
.cfg-preset-trigger:focus-visible {
  outline: none;
  background: var(--v2-surface);
  border-color: color-mix(in srgb, var(--agent-glow, var(--v2-accent)) 48%, rgba(15, 23, 42, 0.08));
  box-shadow: 0 2px 10px -4px color-mix(in srgb, var(--agent-glow, var(--v2-accent)) 22%, rgba(15, 23, 42, 0.08));
}

.cfg-preset-trigger:hover .cfg-action-chevron {
  color: var(--v2-text);
  transform: translateX(2px);
}

.cfg-preset-trigger-title {
  font-size: 13px;
  font-weight: var(--v2-fw-medium);
  color: var(--v2-text);
  white-space: nowrap;
  flex-shrink: 0;
}

.cfg-preset-trigger-tail {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.cfg-preset-file-tag {
  font-size: 12px;
  color: var(--v2-text-2);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

/* 抽屉代码框三色窗口点 */
.cfg-win-dots {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  flex-shrink: 0;
}

.cfg-win-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  opacity: 0.78;
  transition: opacity 0.18s ease;
}

.cfg-win-dot.is-r { background: #ef4444; }
.cfg-win-dot.is-y { background: #f59e0b; }
.cfg-win-dot.is-g { background: #22c55e; }

/* ===== Band 2: 请求超时精密仪表 ===== */
.cfg-timeout-card .cfg-card-head {
  margin-bottom: 12px;
}

.cfg-timeout-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 12px;
}

.cfg-timeout-tile {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 13px 15px 12px;
  border-radius: 11px;
  border: 1px solid rgba(15, 23, 42, 0.05);
  background: var(--v2-surface-2);
  min-width: 0;
  transition: border-color 0.18s ease, box-shadow 0.18s ease, background-color 0.18s ease;
}

.cfg-timeout-tile:hover {
  border-color: color-mix(in srgb, var(--gauge-color, var(--v2-accent)) 36%, rgba(15, 23, 42, 0.08));
}

.cfg-timeout-tile:focus-within {
  border-color: var(--gauge-color, var(--v2-accent));
  background: var(--v2-surface);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--gauge-color, var(--v2-accent)) 13%, transparent);
}

.cfg-timeout-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  cursor: text;
  min-width: 0;
}

.cfg-timeout-label {
  display: inline-flex;
  align-items: center;
  font-size: var(--v2-fs-xs);
  font-weight: var(--v2-fw-medium);
  color: var(--v2-text-2);
  min-width: 0;
}

.cfg-timeout-label-text {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.cfg-timeout-value {
  display: inline-flex;
  align-items: baseline;
  gap: 4px;
  flex-shrink: 0;
}

.cfg-timeout-input {
  width: 68px;
  min-width: 0;
  padding: 0;
  margin: 0;
  border: none;
  outline: none;
  background: transparent;
  color: var(--v2-text);
  font-size: 21px;
  font-weight: var(--v2-fw-bold);
  line-height: 1.1;
  text-align: right;
  -moz-appearance: textfield;
}

.cfg-timeout-input::-webkit-outer-spin-button,
.cfg-timeout-input::-webkit-inner-spin-button {
  -webkit-appearance: none;
  margin: 0;
}

.cfg-timeout-unit {
  flex-shrink: 0;
  font-size: 11px;
  font-weight: var(--v2-fw-medium);
  color: var(--v2-text-3);
}

/* 可拖拽精密刻度滑轨 */
.cfg-gauge-slider {
  -webkit-appearance: none;
  appearance: none;
  width: 100%;
  height: 5px;
  margin: 2px 0 0;
  border-radius: 999px;
  outline: none;
  cursor: pointer;
  background: linear-gradient(
    to right,
    var(--gauge-color, var(--v2-accent)) 0%,
    var(--gauge-color, var(--v2-accent)) var(--pct, 0%),
    color-mix(in srgb, var(--v2-text) 10%, transparent) var(--pct, 0%),
    color-mix(in srgb, var(--v2-text) 10%, transparent) 100%
  );
}

.cfg-gauge-slider::-webkit-slider-thumb {
  -webkit-appearance: none;
  appearance: none;
  width: 13px;
  height: 13px;
  border-radius: 50%;
  background: var(--v2-surface);
  border: 2px solid var(--gauge-color, var(--v2-accent));
  box-shadow: 0 1px 4px rgba(0, 0, 0, 0.28);
  transition: transform 0.14s ease, box-shadow 0.14s ease;
}

.cfg-gauge-slider:hover::-webkit-slider-thumb {
  transform: scale(1.18);
  box-shadow: 0 0 0 4px color-mix(in srgb, var(--gauge-color, var(--v2-accent)) 18%, transparent);
}

.cfg-gauge-slider::-moz-range-thumb {
  width: 13px;
  height: 13px;
  border-radius: 50%;
  background: var(--v2-surface);
  border: 2px solid var(--gauge-color, var(--v2-accent));
  box-shadow: 0 1px 4px rgba(0, 0, 0, 0.28);
  transition: transform 0.14s ease;
}

/* ===== Band 3 Left: 通透基础配置列表（直铺纯白卡片 + 细线分隔） ===== */
.cfg-basic-body {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 0;
}

.cfg-toggle-group {
  border-radius: 0;
  border: none;
  border-bottom: 1px solid var(--v2-surface-2);
  background: transparent;
  overflow: visible;
  display: flex;
  flex-direction: column;
}

.cfg-toggle-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: 44px;
  padding: 6px 10px;
  margin: 0 -10px;
  border-radius: 0;
  cursor: pointer;
  border-bottom: 1px solid var(--v2-surface-2);
  transition: background-color 0.15s ease, border-radius 0.15s ease, border-color 0.15s ease;
}

.cfg-toggle-row:last-child {
  border-bottom: none;
}

.cfg-toggle-row:hover {
  background: var(--v2-surface-2);
  border-radius: 8px;
  border-bottom-color: transparent;
}

/* 网关遥测入口栏 */
.cfg-dock-bar {
  width: calc(100% + 20px);
  margin: 0 -10px;
  min-height: 44px;
  padding: 6px 10px;
  border-radius: 0;
  border: none;
  border-bottom: 1px solid var(--v2-surface-2);
  background: transparent;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  text-align: left;
  cursor: pointer;
  transition: background-color 0.16s ease, border-radius 0.15s ease, border-color 0.15s ease;
}

.cfg-dock-bar:hover {
  background: var(--v2-surface-2);
  border-radius: 8px;
  border-bottom-color: transparent;
}

.cfg-dock-main {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}

.cfg-dock-tail {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.cfg-toggle-t {
  font-size: 13px;
  font-weight: var(--v2-fw-medium);
  color: var(--v2-text);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.cfg-gw-pill {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 3px 10px;
  border-radius: 999px;
  background: var(--v2-surface-2);
  border: 1px solid rgba(15, 23, 42, 0.055);
  font-size: 11px;
  font-weight: var(--v2-fw-medium);
  color: var(--v2-text-2);
}

.cfg-gw-pill.running {
  border-color: color-mix(in srgb, var(--v2-success) 28%, transparent);
}

.cfg-gw-pill.error {
  border-color: color-mix(in srgb, var(--v2-danger) 30%, transparent);
  color: var(--v2-danger);
}

.cfg-status-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex-shrink: 0;
  background: var(--v2-text-3);
}

.cfg-status-dot.running,
.cfg-status-dot.is-on {
  background: var(--v2-success);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--v2-success) 18%, transparent);
}

.cfg-status-dot.running {
  animation: cfg-beacon 2.2s ease-in-out infinite;
}

.cfg-status-dot.error {
  background: var(--v2-danger);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--v2-danger) 18%, transparent);
}

@keyframes cfg-beacon {
  0%, 100% { box-shadow: 0 0 0 2px color-mix(in srgb, var(--v2-success) 24%, transparent); }
  50% { box-shadow: 0 0 0 5px color-mix(in srgb, var(--v2-success) 6%, transparent); }
}

/* 一体化 GitHub 加速模块 */
.cfg-accel-module {
  border-radius: 0;
  border: none;
  background: transparent;
  overflow: visible;
}

.cfg-accel-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: 44px;
  padding: 6px 10px;
  margin: 0 -10px;
  border-radius: 8px;
  cursor: pointer;
  transition: background-color 0.15s ease;
}

.cfg-accel-head:hover {
  background: var(--v2-surface-2);
}

.cfg-accel-body {
  margin-top: 4px;
  padding: 4px 6px 4px 10px;
  border-radius: 9px;
  border: 1px solid rgba(15, 23, 42, 0.06);
  background: var(--v2-surface-2);
  transition: border-color 0.18s ease, box-shadow 0.18s ease, background-color 0.18s ease;
}

.cfg-accel-body:focus-within {
  border-color: var(--v2-accent);
  background: var(--v2-surface);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--v2-accent) 12%, transparent);
}

.cfg-update-prefix-row {
  position: relative;
  display: flex;
  align-items: center;
}

.cfg-accel-input {
  width: 100%;
  height: 30px;
  padding: 0 34px 0 24px;
  border: none;
  outline: none;
  background: transparent;
  color: var(--v2-text);
  font-size: 12px;
  font-weight: var(--v2-fw-medium);
}

.cfg-accel-input::placeholder {
  color: var(--v2-text-3);
}

.cfg-accel-input:disabled {
  opacity: 0.55;
  cursor: not-allowed;
}

/* ===== Band 3 Right Top: 隐私脱敏护盾矩阵 ===== */
.cfg-redaction-card::before {
  content: '';
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  height: 2px;
  background: transparent;
  transition: background 0.3s ease;
  z-index: 2;
}

.cfg-redaction-card.is-active::before {
  background: linear-gradient(90deg, var(--v2-success) 0%, color-mix(in srgb, var(--v2-success) 15%, transparent) 80%);
}

.cfg-redaction-card.is-active {
  border-color: color-mix(in srgb, var(--v2-success) 26%, rgba(0, 0, 0, 0.045));
  background:
    radial-gradient(280px 150px at 100% 0%, color-mix(in srgb, var(--v2-success) 8%, transparent), transparent 72%),
    var(--v2-surface);
}

.cfg-redaction-body {
  flex: 1;
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  gap: 12px;
}

.cfg-redaction-meter {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.cfg-meter-top {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
}

.cfg-meter-fraction {
  display: inline-flex;
  align-items: baseline;
  gap: 4px;
}

.cfg-meter-num {
  font-size: 22px;
  font-weight: var(--v2-fw-bold);
  line-height: 1.05;
  color: var(--v2-text);
}

.cfg-redaction-card.is-active .cfg-meter-num {
  color: var(--v2-success);
}

.cfg-meter-total {
  font-size: var(--v2-fs-xs);
  font-weight: var(--v2-fw-medium);
  color: var(--v2-text-3);
}

.cfg-meter-summary {
  font-size: var(--v2-fs-xs);
  color: var(--v2-text-2);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

/* 硬件传感器式规则矩阵 */
.cfg-rule-matrix {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 6px 8px;
  border-radius: 8px;
  border: 1px solid rgba(15, 23, 42, 0.05);
  background: var(--v2-surface-2);
  cursor: pointer;
}

.cfg-matrix-cell {
  flex: 1 1 0;
  min-width: 3px;
  height: 10px;
  border-radius: 3px;
  background: color-mix(in srgb, var(--v2-text) 9%, transparent);
  transition: background-color 0.22s ease, transform 0.14s ease, box-shadow 0.22s ease;
}

.cfg-matrix-cell.is-on {
  background: color-mix(in srgb, var(--v2-text-3) 56%, transparent);
}

.cfg-redaction-card.is-active .cfg-matrix-cell.is-on {
  background: var(--v2-success);
  box-shadow: 0 0 8px -1px color-mix(in srgb, var(--v2-success) 55%, transparent);
}

.cfg-matrix-cell:hover {
  transform: scaleY(1.32);
}

.cfg-meter-track {
  height: 6px;
  border-radius: 999px;
  background: var(--v2-surface-2);
  overflow: hidden;
}

.cfg-meter-fill {
  height: 100%;
  border-radius: 999px;
  background: var(--v2-text-3);
  transition: width 0.35s cubic-bezier(0.22, 1, 0.36, 1), background-color 0.25s ease;
}

.cfg-redaction-card.is-active .cfg-meter-fill {
  background: var(--v2-success);
}

.cfg-panel-action {
  width: 100%;
  height: 36px;
  padding: 0 14px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  border: 1px solid rgba(15, 23, 42, 0.055);
  border-radius: 9px;
  background: var(--v2-surface-2);
  color: var(--v2-text);
  font-size: 13px;
  font-weight: var(--v2-fw-medium);
  cursor: pointer;
  transition: background-color 0.16s ease, border-color 0.16s ease, box-shadow 0.16s ease, color 0.16s ease;
}

.cfg-panel-action-left {
  display: inline-flex;
  align-items: center;
  min-width: 0;
}

.cfg-panel-action:hover {
  background: var(--v2-surface);
  border-color: rgba(15, 23, 42, 0.12);
  box-shadow: 0 2px 8px -4px rgba(15, 23, 42, 0.1);
}

.cfg-panel-action:hover .cfg-action-chevron {
  color: var(--v2-text);
}

.cfg-action-chevron {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--v2-text-3);
  transition: color 0.15s ease, transform 0.15s ease;
}

.cfg-panel-action:hover .cfg-action-chevron,
.cfg-dock-bar:hover .cfg-action-chevron {
  transform: translateX(2px);
}

/* ===== Band 3 Right Bottom: 备份与同步 ===== */
.cfg-backup-head {
  gap: 10px;
}

.cfg-backup-seg :deep(.v2-seg-btn) {
  min-width: 72px;
  padding: 4px 10px;
  font-size: 12px;
}

.cfg-backup-body {
  display: flex;
  flex-direction: column;
}

.cfg-action-tiles {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}

.cfg-action-tiles.is-triple {
  grid-template-columns: repeat(3, minmax(0, 1fr));
}

.cfg-upload-tile {
  display: flex;
  width: 100%;
}

.cfg-upload-tile :deep(.el-upload) {
  width: 100%;
  display: flex;
}

.cfg-action-tile {
  width: 100%;
  height: 46px;
  padding: 0 10px;
  border: 1px solid rgba(15, 23, 42, 0.055);
  border-radius: 10px;
  background: var(--v2-surface-2);
  display: flex;
  flex-direction: row;
  align-items: center;
  justify-content: center;
  gap: 7px;
  color: var(--v2-text);
  cursor: pointer;
  min-width: 0;
  transition: border-color 0.18s ease, background-color 0.18s ease, box-shadow 0.18s ease;
}

.cfg-action-tile:hover:not(.off):not(:disabled) {
  border-color: color-mix(in srgb, var(--v2-chart-purple) 48%, var(--v2-surface-3));
  background:
    radial-gradient(120px 80px at 50% 0%, color-mix(in srgb, var(--v2-chart-purple) 10%, transparent), transparent 72%),
    var(--v2-surface);
  box-shadow: 0 6px 16px -12px color-mix(in srgb, var(--v2-chart-purple) 40%, transparent);
}

.cfg-action-tile.off,
.cfg-action-tile:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.cfg-tile-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  color: var(--v2-text-2);
  transition: color 0.18s ease, transform 0.18s ease;
}

.cfg-action-tile:hover:not(.off):not(:disabled) .cfg-tile-icon {
  color: var(--v2-chart-purple);
}

.cfg-action-tile.is-up:hover:not(.off):not(:disabled) .cfg-tile-icon {
  transform: translateY(-2px);
}

.cfg-action-tile.is-down:hover:not(.off):not(:disabled) .cfg-tile-icon {
  transform: translateY(2px);
}

.cfg-tile-label {
  font-size: 13px;
  font-weight: var(--v2-fw-medium);
  color: var(--v2-text);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

/* ===== 抽屉样式 ===== */
.cfg-drawer-card {
  padding: 18px;
  border-radius: 11px;
  border: 1px solid rgba(15, 23, 42, 0.055);
  background: var(--v2-surface-2);
}

.v2-input-wrapper {
  position: relative;
  display: flex;
  align-items: center;
}

.v2-input-wrapper .cfg-input-lead {
  left: 11px;
}

.cfg-drawer-input {
  height: 36px !important;
  background: var(--v2-surface);
  border-color: var(--v2-surface-3);
  transition: border-color 0.16s ease, box-shadow 0.16s ease;
}

.cfg-drawer-input:hover {
  border-color: color-mix(in srgb, var(--v2-text-3) 45%, transparent);
}

.cfg-drawer-input:focus {
  border-color: var(--v2-accent);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--v2-accent) 12%, transparent);
}

.v2-input-wrapper.has-lead .cfg-drawer-input {
  padding-left: 34px !important;
}

.v2-input-wrapper.has-tail .cfg-drawer-input {
  padding-right: 36px !important;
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

/* WebDAV 列表抽屉 */
.webdav-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 14px;
}

.webdav-table-card {
  flex: 1;
  min-height: 140px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  border: 1px solid var(--v2-surface-3);
  border-radius: 10px;
}

.webdav-table-scroll {
  flex: 1;
  overflow: auto;
}

.webdav-table-scroll .v2-table {
  table-layout: fixed;
}

.webdav-table-scroll thead th {
  position: sticky;
  top: 0;
  z-index: 1;
}

.webdav-table-scroll .v2-table th,
.webdav-table-scroll .v2-table td {
  padding: 11px 14px;
  text-align: center;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.webdav-table-scroll .v2-table .webdav-col-name {
  text-align: left;
}

.webdav-table-scroll .v2-table .webdav-col-time {
  width: 172px;
}

.webdav-table-scroll .v2-table .webdav-col-size {
  width: 96px;
}

.webdav-table-scroll .v2-table .webdav-col-act {
  width: 140px;
}

.webdav-file-cell {
  display: flex;
  align-items: center;
  justify-content: flex-start;
  gap: 8px;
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
  gap: 6px;
}

.webdav-act-btn {
  appearance: none;
  border: none;
  border-radius: 6px;
  padding: 4px 10px;
  background: transparent;
  color: var(--v2-accent);
  font-size: 12px;
  font-weight: var(--v2-fw-medium);
  cursor: pointer;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.webdav-act-btn:hover {
  background: var(--v2-selected-bg);
}

.webdav-act-btn.danger {
  color: var(--v2-danger);
}

.webdav-act-btn.danger:hover {
  background: var(--v2-danger-bg);
}

.webdav-empty {
  padding: 42px 16px;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  text-align: center;
  font-size: var(--v2-fs-sm);
  color: var(--v2-text-3);
}

/* 全局预设编辑抽屉 */
.preset-drawer-body {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  gap: 14px;
}

.preset-editor-field {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-height: 0;
  margin-bottom: 0;
}

.preset-file-editor {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-height: 0;
  border: 1px solid var(--v2-surface-3);
  border-radius: 11px;
  transition: border-color 0.18s ease, box-shadow 0.18s ease;
}

.preset-file-editor:focus-within {
  border-color: color-mix(in srgb, var(--v2-accent) 55%, var(--v2-surface-3));
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--v2-accent) 10%, transparent);
}

.preset-file-editor:hover .cfg-win-dot,
.preset-file-editor:focus-within .cfg-win-dot { opacity: 1; }

.preset-file-header {
  background: var(--v2-surface-2);
}

html.dark .preset-file-header {
  background: rgba(255, 255, 255, 0.028);
  border-bottom-color: rgba(255, 255, 255, 0.07);
}

html.dark .cfg-drawer-input {
  border-color: rgba(255, 255, 255, 0.08);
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
  min-height: 320px;
}

.preset-err-banner {
  margin-top: 8px;
  padding: 8px 12px;
  border-radius: 8px;
  background: var(--v2-danger-bg);
  color: var(--v2-danger);
  font-size: var(--v2-fs-xs);
  line-height: 1.5;
  display: flex;
  align-items: flex-start;
  gap: 8px;
}

.preset-err-banner svg {
  flex-shrink: 0;
  margin-top: 2px;
}

.cfg-writemode-bar {
  flex-shrink: 0;
  padding: 10px 14px;
  border-radius: 10px;
  border: 1px solid rgba(15, 23, 42, 0.055);
  background: var(--v2-surface-2);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.cfg-writemode-title {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  font-size: 13px;
  font-weight: var(--v2-fw-medium);
  color: var(--v2-text-2);
}

.cfg-writemode-seg :deep(.v2-seg-btn) {
  min-width: 82px;
  padding: 4px 12px;
  font-size: 12px;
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

.spin-once {
  animation: spin-once 0.6s cubic-bezier(0.4, 0, 0.2, 1);
}

@keyframes spin-once {
  from { transform: rotate(0deg); }
  to { transform: rotate(360deg); }
}

/* ===== 暗色模式立体材质调校 ===== */
html.dark .cfg-card {
  border-color: rgba(255, 255, 255, 0.075);
  background: linear-gradient(
    180deg,
    color-mix(in srgb, var(--v2-surface) 92%, #ffffff 3%) 0%,
    var(--v2-surface) 100%
  );
  box-shadow:
    inset 0 1px 0 rgba(255, 255, 255, 0.065),
    0 12px 30px -20px rgba(0, 0, 0, 0.72);
}

html.dark .cfg-hero {
  background:
    radial-gradient(
      540px 230px at 10% -25%,
      color-mix(in srgb, var(--agent-glow, var(--v2-accent)) 15%, transparent),
      transparent 70%
    ),
    linear-gradient(
      180deg,
      color-mix(in srgb, var(--v2-surface) 92%, #ffffff 3%) 0%,
      var(--v2-surface) 100%
    );
}

html.dark .cfg-redaction-card.is-active {
  border-color: color-mix(in srgb, var(--v2-success) 34%, rgba(255, 255, 255, 0.08));
  background:
    radial-gradient(300px 160px at 100% 0%, color-mix(in srgb, var(--v2-success) 15%, transparent), transparent 72%),
    linear-gradient(180deg, color-mix(in srgb, var(--v2-surface) 92%, #ffffff 3%) 0%, var(--v2-surface) 100%);
}

html.dark .cfg-card::after {
  background: radial-gradient(
    360px circle at var(--spot-x, 50%) var(--spot-y, 50%),
    rgba(255, 255, 255, 0.045),
    transparent 65%
  );
}

html.dark .cfg-hero::after {
  background: radial-gradient(
    400px circle at var(--spot-x, 50%) var(--spot-y, 50%),
    color-mix(in srgb, var(--agent-glow, var(--v2-accent)) 10%, transparent),
    transparent 65%
  );
}

html.dark .cfg-hero-divider,
html.dark .cfg-cmd-sep {
  background: rgba(255, 255, 255, 0.11);
}

html.dark .cfg-cmd-bar,
html.dark .cfg-preset-trigger,
html.dark .cfg-timeout-tile,
html.dark .cfg-accel-body,
html.dark .cfg-rule-matrix,
html.dark .cfg-panel-action,
html.dark .cfg-action-tile,
html.dark .cfg-drawer-card,
html.dark .cfg-writemode-bar {
  background: var(--v2-bg-base);
  border-color: rgba(255, 255, 255, 0.075);
}

html.dark .cfg-agent-emblem-sm,
html.dark .cfg-gw-pill,
html.dark .preset-file-editor {
  border-color: rgba(255, 255, 255, 0.075);
}

html.dark .cfg-preset-trigger:hover,
html.dark .cfg-preset-trigger:focus-visible,
html.dark .cfg-panel-action:hover {
  background: var(--v2-surface-2);
  border-color: rgba(255, 255, 255, 0.14);
}

html.dark .cfg-toggle-group,
html.dark .cfg-toggle-row,
html.dark .cfg-dock-bar {
  border-bottom-color: rgba(255, 255, 255, 0.06);
}

/* ===== 响应式布局 ===== */
@media (max-width: 960px) {
  .cfg-bottom-grid {
    grid-template-columns: 1fr;
  }
}

@media (max-width: 820px) {
  .cfg-hero-body.has-preset {
    grid-template-columns: 1fr;
  }
}

@media (max-width: 760px) {
  .cfg-timeout-grid {
    grid-template-columns: 1fr;
  }
}

@media (max-width: 680px) {
  .cfg-hero-head {
    flex-wrap: wrap;
    gap: 12px;
  }
  .cfg-hero-divider {
    display: none;
  }
  .cfg-tabs {
    width: 100%;
    flex-basis: 100%;
  }
  .cfg-cmd-bar {
    height: auto;
    padding: 8px 10px;
    flex-wrap: wrap;
    gap: 8px;
  }
  .cfg-cmd-sep {
    display: none;
  }
  .cfg-backup-head,
  .cfg-writemode-bar {
    flex-wrap: wrap;
  }
}

@media (prefers-reduced-motion: reduce) {
  .cfg-bento *,
  .cfg-bento *::before,
  .cfg-bento *::after {
    transition-duration: 0.01ms !important;
    animation-duration: 0.01ms !important;
  }
}
</style>
