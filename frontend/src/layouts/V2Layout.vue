<template>
  <div class="v2-shell">
    <AppTitleBar />
    <header class="v2-topbar">
      <div class="v2-topbar-inner">
        <div class="v2-brand" @click="go('/')">
          <span class="v2-logo-mark" aria-hidden="true">
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2L2 7l10 5 10-5-10-5z"/><path d="M2 17l10 5 10-5"/><path d="M2 12l10 5 10-5"/></svg>
          </span>
          <span class="v2-logo-text">CCG <span>Gateway</span></span>
          <el-tooltip :content="gatewayStatusText" placement="bottom" effect="light" :show-after="150">
            <button
              class="v2-gateway-status"
              :class="[gatewayStatusTone, { 'needs-attention': !gatewayDialogSeen }]"
              type="button"
              :aria-label="gatewayStatusText"
              @click.stop="openGatewayDialog"
            >
              <span class="v2-gateway-dot"></span>
              <span v-if="gatewayEndpointText" class="v2-gateway-addr mono">{{ gatewayEndpointText }}</span>
            </button>
          </el-tooltip>
        </div>

        <nav ref="navEl" class="v2-nav" :class="{ 'has-slider': navSlider.ready }" :style="navSliderStyle">
          <span class="v2-nav-slider" aria-hidden="true"></span>
          <button
            v-for="it in visibleNav"
            :key="it.path"
            :ref="(el) => setNavItemRef(it.path, el)"
            class="v2-nav-item"
            :class="{ active: isActive(it.path) }"
            @click="go(it.path)"
          >{{ it.label }}</button>

          <el-dropdown v-if="overflowNav.length" trigger="click" placement="bottom-end" popper-class="v2-more-pop">
            <button :ref="(el) => setNavItemRef(MORE_NAV_KEY, el)" class="v2-nav-item v2-nav-more" :class="{ active: overflowActive }">
              {{ t('layout.more') }}
              <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="6 9 12 15 18 9"/></svg>
            </button>
            <template #dropdown>
              <el-dropdown-menu>
                <el-dropdown-item
                  v-for="it in overflowNav"
                  :key="it.path"
                  :class="{ active: isActive(it.path) }"
                  @click="go(it.path)"
                >{{ it.label }}</el-dropdown-item>
              </el-dropdown-menu>
            </template>
          </el-dropdown>
        </nav>

        <div class="v2-topbar-right">
          <div class="v2-util">
            <el-tooltip :content="themeStore.theme === 'light' ? t('layout.theme.toDark') : t('layout.theme.toLight')" placement="bottom" effect="light" :show-after="250">
              <button class="v2-icon-btn" @click="themeStore.toggleTheme()">
                <svg v-if="themeStore.theme === 'light'" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"/></svg>
                <svg v-else width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="5"/><line x1="12" y1="1" x2="12" y2="3"/><line x1="12" y1="21" x2="12" y2="23"/><line x1="4.22" y1="4.22" x2="5.64" y2="5.64"/><line x1="18.36" y1="18.36" x2="19.78" y2="19.78"/><line x1="1" y1="12" x2="3" y2="12"/><line x1="21" y1="12" x2="23" y2="12"/><line x1="4.22" y1="19.78" x2="5.64" y2="18.36"/><line x1="18.36" y1="5.64" x2="19.78" y2="4.22"/></svg>
              </button>
            </el-tooltip>
            <el-tooltip :content="t('layout.language.tooltip')" placement="bottom" effect="light" :show-after="250">
              <el-dropdown trigger="click" placement="bottom-end" popper-class="v2-more-pop" @command="handleLanguageCommand">
                <button class="v2-icon-btn">
                  <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="2" y1="12" x2="22" y2="12"/><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/></svg>
                </button>
                <template #dropdown>
                  <el-dropdown-menu>
                    <el-dropdown-item command="auto" :class="{ active: localeStore.language === 'auto' }">{{ t('layout.language.auto') }}</el-dropdown-item>
                    <el-dropdown-item command="zh-CN" :class="{ active: localeStore.language === 'zh-CN' }">{{ t('layout.language.zhCN') }}</el-dropdown-item>
                    <el-dropdown-item command="en" :class="{ active: localeStore.language === 'en' }">{{ t('layout.language.en') }}</el-dropdown-item>
                  </el-dropdown-menu>
                </template>
              </el-dropdown>
            </el-tooltip>
            <el-tooltip :content="t('layout.devtools')" placement="bottom" effect="light" :show-after="250">
              <button class="v2-icon-btn" @click="toggleDevtools">
                <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="16 18 22 12 16 6"/><polyline points="8 6 2 12 8 18"/></svg>
              </button>
            </el-tooltip>
            <el-tooltip :content="t('layout.github')" placement="bottom" effect="light" :show-after="250">
              <button class="v2-icon-btn" @click="openGithubRepo">
                <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 19c-5 1.5-5-2.5-7-3m14 6v-3.87a3.37 3.37 0 0 0-.94-2.61c3.14-.35 6.44-1.54 6.44-7A5.44 5.44 0 0 0 20 4.77 5.07 5.07 0 0 0 19.91 1S18.73.65 16 2.48a13.38 13.38 0 0 0-7 0C6.27.65 5.09 1 5.09 1A5.07 5.07 0 0 0 5 4.77a5.44 5.44 0 0 0-1.5 3.78c0 5.42 3.3 6.61 6.44 7A3.37 3.37 0 0 0 9 18.13V22"/></svg>
              </button>
            </el-tooltip>
            <el-tooltip :content="t('layout.checkUpdate')" placement="bottom" effect="light" :show-after="250">
              <button class="v2-version mono" :class="{ 'has-update': updaterStore.hasUpdate }" @click="handleCheckUpdate">
                <svg v-if="checkingUpdate" class="spin" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="margin-right: 4px; display: inline-block; vertical-align: middle;"><path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/></svg>
                v{{ appVersion }}
                <span v-if="updaterStore.phase === 'downloading' && updaterStore.progress !== null" class="v2-version-progress">{{ updaterStore.progress }}%</span>
                <span v-if="updaterStore.hasUpdate" class="v2-version-dot" aria-hidden="true"></span>
              </button>
            </el-tooltip>
          </div>
        </div>
      </div>
    </header>

    <main class="v2-main">
      <div class="v2-container">
        <router-view />
      </div>
    </main>

    <V2Drawer
      v-model="gatewayDialogVisible"
      :title="t('layout.gateway.drawerTitle')"
      width="560px"
      :closable="!gatewayEndpointSaving"
    >
      <div class="gateway-listen-status" :class="gatewayStatusTone">
        <el-icon class="gateway-listen-status-icon">
          <CircleCheckFilled v-if="gatewayIsRunning" />
          <CircleCloseFilled v-else-if="gatewayIsError" />
          <Loading v-else />
        </el-icon>
        <div class="gateway-listen-status-copy">
          <div class="gateway-listen-status-title">{{ gatewayListenStatusTitle }}</div>
          <div class="gateway-listen-status-detail">{{ gatewayListenStatusDetail }}</div>
        </div>
      </div>

      <div class="gateway-settings-section">
        <div class="gateway-endpoint-grid">
          <div class="v2-field">
            <label class="v2-label">{{ t('layout.gateway.hostLabel') }}</label>
            <el-tooltip
              :content="t('layout.gateway.envOverrideHost')"
              placement="top"
              effect="light"
              :show-after="250"
              :disabled="!hostEnvOverride"
            >
              <span class="gateway-control-shell">
                <el-autocomplete
                  v-model="gatewayEndpointForm.gateway_host"
                  :fetch-suggestions="gatewayHostSuggestions"
                  :debounce="0"
                  fit-input-width
                  class="gateway-host-autocomplete mono"
                  popper-class="gateway-host-popper v2-scope"
                  :disabled="hostEnvOverride || dataDirChanging"
                  :placeholder="t('layout.gateway.hostPlaceholder')"
                >
                  <template #default="{ item }">
                    <div class="gateway-host-option">
                      <span class="mono">{{ item.value }}</span>
                      <span class="gateway-host-option-label">{{ item.label }}</span>
                    </div>
                  </template>
                </el-autocomplete>
              </span>
            </el-tooltip>
          </div>
          <div class="v2-field">
            <label class="v2-label">{{ t('layout.gateway.portLabel') }}</label>
            <el-tooltip
              :content="t('layout.gateway.envOverridePort')"
              placement="top"
              effect="light"
              :show-after="250"
              :disabled="!portEnvOverride"
            >
              <span class="gateway-control-shell">
                <input
                  v-model.number="gatewayEndpointForm.gateway_port"
                  type="number"
                  min="1"
                  max="65535"
                  step="1"
                  class="v2-input mono"
                  :disabled="portEnvOverride || dataDirChanging"
                  placeholder="7788"
                >
              </span>
            </el-tooltip>
          </div>
        </div>
        <div v-if="exposesGateway" class="gateway-endpoint-warning">
          <el-icon><WarningFilled /></el-icon>
          <span>{{ t('layout.gateway.exposeWarning') }}</span>
        </div>
      </div>

      <div class="gateway-settings-section">
        <div class="v2-field gateway-body-limit-field">
          <label class="v2-label">{{ t('layout.gateway.maxRequestBodyLabel') }}</label>
          <div class="gateway-unit-row">
            <input
              v-model.number="gatewayEndpointForm.max_request_body_mb"
              type="number"
              min="1"
              max="512"
              step="1"
              class="v2-input mono"
              :disabled="dataDirChanging"
              placeholder="64"
            >
            <span class="gateway-unit-suffix mono">MiB</span>
          </div>
        </div>
      </div>

      <div class="gateway-settings-section">
        <div class="v2-field">
          <label class="v2-label">{{ t('layout.gateway.dataDirLabel') }}</label>
          <el-tooltip
            :content="t('layout.gateway.envOverrideDataDir')"
            placement="top"
            effect="light"
            :show-after="250"
            :disabled="!dataDirEnvOverride"
          >
            <div class="gateway-path-row">
              <input
                v-model="gatewayEndpointForm.data_dir"
                class="v2-input mono"
                :disabled="dataDirEnvOverride"
                :placeholder="t('layout.gateway.dataDirPlaceholder')"
              >
              <el-tooltip :content="t('layout.gateway.resetDefault')" placement="top" effect="light" :show-after="250" :disabled="dataDirEnvOverride">
                <button
                  type="button"
                  class="v2-row-act gateway-path-reset"
                  :disabled="dataDirEnvOverride || gatewayEndpointSaving"
                  @click="resetGatewayDataDir"
                >
                  <svg :class="{ spinning: gatewayDataDirResetting }" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/></svg>
                </button>
              </el-tooltip>
            </div>
          </el-tooltip>
          <div v-if="!dataDirEnvOverride && dataDirChanging" class="v2-hint">{{ t('layout.gateway.dataDirHintChanging') }}</div>
          <div v-else-if="!dataDirEnvOverride" class="v2-hint">{{ t('layout.gateway.dataDirHint') }}</div>
        </div>

        <div class="gateway-toggle-row">
          <span class="gateway-toggle-copy">
            <span class="gateway-toggle-title">{{ t('layout.gateway.fileLog') }}</span>
            <span class="gateway-toggle-desc">{{ t('layout.gateway.fileLogDesc') }}</span>
          </span>
          <el-tooltip
            :content="t('layout.gateway.envOverrideLogFile')"
            placement="top"
            effect="light"
            :show-after="250"
            :disabled="!logFileEnvOverride"
          >
            <span class="gateway-switch-control">
              <el-switch v-model="gatewayEndpointForm.log_file" :disabled="logFileEnvOverride" />
            </span>
          </el-tooltip>
        </div>
        <div class="v2-field gateway-log-level-field">
          <label class="v2-label">{{ t('layout.gateway.logLevelLabel') }}</label>
          <el-tooltip
            :content="t('layout.gateway.envOverrideLogLevel')"
            placement="top"
            effect="light"
            :show-after="250"
            :disabled="!logLevelEnvOverride"
          >
            <span class="gateway-control-shell">
              <input
                v-model="gatewayEndpointForm.log_level"
                class="v2-input mono"
                :disabled="logLevelEnvOverride"
                placeholder="info"
              >
            </span>
          </el-tooltip>
        </div>
      </div>

      <template #footer>
        <button class="v2-btn v2-btn-sm v2-btn-ghost" :disabled="gatewayEndpointSaving" @click="gatewayDialogVisible = false">{{ t('common.cancel') }}</button>
        <button
          class="v2-btn v2-btn-sm v2-btn-primary"
          :disabled="gatewayEndpointSaving || !canSaveGatewayEndpoint"
          @click="saveGatewayEndpoint"
        >{{ gatewayEndpointSaving ? t('layout.gateway.processing') : gatewayEndpointActionText }}</button>
      </template>
    </V2Drawer>

    <AppUpdateDialog />
  </div>
</template>

<script setup lang="ts">
import { getVersion } from '@tauri-apps/api/app'
import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-shell'
import { useResizeObserver, useWindowSize } from '@vueuse/core'
import { translate } from '@/locales'
import { useI18n } from 'vue-i18n'
import { useThemeStore } from '@/stores/theme'
import { useSettingsStore } from '@/stores/settings'
import { useAgentStore } from '@/stores/agents'
import { useLocaleStore } from '@/stores/locale'
import { useUpdaterStore } from '@/stores/updater'
import { useUiStore } from '@/stores/ui'
import { settingsApi } from '@/api/settings'
import { confirm } from '@/utils/confirm'
import { notify } from '@/utils/notification'
import { getErrorMessage } from '@/utils/error'
import AppTitleBar from '@/components/AppTitleBar.vue'
import AppUpdateDialog from '@/components/AppUpdateDialog.vue'
import V2Drawer from '@/components/V2Drawer.vue'
import { CircleCheckFilled, CircleCloseFilled, Loading, WarningFilled } from '@element-plus/icons-vue'
import type { ComponentPublicInstance } from 'vue'

const route = useRoute()
const router = useRouter()
const themeStore = useThemeStore()
const settingsStore = useSettingsStore()
const agentStore = useAgentStore()
const localeStore = useLocaleStore()
const updaterStore = useUpdaterStore()
const uiStore = useUiStore()
const { t } = useI18n()

function handleLanguageCommand(command: string | number | object) {
  localeStore.setLanguage(command as 'auto' | 'zh-CN' | 'en')
}

const nav = computed(() => [
  { label: t('layout.nav.dashboard'), path: '/' },
  { label: t('layout.nav.providers'), path: '/providers' },
  { label: t('layout.nav.config'), path: '/config' },
  { label: t('layout.nav.logs'), path: '/logs' },
  { label: t('layout.nav.mcp'), path: '/mcp' },
  { label: t('layout.nav.skills'), path: '/skills' },
  { label: t('layout.nav.prompts'), path: '/prompts' },
  { label: t('layout.nav.sessions'), path: '/sessions' },
  { label: t('layout.nav.scheduledTasks'), path: '/scheduled-tasks' }
])
const MORE_NAV_KEY = '__more'

const { width } = useWindowSize()
const maxVisible = computed(() => {
  const w = width.value
  if (w >= 1180) return nav.value.length
  if (w >= 1040) return 8
  if (w >= 900) return 6
  if (w >= 780) return 4
  return 3
})
const visibleNav = computed(() => nav.value.slice(0, maxVisible.value))
const overflowNav = computed(() => nav.value.slice(maxVisible.value))
const overflowActive = computed(() => overflowNav.value.some(it => isActive(it.path)))
const activeNavKey = computed(() => visibleNav.value.find(it => isActive(it.path))?.path || (overflowActive.value ? MORE_NAV_KEY : ''))
const navEl = ref<HTMLElement | null>(null)
const navItemEls = new Map<string, HTMLElement>()
const navSlider = reactive({ x: 0, width: 0, ready: false })
const navSliderStyle = computed(() => ({
  '--v2-nav-slider-x': `${navSlider.x}px`,
  '--v2-nav-slider-w': `${navSlider.width}px`
}))

function setNavItemRef(path: string, el: Element | ComponentPublicInstance | null) {
  if (el instanceof HTMLElement) {
    navItemEls.set(path, el)
    return
  }
  if (el && '$el' in el && el.$el instanceof HTMLElement) {
    navItemEls.set(path, el.$el)
    return
  }
  navItemEls.delete(path)
}

function updateNavSlider() {
  const navNode = navEl.value
  const activeNode = activeNavKey.value ? navItemEls.get(activeNavKey.value) : null
  if (!navNode || !activeNode) {
    navSlider.ready = false
    return
  }
  const navRect = navNode.getBoundingClientRect()
  const activeRect = activeNode.getBoundingClientRect()
  navSlider.x = activeRect.left - navRect.left
  navSlider.width = activeRect.width
  navSlider.ready = true
}

function scheduleNavSliderUpdate() {
  nextTick(() => requestAnimationFrame(updateNavSlider))
}

useResizeObserver(navEl, updateNavSlider)

watch(
  () => [route.path, width.value, visibleNav.value.map(it => it.label).join('|'), overflowNav.value.length],
  scheduleNavSliderUpdate
)

function isActive(path: string) {
  return path === '/' ? route.path === '/' : route.path.startsWith(path)
}
function go(path: string) {
  if (route.path !== path) router.push(path)
}

const appVersion = ref('0.0.0')
const checkingUpdate = computed(() => updaterStore.phase === 'checking')
const gatewayDialogVisible = ref(false)
const GATEWAY_DIALOG_SEEN_KEY = 'ccg-gateway-endpoint-dialog-seen'

function readGatewayDialogSeen() {
  try {
    return localStorage.getItem(GATEWAY_DIALOG_SEEN_KEY) === '1'
  } catch {
    return true
  }
}

const DEFAULT_MAX_REQUEST_BODY_MB = 64
const MIN_MAX_REQUEST_BODY_MB = 1
const MAX_MAX_REQUEST_BODY_MB = 512

const gatewayDialogSeen = ref(readGatewayDialogSeen())
const gatewayEndpointForm = ref({
  gateway_host: '127.0.0.1',
  gateway_port: 7788,
  max_request_body_mb: DEFAULT_MAX_REQUEST_BODY_MB,
  data_dir: '',
  log_file: false,
  log_level: 'info',
})
const gatewayHostSuggestions = computed(() => [
  { value: '127.0.0.1', label: t('layout.gateway.hostSuggestionLocal') },
  { value: '0.0.0.0', label: t('layout.gateway.hostSuggestionLan') },
])
const gatewayEndpointSaving = ref(false)
const gatewayDataDirResetting = ref(false)
const gatewayStatus = computed(() => settingsStore.gatewayStatus)
const gatewayStatusTone = computed(() => settingsStore.gatewayStatus?.status ?? 'starting')
const gatewayIsRunning = computed(() => gatewayStatus.value?.status === 'running')
const gatewayIsError = computed(() => gatewayStatus.value?.status === 'error')
function formatGatewayEndpoint(host: string, port: number) {
  const normalizedHost = host.includes(':') && !host.startsWith('[') ? `[${host}]` : host
  return `${normalizedHost}:${port}`
}
const gatewayEndpointText = computed(() => {
  const status = gatewayStatus.value
  if (!status || !status.host || !status.port) return ''
  return formatGatewayEndpoint(status.host, status.port)
})
const gatewayListenStatusTitle = computed(() => {
  if (gatewayIsRunning.value) return t('layout.gateway.listenOk')
  if (gatewayIsError.value) return t('layout.gateway.listenFailed')
  return t('layout.gateway.listenStarting')
})
const gatewayErrorDetail = computed(() => {
  const status = gatewayStatus.value
  if (!status || status.status !== 'error') return ''
  const detail = status.error_message || ''
  if (status.error_code === 'bind_failed') {
    return t('layout.gateway.bindFailed', { endpoint: formatGatewayEndpoint(status.host, status.port), detail })
  }
  if (status.error_code === 'serve_stopped') {
    return t('layout.gateway.serveStopped', { detail })
  }
  return detail || t('layout.gateway.startFailed')
})
const gatewayListenStatusDetail = computed(() => {
  const status = gatewayStatus.value
  if (!status) return t('layout.gateway.statusLoading')
  if (status.status === 'error') {
    return gatewayErrorDetail.value || t('layout.gateway.bindFailed', { endpoint: formatGatewayEndpoint(status.host, status.port), detail: '' })
  }
  const endpoint = formatGatewayEndpoint(status.host, status.port)
  return status.status === 'running'
    ? t('layout.gateway.listened', { endpoint })
    : t('layout.gateway.listening', { endpoint })
})
const gatewayStatusText = computed(() => {
  const status = settingsStore.gatewayStatus
  const action = gatewayDialogSeen.value ? t('layout.gateway.actionEdit') : t('layout.gateway.actionView')
  if (!status || status.status === 'starting') return t('layout.gateway.startingWithAction', { action })
  if (status.status === 'running') {
    const host = status.host.includes(':') && !status.host.startsWith('[') ? `[${status.host}]` : status.host
    return t('layout.gateway.runningWithAction', { host: `${host}:${status.port}`, action })
  }
  return t('layout.gateway.failedWithAction', {
    message: gatewayErrorDetail.value || t('layout.gateway.startFailed'),
    action
  })
})
const hostEnvOverride = computed(() => gatewayStatus.value?.host_env_override === true)
const portEnvOverride = computed(() => gatewayStatus.value?.port_env_override === true)
const dataDirEnvOverride = computed(() => gatewayStatus.value?.data_dir_env_override === true)
const logFileEnvOverride = computed(() => gatewayStatus.value?.log_file_env_override === true)
const logLevelEnvOverride = computed(() => gatewayStatus.value?.log_level_env_override === true)
const dataDirChanging = computed(() => (
  !!gatewayStatus.value
  && !dataDirEnvOverride.value
  && gatewayEndpointForm.value.data_dir.trim() !== gatewayStatus.value.data_dir
))
const gatewayListenerDirty = computed(() => {
  const saved = settingsStore.settings?.gateway
  const savedHost = saved?.gateway_host ?? gatewayStatus.value?.host
  const savedPort = saved?.gateway_port ?? gatewayStatus.value?.port
  return savedHost !== undefined && savedPort !== undefined && (
    (!hostEnvOverride.value && gatewayEndpointForm.value.gateway_host.trim() !== savedHost)
    || (!portEnvOverride.value && Number(gatewayEndpointForm.value.gateway_port) !== savedPort)
  )
})
const bootstrapDirty = computed(() => {
  const status = gatewayStatus.value
  return !!status && (
    (!dataDirEnvOverride.value && gatewayEndpointForm.value.data_dir.trim() !== status.data_dir)
    || (!logFileEnvOverride.value && gatewayEndpointForm.value.log_file !== status.log_file)
    || (!logLevelEnvOverride.value && gatewayEndpointForm.value.log_level.trim() !== status.log_level)
  )
})
const gatewayBodyLimitDirty = computed(() => {
  if (dataDirChanging.value) return false
  const saved = settingsStore.settings?.gateway.max_request_body_mb ?? DEFAULT_MAX_REQUEST_BODY_MB
  return Number(gatewayEndpointForm.value.max_request_body_mb) !== saved
})
const gatewayRestartRequired = computed(() => (
  gatewayListenerDirty.value || bootstrapDirty.value
))
const gatewayEndpointDirty = computed(() => (
  gatewayRestartRequired.value || gatewayBodyLimitDirty.value
))
const canSaveGatewayEndpoint = computed(() => gatewayEndpointDirty.value || gatewayStatus.value?.status === 'error')
const gatewayEndpointActionText = computed(() => {
  if (!gatewayEndpointDirty.value) {
    return gatewayStatus.value?.status === 'error' ? t('layout.gateway.actionClose') : t('layout.gateway.actionNoChange')
  }
  return gatewayRestartRequired.value ? t('layout.gateway.actionSaveClose') : t('common.save')
})
const exposesGateway = computed(() => {
  const host = (hostEnvOverride.value
    ? gatewayStatus.value?.host
    : gatewayEndpointForm.value.gateway_host)?.trim().toLowerCase()
  return !!host && host !== 'localhost' && host !== '::1' && !/^127(?:\.\d{1,3}){3}$/.test(host)
})
let gatewayStatusTimer: ReturnType<typeof setInterval> | null = null
let gatewayErrorAutoOpened = false

function markGatewayDialogSeen() {
  if (gatewayDialogSeen.value) return
  gatewayDialogSeen.value = true
  try {
    localStorage.setItem(GATEWAY_DIALOG_SEEN_KEY, '1')
  } catch {
    // Keep the in-memory state when localStorage is unavailable.
  }
}

async function openGatewayDialog() {
  try {
    const [status] = await Promise.all([
      gatewayStatus.value ? Promise.resolve(gatewayStatus.value) : settingsStore.fetchGatewayStatus(),
      settingsStore.settings ? Promise.resolve() : settingsStore.fetchSettings(),
    ])
    if (!status) return
    gatewayEndpointForm.value = {
      gateway_host: status.host,
      gateway_port: status.port,
      max_request_body_mb: settingsStore.settings?.gateway.max_request_body_mb ?? DEFAULT_MAX_REQUEST_BODY_MB,
      data_dir: status.data_dir,
      log_file: status.log_file,
      log_level: status.log_level,
    }
    gatewayDialogVisible.value = true
    markGatewayDialogSeen()
    void settingsStore.fetchGatewayStatus().catch(() => undefined)
  } catch (error) {
    notify(getErrorMessage(error, t('layout.gateway.notify.loadFailed')), 'error')
  }
}

watch(() => uiStore.gatewaySettingsRequested, (requested) => {
  if (!requested) return
  uiStore.consumeGatewaySettingsRequest()
  void openGatewayDialog()
})

function resetGatewayDataDir() {
  if (gatewayDataDirResetting.value) return
  const defaultDataDir = gatewayStatus.value?.default_data_dir
  if (defaultDataDir) gatewayEndpointForm.value.data_dir = defaultDataDir
  gatewayDataDirResetting.value = true
  setTimeout(() => {
    gatewayDataDirResetting.value = false
  }, 600)
}

async function closeGatewayApp(message: string) {
  gatewayEndpointSaving.value = true
  try {
    await settingsApi.closeApp()
    notify(message)
  } catch (error) {
    gatewayEndpointSaving.value = false
    notify(getErrorMessage(error, t('layout.gateway.notify.closeFailed')), 'error')
  }
}

async function saveGatewayEndpoint() {
  if (!gatewayEndpointDirty.value) {
    if (gatewayStatus.value?.status !== 'error') return
    await closeGatewayApp(t('layout.gateway.notify.appWillClose'))
    return
  }

  const host = gatewayEndpointForm.value.gateway_host.trim()
  const port = Number(gatewayEndpointForm.value.gateway_port)
  const maxBodyMb = Number(gatewayEndpointForm.value.max_request_body_mb)
  const dataDir = gatewayEndpointForm.value.data_dir.trim()
  const logLevel = gatewayEndpointForm.value.log_level.trim()

  if (gatewayListenerDirty.value) {
    if (!host) {
      notify(t('layout.gateway.notify.hostRequired'), 'error')
      return
    }
    if (!Number.isInteger(port) || port < 1 || port > 65535) {
      notify(t('layout.gateway.notify.portInvalid'), 'error')
      return
    }
  }
  if (gatewayBodyLimitDirty.value && (
    !Number.isInteger(maxBodyMb) || maxBodyMb < MIN_MAX_REQUEST_BODY_MB || maxBodyMb > MAX_MAX_REQUEST_BODY_MB
  )) {
    notify(t('layout.gateway.notify.maxRequestBodyInvalid'), 'error')
    return
  }
  if (bootstrapDirty.value && !dataDirEnvOverride.value && !dataDir) {
    notify(t('layout.gateway.notify.dataDirRequired'), 'error')
    return
  }
  if (dataDirChanging.value && gatewayListenerDirty.value) {
    notify(t('layout.gateway.notify.dataDirChanging'), 'error')
    return
  }
  if (bootstrapDirty.value && !logLevelEnvOverride.value && !logLevel) {
    notify(t('layout.gateway.notify.logLevelRequired'), 'error')
    return
  }

  if (gatewayListenerDirty.value) {
    const effectiveHost = hostEnvOverride.value ? gatewayStatus.value?.host ?? host : host
    const effectivePort = portEnvOverride.value ? gatewayStatus.value?.port ?? port : port
    try {
      await settingsApi.validateGatewayBind(effectiveHost, effectivePort)
    } catch (error) {
      try {
        await confirm(
          t('layout.gateway.notify.bindUnavailable', { detail: getErrorMessage(error, translate('common.operationFailed')) }),
          t('layout.gateway.notify.bindCheckTitle'),
          { confirmText: t('layout.gateway.notify.continueSave') },
        )
      } catch (confirmError) {
        if (confirmError === 'cancel') return
        throw confirmError
      }
    }
  }

  gatewayEndpointSaving.value = true
  try {
    if (bootstrapDirty.value) {
      const bootstrapUpdate: { data_dir?: string; log_file?: boolean; log_level?: string } = {}
      if (!dataDirEnvOverride.value) bootstrapUpdate.data_dir = dataDir
      if (!logFileEnvOverride.value) bootstrapUpdate.log_file = gatewayEndpointForm.value.log_file
      if (!logLevelEnvOverride.value) bootstrapUpdate.log_level = logLevel
      await settingsStore.updateBootstrap(bootstrapUpdate)
    }
    if (gatewayListenerDirty.value || gatewayBodyLimitDirty.value) {
      const gatewayUpdate: { gateway_host?: string; gateway_port?: number; max_request_body_mb?: number } = {}
      if (gatewayListenerDirty.value) {
        if (!hostEnvOverride.value) gatewayUpdate.gateway_host = host
        if (!portEnvOverride.value) gatewayUpdate.gateway_port = port
      }
      if (gatewayBodyLimitDirty.value) {
        gatewayUpdate.max_request_body_mb = maxBodyMb
      }
      await settingsStore.updateGateway(gatewayUpdate)
    }
    if (gatewayRestartRequired.value) {
      await settingsApi.closeApp()
      notify(t('layout.gateway.notify.saved'))
    } else {
      gatewayEndpointSaving.value = false
      gatewayDialogVisible.value = false
      notify(t('layout.gateway.notify.savedHot'))
    }
  } catch (error) {
    gatewayEndpointSaving.value = false
    notify(getErrorMessage(error, t('layout.gateway.notify.saveFailed')), 'error')
  }
}

async function handleCheckUpdate() {
  updaterStore.openWithCheck()
}
async function openGithubRepo() {
  await open('https://github.com/mos1128/ccg-gateway')
}
async function toggleDevtools() {
  await invoke('toggle_devtools')
}

watch(() => gatewayStatus.value?.status, (status) => {
  if (status === 'running') {
    gatewayErrorAutoOpened = false
    return
  }
  if (status !== 'error' || gatewayErrorAutoOpened) return
  gatewayErrorAutoOpened = true
  if (!gatewayDialogVisible.value) void openGatewayDialog()
}, { immediate: true })

onMounted(async () => {
  scheduleNavSliderUpdate()
  gatewayStatusTimer = setInterval(() => {
    void settingsStore.fetchGatewayStatus().catch(() => undefined)
  }, 2000)
  void settingsStore.fetchGatewayStatus().catch(() => undefined)
  appVersion.value = await getVersion()
  await Promise.all([
    agentStore.agents.length ? Promise.resolve() : agentStore.fetchAgents(),
    settingsStore.settings ? Promise.resolve() : settingsStore.fetchSettings(),
  ])
  await updaterStore.init()
  if (updaterStore.currentVersion) appVersion.value = updaterStore.currentVersion
})

onUnmounted(() => {
  if (gatewayStatusTimer) clearInterval(gatewayStatusTimer)
})
</script>

<style>
/* ========== v2 设计系统：晨雾玻璃（Morning Mist） ========== */
:root {
  --v2-bg-base: #eef2f0;
  --v2-canvas-bg: radial-gradient(66% 54% at 14% 4%, rgba(204, 232, 222, 0.50), transparent 62%), radial-gradient(60% 50% at 88% 12%, rgba(236, 226, 208, 0.44), transparent 60%), #eef2f0;
  --v2-topbar-bg: rgba(255, 255, 255, 0.58);
  --v2-surface: rgba(255, 255, 255, 0.74);
  --v2-surface-solid: #f8faf9;
  --v2-surface-2: rgba(20, 34, 30, 0.048);
  --v2-surface-3: rgba(18, 32, 28, 0.075);
  --v2-control-h: 32px;
  --v2-control-bg: #ffffff;
  --v2-control-shadow: inset 0 0 0 1px rgba(18, 32, 28, 0.095), 0 1px 3px rgba(18, 32, 28, 0.045);
  --v2-control-hover-shadow: inset 0 0 0 1px rgba(18, 32, 28, 0.18), 0 2px 5px -1px rgba(18, 32, 28, 0.06);
  --v2-control-focus-shadow: inset 0 0 0 1px rgba(18, 32, 28, 0.30), 0 2px 6px -1px rgba(18, 32, 28, 0.07);
  --v2-drawer-bg: #f9fbfa;
  --v2-glass-blur: blur(22px) saturate(150%);
  --v2-card-spotlight: rgba(18, 32, 28, 0.025);
  --v2-slider-track: rgba(18, 32, 28, 0.10);
  --v2-editor-border: rgba(18, 32, 28, 0.14);
  --v2-editor-head-bg: rgba(18, 32, 28, 0.025);
  --v2-pop-border: rgba(18, 32, 28, 0.11);
  --v2-hover-wash: rgba(20, 34, 30, 0.045);
  --v2-row-hover-bg: rgba(18, 42, 34, 0.062);
  --v2-table-head-bg: #eef3f0;
  --v2-pop-bg: #ffffff;
  --v2-track-bg: rgba(20, 34, 30, 0.058);
  --v2-thumb-bg: #ffffff;
  --v2-thumb-shadow: 0 2px 8px -2px rgba(18, 32, 28, 0.14);
  --v2-nav-active-bg: rgba(255, 255, 255, 0.94);
  --v2-tab-divider: rgba(18, 32, 28, 0.08);
  --v2-mask-bg: rgba(16, 26, 24, 0.28);

  --v2-text: #141d1b;
  --v2-text-2: #4a5a56;
  --v2-text-3: #7d8e89;
  --v2-text-btn: var(--v2-text-2);

  --v2-accent: #181f1e;
  --v2-accent-press: #2a3533;
  --v2-on-accent: #ffffff;
  --v2-signal: #0e8366;
  --v2-signal-press: #0a6b53;
  --v2-on-signal: #ffffff;

  --v2-success: #0e8366;
  --v2-warning: #c47d1a;
  --v2-danger: #d13838;
  --v2-on-danger: #ffffff;
  --v2-info: #2c5e8a;

  --v2-selected-bg: rgba(14, 131, 102, 0.11);
  --v2-success-bg: rgba(14, 131, 102, 0.11);
  --v2-danger-bg: rgba(209, 56, 56, 0.10);
  --v2-warning-bg: rgba(196, 125, 26, 0.12);
  --v2-brand-bg: color-mix(in srgb, var(--v2-brand-current, var(--v2-signal)) 12%, var(--v2-surface-solid));
  --v2-chip-brand-mix: 13%;

  --v2-tok-key: #1b5e7a;
  --v2-tok-string: #0e8366;
  --v2-tok-number: #b45309;
  --v2-tok-bool: #2c5e8a;
  --v2-tok-section: #0a6b53;

  --v2-chart-1: #10b981;
  --v2-chart-2: #0ea5e9;
  --v2-chart-3: #f59e0b;
  --v2-chart-4: #f43f5e;
  --v2-chart-5: #14b8a6;
  --v2-chart-6: #fb923c;
  --v2-chart-7: #38bdf8;
  --v2-chart-8: #84cc16;
  --v2-chart-9: #ec4899;
  --v2-chart-10: #0284c7;

  --v2-shadow-card: 0 10px 32px -14px rgba(18, 32, 28, 0.10), 0 1px 2px rgba(18, 32, 28, 0.03);
  --v2-shadow-pop: 0 0 0 1px rgba(18, 32, 28, 0.11), 0 18px 44px -10px rgba(16, 28, 24, 0.24), 0 4px 12px -2px rgba(16, 28, 24, 0.08);
  --v2-shadow-pop-elev: 0 18px 44px -10px rgba(16, 28, 24, 0.22), 0 4px 12px -2px rgba(16, 28, 24, 0.08);

  --v2-r-sm: 6px;
  --v2-r: 10px;
  --v2-r-lg: 18px;
  --v2-fs-xs: 12px;
  --v2-fs-sm: 14px;
  --v2-fs-base: 14px;
  --v2-fs-md: 16px;
  --v2-fs-lg: 20px;
  --v2-fs-xl: 24px;
  --v2-fw-regular: 400;
  --v2-fw-medium: 500;
  --v2-fw-semibold: 600;
  --v2-fw-bold: 700;
  --v2-space-1: 4px;
  --v2-space-2: 8px;
  --v2-space-3: 12px;
  --v2-space-4: 16px;
  --v2-space-5: 20px;
  --v2-space-6: 24px;
  --v2-space-7: 28px;
  --v2-space-8: 32px;
  --v2-space-12: 48px;

  /* 同步 Element Plus 亮色主题令牌 */
  --el-color-primary: #0e8366;
  --el-color-primary-light-3: #3ba388;
  --el-color-primary-light-5: #6ec0ab;
  --el-color-primary-light-7: #a4d9cb;
  --el-color-primary-light-8: #c2e6dc;
  --el-color-primary-light-9: #e4f4ef;
  --el-color-primary-dark-2: #0a6b53;
  --el-color-success: #0e8366;
  --el-color-warning: #c47d1a;
  --el-color-danger: #d13838;
  --el-bg-color: #ffffff;
  --el-bg-color-page: #eef2f0;
  --el-bg-color-overlay: #ffffff;
  --el-text-color-primary: #141d1b;
  --el-text-color-regular: #4a5a56;
  --el-text-color-secondary: #687974;
  --el-text-color-placeholder: #7d8e89;
  --el-border-color: rgba(18, 32, 28, 0.10);
  --el-border-color-light: rgba(18, 32, 28, 0.07);
  --el-border-color-extra-light: rgba(18, 32, 28, 0.05);
  --el-fill-color-light: rgba(20, 34, 30, 0.045);
  --el-mask-color: rgba(238, 242, 240, 0.62);
}

.v2-shell {
  height: 100vh;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  background: var(--v2-canvas-bg);
  color: var(--v2-text);
  font-size: var(--v2-fs-base);
  font-family: var(--font-ui);
}

html.dark {
  --v2-bg-base: #0e1114;
  --v2-canvas-bg: #0e1114;
  --v2-topbar-bg: rgba(14, 17, 20, 0.86);
  --v2-surface: #15191f;
  --v2-surface-solid: #15191f;
  --v2-surface-2: rgba(255, 255, 255, 0.048);
  --v2-surface-3: rgba(255, 255, 255, 0.068);
  --v2-control-bg: #10141a;
  --v2-control-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.10);
  --v2-control-hover-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.18);
  --v2-control-focus-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.28);
  --v2-drawer-bg: #161b22;
  --v2-glass-blur: none;
  --v2-card-spotlight: rgba(255, 255, 255, 0.028);
  --v2-slider-track: rgba(255, 255, 255, 0.11);
  --v2-editor-border: rgba(255, 255, 255, 0.10);
  --v2-editor-head-bg: rgba(255, 255, 255, 0.028);
  --v2-pop-border: rgba(255, 255, 255, 0.11);
  --v2-hover-wash: rgba(255, 255, 255, 0.048);
  --v2-row-hover-bg: rgba(255, 255, 255, 0.058);
  --v2-table-head-bg: #1c222b;
  --v2-pop-bg: #1d232c;
  --v2-track-bg: #0f1217;
  --v2-thumb-bg: #242b35;
  --v2-thumb-shadow: 0 2px 6px rgba(0, 0, 0, 0.42);
  --v2-nav-active-bg: #1f252e;
  --v2-tab-divider: rgba(255, 255, 255, 0.07);
  --v2-mask-bg: rgba(4, 6, 8, 0.64);

  --v2-text: #eff3f6;
  --v2-text-2: #96a1ae;
  --v2-text-3: #636e7b;

  --v2-accent: #f0f4f7;
  --v2-accent-press: #d8e0e6;
  --v2-on-accent: #0e1114;
  --v2-signal: #28b894;
  --v2-signal-press: #3fd0ab;
  --v2-on-signal: #081c16;

  --v2-success: #28b894;
  --v2-warning: #e3a448;
  --v2-danger: #e86b6b;
  --v2-info: #5ca0d3;

  --v2-selected-bg: rgba(40, 184, 148, 0.14);
  --v2-success-bg: rgba(40, 184, 148, 0.14);
  --v2-danger-bg: rgba(232, 107, 107, 0.14);
  --v2-warning-bg: rgba(227, 164, 72, 0.14);
  --v2-chip-brand-mix: 20%;

  --v2-tok-key: #7cc4e8;
  --v2-tok-string: #5ce0be;
  --v2-tok-number: #f3c16c;
  --v2-tok-bool: #94b8e8;
  --v2-tok-section: #28b894;

  --v2-chart-1: #2dd4bf;
  --v2-chart-2: #38bdf8;
  --v2-chart-3: #fbbf24;
  --v2-chart-4: #fb7185;
  --v2-chart-5: #34d399;
  --v2-chart-6: #fb923c;
  --v2-chart-7: #22d3ee;
  --v2-chart-8: #a3e635;
  --v2-chart-9: #f472b6;
  --v2-chart-10: #60a5fa;

  --v2-shadow-card: 0 12px 32px -14px rgba(0, 0, 0, 0.65);
  --v2-shadow-pop: 0 0 0 1px rgba(255, 255, 255, 0.11), 0 20px 48px -8px rgba(0, 0, 0, 0.80);
  --v2-shadow-pop-elev: 0 20px 48px -8px rgba(0, 0, 0, 0.78);

  /* 同步 Element Plus 暗色主题令牌 */
  --el-color-primary: #28b894;
  --el-color-primary-light-3: #1f9376;
  --el-color-primary-light-5: #19715c;
  --el-color-primary-light-7: #134e41;
  --el-color-primary-light-8: #103c33;
  --el-color-primary-light-9: #0d2b25;
  --el-color-primary-dark-2: #4dd0ae;
  --el-color-success: #28b894;
  --el-color-warning: #e3a448;
  --el-color-danger: #e86b6b;
  --el-bg-color: #15191f;
  --el-bg-color-page: #0e1114;
  --el-bg-color-overlay: #1a1f27;
  --el-text-color-primary: #eff3f6;
  --el-text-color-regular: #96a1ae;
  --el-text-color-secondary: #7b8694;
  --el-text-color-placeholder: #636e7b;
  --el-border-color: rgba(255, 255, 255, 0.08);
  --el-border-color-light: rgba(255, 255, 255, 0.065);
  --el-border-color-extra-light: rgba(255, 255, 255, 0.045);
  --el-fill-color-light: rgba(255, 255, 255, 0.048);
  --el-mask-color: rgba(14, 17, 20, 0.65);
}

/* ===== 顶栏 ===== */
.v2-topbar {
  flex-shrink: 0;
  background: var(--v2-topbar-bg);
  backdrop-filter: blur(18px) saturate(140%);
  -webkit-backdrop-filter: blur(18px) saturate(140%);
  border-bottom: none;
  position: relative;
  z-index: 10;
}
.v2-topbar-inner {
  max-width: 1240px;
  margin: 0 auto;
  height: 54px;
  padding: 0 28px;
  display: flex;
  align-items: center;
  gap: 28px;
}
.v2-brand {
  display: flex;
  align-items: center;
  gap: 9px;
  cursor: pointer;
  flex-shrink: 0;
}
.v2-logo-mark {
  width: 24px;
  height: 24px;
  border-radius: 7px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background: var(--v2-accent);
  color: var(--v2-on-accent);
  flex-shrink: 0;
}
.v2-logo-text {
  font-size: var(--v2-fs-base);
  font-weight: var(--v2-fw-semibold);
  letter-spacing: -0.01em;
  color: var(--v2-text);
}
.v2-logo-text span {
  color: var(--v2-text-3);
  font-weight: var(--v2-fw-medium);
}
.v2-gateway-status {
  position: relative;
  height: 24px;
  padding: 0 9px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  border: none;
  border-radius: 999px;
  background: var(--v2-surface-2);
  color: var(--v2-text-2);
  font-size: 11px;
  font-weight: var(--v2-fw-medium);
  cursor: pointer;
  transition: background 0.15s, color 0.15s;
}
.v2-gateway-status:hover {
  background: var(--v2-hover-wash);
  color: var(--v2-text);
}
.v2-gateway-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex-shrink: 0;
  background: var(--v2-text-3);
}
.v2-gateway-addr {
  line-height: 1;
  white-space: nowrap;
}
.v2-gateway-status.running {
  background: var(--v2-success-bg);
  color: var(--v2-success);
}
.v2-gateway-status.running .v2-gateway-dot {
  background: var(--v2-success);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--v2-success) 20%, transparent);
  animation: gateway-live-pulse 2.2s ease-in-out infinite;
}
.v2-gateway-status.error {
  background: var(--v2-danger-bg);
  color: var(--v2-danger);
}
.v2-gateway-status.error .v2-gateway-dot {
  background: var(--v2-danger);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--v2-danger) 18%, transparent);
}
.v2-gateway-status.starting .v2-gateway-dot {
  animation: gateway-status-pulse 1.4s ease-in-out infinite;
}
.v2-gateway-status.needs-attention::after {
  content: "";
  position: absolute;
  inset: -2px;
  border: 1px solid color-mix(in srgb, var(--v2-signal) 65%, transparent);
  border-radius: 999px;
  animation: gateway-status-guide 1.8s ease-out infinite;
  pointer-events: none;
}
@media (max-width: 1020px) {
  .v2-gateway-status {
    width: 24px;
    padding: 0;
  }
  .v2-gateway-addr {
    display: none;
  }
}
@keyframes gateway-live-pulse {
  0%, 100% { box-shadow: 0 0 0 2px color-mix(in srgb, var(--v2-success) 22%, transparent); }
  50% { box-shadow: 0 0 0 5px color-mix(in srgb, var(--v2-success) 0%, transparent); }
}
@keyframes gateway-status-pulse {
  50% { opacity: 0.35; }
}
@keyframes gateway-status-guide {
  0% { opacity: 0.75; transform: scale(0.95); }
  80%, 100% { opacity: 0; transform: scale(1.22); }
}

.gateway-listen-status {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 12px 14px;
  margin-bottom: 20px;
  border: none;
  border-radius: var(--v2-r);
  background: var(--v2-surface-2);
}
.gateway-listen-status.running {
  background: var(--v2-success-bg);
}
.gateway-listen-status.error {
  background: var(--v2-danger-bg);
}
.gateway-listen-status-icon {
  margin-top: 1px;
  flex-shrink: 0;
  color: var(--v2-text-3);
  font-size: 16px;
}
.gateway-listen-status.running .gateway-listen-status-icon {
  color: var(--v2-success);
}
.gateway-listen-status.error .gateway-listen-status-icon {
  color: var(--v2-danger);
}
.gateway-listen-status.starting .gateway-listen-status-icon {
  animation: gateway-reset-spin 1s linear infinite;
}
.gateway-listen-status-copy {
  min-width: 0;
}
.gateway-listen-status-title {
  color: var(--v2-text);
  font-size: var(--v2-fs-sm);
  font-weight: var(--v2-fw-medium);
  line-height: 1.4;
}
.gateway-listen-status.running .gateway-listen-status-title {
  color: var(--v2-success);
}
.gateway-listen-status.error .gateway-listen-status-title {
  color: var(--v2-danger);
}
.gateway-listen-status-detail {
  margin-top: 3px;
  color: var(--v2-text-2);
  font-size: var(--v2-fs-xs);
  line-height: 1.5;
  overflow-wrap: anywhere;
}

.gateway-endpoint-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 180px;
  gap: 12px;
}
.gateway-settings-section + .gateway-settings-section {
  margin-top: 20px;
  padding-top: 20px;
  border-top: 1px solid var(--v2-surface-3);
}
.gateway-endpoint-grid .v2-field,
.gateway-body-limit-field {
  margin-bottom: 0;
}
.gateway-unit-row {
  position: relative;
  display: flex;
  align-items: center;
}
.gateway-unit-row .v2-input {
  flex: 1;
  padding-right: 48px;
}
.gateway-unit-suffix {
  position: absolute;
  right: 14px;
  font-size: var(--v2-fs-xs);
  color: var(--v2-text-3);
  pointer-events: none;
}
.gateway-path-row {
  position: relative;
  display: flex;
  align-items: center;
}
.gateway-path-row .v2-input {
  flex: 1;
  padding-right: 36px;
}
.gateway-path-row .v2-row-act {
  position: absolute;
  right: 4px;
  flex-shrink: 0;
}
.gateway-path-reset:disabled {
  color: var(--v2-text-3);
  cursor: not-allowed;
  opacity: 0.45;
}
.gateway-path-reset svg.spinning {
  animation: gateway-reset-spin 0.6s cubic-bezier(0.4, 0, 0.2, 1);
}
@keyframes gateway-reset-spin {
  from { transform: rotate(0deg); }
  to { transform: rotate(360deg); }
}
.gateway-control-shell {
  display: block;
  width: 100%;
  min-width: 0;
}
.gateway-switch-control {
  display: inline-flex;
  width: auto;
}
.gateway-toggle-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 20px;
  margin: 0 0 16px;
  padding: 12px 0;
  border-top: 1px solid var(--v2-surface-2);
}
.gateway-toggle-copy {
  min-width: 0;
}
.gateway-toggle-title {
  display: block;
  font-size: var(--v2-fs-sm);
  font-weight: var(--v2-fw-medium);
  color: var(--v2-text);
}
.gateway-toggle-desc {
  display: block;
  margin-top: 3px;
  font-size: var(--v2-fs-xs);
  line-height: 1.4;
  color: var(--v2-text-3);
}
.gateway-log-level-field {
  margin-bottom: 0;
}
.gateway-host-autocomplete {
  width: 100%;
}
.gateway-host-autocomplete .el-input__wrapper {
  height: var(--v2-control-h, 32px);
  padding: 0 14px;
  border-radius: var(--v2-r);
  background: var(--v2-control-bg);
  box-shadow: var(--v2-control-shadow) !important;
  transition: box-shadow 0.16s ease;
}
.gateway-host-autocomplete .el-input__wrapper:hover {
  box-shadow: var(--v2-control-hover-shadow) !important;
}
.gateway-host-autocomplete .el-input__wrapper.is-focus {
  box-shadow: var(--v2-control-focus-shadow) !important;
}
.gateway-host-autocomplete .el-input__inner {
  color: var(--v2-text);
  font-family: var(--font-mono);
  font-size: 13px;
  font-weight: var(--v2-fw-medium);
}
.gateway-host-option {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
}
.gateway-host-option-label {
  color: var(--v2-text-3);
  font-size: var(--v2-fs-xs);
}
.gateway-endpoint-warning {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 9px 11px;
  margin-top: 16px;
  border-radius: var(--v2-r-sm);
  background: var(--v2-warning-bg);
  color: var(--v2-text-2);
  font-size: var(--v2-fs-xs);
  line-height: 1.5;
}
.gateway-endpoint-warning .el-icon {
  margin-top: 2px;
  flex-shrink: 0;
  color: var(--v2-warning);
}
@media (max-width: 520px) {
  .gateway-endpoint-grid {
    grid-template-columns: 1fr;
  }
}

.v2-nav {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 2px;
  flex: 1;
  min-width: 0;
  position: relative;
}
.v2-nav-slider {
  position: absolute;
  top: 0;
  left: 0;
  bottom: 0;
  width: var(--v2-nav-slider-w, 0);
  border-radius: 999px;
  background: var(--v2-nav-active-bg);
  box-shadow: var(--v2-thumb-shadow);
  opacity: 0;
  transform: translateX(var(--v2-nav-slider-x, 0));
  transition: transform 0.22s cubic-bezier(0.2, 0.8, 0.2, 1), width 0.22s cubic-bezier(0.2, 0.8, 0.2, 1), opacity 0.12s ease;
  pointer-events: none;
}
.v2-nav.has-slider .v2-nav-slider {
  opacity: 1;
}
.v2-nav-item {
  appearance: none;
  border: none;
  background: transparent;
  color: var(--v2-text-2);
  font-size: var(--v2-fs-sm);
  font-weight: var(--v2-fw-regular);
  padding: 7px 13px;
  line-height: 20px;
  border-radius: 999px;
  cursor: pointer;
  white-space: nowrap;
  transition: background 0.15s, color 0.15s;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  position: relative;
  z-index: 1;
}
.v2-nav-item:hover {
  background: var(--v2-hover-wash);
  color: var(--v2-text);
}
.v2-nav-item.active {
  background: var(--v2-nav-active-bg);
  color: var(--v2-text);
  font-weight: var(--v2-fw-semibold);
}
.v2-nav.has-slider .v2-nav-item.active,
.v2-nav.has-slider .v2-nav-item.active:hover {
  background: transparent;
}
.v2-nav-more svg {
  opacity: 0.6;
}

.v2-topbar-right {
  display: flex;
  align-items: center;
  gap: 14px;
  flex-shrink: 0;
}
.v2-util {
  display: flex;
  align-items: center;
  gap: 2px;
}
.v2-icon-btn {
  width: 30px;
  height: 30px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  background: transparent;
  color: var(--v2-text-3);
  border-radius: var(--v2-r-sm);
  cursor: pointer;
  transition: background 0.15s, color 0.15s;
}
.v2-icon-btn:hover {
  background: var(--v2-surface-2);
  color: var(--v2-text);
}
.v2-icon-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}
.v2-version {
  position: relative;
  margin-left: 4px;
  font-size: var(--v2-fs-xs);
  color: var(--v2-text-3);
  background: transparent;
  border: none;
  padding: 2px 6px;
  border-radius: var(--v2-r-sm);
  cursor: pointer;
  transition: background 0.15s, color 0.15s;
  display: inline-flex;
  align-items: center;
}
.v2-version:hover {
  background: var(--v2-surface-2);
  color: var(--v2-text);
}
.v2-version:disabled {
  cursor: not-allowed;
  opacity: 0.7;
}
.v2-version-progress {
  margin-left: 4px;
  color: var(--v2-signal);
}
.v2-version.has-update {
  color: var(--v2-signal);
  font-weight: var(--v2-fw-semibold);
}
.v2-version-dot {
  position: absolute;
  top: 2px;
  right: 1px;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--v2-danger);
  box-shadow: 0 0 0 2px var(--v2-surface-solid);
}
.v2-shell button:focus,
.v2-scope button:focus {
  outline: none;
}
.v2-shell .spin {
  animation: v2-spin 1.6s linear infinite;
}
@keyframes v2-spin {
  to { transform: rotate(360deg); }
}

/* ===== 主区 ===== */
.v2-main {
  flex: 1;
  min-height: 0;
  overflow: hidden;
}
.v2-container {
  padding: 28px max(28px, calc((100% - 1184px) / 2)) 48px;
  height: 100%;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
}

/* ========== 可复用基元 ========== */
.v2-shell .mono, .v2-scope .mono {
  font-family: var(--font-mono);
  font-feature-settings: "tnum" 1, "cv01" 1;
  letter-spacing: 0;
}

/* 页头 */
.v2-page-head {
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  gap: 16px;
  margin-bottom: var(--v2-space-6);
}
.v2-page-title {
  font-size: var(--v2-fs-lg);
  font-weight: var(--v2-fw-semibold);
  letter-spacing: 0;
  color: var(--v2-text);
  margin: 0;
}
.v2-page-sub {
  font-size: var(--v2-fs-sm);
  color: var(--v2-text-3);
  margin: 5px 0 0;
}
.v2-head-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-shrink: 0;
}

/* 卡片 */
.v2-card {
  background: var(--v2-surface);
  backdrop-filter: var(--v2-glass-blur);
  -webkit-backdrop-filter: var(--v2-glass-blur);
  border: none;
  border-radius: var(--v2-r-lg);
  box-shadow: var(--v2-shadow-card);
}
.v2-card-pad {
  padding: 18px 20px;
}
.v2-card-title {
  font-size: var(--v2-fs-base);
  font-weight: var(--v2-fw-semibold);
  color: var(--v2-text);
}

/* 按钮 */
.v2-btn {
  appearance: none;
  border: none;
  border-radius: var(--v2-r-sm);
  padding: 8px 14px;
  font-size: var(--v2-fs-sm);
  font-weight: var(--v2-fw-medium);
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  transition: background 0.15s, color 0.15s, box-shadow 0.15s, opacity 0.15s;
  white-space: nowrap;
}
.v2-btn:disabled {
  cursor: not-allowed;
  opacity: 0.5;
}
.v2-btn-sm {
  padding: 6px 11px;
  font-size: 13px;
  gap: 5px;
}
.v2-btn-sm svg {
  width: 14px;
  height: 14px;
}
.v2-btn-primary {
  background: var(--v2-signal);
  color: var(--v2-on-signal);
}
.v2-btn-primary:hover:not(:disabled) {
  background: var(--v2-signal-press);
}
.v2-btn-outline {
  background: var(--v2-control-bg);
  box-shadow: var(--v2-control-shadow);
  color: var(--v2-text-btn);
}
.v2-btn-outline:hover:not(:disabled) {
  background: var(--v2-hover-wash);
  color: var(--v2-text);
}
.v2-btn-ghost {
  background: transparent;
  color: var(--v2-text-2);
}
.v2-btn-ghost:hover:not(:disabled) {
  background: var(--v2-hover-wash);
  color: var(--v2-text);
}

/* 分段控件（保留 padding: 4px 与 slider inset 4px 以兼容视图内联宽度公式） */
.v2-seg {
  display: inline-flex;
  padding: 4px;
  background: var(--v2-track-bg);
  border: none;
  border-radius: 999px;
  gap: 2px;
}
.v2-seg-btn {
  border: none;
  background: transparent;
  color: var(--v2-text-2);
  font-size: var(--v2-fs-sm);
  font-weight: var(--v2-fw-medium);
  padding: 5px 14px;
  line-height: 20px;
  border-radius: 999px;
  cursor: pointer;
  transition: background 0.15s, color 0.15s, box-shadow 0.15s;
  white-space: nowrap;
}
.v2-seg-btn:hover {
  color: var(--v2-text);
}
.v2-seg-btn.active {
  background: var(--v2-thumb-bg);
  color: var(--v2-text);
  font-weight: var(--v2-fw-semibold);
  box-shadow: var(--v2-thumb-shadow);
}

/* 滑块动画全局支持 */
.v2-seg:has(.v2-seg-slider) {
  position: relative;
  display: inline-grid;
  grid-auto-flow: column;
  grid-auto-columns: 1fr;
  gap: 0;
}
.v2-seg-slider {
  position: absolute;
  top: 4px;
  bottom: 4px;
  left: 4px;
  background: var(--v2-thumb-bg);
  border: none;
  border-radius: 999px;
  box-shadow: var(--v2-thumb-shadow);
  transition: transform 0.22s cubic-bezier(0.2, 0.8, 0.2, 1);
  z-index: 0;
}
.v2-seg:has(.v2-seg-slider) .v2-seg-btn {
  position: relative;
  z-index: 1;
  min-width: 86px;
  background: transparent !important;
  box-shadow: none !important;
  font-weight: var(--v2-fw-medium);
  text-align: center;
}
.v2-seg:has(.v2-seg-slider) .v2-seg-btn.active {
  background: transparent !important;
  color: var(--v2-text) !important;
  box-shadow: none !important;
  font-weight: var(--v2-fw-semibold) !important;
}

/* 标签 */
.v2-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: var(--v2-fs-xs);
  line-height: 16px;
  font-weight: var(--v2-fw-medium);
  border: 1px solid transparent;
  flex-shrink: 0;
}
.v2-pill-neutral { background: var(--v2-surface-2); color: var(--v2-text-2); border-color: transparent; }
.v2-pill-success { background: color-mix(in srgb, var(--v2-success) 12%, transparent); color: var(--v2-success); border-color: transparent; }
.v2-pill-danger { background: var(--v2-danger-bg); color: var(--v2-danger); border-color: transparent; }
.v2-pill-accent { background: var(--v2-selected-bg); color: var(--v2-signal); border-color: transparent; }
.v2-pill-warn { background: color-mix(in srgb, var(--v2-warning) 12%, transparent); color: var(--v2-warning); border-color: transparent; }
.v2-pill-info { background: color-mix(in srgb, var(--v2-info) 12%, transparent); color: var(--v2-info); border-color: transparent; }
.v2-pill.dot::before { content: ""; width: 5px; height: 5px; border-radius: 50%; background: currentColor; flex-shrink: 0; }

/* 列表行（可复用基元） */
.v2-row { display: flex; align-items: center; gap: 12px; padding: 13px 16px; border-bottom: 1px solid var(--v2-surface-2); }
.v2-row:last-child { border-bottom: none; }
.v2-row.blacklisted { background: var(--v2-danger-bg); }
.v2-row-drag { display: flex; flex-direction: column; gap: 3px; cursor: grab; padding: 4px; opacity: 0.3; flex-shrink: 0; transition: opacity 0.15s; }
.v2-row-drag:hover { opacity: 0.7; }
.v2-row-drag span { width: 3px; height: 3px; border-radius: 50%; background: var(--v2-text-3); }
.v2-row-dot { width: 8px; height: 8px; border-radius: 50%; flex-shrink: 0; background: var(--v2-text-3); }
.v2-row-dot.ok { background: var(--v2-success); }
.v2-row-dot.danger { background: var(--v2-danger); }
.v2-row-name { font-size: var(--v2-fs-base); font-weight: var(--v2-fw-semibold); color: var(--v2-text); white-space: nowrap; flex-shrink: 0; }
.v2-row-name.off { color: var(--v2-text-3); }
.v2-row-gap { flex: 1; min-width: 8px; }
.v2-row-acts { display: flex; align-items: center; gap: 2px; flex-shrink: 0; }
.v2-row-act { width: 30px; height: 30px; display: flex; align-items: center; justify-content: center; border: none; background: transparent; color: var(--v2-text-btn); border-radius: 4px; cursor: pointer; transition: background 0.15s, color 0.15s; }
.v2-row-act:hover { background: var(--v2-surface-2); color: var(--v2-text); }
.v2-row-act.danger:hover { background: var(--v2-danger-bg); color: var(--v2-danger); }
.v2-row-act.off { color: var(--v2-text-3); opacity: 0.4; pointer-events: none; }
.v2-row-act svg { fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }

/* Element Plus 开关适配信号绿 */
.v2-shell .el-switch.is-checked .el-switch__core,
.v2-scope .el-switch.is-checked .el-switch__core { background-color: var(--v2-signal); border-color: var(--v2-signal); }
.v2-shell .el-switch.is-checked .el-switch__core .el-switch__action,
.v2-scope .el-switch.is-checked .el-switch__core .el-switch__action { background-color: var(--v2-on-signal); }

/* Element Plus Pagination Override */
.v2-shell .el-pagination {
  --el-color-primary: var(--v2-signal) !important;
  --el-pagination-hover-color: var(--v2-signal-press);
}
.v2-shell .el-pagination .el-select__wrapper,
.v2-shell .el-pagination .el-input__wrapper,
.v2-shell .el-pagination .el-select__wrapper:hover,
.v2-shell .el-pagination .el-input__wrapper:hover,
.v2-shell .el-pagination .el-select__wrapper.is-focused,
.v2-shell .el-pagination .el-input__wrapper.is-focused {
  box-shadow: var(--v2-control-shadow) !important;
  border-color: transparent !important;
  background-color: var(--v2-control-bg) !important;
}
.v2-shell .el-pagination .el-select__placeholder,
.v2-shell .el-pagination .el-select__selected-item {
  color: var(--v2-text) !important;
}
.v2-shell .el-pagination button,
.v2-shell .el-pagination .el-pager li,
.v2-shell .el-pagination button:hover,
.v2-shell .el-pagination .el-pager li:hover,
.v2-shell .el-pagination button:disabled {
  background-color: transparent !important;
  border: none !important;
  box-shadow: none !important;
}
.v2-shell .el-pagination .el-pager li {
  color: var(--v2-text-3) !important;
  font-weight: var(--v2-fw-medium);
}
.v2-shell .el-pagination .el-pager li.is-active {
  color: var(--v2-signal) !important;
  font-weight: var(--v2-fw-semibold);
}
.v2-shell .el-pagination .el-pager li:hover:not(.is-active) {
  color: var(--v2-text) !important;
}
.v2-shell .el-pagination button {
  color: var(--v2-text-3) !important;
}
.v2-shell .el-pagination button:hover:not(:disabled) {
  color: var(--v2-text) !important;
}

/* v2 浮层作用域（teleport 到 body 的抽屉/气泡继承 v2 字体） */
.v2-scope { font-family: var(--font-ui); }

/* 表单 */
.v2-field { margin-bottom: 16px; }
.v2-label { display: block; font-size: var(--v2-fs-sm); font-weight: var(--v2-fw-medium); color: var(--v2-text); margin-bottom: 7px; }
.v2-label .req { color: var(--v2-danger); margin-left: 4px; }
.v2-input {
  width: 100%;
  background: var(--v2-control-bg);
  color: var(--v2-text);
  border: none;
  border-radius: var(--v2-r);
  box-shadow: var(--v2-control-shadow);
  font-size: 13px;
  font-weight: var(--v2-fw-medium);
  font-family: inherit;
  outline: none;
  box-sizing: border-box;
  transition: box-shadow 0.16s ease, background 0.16s ease;
}
input.v2-input {
  height: var(--v2-control-h, 32px);
  padding: 0 14px;
}
textarea.v2-input {
  padding: 8px 14px;
  resize: vertical;
  line-height: 1.55;
}
.v2-input:hover:not(:disabled):not(:focus) {
  box-shadow: var(--v2-control-hover-shadow);
}
.v2-input:focus {
  outline: none;
  background: var(--v2-control-bg);
  box-shadow: var(--v2-control-focus-shadow);
}
.v2-input-surface {
  background: var(--v2-surface-solid);
}
.v2-input:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}
.v2-input::placeholder {
  color: var(--v2-text-3);
}
.v2-input::-webkit-outer-spin-button,
.v2-input::-webkit-inner-spin-button {
  -webkit-appearance: none;
  margin: 0;
}
.v2-input[type="number"] {
  -moz-appearance: textfield;
}
.v2-hint { font-size: var(--v2-fs-xs); line-height: 1.5; color: var(--v2-text-3); margin-top: 6px; }
.v2-grid-2 { display: grid; grid-template-columns: 1fr 1fr; gap: var(--v2-space-4); }

.v2-file-editor {
  border: 1px solid var(--v2-editor-border);
  border-radius: var(--v2-r);
  background: var(--v2-control-bg);
  box-shadow: none;
  overflow: hidden;
  display: flex;
  flex-direction: column;
}
.v2-file-editor.is-fill {
  flex: 1;
  min-height: 0;
}
.v2-file-editor.is-fill .v2-code-editor {
  flex: 1;
  height: 100%;
}
.v2-file-editor-header {
  height: 42px;
  padding: 0 14px;
  background: var(--v2-editor-head-bg);
  border-bottom: 1px solid var(--v2-surface-3);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-shrink: 0;
}
.v2-file-editor-title {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 10px;
  color: var(--v2-text);
  font-size: var(--v2-fs-xs);
  font-weight: var(--v2-fw-medium);
}
.v2-win-dots {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  flex-shrink: 0;
}
.v2-win-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  opacity: 0.78;
  transition: opacity 0.18s ease;
}
.v2-win-dot.is-r { background: #ef4444; }
.v2-win-dot.is-y { background: #f59e0b; }
.v2-win-dot.is-g { background: #22c55e; }
.v2-file-editor:hover .v2-win-dot,
.v2-file-editor:focus-within .v2-win-dot { opacity: 1; }
.v2-file-editor-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}
.v2-file-editor-title .file-icon {
  flex-shrink: 0;
  color: var(--v2-text-3);
  opacity: 0.8;
  margin-top: 1px;
}
.v2-file-editor-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: var(--font-mono);
  font-weight: var(--v2-fw-semibold);
  font-size: 13px;
}

.v2-file-editor-action {
  flex-shrink: 0;
  appearance: none;
  background: var(--v2-surface-2);
  border: none;
  border-radius: var(--v2-r-sm);
  padding: 5px 12px;
  font-size: 11px;
  font-weight: var(--v2-fw-medium);
  color: var(--v2-text-2);
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  transition: background 0.15s, color 0.15s;
}
.v2-file-editor-action:hover:not(:disabled) {
  background: var(--v2-hover-wash);
  color: var(--v2-text);
}
.v2-file-editor-action:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}
.v2-file-editor-action svg {
  color: var(--v2-text-3);
}
.v2-file-editor-body {
  position: relative;
  background: transparent;
}
.v2-file-editor.is-fill .v2-file-editor-body {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-height: 0;
}
.v2-file-editor-textarea {
  width: 100%;
  padding: 14px;
  line-height: 1.6;
  font-family: var(--font-mono);
  font-size: 13px;
  tab-size: 2;
  background: transparent;
  border: none;
  outline: none;
  color: var(--v2-text);
}
.v2-file-editor-textarea::placeholder {
  color: var(--v2-text-3);
}
/* 选项卡 */
.v2-tabs { display: flex; border-bottom: 1px solid var(--v2-tab-divider); margin-bottom: var(--v2-space-4); }
.v2-tab { padding: 9px 4px; margin-right: 12px; font-size: var(--v2-fs-sm); font-weight: var(--v2-fw-medium); color: var(--v2-text-2); cursor: pointer; margin-bottom: -1px; transition: color 0.15s; display: inline-flex; align-items: center; gap: 6px; position: relative; }
.v2-tab:hover { color: var(--v2-text); }
.v2-tab.active { color: var(--v2-signal); font-weight: var(--v2-fw-semibold); }
.v2-tab::after {
  content: '';
  position: absolute;
  bottom: 0;
  left: 50%;
  width: 0;
  height: 2px;
  background: var(--v2-signal);
  border-radius: 99px;
  transform: translateX(-50%);
  transition: width 0.25s cubic-bezier(0.25, 1, 0.5, 1);
}
.v2-tab.active::after {
  width: 16px;
}
.tab-brand-icon { display: inline-flex; align-items: center; justify-content: center; width: 14px; height: 14px; flex-shrink: 0; }

/* 移除按钮 */
.v2-x { width: var(--v2-control-h, 32px); height: var(--v2-control-h, 32px); flex-shrink: 0; display: flex; align-items: center; justify-content: center; border: none; border-radius: var(--v2-r-sm); background: var(--v2-control-bg); box-shadow: var(--v2-control-shadow); color: var(--v2-text-3); cursor: pointer; transition: background 0.15s, color 0.15s; }
.v2-x:hover { background: var(--v2-danger-bg); color: var(--v2-danger); }
.v2-x svg { fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; }

/* CLI 徽章（跨 CLI 启用控件，自动换行可扩展） */
.v2-chip-row {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.v2-chip {
  --v2-chip-brand: var(--v2-chip-brand-light, var(--v2-signal));
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 5px 12px 5px 8px;
  border-radius: 999px;
  border: none;
  background: var(--v2-surface-2);
  color: var(--v2-text-3);
  font-size: var(--v2-fs-sm);
  font-weight: var(--v2-fw-medium);
  cursor: pointer;
  transition: background 0.15s, color 0.15s, box-shadow 0.15s;
}
html.dark .v2-chip {
  --v2-chip-brand: var(--v2-chip-brand-dark, var(--v2-signal));
}
.v2-chip:hover {
  background: var(--v2-hover-wash);
  color: var(--v2-text-2);
}
.v2-chip-icon-wrapper {
  width: 19px;
  height: 19px;
  border-radius: 5px;
  flex-shrink: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  opacity: 0.52;
  filter: grayscale(20%);
  transition: background 0.15s, opacity 0.15s, filter 0.15s;
}
.v2-chip:hover .v2-chip-icon-wrapper {
  opacity: 0.85;
  filter: none;
}
.v2-chip-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--v2-surface-3);
  transition: background 0.15s;
}
.v2-chip.on {
  background: color-mix(in srgb, var(--v2-chip-brand) var(--v2-chip-brand-mix, 13%), transparent);
  color: var(--v2-chip-brand);
  font-weight: var(--v2-fw-semibold);
  box-shadow: none;
}
.v2-chip.on:hover {
  background: color-mix(in srgb, var(--v2-chip-brand) calc(var(--v2-chip-brand-mix, 13%) + 5%), transparent);
  color: var(--v2-chip-brand);
}
.v2-chip.on .v2-chip-dot { background: var(--v2-chip-brand); }
.v2-chip.on .v2-chip-icon-wrapper {
  opacity: 1;
  filter: none;
  background: transparent;
}
html.dark .v2-chip-icon-wrapper.is-dark-icon {
  background: rgba(255, 255, 255, 0.90);
  color: #141d1b;
}
html.dark .v2-chip-icon-wrapper.is-dark-icon .cli-icon {
  color: #141d1b;
}
html.dark .v2-chip.on .v2-chip-icon-wrapper.is-dark-icon {
  background: rgba(255, 255, 255, 0.94);
}
html.dark .cli-icon.is-dark-icon {
  background: rgba(255, 255, 255, 0.90);
  color: #141d1b;
  border-radius: 5px;
  padding: 2px;
  box-sizing: content-box;
}
html.dark .v2-chip-icon-wrapper .cli-icon.is-dark-icon {
  background: transparent;
  padding: 0;
}

/* 配置卡片墙（MCP / 提示词等） */
.v2-cardgrid { display: grid; grid-template-columns: repeat(auto-fill, minmax(290px, 1fr)); gap: var(--v2-space-4); }
.v2-ccard { padding: 15px 16px; display: flex; flex-direction: column; gap: 13px; }
.v2-ccard-head { display: flex; align-items: center; gap: 10px; }
.v2-ccard-icon { width: 34px; height: 34px; border-radius: 6px; background: var(--v2-surface-2); display: flex; align-items: center; justify-content: center; color: var(--v2-text-2); flex-shrink: 0; }
.v2-ccard-icon svg { fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
.v2-ccard-tt { flex: 1; min-width: 0; }
.v2-ccard-name { font-size: var(--v2-fs-base); font-weight: var(--v2-fw-medium); color: var(--v2-text); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; padding-left: 2px; }
.v2-ccard-sub { font-size: var(--v2-fs-xs); color: var(--v2-text-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; margin-top: 2px; padding-left: 2px; }
.v2-ccard-acts { display: flex; gap: 2px; flex-shrink: 0; }
.v2-ccard .v2-chip-row { border-top: 1px solid var(--v2-surface-3); padding-top: 12px; }
.v2-addcard { border: 1.5px dashed color-mix(in srgb, var(--v2-text-3) 45%, transparent); border-radius: var(--v2-r-lg); background: transparent; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; color: var(--v2-text-3); cursor: pointer; min-height: 122px; transition: border-color 0.15s, color 0.15s, background 0.15s; }
.v2-addcard:hover { border-color: var(--v2-signal); color: var(--v2-signal); background: var(--v2-surface); }
.v2-addcard svg { fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
.v2-addcard span { font-size: var(--v2-fs-sm); font-weight: var(--v2-fw-medium); }
.v2-addcard-row { flex-direction: row; min-height: 66px; gap: 8px; }
.v2-addcard-row svg { width: 17px; height: 17px; }

/* v2 纤细滚动条（覆盖全局粗滚动条，内部滚动区不抢眼） */
.v2-shell ::-webkit-scrollbar { width: 10px; height: 10px; }
.v2-shell ::-webkit-scrollbar-track { background: transparent; }
.v2-shell ::-webkit-scrollbar-thumb { background-color: rgba(18, 32, 28, 0.16); border: 3px solid transparent; background-clip: padding-box; border-radius: 999px; }
.v2-shell ::-webkit-scrollbar-thumb:hover { background-color: rgba(18, 32, 28, 0.30); }
.v2-shell ::-webkit-scrollbar-corner { background: transparent; }
.v2-scope ::-webkit-scrollbar { width: 10px; height: 10px; }
.v2-scope ::-webkit-scrollbar-track { background: transparent; }
.v2-scope ::-webkit-scrollbar-thumb { background-color: rgba(18, 32, 28, 0.16); border: 3px solid transparent; background-clip: padding-box; border-radius: 999px; }
.v2-scope ::-webkit-scrollbar-thumb:hover { background-color: rgba(18, 32, 28, 0.30); }
.v2-scope ::-webkit-scrollbar-corner { background: transparent; }

html.dark .v2-shell ::-webkit-scrollbar-thumb,
html.dark .v2-scope ::-webkit-scrollbar-thumb {
  background-color: rgba(255, 255, 255, 0.14);
}
html.dark .v2-shell ::-webkit-scrollbar-thumb:hover,
html.dark .v2-scope ::-webkit-scrollbar-thumb:hover {
  background-color: rgba(255, 255, 255, 0.28);
}

/* KPI */
.v2-kpi-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(148px, 1fr));
  gap: 12px;
}
.v2-kpi {
  background: var(--v2-surface);
  backdrop-filter: var(--v2-glass-blur);
  -webkit-backdrop-filter: var(--v2-glass-blur);
  border: none;
  border-radius: var(--v2-r-lg);
  padding: 15px 16px;
  box-shadow: var(--v2-shadow-card);
}
.v2-kpi-label {
  font-size: var(--v2-fs-xs);
  color: var(--v2-text-3);
  margin-bottom: 9px;
}
.v2-kpi-value {
  font-size: var(--v2-fs-xl);
  font-weight: var(--v2-fw-bold);
  letter-spacing: 0;
  line-height: 1.1;
  color: var(--v2-text);
}

/* 自适应卡片栅格 */
.v2-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
  gap: var(--v2-space-4);
}

/* 表格 */
.v2-table {
  width: 100%;
  border-collapse: separate;
  border-spacing: 0;
}
.v2-table th {
  text-align: left;
  font-size: var(--v2-fs-xs);
  font-weight: var(--v2-fw-semibold);
  color: var(--v2-text-2);
  padding: 12px 16px;
  border-bottom: 1px solid var(--v2-surface-3);
  white-space: nowrap;
  background: var(--v2-table-head-bg);
}
.v2-table td {
  font-size: var(--v2-fs-sm);
  color: var(--v2-text);
  padding: 12px 16px;
  border-bottom: none;
  white-space: nowrap;
}
.v2-table tbody tr:hover td {
  background: var(--v2-row-hover-bg);
}

/* 更多菜单 popper */
.v2-more-pop.el-popper {
  border-radius: var(--v2-r) !important;
  background: var(--v2-pop-bg) !important;
}
.v2-more-pop .el-dropdown-menu__item.active {
  color: var(--v2-signal);
  font-weight: var(--v2-fw-semibold);
}
.el-popper.is-light {
  --el-popper-bg-color-light: var(--v2-pop-bg);
  --el-border-color-light: var(--v2-pop-border);
  --el-bg-color-overlay: var(--v2-pop-bg);
  background: var(--v2-pop-bg) !important;
  color: var(--v2-text);
  border: 1px solid var(--v2-pop-border) !important;
  box-shadow: var(--v2-shadow-pop-elev) !important;
}

/* 通用帮助提示 */
.v2-help {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: help;
  color: var(--v2-text-3);
}
.v2-help:hover {
  color: var(--v2-text-2);
}
.v2-help .el-icon {
  width: 14px;
  height: 14px;
  font-size: 14px;
}
.v2-profile-pop.el-popper {
  border-radius: 12px;
  padding: 14px;
  background: var(--v2-pop-bg) !important;
}
.v2-profile-pop .profile-help {
  width: 300px;
}
.v2-profile-pop .profile-help .tooltip-title {
  font-size: var(--v2-fs-sm);
  font-weight: var(--v2-fw-semibold);
  color: var(--v2-text);
  margin-bottom: 8px;
}
.v2-profile-pop .profile-help .tooltip-item {
  font-size: var(--v2-fs-xs);
  line-height: 1.5;
  color: var(--v2-text-2);
}
.v2-profile-pop .profile-help .tooltip-item + .tooltip-item {
  margin-top: 8px;
}
.v2-profile-pop .profile-help .tooltip-item strong {
  font-weight: var(--v2-fw-semibold);
  color: var(--v2-text-2);
}
.v2-profile-pop .profile-help .tooltip-item span {
  color: var(--v2-text-2);
}

/* Unify global dropdown popups (Select & Dropdown menu) */
.el-select-dropdown__item,
.el-dropdown-menu__item {
  font-family: var(--font-ui) !important;
  font-size: 13px !important;
  font-weight: var(--v2-fw-medium) !important;
  height: 32px !important;
  line-height: 32px !important;
  color: var(--v2-text-2) !important;
}

.el-select-dropdown__item {
  padding: 0 32px 0 16px !important;
}

.el-dropdown-menu__item {
  padding: 0 16px !important;
}

/* Selected item styling */
.el-select-dropdown__item.is-selected,
.el-dropdown-menu__item.selected,
.el-dropdown-menu__item.active {
  color: var(--v2-signal) !important;
  font-weight: var(--v2-fw-semibold) !important;
  background-color: transparent !important;
}

/* Hover and focus item styling */
.el-select-dropdown__item:hover:not(.is-disabled),
.el-dropdown-menu__item:hover:not(.is-disabled),
.el-select-dropdown__item.is-hovering,
.el-dropdown-menu__item:focus:not(.is-disabled) {
  background-color: var(--v2-hover-wash) !important;
  color: var(--v2-text) !important;
}

</style>
