use std::collections::HashSet;

use regex::Regex;

use crate::db::models::RedactionRule;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCustomRule {
    pub name: String,
    pub kind: &'static str,
    pub pattern: String,
    pub replacement: String,
}

/// 解析多行自定义脱敏规则文本。
///
/// 支持三种行语法（`#` 开头或空行忽略）：
/// 1. `regex:<pattern>` 或 `regex:<pattern> => <replacement>`（编译失败返回带行号的错误）
/// 2. `<exact_word> => <replacement>`
/// 3. 普通精确词
pub fn parse_custom_rules_text(text: &str) -> Result<Vec<ParsedCustomRule>, String> {
    let mut rules = Vec::new();
    let mut seen: HashSet<(&'static str, String)> = HashSet::new();

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        // 1. regex: 语法
        if let Some(rest) = strip_regex_prefix(line) {
            let (pattern, replacement) = match rest.split_once(" => ") {
                Some((p, r)) => (p.trim(), r.trim()),
                None => (rest.trim(), ""),
            };
            if pattern.is_empty() {
                continue;
            }
            if let Err(err) = Regex::new(pattern) {
                return Err(crate::tr!("err.redaction.line_invalid_regex", line_no, err));
            }
            if seen.insert(("regex", pattern.to_string())) {
                rules.push(ParsedCustomRule {
                    name: format!("L{}: regex", line_no),
                    kind: "regex",
                    pattern: pattern.to_string(),
                    replacement: replacement.to_string(),
                });
            }
            continue;
        }

        // 2. 精确词别名：原词 => 占位符
        if let Some((raw_pat, raw_repl)) = line.split_once(" => ") {
            let pattern = raw_pat.trim();
            if pattern.is_empty() {
                continue;
            }
            let replacement = raw_repl.trim();
            if seen.insert(("exact", pattern.to_string())) {
                rules.push(ParsedCustomRule {
                    name: pattern.to_string(),
                    kind: "exact",
                    pattern: pattern.to_string(),
                    replacement: replacement.to_string(),
                });
            }
            continue;
        }

        // 3. 普通精确词
        if seen.insert(("exact", line.to_string())) {
            rules.push(ParsedCustomRule {
                name: line.to_string(),
                kind: "exact",
                pattern: line.to_string(),
                replacement: String::new(),
            });
        }
    }

    Ok(rules)
}

/// 当 `redaction_custom_text` 为空但表里已有旧版自定义规则时，反向拼回多行文本兜底。
pub fn format_custom_rules_text(rules: &[RedactionRule]) -> String {
    let mut lines = Vec::new();
    for rule in rules {
        if rule.is_builtin != 0 {
            continue;
        }
        let repl = rule.replacement.trim();
        let line = match (rule.kind.as_str(), repl.is_empty()) {
            ("regex", true) => format!("regex:{}", rule.pattern),
            ("regex", false) => format!("regex:{} => {}", rule.pattern, repl),
            (_, true) => rule.pattern.clone(),
            (_, false) => format!("{} => {}", rule.pattern, repl),
        };
        lines.push(line);
    }
    lines.join("\n")
}

fn strip_regex_prefix(line: &str) -> Option<&str> {
    if line.len() >= 6 && line[..6].eq_ignore_ascii_case("regex:") {
        Some(&line[6..])
    } else {
        None
    }
}
