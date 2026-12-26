use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, RwLock};

use aho_corasick::{AhoCorasick, AhoCorasickBuilder, MatchKind};
use regex::Regex;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

use crate::db::models::{RedactionMatchItem, RedactionRule};

/// 单次请求内的占位符 -> 原文映射表。
pub type RedactionMap = HashMap<String, String>;

const RECENT_VAULT_CAP: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FilterMode {
    None,
    KvLiteral,
}

impl FilterMode {
    fn from_db(value: &str) -> Self {
        match value.trim() {
            "kv_literal" => Self::KvLiteral,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone)]
struct CompiledExactRule {
    name: String,
    replacement: String,
}

#[derive(Debug, Clone)]
struct CompiledRegexRule {
    name: String,
    regex: Regex,
    replacement: String,
    filter_mode: FilterMode,
    has_capture_groups: bool,
}

#[derive(Debug, Clone)]
struct AcceptedSpan {
    start: usize,
    end: usize,
    placeholder: String,
    original: String,
    rule_name: String,
}

/// 进程内脱敏引擎快照，无锁读取、规则变更时原子替换。
pub struct RedactionEngine {
    global_enabled: bool,
    salt: String,
    exact_ac: Option<AhoCorasick>,
    exact_rules: Vec<CompiledExactRule>,
    regex_rules: Vec<CompiledRegexRule>,
}

impl Default for RedactionEngine {
    fn default() -> Self {
        Self {
            global_enabled: false,
            salt: String::new(),
            exact_ac: None,
            exact_rules: Vec::new(),
            regex_rules: Vec::new(),
        }
    }
}

impl RedactionEngine {
    pub fn from_rules(global_enabled: bool, salt: String, rules: &[RedactionRule]) -> Self {
        let mut exact_patterns = Vec::new();
        let mut exact_rules = Vec::new();
        let mut regex_rules = Vec::new();

        for rule in rules {
            if rule.enabled == 0 {
                continue;
            }
            let pattern = rule.pattern.as_str();
            if pattern.is_empty() {
                continue;
            }
            match rule.kind.as_str() {
                "exact" => {
                    exact_patterns.push(pattern.to_string());
                    exact_rules.push(CompiledExactRule {
                        name: rule.name.clone(),
                        replacement: rule.replacement.trim().to_string(),
                    });
                }
                "regex" => match Regex::new(pattern) {
                    Ok(regex) => {
                        let has_capture_groups = regex.captures_len() > 1;
                        regex_rules.push(CompiledRegexRule {
                            name: rule.name.clone(),
                            regex,
                            replacement: rule.replacement.clone(),
                            filter_mode: FilterMode::from_db(&rule.filter_mode),
                            has_capture_groups,
                        });
                    }
                    Err(error) => {
                        tracing::warn!(rule = %rule.name, %error, "跳过无法编译的脱敏正则规则");
                    }
                },
                other => {
                    tracing::warn!(rule = %rule.name, kind = %other, "跳过未知类型的脱敏规则");
                }
            }
        }

        let exact_ac = if exact_patterns.is_empty() {
            None
        } else {
            AhoCorasickBuilder::new()
                .match_kind(MatchKind::LeftmostLongest)
                .build(&exact_patterns)
                .ok()
        };

        Self {
            global_enabled,
            salt,
            exact_ac,
            exact_rules,
            regex_rules,
        }
    }

    pub fn global_enabled(&self) -> bool {
        self.global_enabled
    }

    pub fn has_active_rules(&self) -> bool {
        self.exact_ac.is_some() || !self.regex_rules.is_empty()
    }

    pub fn is_active_for_provider(&self, provider_mode: &str) -> bool {
        is_active_for_provider(self.global_enabled, provider_mode)
    }

    /// 单次非重叠扫描脱敏：精确词表优先于正则，长词优先于短词，避免二次递归替换。
    pub fn mask_text<'a>(
        &self,
        text: &'a str,
        map: &mut RedactionMap,
        mut record_matches: Option<&mut Vec<RedactionMatchItem>>,
    ) -> Cow<'a, str> {
        if text.is_empty() || !self.has_active_rules() {
            return Cow::Borrowed(text);
        }

        let mut accepted: Vec<AcceptedSpan> = Vec::new();

        // 1. 精确词表优先（LeftmostLongest）
        if let Some(ref ac) = self.exact_ac {
            for m in ac.find_iter(text) {
                let start = m.start();
                let end = m.end();
                let original = &text[start..end];
                if looks_like_placeholder(original) || map.contains_key(original) {
                    continue;
                }
                let rule = &self.exact_rules[m.pattern().as_usize()];
                let placeholder =
                    self.build_exact_placeholder(&rule.replacement, original, map);
                accepted.push(AcceptedSpan {
                    start,
                    end,
                    placeholder,
                    original: original.to_string(),
                    rule_name: rule.name.clone(),
                });
            }
        }

        // 2. 正则规则按优先级依次收集非重叠匹配
        for rule in &self.regex_rules {
            for caps in rule.regex.captures_iter(text) {
                let target = if rule.has_capture_groups {
                    (1..caps.len()).find_map(|idx| caps.get(idx))
                } else {
                    caps.get(0)
                };
                let Some(m) = target else {
                    continue;
                };
                let start = m.start();
                let end = m.end();
                if start == end || overlaps_any(&accepted, start, end) {
                    continue;
                }
                let original = &text[start..end];
                if looks_like_placeholder(original) || map.contains_key(original) {
                    continue;
                }
                if rule.filter_mode == FilterMode::KvLiteral && is_kv_false_positive(original) {
                    continue;
                }
                let placeholder =
                    self.build_regex_placeholder(&rule.replacement, original, map);
                accepted.push(AcceptedSpan {
                    start,
                    end,
                    placeholder,
                    original: original.to_string(),
                    rule_name: rule.name.clone(),
                });
            }
        }

        if accepted.is_empty() {
            return Cow::Borrowed(text);
        }

        accepted.sort_by_key(|span| span.start);

        let mut output = String::with_capacity(text.len());
        let mut cursor = 0usize;
        for span in accepted {
            if span.start < cursor {
                continue;
            }
            output.push_str(&text[cursor..span.start]);
            output.push_str(&span.placeholder);
            map.entry(span.placeholder.clone())
                .or_insert_with(|| span.original.clone());
            if let Some(ref mut matches) = record_matches {
                matches.push(RedactionMatchItem {
                    rule_name: span.rule_name,
                    placeholder: span.placeholder,
                    original: span.original,
                });
            }
            cursor = span.end;
        }
        output.push_str(&text[cursor..]);
        Cow::Owned(output)
    }

    /// 只读检测文本是否包含任意命中当前规则的敏感内容（用于历史思考块安全判定）。
    pub fn contains_secret(&self, text: &str) -> bool {
        if text.is_empty() || !self.has_active_rules() {
            return false;
        }
        if let Some(ref ac) = self.exact_ac {
            for m in ac.find_iter(text) {
                let matched = &text[m.start()..m.end()];
                if !looks_like_placeholder(matched) {
                    return true;
                }
            }
        }
        for rule in &self.regex_rules {
            for caps in rule.regex.captures_iter(text) {
                let target = if rule.has_capture_groups {
                    (1..caps.len()).find_map(|idx| caps.get(idx))
                } else {
                    caps.get(0)
                };
                let Some(m) = target else {
                    continue;
                };
                let matched = &text[m.start()..m.end()];
                if matched.is_empty() || looks_like_placeholder(matched) {
                    continue;
                }
                if rule.filter_mode == FilterMode::KvLiteral && is_kv_false_positive(matched) {
                    continue;
                }
                return true;
            }
        }
        false
    }

    fn hash_bytes(&self, original: &str) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update(self.salt.as_bytes());
        hasher.update(b"\0");
        hasher.update(original.as_bytes());
        hasher.finalize().into()
    }

    fn hash8_upper(&self, original: &str) -> String {
        let digest = self.hash_bytes(original);
        format!(
            "{:02X}{:02X}{:02X}{:02X}",
            digest[0], digest[1], digest[2], digest[3]
        )
    }

    fn build_exact_placeholder(
        &self,
        template: &str,
        original: &str,
        map: &RedactionMap,
    ) -> String {
        if template.is_empty() {
            return format!("CCGMASK_VAL_{}", self.hash8_upper(original));
        }
        if template.contains("{ipv4}") {
            return self.build_ipv4_placeholder(original, map);
        }
        if template.contains("{hash}") {
            return template.replace("{hash}", &self.hash8_upper(original));
        }
        template.to_string()
    }

    fn build_regex_placeholder(
        &self,
        template: &str,
        original: &str,
        map: &RedactionMap,
    ) -> String {
        let trimmed = template.trim();
        if trimmed.is_empty() {
            return format!("CCGMASK_SECRET_{}", self.hash8_upper(original));
        }
        if trimmed.contains("{ipv4}") {
            let ip = self.build_ipv4_placeholder(original, map);
            return trimmed.replace("{ipv4}", &ip);
        }
        if template.contains("{hash}") {
            return template.replace("{hash}", &self.hash8_upper(original));
        }
        format!("{}_{}", trimmed, self.hash8_upper(original))
    }

    /// 确定性 RFC 2544 保留网段 IPv4（198.18.x.y），冲突时顺延尾段。
    fn build_ipv4_placeholder(&self, original: &str, map: &RedactionMap) -> String {
        let digest = self.hash_bytes(original);
        let mut b2 = digest[0];
        let mut b3 = (digest[1] % 254) + 1;
        for _ in 0..256u16 {
            let candidate = format!("198.18.{}.{}", b2, b3);
            match map.get(&candidate) {
                Some(existing) if existing != original => {
                    b3 = (b3 % 254) + 1;
                    if b3 == (digest[1] % 254) + 1 {
                        b2 = b2.wrapping_add(1);
                    }
                }
                _ => return candidate,
            }
        }
        format!("198.18.{}.{}", digest[0], (digest[1] % 254) + 1)
    }
}

fn overlaps_any(spans: &[AcceptedSpan], start: usize, end: usize) -> bool {
    spans.iter().any(|s| start < s.end && end > s.start)
}

fn looks_like_placeholder(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.contains("ccgmask") || lower.contains("example.invalid")
}

fn is_kv_false_positive(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.len() < 6 {
        return true;
    }
    if trimmed.starts_with('$')
        || trimmed.starts_with("{{")
        || trimmed.starts_with('<')
        || trimmed.starts_with('%')
        || trimmed.starts_with('#')
    {
        return true;
    }
    if trimmed.contains('(')
        || trimmed.contains(')')
        || trimmed.contains("::")
        || trimmed.contains("->")
    {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    const CODE_PREFIXES: &[&str] = &[
        "process.env",
        "os.getenv",
        "os.environ",
        "env.",
        "req.",
        "res.",
        "ctx.",
        "self.",
        "this.",
        "config.",
        "cfg.",
        "props.",
        "args.",
        "params.",
        "options.",
        "opts.",
        "data.",
        "body.",
        "settings.",
        "input.",
        "payload.",
        "state.",
        "app.",
    ];
    if CODE_PREFIXES.iter().any(|prefix| lower.starts_with(prefix)) {
        return true;
    }
    const PLACEHOLDERS: &[&str] = &[
        "true",
        "false",
        "null",
        "none",
        "undefined",
        "example",
        "changeme",
        "change_me",
        "change-me",
        "placeholder",
        "your_password",
        "your-password",
        "your_secret",
        "your-secret",
        "your_api_key",
        "your-api-key",
        "your_token",
        "your-token",
        "password",
        "passwd",
        "secret",
        "api_key",
        "apikey",
        "token",
        "testing",
        "dummy",
        "sample",
        "redacted",
        "masked",
    ];
    if PLACEHOLDERS.contains(&lower.as_str()) {
        return true;
    }
    if trimmed.bytes().all(|b| b == b'*' || b == b'x' || b == b'X' || b == b'.') {
        return true;
    }
    false
}

pub fn is_active_for_provider(global_enabled: bool, provider_mode: &str) -> bool {
    match provider_mode.trim() {
        "force_on" => true,
        "force_off" => false,
        _ => global_enabled,
    }
}

struct AcMatcher {
    ac: AhoCorasick,
    originals: Vec<String>,
    keys: Vec<String>,
    max_key_len: usize,
}

impl AcMatcher {
    fn build(pairs: Vec<(String, String)>) -> Option<Self> {
        if pairs.is_empty() {
            return None;
        }
        let mut keys = Vec::with_capacity(pairs.len());
        let mut originals = Vec::with_capacity(pairs.len());
        let mut max_key_len = 0usize;

        for (key, original) in pairs {
            if key.is_empty() || key == original {
                continue;
            }
            max_key_len = max_key_len.max(key.len());
            keys.push(key);
            originals.push(original);
        }
        if keys.is_empty() {
            return None;
        }

        let ac = AhoCorasickBuilder::new()
            .match_kind(MatchKind::LeftmostLongest)
            .build(&keys)
            .ok()?;

        Some(Self {
            ac,
            originals,
            keys,
            max_key_len,
        })
    }

    fn replace_complete(&self, input: &str, escape_output: bool) -> (String, bool) {
        if input.is_empty() {
            return (String::new(), false);
        }
        let mut changed = false;
        let mut output = String::with_capacity(input.len());
        self.ac.replace_all_with(input, &mut output, |mat, _, dst| {
            let idx = mat.pattern().as_usize();
            let original = &self.originals[idx];
            if escape_output {
                dst.push_str(&json_escape_inner(original));
            } else {
                dst.push_str(original);
            }
            changed = true;
            true
        });
        (output, changed)
    }

    /// 流式增量扫描并还原 `buf` 中已确定不会被后续分片推翻的占位符。
    ///
    /// 与整段 `LeftmostLongest` 严格等价：只有当匹配起点落在 `hold_start` 之前时才提交，
    /// 否则在 `hold_start` 处停下并把可能继续变长或形成更靠左匹配的尾巴留在 `buf` 中。
    /// 所有索引均作用于未转义的原始 `buf`，已还原明文仅写入返回值，绝不回灌 `buf`。
    fn push_streaming(&self, buf: &mut String, escape_output: bool) -> String {
        if buf.is_empty() {
            return String::new();
        }
        let tail_min = buf.len().saturating_sub(self.max_key_len.saturating_sub(1));
        let mut output = String::with_capacity(buf.len());
        let mut cursor = 0usize;
        let mut stopped_early = false;

        for mat in self.ac.find_iter(buf.as_str()) {
            if mat.start() < cursor {
                continue;
            }
            if mat.start() >= tail_min {
                let hold_len = self.longest_prefix_suffix_len(&buf[cursor..]);
                let hold_start = buf.len() - hold_len;
                if mat.start() >= hold_start {
                    output.push_str(&buf[cursor..hold_start]);
                    cursor = hold_start;
                    stopped_early = true;
                    break;
                }
            }
            output.push_str(&buf[cursor..mat.start()]);
            let original = &self.originals[mat.pattern().as_usize()];
            if escape_output {
                output.push_str(&json_escape_inner(original));
            } else {
                output.push_str(original);
            }
            cursor = mat.end();
        }

        if !stopped_early {
            let hold_len = self.longest_prefix_suffix_len(&buf[cursor..]);
            let safe_end = buf.len() - hold_len;
            output.push_str(&buf[cursor..safe_end]);
            cursor = safe_end;
        }

        if cursor == buf.len() {
            buf.clear();
        } else if cursor > 0 {
            buf.drain(..cursor);
        }
        output
    }

    /// 返回 `text` 末尾最长可能是某个占位符真前缀的字节数（按 UTF-8 字符边界对齐）。
    fn longest_prefix_suffix_len(&self, text: &str) -> usize {
        if text.is_empty() || self.max_key_len <= 1 {
            return 0;
        }
        let min_start = text.len().saturating_sub(self.max_key_len - 1);
        for (idx, _) in text.char_indices() {
            if idx < min_start {
                continue;
            }
            let suffix = &text[idx..];
            if self
                .keys
                .iter()
                .any(|key| key.len() > suffix.len() && key.starts_with(suffix))
            {
                return suffix.len();
            }
        }
        0
    }
}

/// 响应还原器：基于 Aho-Corasick 最长匹配一次扫描还原所有占位符。
/// 当存在含 `\n` / `\` / `"` 等 JSON 需转义字符的占位符 Key 时，额外构建全量转义匹配器
/// 以覆盖流式工具参数 JSON 片段与非结构化参数兜底还原。
pub struct UnmaskResolver {
    plain: AcMatcher,
    escaped: Option<AcMatcher>,
}

impl UnmaskResolver {
    pub fn from_map(map: &RedactionMap) -> Option<Self> {
        if map.is_empty() {
            return None;
        }
        let pairs: Vec<(String, String)> = map
            .iter()
            .filter(|(k, v)| !k.is_empty() && k.as_str() != v.as_str())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let plain = AcMatcher::build(pairs)?;
        let needs_escaped = plain.keys.iter().any(|k| json_escape_inner(k) != *k);
        let escaped = needs_escaped.then(|| {
            let escaped_pairs = plain
                .keys
                .iter()
                .zip(plain.originals.iter())
                .map(|(k, v)| (json_escape_inner(k), json_escape_inner(v)))
                .collect();
            AcMatcher::build(escaped_pairs)
        }).flatten();

        Some(Self { plain, escaped })
    }

    pub fn replace_complete(&self, input: &str, escape_json_inner: bool) -> (String, bool) {
        if escape_json_inner {
            if let Some(ref esc) = self.escaped {
                return esc.replace_complete(input, false);
            }
            return self.plain.replace_complete(input, true);
        }
        self.plain.replace_complete(input, false)
    }

    pub fn push_streaming(&self, buf: &mut String, escape_json_inner: bool) -> String {
        if escape_json_inner {
            if let Some(ref esc) = self.escaped {
                return esc.push_streaming(buf, false);
            }
            return self.plain.push_streaming(buf, true);
        }
        self.plain.push_streaming(buf, false)
    }

    /// 返回 `text` 末尾最长可能是某个占位符真前缀的字节数（按 UTF-8 字符边界对齐）。
    pub fn longest_prefix_suffix_len(&self, text: &str) -> usize {
        self.plain.longest_prefix_suffix_len(text)
    }
}

/// 将字符串序列化为 JSON 字符串内容（去掉首尾双引号）。
pub fn json_escape_inner(value: &str) -> String {
    match serde_json::to_string(value) {
        Ok(quoted) if quoted.len() >= 2 => quoted[1..quoted.len() - 1].to_string(),
        _ => value.to_string(),
    }
}

/// 流式文本占位符滑动缓冲区：遇到疑似占位符前缀时扣留尾巴，其余立即放行。
pub struct TextUnmaskBuffer {
    buf: String,
    escape_json_inner: bool,
}

impl TextUnmaskBuffer {
    pub fn new(escape_json_inner: bool) -> Self {
        Self {
            buf: String::new(),
            escape_json_inner,
        }
    }

    pub fn push(&mut self, delta: &str, resolver: &UnmaskResolver) -> String {
        if delta.is_empty() {
            return String::new();
        }
        self.buf.push_str(delta);
        resolver.push_streaming(&mut self.buf, self.escape_json_inner)
    }

    pub fn flush(&mut self, resolver: &UnmaskResolver) -> String {
        if self.buf.is_empty() {
            return String::new();
        }
        let pending = std::mem::take(&mut self.buf);
        let (replaced, _) = resolver.replace_complete(&pending, self.escape_json_inner);
        replaced
    }

    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }
}

/// 纯内存有界最近映射表（兜底历史裁剪后的极少数还原需求，退出即焚）。
struct RecentVault {
    order: VecDeque<String>,
    map: HashMap<String, String>,
}

impl RecentVault {
    fn new() -> Self {
        Self {
            order: VecDeque::new(),
            map: HashMap::new(),
        }
    }

    fn record(&mut self, entries: &RedactionMap) {
        for (placeholder, original) in entries {
            if self.map.contains_key(placeholder) {
                self.map.insert(placeholder.clone(), original.clone());
                continue;
            }
            if self.order.len() >= RECENT_VAULT_CAP {
                if let Some(oldest) = self.order.pop_front() {
                    self.map.remove(&oldest);
                }
            }
            self.order.push_back(placeholder.clone());
            self.map.insert(placeholder.clone(), original.clone());
        }
    }
}

/// 全局共享脱敏运行时。
pub struct RedactionRuntime {
    engine: RwLock<Arc<RedactionEngine>>,
    recent_vault: Mutex<RecentVault>,
}

impl Default for RedactionRuntime {
    fn default() -> Self {
        Self {
            engine: RwLock::new(Arc::new(RedactionEngine::default())),
            recent_vault: Mutex::new(RecentVault::new()),
        }
    }
}

impl RedactionRuntime {
    pub async fn load(db: &SqlitePool) -> Result<Self, sqlx::Error> {
        let runtime = Self::default();
        runtime.reload(db).await?;
        Ok(runtime)
    }

    pub async fn reload(&self, db: &SqlitePool) -> Result<(), sqlx::Error> {
        let (enabled, salt): (i64, String) =
            sqlx::query_as("SELECT redaction_enabled, redaction_salt FROM gateway_settings WHERE id = 1")
                .fetch_one(db)
                .await?;
        let rules = sqlx::query_as::<_, RedactionRule>(
            "SELECT * FROM redaction_rules ORDER BY sort_order, id",
        )
        .fetch_all(db)
        .await?;
        let engine = Arc::new(RedactionEngine::from_rules(enabled != 0, salt, &rules));
        *self
            .engine
            .write()
            .unwrap_or_else(|err| err.into_inner()) = engine;
        Ok(())
    }

    pub fn snapshot(&self) -> Arc<RedactionEngine> {
        self.engine
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .clone()
    }

    pub fn record_recent(&self, entries: &RedactionMap) {
        if entries.is_empty() {
            return;
        }
        let mut vault = self
            .recent_vault
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        vault.record(entries);
    }

    /// 合并本次请求映射与内存最近映射构造还原器；两者皆空时返回 None 实现零开销跳过。
    pub fn build_unmask_resolver(&self, request_map: &RedactionMap) -> Option<Arc<UnmaskResolver>> {
        let vault = self
            .recent_vault
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        if request_map.is_empty() && vault.map.is_empty() {
            return None;
        }
        let mut merged = vault.map.clone();
        for (k, v) in request_map {
            merged.insert(k.clone(), v.clone());
        }
        drop(vault);
        UnmaskResolver::from_map(&merged).map(Arc::new)
    }
}
