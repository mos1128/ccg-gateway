export default {
  cli: {
    title: 'Agent Runtime Configuration',
    configDir: 'Agent Directory',
    configDirPlaceholder: 'Agent config directory',
    restoreDefault: 'Restore Defaults'
  },
  preset: {
    cordisHint: 'Enter YAML keyed by plugin entry ID. While active, each entry receives the complete config here; include custom models or parameters you want to retain.',
    title: 'Global Preset',
    clickToEdit: 'Click to edit configuration',
    editTitle: 'Edit Global Preset - {name}',
    format: 'Format',
    writeMode: {
      merge: 'Merge',
      overwrite: 'Overwrite'
    },
    writeModeTip: {
      title: 'Config Write Mode',
      mergeDesc: 'Only writes the fields that need to change, keeping the existing configuration in the file (such as MCP / plugin toggles).',
      overwriteDesc: 'Replaces managed configuration. Private credential files retain other fields; DSH replaces only settings managed by CCG.'
    }
  },
  backup: {
    title: 'Backup & Sync',
    local: 'Local Backup',
    export: 'Export',
    import: 'Import',
    configure: 'Config',
    webdavSettings: 'WebDAV Settings',
    exportToWebdav: 'Export to WebDAV',
    importFromWebdav: 'Import from WebDAV'
  },
  webdav: {
    url: 'Server URL',
    username: 'Username',
    password: 'Password',
    showPassword: 'Show password',
    hidePassword: 'Hide password',
    testConnection: 'Test Connection',
    testing: 'Testing...',
    saving: 'Saving...'
  },
  webdavList: {
    title: 'Manage WebDAV Backups',
    loading: 'Loading',
    count: '{count} backup file | {count} backup files',
    empty: 'No backup files',
    refreshing: 'Refreshing',
    file: 'Backup File',
    modified: 'Modified',
    size: 'Size',
    actions: 'Actions',
    restore: 'Restore',
    emptyHint: 'No backup files yet. Run "Export to WebDAV" first.'
  },
  timeout: {
    title: 'Request Timeouts',
    streamFirstByte: 'First byte timeout',
    streamIdle: 'Response gap timeout',
    nonStream: 'Non-streaming timeout',
    unitSeconds: 's'
  },
  basic: {
    title: 'Basic Settings',
    launchOnStartup: 'Launch on Startup',
    silentStartup: 'Silent Startup',
    minimizeToTray: 'Minimize to Tray on Close'
  },
  gateway: {
    title: 'Gateway Settings',
    open: 'Open'
  },
  update: {
    accelEnabled: 'Use GitHub acceleration',
    resetDefault: 'Reset to default'
  },
  redaction: {
    title: 'Privacy Redaction',
    manageTitle: 'Privacy Redaction Rules',
    enabledRules: '{count} rule enabled | {count} rules enabled',
    noEnabledRules: 'No rules enabled',
    manage: 'Manage Rules',
    tabs: {
      builtin: 'Built-in Rules',
      custom: 'Custom Rules',
      test: 'Live Test'
    },
    categories: {
      ai_cloud: 'Cloud & AI Keys',
      credentials: 'Generic Credentials',
      database: 'Database URIs',
      config_secrets: 'Config Assignments',
      pii: 'PII & Private Network'
    },
    builtinNames: {
      builtin_anthropic_key: 'Anthropic API Key',
      builtin_openai_key: 'OpenAI API Key',
      builtin_github_token: 'GitHub Token',
      builtin_aws_access_key: 'AWS Access Key',
      builtin_google_api_key: 'Google API Key',
      builtin_aliyun_key: 'Aliyun AccessKey',
      builtin_private_key_pem: 'PEM Private Key',
      builtin_jwt_token: 'JWT Token',
      builtin_bearer_token: 'Authorization Bearer',
      builtin_db_uri_password: 'Database URI Password',
      builtin_kv_secret: 'Config Secret Assignment',
      builtin_private_ipv4: 'Private IPv4 (Format-preserving)',
      builtin_email: 'Email Address (Format-preserving)',
      builtin_cn_phone: 'CN Mobile Phone',
      builtin_cn_id_card: 'CN ID Card'
    },
    custom: {
      fileName: 'custom-rules.txt',
      activeCount: '{count} active',
      placeholder: '# 1. One literal per line (auto-masked with a deterministic placeholder)\norders_prod\nmy-super-secret\n\n# 2. Custom alias (recommended for internal domains or DB names)\ncompany.com => corp.example.com',
      helpTitle: 'Supported line formats (# for comments)',
      helpExactTitle: 'Plain literal (auto deterministic placeholder)',
      helpAliasTitle: 'Custom alias (preserves structure/semantics)',
      helpRegexTitle: 'Advanced: regular expression',
      save: 'Save',
      saved: 'Custom rules saved'
    },
    test: {
      inputPlaceholder: 'Paste text containing keys, DB URIs, or custom words',
      fillSample: 'Load Sample',
      run: 'Run Test',
      maskedLabel: 'Masked (Sent Upstream)',
      restoredLabel: 'Restored (Returned Locally)',
      matchesLabel: 'Matches ({count})',
      noMatch: 'No enabled rules matched',
      sampleText: "Timeout connecting to postgres://admin:MySuperSecret99{'@'}10.0.1.5:5432/orders_prod\nANTHROPIC_API_KEY=sk-ant-api03-abcdefghijklmnopqrstuvwxyz012345\nAuthorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abc123def456ghi789"
    },
    msg: {
      enabled: 'Global redaction enabled; active sessions will rebuild prompt cache once',
      disabled: 'Global redaction disabled; active sessions will rebuild prompt cache once',
      loadFailed: 'Failed to load redaction config',
      testFailed: 'Test failed'
    }
  },
  msg: {
    presetInvalid: 'Invalid configuration format. Fix it before saving.',
    presetSaved: 'Preset configuration saved',
    saveFailed: 'Failed to save',
    updateFailed: 'Failed to update',
    configDirUpdated: 'Agent directory updated',
    timeoutsSaved: 'Request timeouts saved',
    basicSaved: 'Basic settings saved',
    updateSaved: 'Update settings saved',
    webdavSaved: 'WebDAV configuration saved',
    exportSuccess: 'Exported',
    exportFailed: 'Failed to export',
    importConfirm: 'Importing will overwrite all current data. Continue?',
    importSuccess: 'Imported. The app will exit automatically, please reopen it.',
    importFailed: 'Failed to import',
    deleteConfirm: 'Delete the remote backup {filename}?',
    deleted: 'Deleted',
    deleteFailed: 'Failed to delete',
    connectSuccess: 'Connected',
    connectFailed: 'Connection failed',
    syncSuccess: 'Synced: {filename}',
    syncFailed: 'Failed to sync',
    listFailed: 'Failed to load the backup list',
    yamlInvalid: 'YAML format error',
    tomlInvalid: 'TOML format error',
    jsonInvalid: 'Invalid JSON / JSONC format'
  }
}
