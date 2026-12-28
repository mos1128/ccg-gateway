export default {
  cli: {
    title: 'Agent 运行配置',
    configDir: 'Agent 目录',
    configDirPlaceholder: 'Agent 配置目录',
    restoreDefault: '恢复默认'
  },
  preset: {
    cordisHint: '以插件条目 ID 为键填写 YAML 配置。接管期间会替换对应条目的完整配置；需保留的自定义模型或参数请一并填写。',
    title: '全局预设',
    clickToEdit: '点击编辑配置',
    editTitle: '编辑全局预设 - {name}',
    format: '格式化',
    writeMode: {
      merge: '增量合并',
      overwrite: '全量写入'
    },
    writeModeTip: {
      title: '配置写入模式',
      mergeDesc: '只写入需要变更的字段，保留配置文件中已有的其他配置（如 MCP / plugin 开关等配置）。',
      overwriteDesc: '替换受管配置内容。私有凭证文件保留其他字段，DSH 仅替换 CCG 管理的设置。'
    }
  },
  backup: {
    title: '备份与同步',
    local: '本地备份',
    export: '导出',
    import: '导入',
    configure: '配置',
    webdavSettings: 'WebDAV 设置',
    exportToWebdav: '导出到 WebDAV',
    importFromWebdav: '从 WebDAV 导入'
  },
  webdav: {
    url: '服务器地址',
    username: '用户名',
    password: '密码',
    showPassword: '显示密码',
    hidePassword: '隐藏密码',
    testConnection: '测试链接',
    testing: '测试中...',
    saving: '保存中...'
  },
  webdavList: {
    title: '管理 WebDAV 备份',
    loading: '读取中',
    count: '共 {count} 个备份文件',
    empty: '暂无备份文件',
    refreshing: '刷新中',
    file: '备份文件',
    modified: '修改时间',
    size: '大小',
    actions: '操作',
    restore: '恢复',
    emptyHint: '暂无备份文件，请先执行「导出到 WebDAV」'
  },
  timeout: {
    title: '请求超时',
    streamFirstByte: '首字节超时',
    streamIdle: '响应间隔超时',
    nonStream: '非流式超时',
    unitSeconds: '秒'
  },
  basic: {
    title: '基础配置',
    launchOnStartup: '开机自启',
    silentStartup: '静默启动',
    minimizeToTray: '关闭时最小化到托盘'
  },
  gateway: {
    title: '网关设置',
    open: '打开'
  },
  update: {
    accelEnabled: '使用 GitHub 加速',
    resetDefault: '恢复默认'
  },
  redaction: {
    title: '隐私脱敏',
    manageTitle: '隐私脱敏规则',
    enabledRules: '已启用 {count} 条规则',
    noEnabledRules: '未启用规则',
    manage: '管理规则',
    tabs: {
      builtin: '内置规则',
      custom: '自定义规则',
      test: '效果测试'
    },
    categories: {
      ai_cloud: '云厂商与 AI 密钥',
      credentials: '通用加密凭据',
      database: '数据库连接串',
      config_secrets: '配置文件赋值',
      pii: '个人隐私与内网地址'
    },
    builtinNames: {
      builtin_anthropic_key: 'Anthropic API Key',
      builtin_openai_key: 'OpenAI API Key',
      builtin_github_token: 'GitHub Token',
      builtin_aws_access_key: 'AWS Access Key',
      builtin_google_api_key: 'Google API Key',
      builtin_aliyun_key: '阿里云 AccessKey',
      builtin_private_key_pem: 'PEM 私钥块',
      builtin_jwt_token: 'JWT Token',
      builtin_bearer_token: 'Authorization Bearer',
      builtin_db_uri_password: '数据库 URI 密码',
      builtin_kv_secret: '配置文件密码赋值',
      builtin_private_ipv4: '内网 IPv4（保留格式）',
      builtin_email: '邮箱地址（保留格式）',
      builtin_cn_phone: '中国大陆手机号',
      builtin_cn_id_card: '中国大陆身份证号'
    },
    custom: {
      fileName: 'custom-rules.txt',
      activeCount: '{count} 条生效',
      placeholder: '# 1. 每行写一个敏感词（自动替换为固定占位符）\norders_prod\nmy-super-secret\n\n# 2. 指定假名（推荐用于内部域名、库名）\ncompany.com => corp.example.com',
      helpTitle: '支持的行格式（# 开头为注释）',
      helpExactTitle: '敏感词（自动生成确定性占位符）',
      helpAliasTitle: '指定假名（保留域名/结构语义）',
      helpRegexTitle: '高级：正则表达式',
      save: '保存',
      saved: '自定义规则已保存'
    },
    test: {
      inputPlaceholder: '粘贴包含密钥、数据库连接串、自定义词的文本',
      fillSample: '填入示例',
      run: '运行测试',
      maskedLabel: '脱敏后（发往上游）',
      restoredLabel: '还原后（返回本地）',
      matchesLabel: '命中记录（{count}）',
      noMatch: '未命中任何已启用规则',
      sampleText: "连接 postgres://admin:MySuperSecret99{'@'}10.0.1.5:5432/orders_prod 超时\nANTHROPIC_API_KEY=sk-ant-api03-abcdefghijklmnopqrstuvwxyz012345\nAuthorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abc123def456ghi789"
    },
    msg: {
      enabled: '已开启全局脱敏，长对话下一轮将重建一次提示词缓存',
      disabled: '已关闭全局脱敏，长对话下一轮将重建一次提示词缓存',
      loadFailed: '读取脱敏配置失败',
      testFailed: '测试失败'
    }
  },
  msg: {
    presetInvalid: '配置格式错误，请修正后再保存',
    presetSaved: '预设配置已保存',
    saveFailed: '保存失败',
    updateFailed: '更新失败',
    configDirUpdated: 'Agent 目录已更新',
    timeoutsSaved: '请求超时已保存',
    basicSaved: '基础配置已保存',
    updateSaved: '更新设置已保存',
    webdavSaved: 'WebDAV 配置已保存',
    exportSuccess: '导出成功',
    exportFailed: '导出失败',
    importConfirm: '导入将覆盖当前所有数据，确定继续？',
    importSuccess: '导入成功，应用将自动退出，请重新打开应用',
    importFailed: '导入失败',
    deleteConfirm: '确定要删除远程备份 {filename} 吗？',
    deleted: '已删除',
    deleteFailed: '删除失败',
    connectSuccess: '连接成功',
    connectFailed: '连接失败',
    syncSuccess: '同步成功: {filename}',
    syncFailed: '同步失败',
    listFailed: '读取备份列表失败',
    yamlInvalid: 'YAML 格式错误',
    tomlInvalid: 'TOML 格式错误',
    jsonInvalid: 'JSON / JSONC 格式错误'
  }
}
