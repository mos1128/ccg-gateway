export type CodeLanguage = 'json' | 'jsonc' | 'yaml' | 'cordis_yaml' | 'toml' | 'env' | 'redaction'

export type CodeTokenKind =
  | 'key'
  | 'string'
  | 'number'
  | 'bool'
  | 'comment'
  | 'punct'
  | 'section'
  | 'plain'

export interface CodeToken {
  type: CodeTokenKind
  text: string
}

function pushPlaceholderTokens(text: string, tokens: CodeToken[]) {
  const re = /(\{(?:hash|ipv4)\})/g
  let last = 0
  let match: RegExpExecArray | null
  while ((match = re.exec(text)) !== null) {
    if (match.index > last) tokens.push({ type: 'string', text: text.slice(last, match.index) })
    tokens.push({ type: 'number', text: match[0] })
    last = match.index + match[0].length
  }
  if (last < text.length) tokens.push({ type: 'string', text: text.slice(last) })
}

export function tokenizeCodeLine(line: string, language?: string | null): CodeToken[] {
  if (!line) return []
  const tokens: CodeToken[] = []

  if (language === 'redaction') {
    const trimmed = line.trimStart()
    const indent = line.slice(0, line.length - trimmed.length)
    if (indent) tokens.push({ type: 'plain', text: indent })
    if (trimmed.startsWith('#')) {
      tokens.push({ type: 'comment', text: trimmed })
      return tokens
    }
    let body = trimmed
    if (body.startsWith('regex:')) {
      tokens.push({ type: 'bool', text: 'regex:' })
      body = body.slice(6)
    }
    const arrowIdx = body.indexOf('=>')
    if (arrowIdx !== -1) {
      const lhs = body.slice(0, arrowIdx)
      const rhs = body.slice(arrowIdx + 2)
      if (lhs) tokens.push({ type: 'key', text: lhs })
      tokens.push({ type: 'section', text: '=>' })
      if (rhs) pushPlaceholderTokens(rhs, tokens)
      return tokens
    }
    if (body) tokens.push({ type: 'key', text: body })
    return tokens
  }

  if (language === 'yaml' || language === 'cordis_yaml' || language === 'toml' || language === 'env') {
    const trimmed = line.trimStart()
    const indent = line.slice(0, line.length - trimmed.length)
    if (indent) tokens.push({ type: 'plain', text: indent })
    if (trimmed.startsWith('#')) {
      tokens.push({ type: 'comment', text: trimmed })
      return tokens
    }
    if (language === 'toml' && /^\[[^\]]+\]/.test(trimmed)) {
      tokens.push({ type: 'section', text: trimmed })
      return tokens
    }
    const kv = language === 'toml' || language === 'env'
      ? trimmed.match(/^([A-Za-z0-9_.-]+)(\s*=\s*)(.*)$/)
      : trimmed.match(/^(-?\s*["']?[A-Za-z0-9_./@-]+["']?)(:\s*)(.*)$/)
    if (kv) {
      tokens.push({ type: 'key', text: kv[1] })
      tokens.push({ type: 'punct', text: kv[2] })
      const val = kv[3]
      if (val) {
        if (/^["'].*["']$/.test(val.trim())) tokens.push({ type: 'string', text: val })
        else if (/^-?\d+(\.\d+)?$/.test(val.trim())) tokens.push({ type: 'number', text: val })
        else if (/^(true|false|null|~)$/i.test(val.trim())) tokens.push({ type: 'bool', text: val })
        else tokens.push({ type: language === 'env' ? 'string' : 'plain', text: val })
      }
      return tokens
    }
    tokens.push({ type: 'plain', text: trimmed })
    return tokens
  }

  // JSON / JSONC
  const regex = /(\/\/.*$|"(?:\\.|[^"\\])*"(?=\s*:)|"(?:\\.|[^"\\])*"|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?|\b(?:true|false|null)\b|[{}\[\]:,])/g
  let last = 0
  let match: RegExpExecArray | null
  while ((match = regex.exec(line)) !== null) {
    if (match.index > last) tokens.push({ type: 'plain', text: line.slice(last, match.index) })
    const text = match[0]
    if (text.startsWith('//')) {
      tokens.push({ type: 'comment', text })
    } else if (text.startsWith('"')) {
      const rest = line.slice(match.index + text.length)
      tokens.push({ type: /^\s*:/.test(rest) ? 'key' : 'string', text })
    } else if (/^[{}\[\]:,]$/.test(text)) {
      tokens.push({ type: 'punct', text })
    } else if (/^(true|false|null)$/.test(text)) {
      tokens.push({ type: 'bool', text })
    } else {
      tokens.push({ type: 'number', text })
    }
    last = match.index + text.length
  }
  if (last < line.length) tokens.push({ type: 'plain', text: line.slice(last) })
  return tokens
}
