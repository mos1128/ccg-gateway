export default {
  addPrompt: '添加提示词',
  editPrompt: '编辑提示词',
  name: '提示词名称',
  namePlaceholder: '例如：单元测试生成器',
  content: '提示词内容',
  contentPlaceholder: '请输入提示词内容...',
  requiredFields: '请填写完整的必填项',
  addSuccess: '添加成功',
  updateSuccess: '更新成功',
  updated: '已更新',
  deleted: '已删除',
  updateFailed: '更新失败',
  deleteFailed: '删除失败',
  deleteConfirm: '确定删除提示词 "{name}"?',
  deleteConfirmTitle: '确认删除',
  writeMode: {
    merge: '增量合并',
    overwrite: '全量写入'
  },
  writeModeTip: {
    title: '写入模式',
    mergeDesc: '仅通过注释标记块写入或更新受管片段，保留目标文件中你手写的其他内容。',
    overwriteDesc: '直接用当前提示词替换目标文件的完整内容（WorkBuddy 替换 customPrompt 字段）。'
  }
}
