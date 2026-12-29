export default {
  tabs: {
    skills: 'Skills',
    repos: 'Repositories',
    favorites: 'Favorites'
  },
  invalid: 'Unavailable',
  favorite: 'Add to Favorites',
  unfavorite: 'Remove from Favorites',
  removeFavorite: 'Remove from Favorites',
  install: 'Install',
  installing: 'Installing…',
  reinstall: 'Reinstall',
  uninstall: 'Uninstall',
  searchPlaceholder: 'Search…',
  repo: {
    add: 'Add Repository',
    addTitle: 'Add Skill Repository',
    url: 'Repository URL',
    urlPlaceholder: 'owner/repo or local path',
    urlHint: 'Supports GitHub repository URLs or local directory paths.',
    back: 'Back'
  },
  empty: {
    installedTitle: 'No skills installed yet',
    installedDesc: 'Install skills from Repositories or Favorites, then enable them to apply to Agents',
    noMatch: 'No matching results',
    repoEmpty: 'No Skills in this repository',
    favoritesTitle: 'No favorite skills yet',
    favoritesDesc: 'Favorites keep their source repository so you can install them anytime with one click'
  },
  confirm: {
    uninstallTitle: 'Confirm Uninstall',
    uninstallMsg: 'Uninstall skill "{name}"?',
    reinstallTitle: 'Confirm Reinstall',
    reinstallMsg: 'Reinstall "{name}"? (will update to the latest version)',
    reinstallSkillMsg: 'Reinstall skill "{name}"?',
    removeRepoTitle: 'Confirm Delete',
    removeRepoMsg: 'Delete repository "{name}" and uninstall all skills installed from it?',
    disableSharedTitle: 'Confirm Disable Shared Skill',
    disableSharedMsg: '{agents} share directory {dir}. Disabling will turn off "{name}" for all of them. Continue?'
  },
  msg: {
    loadFailed: 'Failed to load',
    installSuccess: 'Installed',
    installFailed: 'Failed to install',
    reinstallSuccess: 'Reinstalled',
    reinstallFailed: 'Failed to reinstall',
    missingRepo: 'Missing repository information, cannot reinstall',
    uninstalled: 'Uninstalled',
    uninstallFailed: 'Failed to uninstall',
    listRefreshed: 'Latest list loaded',
    refreshFailed: 'Failed to refresh',
    updated: 'Updated',
    enabledShared: 'Enabled (shared directory {dir}, synced to {agents})',
    disabledShared: 'Disabled (shared directory {dir}, synced to {agents})',
    updateFailed: 'Failed to update',
    favorited: 'Added to Favorites',
    unfavorited: 'Removed from Favorites',
    removed: 'Removed',
    descriptionCopied: 'Description copied',
    copyFailed: 'Failed to copy',
    repoUrlRequired: 'Please enter a repository URL',
    added: 'Added',
    addFailed: 'Failed to add',
    deleted: 'Deleted',
    deleteFailed: 'Failed to delete'
  }
}
