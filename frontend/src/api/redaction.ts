import { invoke } from './tauri-bridge'
import type {
  RedactionConfig,
  RedactionRule,
  RedactionRuleUpdate,
  RedactionTestResult,
} from '@/types/models'

export const redactionApi = {
  getConfig: async (): Promise<RedactionConfig> => {
    return invoke<RedactionConfig>('get_redaction_config')
  },
  setEnabled: async (enabled: boolean): Promise<void> => {
    await invoke('set_redaction_enabled', { enabled })
  },
  updateRule: async (id: number, input: RedactionRuleUpdate): Promise<RedactionRule> => {
    return invoke<RedactionRule>('update_redaction_rule', { id, input })
  },
  saveCustomRules: async (text: string): Promise<RedactionConfig> => {
    return invoke<RedactionConfig>('save_custom_redaction_rules', { text })
  },
  test: async (text: string): Promise<RedactionTestResult> => {
    return invoke<RedactionTestResult>('test_redaction', { text })
  },
}
