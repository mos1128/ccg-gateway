use std::io::Write;
use std::sync::Arc;

use bytes::Bytes;
use flate2::write::{DeflateEncoder, GzEncoder, ZlibEncoder};
use flate2::Compression;
use futures_util::{stream, StreamExt};
use serde_json::{json, Value};

use crate::db::models::{Protocol, RedactionRule};

use super::custom_rules::{format_custom_rules_text, parse_custom_rules_text};
use super::engine::{RedactionEngine, RedactionMap, UnmaskResolver};
use super::presets::BUILTIN_RULES;
use super::protocol_json::{mask_request_json, unmask_response_json};
use super::stream::{decompress_response_stream, filter_supported_accept_encoding, SseUnmasker};

fn build_builtin_rules(enable_pii: bool) -> Vec<RedactionRule> {
    BUILTIN_RULES
        .iter()
        .enumerate()
        .map(|(idx, def)| RedactionRule {
            id: (idx + 1) as i64,
            rule_key: Some(def.rule_key.to_string()),
            name: def.name.to_string(),
            category: def.category.to_string(),
            kind: def.kind.to_string(),
            pattern: def.pattern.to_string(),
            replacement: def.replacement.to_string(),
            filter_mode: def.filter_mode.to_string(),
            enabled: if enable_pii || def.enabled { 1 } else { 0 },
            is_builtin: 1,
            sort_order: def.sort_order,
            created_at: 0,
            updated_at: 0,
        })
        .collect()
}

fn make_exact_rule(id: i64, name: &str, pattern: &str, replacement: &str) -> RedactionRule {
    RedactionRule {
        id,
        rule_key: None,
        name: name.to_string(),
        category: "custom".to_string(),
        kind: "exact".to_string(),
        pattern: pattern.to_string(),
        replacement: replacement.to_string(),
        filter_mode: "none".to_string(),
        enabled: 1,
        is_builtin: 0,
        sort_order: 300 + id,
        created_at: 0,
        updated_at: 0,
    }
}

#[test]
fn builtin_rules_compile_and_are_deterministic() {
    let rules = build_builtin_rules(true);
    let engine = RedactionEngine::from_rules(true, "fixed-salt".to_string(), &rules);

    let anthropic_key = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz012345";
    let input = format!("key={}", anthropic_key);

    let mut map1 = RedactionMap::new();
    let masked1 = engine.mask_text(&input, &mut map1, None).into_owned();
    let mut map2 = RedactionMap::new();
    let masked2 = engine.mask_text(&input, &mut map2, None).into_owned();

    assert_eq!(masked1, masked2);
    assert!(masked1.contains("sk-ant-ccgmask-"));
    assert!(!masked1.contains(anthropic_key));

    let resolver = UnmaskResolver::from_map(&map1).unwrap();
    let (restored, changed) = resolver.replace_complete(&masked1, false);
    assert!(changed);
    assert_eq!(restored, input);
}

#[test]
fn db_uri_preserves_shell_and_kv_skips_false_positives() {
    let rules = build_builtin_rules(false);
    let engine = RedactionEngine::from_rules(true, "salt-2".to_string(), &rules);

    let sample = concat!(
        "postgres://admin:RealPwd#99@10.0.1.5:5432/orders_prod\n",
        "redis://:RedisSecret123@127.0.0.1:6379/0\n",
        "DB_PASSWORD=MySuperSecret99\n",
        "\"api_key\": \"AnotherSecret42\"\n",
        "DB_PASSWORD=${DB_PASSWORD}\n",
        "const password = req.body.password\n",
        "const api_key = process.env.API_KEY\n",
        "password: changeme\n",
        "secret: \"placeholder\"\n",
    );

    let mut map = RedactionMap::new();
    let masked = engine.mask_text(sample, &mut map, None).into_owned();

    assert!(masked.contains("postgres://admin:CCGMASK_DBPWD_"));
    assert!(masked.contains("@10.0.1.5:5432/orders_prod"));
    assert!(masked.contains("redis://:CCGMASK_DBPWD_"));
    assert!(!masked.contains("RealPwd#99"));
    assert!(!masked.contains("RedisSecret123"));
    assert!(!masked.contains("MySuperSecret99"));
    assert!(!masked.contains("AnotherSecret42"));

    // 防误杀项保持原样
    assert!(masked.contains("${DB_PASSWORD}"));
    assert!(masked.contains("req.body.password"));
    assert!(masked.contains("process.env.API_KEY"));
    assert!(masked.contains("password: changeme"));
    assert!(masked.contains("secret: \"placeholder\""));

    let resolver = UnmaskResolver::from_map(&map).unwrap();
    let (restored, _) = resolver.replace_complete(&masked, false);
    assert_eq!(restored, sample);
}

#[test]
fn exact_longest_wins_and_prevents_double_replacement() {
    let mut rules = build_builtin_rules(false);
    rules.push(make_exact_rule(100, "short", "orders", "DB_SHORT"));
    rules.push(make_exact_rule(101, "long", "orders_prod", "DB_LONG"));
    rules.push(make_exact_rule(102, "chain_a", "ALPHA", "BETA"));
    rules.push(make_exact_rule(103, "chain_b", "BETA", "GAMMA"));

    let engine = RedactionEngine::from_rules(true, "s".to_string(), &rules);
    let mut map = RedactionMap::new();
    let masked = engine
        .mask_text("query orders_prod and orders; ALPHA", &mut map, None)
        .into_owned();
    assert_eq!(masked, "query DB_LONG and DB_SHORT; BETA");

    let resolver = UnmaskResolver::from_map(&map).unwrap();
    let (restored, _) = resolver.replace_complete(&masked, false);
    assert_eq!(restored, "query orders_prod and orders; ALPHA");
}

#[test]
fn private_ipv4_format_preserving_and_collision_safe() {
    let rules = build_builtin_rules(true);
    let engine = RedactionEngine::from_rules(true, "ip-salt".to_string(), &rules);
    let mut map = RedactionMap::new();
    let masked = engine
        .mask_text("hosts 10.0.1.5 and 192.168.10.22 and 172.16.0.8", &mut map, None)
        .into_owned();
    assert!(!masked.contains("10.0.1.5"));
    assert!(!masked.contains("192.168.10.22"));
    assert!(!masked.contains("172.16.0.8"));
    assert!(masked.contains("198.18."));
    assert_eq!(map.len(), 3);

    let resolver = UnmaskResolver::from_map(&map).unwrap();
    let (restored, _) = resolver.replace_complete(&masked, false);
    assert_eq!(restored, "hosts 10.0.1.5 and 192.168.10.22 and 172.16.0.8");
}

#[test]
fn protocol_json_roundtrip_and_thinking_handling() {
    let mut rules = build_builtin_rules(false);
    rules.push(make_exact_rule(100, "pwd", "p\"a\\ss\n123", ""));
    let engine = RedactionEngine::from_rules(true, "proto-salt".to_string(), &rules);

    // 1. Anthropic: 保留无敏感词思考块签名，移除含敏感词思考块
    let mut anth_req = json!({
        "system": "use p\"a\\ss\n123",
        "messages": [
            {
                "role": "assistant",
                "content": [
                    { "type": "thinking", "thinking": "safe reasoning", "signature": "sig-keep" },
                    { "type": "thinking", "thinking": "leaked sk-ant-api03-abcdefghijklmnopqrstuvwxyz012345", "signature": "sig-drop" },
                    { "type": "text", "text": "done" }
                ]
            },
            {
                "role": "user",
                "content": [
                    { "type": "tool_result", "content": "pwd is p\"a\\ss\n123" }
                ]
            }
        ]
    });
    let mut map = RedactionMap::new();
    assert!(mask_request_json(
        Protocol::AnthropicMessages,
        &mut anth_req,
        &engine,
        &mut map
    ));
    let assistant_blocks = anth_req["messages"][0]["content"].as_array().unwrap();
    assert_eq!(assistant_blocks.len(), 2);
    assert_eq!(assistant_blocks[0]["signature"], "sig-keep");
    assert_eq!(assistant_blocks[1]["type"], "text");
    assert!(!anth_req["system"].as_str().unwrap().contains("p\"a\\ss"));

    let resolver = UnmaskResolver::from_map(&map).unwrap();
    let placeholder = map.keys().find(|k| k.starts_with("CCGMASK_VAL_")).unwrap().clone();
    let mut anth_resp = json!({
        "content": [
            { "type": "text", "text": format!("ok {}", placeholder) },
            { "type": "tool_use", "id": "t1", "name": "run", "input": { "pwd": placeholder } }
        ]
    });
    assert!(unmask_response_json(Protocol::AnthropicMessages, &mut anth_resp, &resolver));
    assert_eq!(anth_resp["content"][0]["text"], "ok p\"a\\ss\n123");
    assert_eq!(anth_resp["content"][1]["input"]["pwd"], "p\"a\\ss\n123");

    // 2. OpenAI Chat tool_calls arguments round-trip
    let mut chat_req = json!({
        "messages": [
            { "role": "user", "content": "connect with p\"a\\ss\n123" },
            { "role": "assistant", "reasoning_content": "sk-ant-api03-abcdefghijklmnopqrstuvwxyz012345", "content": "ok" }
        ]
    });
    let mut chat_map = RedactionMap::new();
    assert!(mask_request_json(Protocol::OpenaiChat, &mut chat_req, &engine, &mut chat_map));
    assert!(chat_req["messages"][1].get("reasoning_content").is_none());
    let chat_resolver = UnmaskResolver::from_map(&chat_map).unwrap();
    let chat_ph = chat_map.keys().find(|k| k.starts_with("CCGMASK_VAL_")).unwrap().clone();
    let mut chat_resp = json!({
        "choices": [{
            "message": {
                "content": format!("use {}", chat_ph),
                "tool_calls": [{
                    "function": { "name": "login", "arguments": serde_json::to_string(&json!({ "password": chat_ph })).unwrap() }
                }]
            }
        }]
    });
    assert!(unmask_response_json(Protocol::OpenaiChat, &mut chat_resp, &chat_resolver));
    let parsed_args: Value =
        serde_json::from_str(chat_resp["choices"][0]["message"]["tool_calls"][0]["function"]["arguments"].as_str().unwrap())
            .unwrap();
    assert_eq!(parsed_args["password"], "p\"a\\ss\n123");

    // 3. OpenAI Responses
    let mut resp_req = json!({
        "instructions": "safe",
        "input": [
            { "type": "reasoning", "summary": [{ "type": "summary_text", "text": "sk-ant-api03-abcdefghijklmnopqrstuvwxyz012345" }], "encrypted_content": "enc-drop" },
            { "type": "reasoning", "summary": [{ "type": "summary_text", "text": "ok" }], "encrypted_content": "enc-keep" },
            { "type": "message", "content": [{ "type": "input_text", "text": "p\"a\\ss\n123" }] }
        ]
    });
    let mut r_map = RedactionMap::new();
    assert!(mask_request_json(Protocol::OpenaiResponses, &mut resp_req, &engine, &mut r_map));
    let items = resp_req["input"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["encrypted_content"], "enc-keep");

    // 4. Gemini
    let mut gem_req = json!({
        "contents": [{
            "parts": [
                { "thought": true, "text": "normal thinking", "thoughtSignature": "ts-keep" },
                { "thought": true, "text": "sk-ant-api03-abcdefghijklmnopqrstuvwxyz012345", "thoughtSignature": "ts-drop" },
                { "text": "hello p\"a\\ss\n123" }
            ]
        }]
    });
    let mut g_map = RedactionMap::new();
    assert!(mask_request_json(Protocol::GeminiGenerateContent, &mut gem_req, &engine, &mut g_map));
    let parts = gem_req["contents"][0]["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0]["thoughtSignature"], "ts-keep");
}

#[test]
fn sse_unmasker_handles_split_utf8_and_tool_json_escaping() {
    let mut map = RedactionMap::new();
    map.insert(
        "CCGMASK_DBPWD_12345678".to_string(),
        "p\"a\\ss\nword".to_string(),
    );
    let resolver = Arc::new(UnmaskResolver::from_map(&map).unwrap());

    // Anthropic: 中文 + 占位符被拆成 3 段 + 工具参数 JSON 转义
    let mut unmasker = SseUnmasker::new(Protocol::AnthropicMessages, resolver.clone());
    let frames = [
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": "你好 CCG" } }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": "MASK_DBPWD_" } }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": "12345678 结束" } }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "input_json_delta", "partial_json": "{\"pwd\":\"CCGMASK_" } }),
        json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "input_json_delta", "partial_json": "DBPWD_12345678\"}" } }),
        json!({ "type": "content_block_stop", "index": 1 }),
        json!({ "type": "message_stop" }),
    ];

    let mut combined = Vec::new();
    for f in &frames {
        let raw = format!("event: {}\ndata: {}\n\n", f["type"].as_str().unwrap(), f);
        combined.extend_from_slice(&unmasker.process_event(raw.as_bytes()));
    }
    combined.extend_from_slice(&unmasker.finish());

    let output_str = String::from_utf8(combined).unwrap();
    let mut text_acc = String::new();
    let mut json_acc = String::new();
    for block in output_str.split("\n\n") {
        if let Some(data) = block.lines().find_map(|l| l.strip_prefix("data: ")) {
            if let Ok(v) = serde_json::from_str::<Value>(data) {
                if v["type"] == "content_block_delta" {
                    if v["delta"]["type"] == "text_delta" {
                        text_acc.push_str(v["delta"]["text"].as_str().unwrap());
                    } else if v["delta"]["type"] == "input_json_delta" {
                        json_acc.push_str(v["delta"]["partial_json"].as_str().unwrap());
                    }
                }
            }
        }
    }
    assert_eq!(text_acc, "你好 p\"a\\ss\nword 结束");
    let parsed_tool_json: Value = serde_json::from_str(&json_acc).unwrap();
    assert_eq!(parsed_tool_json["pwd"], "p\"a\\ss\nword");

    // 疑似前缀误报必须正常冲刷不卡死
    let mut false_alarm = SseUnmasker::new(Protocol::OpenaiChat, resolver);
    let mut chat_out = Vec::new();
    for chunk in ["CCG", "MASK_NOT_REAL ok"] {
        let raw = format!(
            "data: {}\n\n",
            json!({ "choices": [{ "index": 0, "delta": { "content": chunk }, "finish_reason": null }] })
        );
        chat_out.extend_from_slice(&false_alarm.process_event(raw.as_bytes()));
    }
    let done_frame = false_alarm.process_event(b"data: [DONE]\n\n");
    chat_out.extend_from_slice(&done_frame);
    let mut chat_text = String::new();
    for block in String::from_utf8(chat_out).unwrap().split("\n\n") {
        if let Some(data) = block.lines().find_map(|l| l.strip_prefix("data: ")) {
            if data == "[DONE]" {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<Value>(data) {
                if let Some(c) = v["choices"][0]["delta"]["content"].as_str() {
                    chat_text.push_str(c);
                }
            }
        }
    }
    assert_eq!(chat_text, "CCGMASK_NOT_REAL ok");
}

#[test]
fn custom_rules_parser_handles_exact_alias_and_regex() {
    let content = r#"
# comment line

orders_prod
orders_prod
company.com => corp.example.com
DB_PASSWORD=my-super-secret
token=abc12345
regex:\bCORP_[A-Z0-9]{8}\b
regex:\bPROJ_[A-Z0-9]{6}\b => PROJ_{hash}
"#;
    let parsed = parse_custom_rules_text(content).unwrap();
    assert_eq!(parsed.len(), 6);

    assert_eq!(parsed[0].kind, "exact");
    assert_eq!(parsed[0].pattern, "orders_prod");
    assert_eq!(parsed[0].replacement, "");

    assert_eq!(parsed[1].kind, "exact");
    assert_eq!(parsed[1].pattern, "company.com");
    assert_eq!(parsed[1].replacement, "corp.example.com");

    // 含 = 的行不再做 .env 拆分，一律按普通精确词保留
    assert_eq!(parsed[2].kind, "exact");
    assert_eq!(parsed[2].pattern, "DB_PASSWORD=my-super-secret");

    assert_eq!(parsed[3].kind, "exact");
    assert_eq!(parsed[3].pattern, "token=abc12345");

    assert_eq!(parsed[4].kind, "regex");
    assert_eq!(parsed[4].pattern, r"\bCORP_[A-Z0-9]{8}\b");
    assert_eq!(parsed[4].replacement, "");

    assert_eq!(parsed[5].kind, "regex");
    assert_eq!(parsed[5].pattern, r"\bPROJ_[A-Z0-9]{6}\b");
    assert_eq!(parsed[5].replacement, "PROJ_{hash}");

    // 无效正则报错并包含行号
    let err = parse_custom_rules_text("ok_word\nregex:[unclosed").unwrap_err();
    assert!(err.contains('2'), "expected line number 2 in error: {}", err);

    // 反向拼回文本兜底
    let rows = vec![
        make_exact_rule(1, "a", "orders_prod", ""),
        make_exact_rule(2, "b", "company.com", "corp.example.com"),
        RedactionRule {
            id: 3,
            rule_key: None,
            name: "r".to_string(),
            category: "custom".to_string(),
            kind: "regex".to_string(),
            pattern: r"\bFOO_\d+\b".to_string(),
            replacement: "FOO_{hash}".to_string(),
            filter_mode: "none".to_string(),
            enabled: 1,
            is_builtin: 0,
            sort_order: 330,
            created_at: 0,
            updated_at: 0,
        },
    ];
    assert_eq!(
        format_custom_rules_text(&rows),
        "orders_prod\ncompany.com => corp.example.com\nregex:\\bFOO_\\d+\\b => FOO_{hash}"
    );
}

#[test]
fn accept_encoding_filter_keeps_supported_only() {
    assert_eq!(
        filter_supported_accept_encoding("gzip, br, zstd, unknownenc;q=0.5, deflate"),
        "gzip, br, zstd, deflate"
    );
    assert_eq!(filter_supported_accept_encoding("foo, bar"), "identity");
}

fn encode_gzip(data: &[u8]) -> Vec<u8> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(data).unwrap();
    enc.finish().unwrap()
}

fn encode_zlib(data: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(data).unwrap();
    enc.finish().unwrap()
}

fn encode_raw_deflate(data: &[u8]) -> Vec<u8> {
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
    enc.write_all(data).unwrap();
    enc.finish().unwrap()
}

fn encode_brotli(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = brotli::CompressorWriter::new(&mut out, 4096, 5, 22);
        enc.write_all(data).unwrap();
    }
    out
}

fn encode_zstd(data: &[u8]) -> Vec<u8> {
    zstd::encode_all(data, 3).unwrap()
}

async fn run_decompress_chunks(compressed: Vec<u8>, encoding: &str, chunk_size: usize) -> Vec<u8> {
    let chunks: Vec<Result<Bytes, reqwest::Error>> = compressed
        .chunks(chunk_size)
        .map(|c| Ok(Bytes::copy_from_slice(c)))
        .collect();
    let (mut decoded_stream, was_decoded) =
        decompress_response_stream(stream::iter(chunks), Some(encoding)).unwrap();
    assert!(was_decoded);
    let mut out = Vec::new();
    while let Some(item) = decoded_stream.next().await {
        out.extend_from_slice(&item.unwrap());
    }
    out
}

#[tokio::test]
async fn streaming_decompress_all_codecs_and_stacked() {
    let payload = "data: {\"text\":\"你好，世界！CCGMASK_DBPWD_12345678 测试流式解压\"}\n\n".repeat(4);
    let raw = payload.as_bytes();

    assert_eq!(run_decompress_chunks(encode_gzip(raw), "gzip", 3).await, raw);
    assert_eq!(run_decompress_chunks(encode_zlib(raw), "deflate", 3).await, raw);
    assert_eq!(run_decompress_chunks(encode_raw_deflate(raw), "deflate", 3).await, raw);
    assert_eq!(run_decompress_chunks(encode_brotli(raw), "br", 5).await, raw);
    assert_eq!(run_decompress_chunks(encode_zstd(raw), "zstd", 4).await, raw);

    let stacked = encode_brotli(&encode_gzip(raw));
    assert_eq!(run_decompress_chunks(stacked, "gzip, br", 4).await, raw);
}
