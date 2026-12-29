<template>
  <div class="sk-page">
    <V2Tabs class="sk-tabs">
      <div class="v2-tab" :class="{ active: activeTab === 'skills' }" @click="activeTab = 'skills'">{{ t('skills.tabs.skills') }}</div>
      <div class="v2-tab" :class="{ active: activeTab === 'repos' }" @click="activeTab = 'repos'">{{ t('skills.tabs.repos') }}</div>
      <div class="v2-tab" :class="{ active: activeTab === 'favorites' }" @click="activeTab = 'favorites'">{{ t('skills.tabs.favorites') }}</div>
    </V2Tabs>

    <!-- 技能 -->
    <template v-if="activeTab === 'skills'">
      <div v-loading="loadingInstalled || loadingInstalledOperation" class="sk-body">
        <V2Empty class="v2-card" v-if="installedList.length === 0" :title="t('skills.empty.installedTitle')" :description="t('skills.empty.installedDesc')">
          <template #icon><SkillIcon :size="40" :stroke-width="1.6" /></template>
        </V2Empty>
        <div v-else class="v2-cardgrid">
          <div v-for="skill in installedList" :key="skill.id" class="v2-card v2-ccard">
            <div class="v2-ccard-head">
              <div class="v2-ccard-icon"><SkillIcon /></div>
              <div class="v2-ccard-tt">
                <div class="v2-ccard-name">{{ skill.name }}<span v-if="!skill.exists_on_disk" class="v2-pill v2-pill-warn sk-inline">{{ t('skills.invalid') }}</span></div>
                <div class="v2-ccard-sub mono">{{ skill.market_display }}</div>
              </div>
              <div class="v2-ccard-acts">
                <el-tooltip :content="skill.is_favorited ? t('skills.unfavorite') : t('skills.favorite')" placement="top" effect="light" :show-after="250">
                  <button class="v2-row-act" :class="{ 'sk-star-on': skill.is_favorited }" @click="toggleInstalledFavorite(skill)"><svg width="16" height="16" viewBox="0 0 24 24" :fill="skill.is_favorited ? 'currentColor' : 'none'" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/></svg></button>
                </el-tooltip>
                <el-tooltip :content="t('skills.reinstall')" placement="top" effect="light" :show-after="250">
                  <button class="v2-row-act" :class="{ off: installingSkillId === `installed-${skill.id}` }" @click="handleReinstallFromInstalled(skill)"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M3 21v-5h5"/></svg></button>
                </el-tooltip>
                <el-tooltip :content="t('skills.uninstall')" placement="top" effect="light" :show-after="250">
                  <button class="v2-row-act danger" @click="handleUninstall(skill)"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/></svg></button>
                </el-tooltip>
              </div>
            </div>
            <V2CliChips :flags="skill.cli_flags" feature="skills" @toggle="(c, e) => handleCliToggle(skill, c, e)" />
          </div>
        </div>
      </div>
    </template>

    <!-- 仓库 -->
    <template v-else-if="activeTab === 'repos'">
      <template v-if="!currentRepo">
        <div v-loading="loadingRepos" class="sk-body">
          <div class="v2-cardgrid">
            <div class="v2-addcard v2-addcard-row" @click="showAddRepoDialog = true">
              <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 5v14M5 12h14"/></svg>
              <span>{{ t('skills.repo.add') }}</span>
            </div>
            <div v-for="repo in repoList" :key="repo.name" class="v2-card v2-ccard sk-repocard" @click="handleRepoClick(repo)">
              <div class="v2-ccard-head">
                <div class="v2-ccard-icon"><svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 9 12 3l9 6v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z"/><polyline points="9 22 9 12 15 12 15 22"/></svg></div>
                <div class="v2-ccard-tt"><div class="v2-ccard-name">{{ repo.name }}</div><div class="v2-ccard-sub mono">{{ repo.source }}</div></div>
                <div class="v2-ccard-acts">
                  <el-tooltip :content="t('skills.reinstall')" placement="top" effect="light" :show-after="250">
                    <button class="v2-row-act" @click.stop="handleReinstallRepo(repo)"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M3 21v-5h5"/></svg></button>
                  </el-tooltip>
                  <el-tooltip :content="t('common.delete')" placement="top" effect="light" :show-after="250">
                    <button class="v2-row-act danger" @click.stop="handleRemoveRepo(repo)"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/></svg></button>
                  </el-tooltip>
                </div>
              </div>
            </div>
          </div>
        </div>
      </template>
      <template v-else>
        <div class="sk-repohead">
          <div class="sk-repohead-l">
            <el-tooltip :content="t('skills.repo.back')" placement="top" effect="light" :show-after="250">
              <button class="v2-row-act" @click="handleBackToRepos"><svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 19-7-7 7-7"/><path d="M19 12H5"/></svg></button>
            </el-tooltip>
            <div><div class="sk-repohead-t">{{ currentRepo.name }}</div><div class="v2-hint mono">{{ currentRepo.source }}</div></div>
          </div>
          <div class="sk-repohead-r">
            <input v-model="skillSearchQuery" class="v2-input v2-input-surface sk-search" :placeholder="t('skills.searchPlaceholder')">
            <el-tooltip :content="t('common.refresh')" placement="top" effect="light" :show-after="250">
              <button class="v2-row-act" :disabled="loadingSkills" @click="refreshRepoSkills"><svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M3 21v-5h5"/></svg></button>
            </el-tooltip>
          </div>
        </div>
        <div v-loading="loadingSkills || loadingSkillsOperation" class="sk-body">
          <V2Empty class="v2-card" v-if="filteredSkillList.length === 0" :title="skillSearchQuery ? t('skills.empty.noMatch') : t('skills.empty.repoEmpty')" />
          <div v-else class="v2-card sk-dlist">
            <div v-for="skill in filteredSkillList" :key="skill.key" class="sk-drow">
              <div class="sk-drow-icon">
                <SkillIcon :size="15" />
              </div>
              <div class="sk-dinfo">
                <div class="sk-dname">{{ skill.name }}</div>
                <div v-if="skill.description" class="sk-ddesc" @click="copyDescription(skill.description)">{{ skill.description }}</div>
              </div>
              <button class="v2-btn v2-btn-sm sk-install" :class="skill.is_installed ? 'v2-btn-outline' : 'v2-btn-primary'" :disabled="installingSkillId === skill.key" @click="handleInstall(skill, skill.is_installed)">{{ installingSkillId === skill.key ? t('skills.installing') : (skill.is_installed ? t('skills.reinstall') : t('skills.install')) }}</button>
            </div>
          </div>
        </div>
      </template>
    </template>

    <!-- 收藏 -->
    <template v-else>
      <div v-loading="loadingFavorites || loadingFavoritesOperation" class="sk-body">
        <V2Empty class="v2-card" v-if="favoriteList.length === 0" :title="t('skills.empty.favoritesTitle')" :description="t('skills.empty.favoritesDesc')">
          <template #icon><svg width="40" height="40" viewBox="0 0 24 24"><polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/></svg></template>
        </V2Empty>
        <div v-else class="v2-cardgrid">
          <div v-for="favorite in favoriteList" :key="favorite.key" class="v2-card v2-ccard">
            <div class="v2-ccard-head">
              <div class="v2-ccard-icon"><SkillIcon /></div>
              <div class="v2-ccard-tt"><div class="v2-ccard-name">{{ favorite.name }}</div><div class="v2-ccard-sub mono">{{ favorite.repo.name }}</div></div>
              <div class="v2-ccard-acts">
                <el-tooltip :content="favorite.is_installed ? t('skills.reinstall') : t('skills.install')" placement="top" effect="light" :show-after="250">
                  <button class="v2-row-act" :class="{ off: installingSkillId === favorite.key }" @click="handleInstallFavorite(favorite, favorite.is_installed)">
                    <svg v-if="favorite.is_installed" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M3 21v-5h5"/></svg>
                    <svg v-else width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg>
                  </button>
                </el-tooltip>
                <el-tooltip :content="t('skills.removeFavorite')" placement="top" effect="light" :show-after="250">
                  <button class="v2-row-act danger" @click="handleRemoveFavoriteById(favorite)"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/></svg></button>
                </el-tooltip>
              </div>
            </div>
            <div v-if="favorite.description" class="sk-fdesc">{{ favorite.description }}</div>
          </div>
        </div>
      </div>
    </template>

    <V2Drawer v-model="showAddRepoDialog" :title="t('skills.repo.addTitle')" @confirm="handleAddRepo">
      <div class="v2-field"><label class="v2-label">{{ t('skills.repo.url') }} <span class="req">*</span></label><input v-model="repoForm.url" class="v2-input mono" :placeholder="t('skills.repo.urlPlaceholder')"></div>
      <div class="v2-hint">{{ t('skills.repo.urlHint') }}</div>
    </V2Drawer>
  </div>
</template>

<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import V2Drawer from '@/components/V2Drawer.vue'
import V2CliChips from '@/components/V2CliChips.vue'
import V2Empty from '@/components/V2Empty.vue'
import V2Tabs from '@/components/V2Tabs.vue'
import SkillIcon from '@/components/SkillIcon.vue'
import { confirm } from '@/utils/confirm'
import { notify } from '@/utils/notification'
import { getErrorMessage } from '@/utils/error'
import { skillsApi } from '@/api/skills'
import { useAgentStore } from '@/stores/agents'
import type { CliType, SkillRepo, DiscoverableSkill, InstalledSkill, SkillFavoriteItem, SkillSharedDirGroup } from '@/types/models'

const { t, locale } = useI18n()
const agentStore = useAgentStore()

const activeTab = ref<'skills' | 'repos' | 'favorites'>('skills')

const installedList = ref<InstalledSkill[]>([])
const sharedGroups = ref<SkillSharedDirGroup[]>([])
const loadingInstalled = ref(false)
const loadingInstalledOperation = ref(false)
const installingSkillId = ref<string | null>(null)

const repoList = ref<SkillRepo[]>([])
const loadingRepos = ref(false)
const showAddRepoDialog = ref(false)
const repoForm = ref({ url: '' })

const currentRepo = ref<SkillRepo | null>(null)
const repoSkillList = ref<DiscoverableSkill[]>([])
const loadingSkills = ref(false)
const loadingSkillsOperation = ref(false)
const skillSearchQuery = ref('')

const favoriteList = ref<SkillFavoriteItem[]>([])
const loadingFavorites = ref(false)
const loadingFavoritesOperation = ref(false)

const filteredSkillList = computed(() => {
  if (!skillSearchQuery.value) return repoSkillList.value
  const q = skillSearchQuery.value.toLowerCase()
  return repoSkillList.value.filter(s => s.name.toLowerCase().includes(q) || s.directory.toLowerCase().includes(q) || s.description?.toLowerCase().includes(q))
})

async function fetchInstalled() {
  loadingInstalled.value = true
  try {
    installedList.value = await skillsApi.getInstalled()
  } catch (error: any) {
    notify(getErrorMessage(error, t('skills.msg.loadFailed')), 'error')
  } finally {
    loadingInstalled.value = false
  }
}
async function fetchRepos() {
  loadingRepos.value = true
  try {
    repoList.value = await skillsApi.getRepos()
  } catch (error: any) {
    notify(getErrorMessage(error, t('skills.msg.loadFailed')), 'error')
  } finally {
    loadingRepos.value = false
  }
}
async function fetchFavorites() {
  loadingFavorites.value = true
  try {
    favoriteList.value = await skillsApi.getFavorites()
  } catch (error: any) {
    notify(getErrorMessage(error, t('skills.msg.loadFailed')), 'error')
  } finally {
    loadingFavorites.value = false
  }
}
async function fetchSharedGroups() {
  try {
    sharedGroups.value = await skillsApi.getSharedGroups()
  } catch {
    sharedGroups.value = []
  }
}
function getSharedGroupsForCli(cliType: CliType): SkillSharedDirGroup[] {
  return sharedGroups.value.filter(group => group.cli_types.includes(cliType))
}
function formatSharedGroupSummary(groups: SkillSharedDirGroup[]): { dir: string; agents: string } {
  const dirs = [...new Set(groups.map(group => group.directory))]
  const agentIds = [...new Set(groups.flatMap(group => group.cli_types))]
  const sep = locale.value.startsWith('zh') ? '、' : ', '
  return {
    dir: dirs.join(', '),
    agents: agentIds.map(id => agentStore.get(id)?.name || id).join(sep)
  }
}
async function refreshInstallationState() {
  await Promise.all([fetchInstalled(), fetchFavorites(), fetchRepos(), fetchSharedGroups()])
}
async function refreshCurrentRepoSkillsIfNeeded(repoName?: string) {
  if (!currentRepo.value) return
  if (repoName && currentRepo.value.name !== repoName) return
  await fetchRepoSkills()
}
function handleRepoClick(repo: SkillRepo) {
  currentRepo.value = repo
  fetchRepoSkills()
}
async function handleReinstallRepo(repo: SkillRepo) {
  loadingRepos.value = true
  try {
    await skillsApi.reinstallRepo(repo.name)
    notify(t('skills.msg.reinstallSuccess'))
    await fetchRepos()
    if (currentRepo.value?.name === repo.name) await fetchRepoSkills()
  } catch (error: any) {
    notify(getErrorMessage(error, t('skills.msg.reinstallFailed')), 'error')
  } finally {
    loadingRepos.value = false
  }
}
async function fetchRepoSkills() {
  if (!currentRepo.value) return
  loadingSkills.value = true
  try {
    repoSkillList.value = await skillsApi.discoverRepoSkills(currentRepo.value.name)
  } catch (error: any) {
    notify(getErrorMessage(error, t('skills.msg.loadFailed')), 'error')
  } finally {
    loadingSkills.value = false
  }
}
async function refreshRepoSkills() {
  if (!currentRepo.value) return
  loadingSkills.value = true
  try {
    repoSkillList.value = await skillsApi.reinstallRepo(currentRepo.value.name)
    notify(t('skills.msg.listRefreshed'))
  } catch (error: any) {
    notify(getErrorMessage(error, t('skills.msg.refreshFailed')), 'error')
  } finally {
    loadingSkills.value = false
  }
}
function handleBackToRepos() {
  currentRepo.value = null
  repoSkillList.value = []
  skillSearchQuery.value = ''
}
async function handleCliToggle(skill: InstalledSkill, cliType: CliType, enabled: boolean) {
  const matchedGroups = getSharedGroupsForCli(cliType)
  if (!enabled && matchedGroups.length > 0) {
    const summary = formatSharedGroupSummary(matchedGroups)
    try {
      await confirm(
        t('skills.confirm.disableSharedMsg', {
          name: skill.name,
          dir: summary.dir,
          agents: summary.agents,
        }),
        t('skills.confirm.disableSharedTitle'),
      )
    } catch {
      return
    }
  }
  loadingInstalledOperation.value = true
  try {
    skill.cli_flags = await skillsApi.toggleCli(skill.id, cliType, enabled)
    if (matchedGroups.length > 0) {
      notify(t(enabled ? 'skills.msg.enabledShared' : 'skills.msg.disabledShared', formatSharedGroupSummary(matchedGroups)))
    } else {
      notify(t('skills.msg.updated'))
    }
  } catch (error: any) {
    notify(getErrorMessage(error, t('skills.msg.updateFailed')), 'error')
    await fetchInstalled()
  } finally {
    loadingInstalledOperation.value = false
  }
}
async function handleUninstall(skill: InstalledSkill) {
  try {
    await confirm(t('skills.confirm.uninstallMsg', { name: skill.name }), t('skills.confirm.uninstallTitle'))
    loadingInstalledOperation.value = true
    await skillsApi.uninstall(skill.id)
    notify(t('skills.msg.uninstalled'))
    await Promise.all([refreshInstallationState(), refreshCurrentRepoSkillsIfNeeded(skill.repo?.name)])
  } catch (error: any) {
    if (error !== 'cancel' && error?.toString() !== 'cancel') notify(getErrorMessage(error, t('skills.msg.uninstallFailed')), 'error')
  } finally {
    loadingInstalledOperation.value = false
  }
}
async function handleInstall(skill: DiscoverableSkill, reinstall = false) {
  try {
    if (reinstall) await confirm(t('skills.confirm.reinstallMsg', { name: skill.name }), t('skills.confirm.reinstallTitle'))
    loadingSkillsOperation.value = true
    installingSkillId.value = skill.key
    await skillsApi.install(skill, reinstall)
    notify(reinstall ? t('skills.msg.reinstallSuccess') : t('skills.msg.installSuccess'))
    await Promise.all([refreshInstallationState(), refreshCurrentRepoSkillsIfNeeded(skill.repo.name)])
  } catch (error: any) {
    if (error !== 'cancel' && error?.toString() !== 'cancel') notify(getErrorMessage(error, t('skills.msg.installFailed')), 'error')
  } finally {
    installingSkillId.value = null
    loadingSkillsOperation.value = false
  }
}
async function handleReinstallFromInstalled(skill: InstalledSkill) {
  if (!skill.can_favorite) {
    notify(t('skills.msg.missingRepo'), 'error')
    return
  }
  try {
    await confirm(t('skills.confirm.reinstallSkillMsg', { name: skill.name }), t('skills.confirm.reinstallTitle'))
    loadingInstalledOperation.value = true
    installingSkillId.value = `installed-${skill.id}`
    await skillsApi.reinstall(skill.directory)
    notify(t('skills.msg.reinstallSuccess'))
    await Promise.all([refreshInstallationState(), refreshCurrentRepoSkillsIfNeeded(skill.repo?.name)])
  } catch (error: any) {
    if (error !== 'cancel' && error?.toString() !== 'cancel') notify(getErrorMessage(error, t('skills.msg.reinstallFailed')), 'error')
  } finally {
    installingSkillId.value = null
    loadingInstalledOperation.value = false
  }
}
async function toggleInstalledFavorite(skill: InstalledSkill) {
  loadingInstalledOperation.value = true
  try {
    const isFavorited = await skillsApi.toggleInstalledFavorite(skill.id)
    notify(isFavorited ? t('skills.msg.favorited') : t('skills.msg.unfavorited'))
    await fetchInstalled()
    await fetchFavorites()
  } catch (error: any) {
    notify(getErrorMessage(error, t('common.operationFailed')), 'error')
  } finally {
    loadingInstalledOperation.value = false
  }
}
async function handleInstallFavorite(favorite: SkillFavoriteItem, reinstall = false) {
  try {
    if (reinstall) await confirm(t('skills.confirm.reinstallMsg', { name: favorite.name }), t('skills.confirm.reinstallTitle'))
    loadingFavoritesOperation.value = true
    installingSkillId.value = favorite.key
    if (reinstall) await skillsApi.reinstallFavorite(favorite.key)
    else await skillsApi.installFavorite(favorite.key)
    notify(reinstall ? t('skills.msg.reinstallSuccess') : t('skills.msg.installSuccess'))
    await Promise.all([refreshInstallationState(), refreshCurrentRepoSkillsIfNeeded(favorite.repo.name)])
  } catch (error: any) {
    if (error !== 'cancel' && error?.toString() !== 'cancel') notify(getErrorMessage(error, reinstall ? t('skills.msg.reinstallFailed') : t('skills.msg.installFailed')), 'error')
  } finally {
    installingSkillId.value = null
    loadingFavoritesOperation.value = false
  }
}
async function handleRemoveFavoriteById(favorite: SkillFavoriteItem) {
  loadingFavoritesOperation.value = true
  try {
    await skillsApi.removeFavorite(favorite.key)
    await Promise.all([fetchFavorites(), fetchInstalled()])
    notify(t('skills.msg.removed'))
  } catch (error: any) {
    notify(getErrorMessage(error, t('common.operationFailed')), 'error')
  } finally {
    loadingFavoritesOperation.value = false
  }
}
async function copyDescription(text: string) {
  if (!text) return
  try {
    await navigator.clipboard.writeText(text)
    notify(t('skills.msg.descriptionCopied'))
  } catch {
    notify(t('skills.msg.copyFailed'), 'error')
  }
}
async function handleAddRepo() {
  if (!repoForm.value.url.trim()) {
    notify(t('skills.msg.repoUrlRequired'), 'error')
    return
  }
  const payload = { url: repoForm.value.url.trim() }
  showAddRepoDialog.value = false
  repoForm.value = { url: '' }
  loadingRepos.value = true
  try {
    await skillsApi.addRepo(payload)
    notify(t('skills.msg.added'))
    await fetchRepos()
  } catch (error: any) {
    notify(getErrorMessage(error, t('skills.msg.addFailed')), 'error')
    loadingRepos.value = false
  }
}
async function handleRemoveRepo(repo: SkillRepo) {
  try {
    await confirm(t('skills.confirm.removeRepoMsg', { name: repo.name }), t('skills.confirm.removeRepoTitle'))
    loadingRepos.value = true
    await skillsApi.removeRepo(repo.name)
    notify(t('skills.msg.deleted'))
    await refreshInstallationState()
  } catch (error: any) {
    if (error !== 'cancel' && error?.toString() !== 'cancel') notify(getErrorMessage(error, t('skills.msg.deleteFailed')), 'error')
    loadingRepos.value = false
  }
}

onMounted(() => {
  fetchInstalled()
  fetchSharedGroups()
  fetchRepos()
  fetchFavorites()
})
</script>

<style scoped>
.sk-page { height: 100%; display: flex; flex-direction: column; min-height: 0; margin-top: -16px; }
.sk-tabs { margin-bottom: 16px; flex-shrink: 0; }
.sk-toolbar { display: flex; justify-content: flex-end; margin-bottom: 14px; flex-shrink: 0; }
.sk-body { flex: 1; overflow-y: auto; min-height: 0; }
.sk-empty { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 9px; padding: 60px; color: var(--v2-text-3); }
.sk-empty-t { font-size: var(--v2-fs-base); font-weight: var(--v2-fw-medium); color: var(--v2-text-2); }
.sk-inline { margin-left: 8px; }
.sk-star-on { color: var(--v2-warning); }

.sk-repocard { cursor: pointer; transition: transform 0.16s ease, box-shadow 0.16s ease; }
.sk-repocard:hover { box-shadow: var(--v2-shadow-pop); }

.sk-repohead { display: flex; align-items: center; justify-content: space-between; gap: 16px; margin-bottom: 14px; flex-shrink: 0; }
.sk-repohead-l { display: flex; align-items: center; gap: 12px; min-width: 0; }
.sk-repohead-t { font-size: var(--v2-fs-md); font-weight: var(--v2-fw-medium); color: var(--v2-text); }
.sk-repohead-r { display: flex; align-items: center; gap: 8px; }
.sk-search { width: 220px; }

.sk-dlist { padding: 6px 8px; }
.sk-drow { display: flex; align-items: center; gap: 16px; padding: 13px 12px; border-bottom: none; border-radius: var(--v2-r); transition: background 0.15s ease; }
.sk-drow:hover { background: var(--v2-row-hover-bg); }
.sk-drow-icon { width: 32px; height: 32px; border-radius: 8px; background: var(--v2-control-bg); box-shadow: var(--v2-control-shadow); color: var(--v2-text-2); display: flex; align-items: center; justify-content: center; flex-shrink: 0; }
.sk-dinfo { flex: 1; min-width: 0; }
.sk-dname { font-size: var(--v2-fs-sm); font-weight: var(--v2-fw-medium); color: var(--v2-text); }
.sk-ddesc { font-size: var(--v2-fs-sm); color: var(--v2-text-3); margin-top: 3px; cursor: pointer; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.sk-install { flex-shrink: 0; }
.sk-fdesc { font-size: var(--v2-fs-sm); color: var(--v2-text-3); line-height: 1.5; overflow: hidden; text-overflow: ellipsis; display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; }
.v2-ccard-name { display: flex; align-items: center; }
</style>
