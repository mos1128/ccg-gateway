use std::io::Write;
use std::sync::Arc;

use bytes::Bytes;
use flate2::write::{DeflateEncoder, GzEncoder, ZlibEncoder};
use flate2::Compression;
use futures_util::{stream, StreamExt};
use serde_json::{json, Value};

use crate::db::models::{Protocol, RedactionRule};

use super::custom_rules::{format_custom_rules_text, parse_custom_rules_text};
use super::engine::{RedactionEngine, RedactionMap, TextUnmaskBuffer, UnmaskResolver};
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
    let (mut decoded_stream, was_decoded) = decompress_response_stream(stream::iter(chunks), Some(encoding))
        .unwrap_or_else(|(_, e)| panic!("decompress init failed: {}", e));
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

#[tokio::test]
async fn streaming_decompress_multi_member_gzip_and_returns_upstream_on_unsupported() {
    let mut multi = encode_gzip(b"data: {\"a\":1}\n\n");
    multi.extend_from_slice(&encode_gzip(b"data: {\"b\":2}\n\n"));
    assert_eq!(
        run_decompress_chunks(multi, "gzip", 3).await,
        b"data: {\"a\":1}\n\ndata: {\"b\":2}\n\n"
    );

    let chunks: Vec<Result<Bytes, reqwest::Error>> = vec![Ok(Bytes::from_static(b"raw-bytes"))];
    let Err((mut returned, encoding)) =
        decompress_response_stream(stream::iter(chunks), Some("lz4"))
    else {
        panic!("expected unsupported encoding error");
    };
    assert_eq!(encoding, "lz4");
    assert_eq!(returned.next().await.unwrap().unwrap(), Bytes::from_static(b"raw-bytes"));
}

#[test]
fn streaming_unmask_handles_same_prefix_cross_start_overlap_and_no_refeed() {
    // 1. 同前缀内网 IPv4 跨分片不发生贪婪误替换
    let mut ip_map = RedactionMap::new();
    ip_map.insert("198.18.10.2".to_string(), "10.0.0.1".to_string());
    ip_map.insert("198.18.10.25".to_string(), "10.0.0.2".to_string());
    let ip_resolver = UnmaskResolver::from_map(&ip_map).unwrap();
    let mut ip_buf = TextUnmaskBuffer::new(false);
    let mut ip_out = ip_buf.push("198.18.10.2", &ip_resolver);
    ip_out.push_str(&ip_buf.push("5", &ip_resolver));
    ip_out.push_str(&ip_buf.flush(&ip_resolver));
    assert_eq!(ip_out, "10.0.0.2");

    // 2. 跨起点重叠反例：["ab", "xabc"] 与 ["PROD", "MY_PROD_DB"]
    let mut overlap_map = RedactionMap::new();
    overlap_map.insert("ab".to_string(), "SHORT".to_string());
    overlap_map.insert("xabc".to_string(), "LONG".to_string());
    overlap_map.insert("PROD".to_string(), "SHORT_DB".to_string());
    overlap_map.insert("MY_PROD_DB".to_string(), "REAL_DB".to_string());
    let overlap_resolver = UnmaskResolver::from_map(&overlap_map).unwrap();

    let mut b1 = TextUnmaskBuffer::new(false);
    let mut o1 = b1.push("xab", &overlap_resolver);
    o1.push_str(&b1.push("c", &overlap_resolver));
    o1.push_str(&b1.flush(&overlap_resolver));
    assert_eq!(o1, "LONG");

    let mut b2 = TextUnmaskBuffer::new(false);
    let mut o2 = b2.push("MY_PROD", &overlap_resolver);
    o2.push_str(&b2.push("_DB", &overlap_resolver));
    o2.push_str(&b2.flush(&overlap_resolver));
    assert_eq!(o2, "REAL_DB");

    // 3. 已还原明文尾字符（如 C）不得二次回灌参与下一分片替换
    let mut refeed_map = RedactionMap::new();
    refeed_map.insert("CCGMASK_1".to_string(), "SECRET_C".to_string());
    refeed_map.insert("CGMASK_2".to_string(), "WRONG".to_string());
    let refeed_resolver = UnmaskResolver::from_map(&refeed_map).unwrap();
    let mut b3 = TextUnmaskBuffer::new(false);
    let mut o3 = b3.push("CCGMASK_1", &refeed_resolver);
    o3.push_str(&b3.push("GMASK_2", &refeed_resolver));
    o3.push_str(&b3.flush(&refeed_resolver));
    assert_eq!(o3, "SECRET_CGMASK_2");

    // 4. escape_json_inner = true 时含引号/反斜杠/换行仍输出合法 JSON 片段
    let mut esc_map = RedactionMap::new();
    esc_map.insert("CCGMASK_KEY".to_string(), "a\"b\\c\nd".to_string());
    let esc_resolver = UnmaskResolver::from_map(&esc_map).unwrap();
    let mut b4 = TextUnmaskBuffer::new(true);
    let mut o4 = b4.push("{\"k\":\"CCG", &esc_resolver);
    o4.push_str(&b4.push("MASK_KEY\"}", &esc_resolver));
    o4.push_str(&b4.flush(&esc_resolver));
    let parsed: Value = serde_json::from_str(&o4).unwrap();
    assert_eq!(parsed["k"], "a\"b\\c\nd");
}

#[test]
fn sse_unmasker_responses_custom_tool_content_part_and_chat_meta() {
    let mut map = RedactionMap::new();
    map.insert(
        "CCGMASK_PATCH".to_string(),
        "line1 \"quoted\"\nline2".to_string(),
    );
    let resolver = Arc::new(UnmaskResolver::from_map(&map).unwrap());

    // Responses: custom_tool_call_input.{delta,done} + content_part.done + output_item.done 前置冲刷
    let mut resp_unmasker = SseUnmasker::new(Protocol::OpenaiResponses, resolver.clone());
    let frames = [
        (
            "response.custom_tool_call_input.delta",
            json!({
                "type": "response.custom_tool_call_input.delta",
                "output_index": 0,
                "item_id": "ctc_1",
                "sequence_number": 1,
                "delta": "prefix CCGMASK_"
            }),
        ),
        (
            "response.custom_tool_call_input.delta",
            json!({
                "type": "response.custom_tool_call_input.delta",
                "output_index": 0,
                "item_id": "ctc_1",
                "sequence_number": 2,
                "delta": "PATCH suffix"
            }),
        ),
        (
            "response.custom_tool_call_input.done",
            json!({
                "type": "response.custom_tool_call_input.done",
                "output_index": 0,
                "item_id": "ctc_1",
                "sequence_number": 3,
                "input": "prefix CCGMASK_PATCH suffix"
            }),
        ),
        (
            "response.output_text.delta",
            json!({
                "type": "response.output_text.delta",
                "output_index": 1,
                "content_index": 0,
                "item_id": "msg_1",
                "sequence_number": 4,
                "delta": "val CCGMASK_"
            }),
        ),
        // 故意跳过 output_text.done，验证 content_part.done 前置冲刷与文本还原
        (
            "response.content_part.done",
            json!({
                "type": "response.content_part.done",
                "output_index": 1,
                "content_index": 0,
                "item_id": "msg_1",
                "sequence_number": 5,
                "part": { "type": "output_text", "text": "val CCGMASK_PATCH" }
            }),
        ),
        // 故意跳过 output_text.done/content_part.done，验证 output_item.done 前置冲刷
        (
            "response.output_text.delta",
            json!({
                "type": "response.output_text.delta",
                "output_index": 2,
                "content_index": 0,
                "item_id": "msg_2",
                "sequence_number": 6,
                "delta": "end CCG"
            }),
        ),
        (
            "response.output_item.done",
            json!({
                "type": "response.output_item.done",
                "output_index": 2,
                "sequence_number": 7,
                "item": {
                    "type": "message",
                    "id": "msg_2",
                    "content": [{ "type": "output_text", "text": "end CCG" }]
                }
            }),
        ),
    ];

    let mut out = Vec::new();
    for (name, val) in &frames {
        let raw = format!("event: {}\ndata: {}\n\n", name, val);
        out.extend_from_slice(&resp_unmasker.process_event(raw.as_bytes()));
    }
    out.extend_from_slice(&resp_unmasker.finish());

    let out_str = String::from_utf8(out).unwrap();
    let mut custom_acc = String::new();
    let mut custom_done = String::new();
    let mut content_part_done = String::new();
    let mut item_done_idx = None;
    let mut flushed_msg2_idx = None;
    let mut event_idx = 0usize;
    for block in out_str.split("\n\n").filter(|b| !b.trim().is_empty()) {
        let data = block
            .lines()
            .find_map(|l| l.strip_prefix("data: "))
            .unwrap();
        let v: Value = serde_json::from_str(data).unwrap();
        match v["type"].as_str().unwrap_or("") {
            "response.custom_tool_call_input.delta" => {
                assert_eq!(v["item_id"], "ctc_1");
                custom_acc.push_str(v["delta"].as_str().unwrap());
            }
            "response.custom_tool_call_input.done" => {
                custom_done = v["input"].as_str().unwrap().to_string();
            }
            "response.output_text.delta" if v["output_index"] == 2 => {
                assert_eq!(v["item_id"], "msg_2");
                if v["delta"] == "end " {
                    assert_eq!(v["sequence_number"], 6);
                } else {
                    assert_eq!(v["delta"], "CCG");
                    assert!(v.get("sequence_number").is_none());
                    flushed_msg2_idx = Some(event_idx);
                }
            }
            "response.content_part.done" => {
                content_part_done = v["part"]["text"].as_str().unwrap().to_string();
            }
            "response.output_item.done" if v["output_index"] == 2 => {
                item_done_idx = Some(event_idx);
            }
            _ => {}
        }
        event_idx += 1;
    }
    assert_eq!(custom_acc, "prefix line1 \"quoted\"\nline2 suffix");
    assert_eq!(custom_done, "prefix line1 \"quoted\"\nline2 suffix");
    assert_eq!(content_part_done, "val line1 \"quoted\"\nline2");
    assert!(flushed_msg2_idx.unwrap() < item_done_idx.unwrap());

    // OpenAI Chat 合成 chunk 补齐 id / object / model / created
    let mut chat_unmasker = SseUnmasker::new(Protocol::OpenaiChat, resolver);
    let c1 = format!(
        "data: {}\n\n",
        json!({
            "id": "chatcmpl-123",
            "object": "chat.completion.chunk",
            "created": 1700000000,
            "model": "gpt-5",
            "choices": [{ "index": 0, "delta": { "content": "CCG" }, "finish_reason": null }]
        })
    );
    let c2 = format!(
        "data: {}\n\n",
        json!({
            "id": "chatcmpl-123",
            "object": "chat.completion.chunk",
            "created": 1700000000,
            "model": "gpt-5",
            "choices": [{ "index": 0, "delta": {}, "finish_reason": "stop" }]
        })
    );
    let mut chat_out = Vec::new();
    chat_out.extend_from_slice(&chat_unmasker.process_event(c1.as_bytes()));
    chat_out.extend_from_slice(&chat_unmasker.process_event(c2.as_bytes()));
    let first_block = String::from_utf8(chat_out)
        .unwrap()
        .split("\n\n")
        .next()
        .unwrap()
        .to_string();
    let syn: Value =
        serde_json::from_str(first_block.strip_prefix("data: ").unwrap()).unwrap();
    assert_eq!(syn["id"], "chatcmpl-123");
    assert_eq!(syn["object"], "chat.completion.chunk");
    assert_eq!(syn["created"], 1700000000);
    assert_eq!(syn["model"], "gpt-5");
    assert_eq!(syn["choices"][0]["delta"]["content"], "CCG");
}

#[test]
fn gemini_stream_suppresses_empty_parts_and_unmasks_array_response() {
    let mut map = RedactionMap::new();
    map.insert("CCGMASK_SEC".to_string(), "real-val".to_string());
    let resolver = Arc::new(UnmaskResolver::from_map(&map).unwrap());

    let mut unmasker = SseUnmasker::new(Protocol::GeminiGenerateContent, resolver.clone());

    // 中间帧带 usageMetadata 且文本全被前缀扣留 -> 必须抑制返回空
    let mid = format!(
        "data: {}\n\n",
        json!({
            "candidates": [{ "index": 0, "content": { "role": "model", "parts": [{ "text": "CCG" }] } }],
            "usageMetadata": { "promptTokenCount": 10 }
        })
    );
    assert!(unmasker.process_event(mid.as_bytes()).is_empty());

    // candidates: [] 纯用量终结帧必须原样放行
    let usage_only = format!(
        "data: {}\n\n",
        json!({ "candidates": [], "usageMetadata": { "totalTokenCount": 20 } })
    );
    assert_eq!(
        unmasker.process_event(usage_only.as_bytes()),
        usage_only.as_bytes()
    );

    // finishReason 帧若冲刷后仍无 parts，应移除 content 而不是输出 parts: []
    let mut unmasker2 = SseUnmasker::new(Protocol::GeminiGenerateContent, resolver.clone());
    let empty_finish = format!(
        "data: {}\n\n",
        json!({
            "candidates": [{
                "index": 0,
                "content": { "role": "model", "parts": [] },
                "finishReason": "STOP"
            }]
        })
    );
    let out = String::from_utf8(unmasker2.process_event(empty_finish.as_bytes())).unwrap();
    let v: Value = serde_json::from_str(out.trim().strip_prefix("data: ").unwrap()).unwrap();
    assert!(v["candidates"][0].get("content").is_none());

    // unmask_gemini_response 支持根级 JSON 数组
    let mut arr = json!([
        { "candidates": [{ "content": { "parts": [{ "text": "a CCGMASK_SEC" }] } }] },
        { "candidates": [{ "content": { "parts": [{ "text": "b CCGMASK_SEC" }] } }] }
    ]);
    assert!(unmask_response_json(
        Protocol::GeminiGenerateContent,
        &mut arr,
        &resolver
    ));
    assert_eq!(arr[0]["candidates"][0]["content"]["parts"][0]["text"], "a real-val");
    assert_eq!(arr[1]["candidates"][0]["content"]["parts"][0]["text"], "b real-val");
}

#[test]
fn streaming_tool_json_unmasks_escaped_keys_pem_and_windows_paths() {
    let pem_placeholder = "-----BEGIN PRIVATE KEY-----\nCCGMASK_PRIVKEY_DEADBEEF\n-----END PRIVATE KEY-----";
    let pem_real = "-----BEGIN PRIVATE KEY-----\nREALKEYDATA\n-----END PRIVATE KEY-----";
    let mut map = RedactionMap::new();
    map.insert(pem_placeholder.to_string(), pem_real.to_string());
    map.insert(r"C:\Users\dev".to_string(), r"C:\Users\mos".to_string());
    map.insert(
        "sk-ant-ccgmask-11112222".to_string(),
        "sk-ant-api03-realsecret0000".to_string(),
    );
    let resolver = Arc::new(UnmaskResolver::from_map(&map).unwrap());

    // 模拟 Anthropic input_json_delta 逐片拆碎（包含 \n、\\ 和普通无转义 key 混用）
    let full_args = serde_json::to_string(&json!({
        "pem": pem_placeholder,
        "path": r"C:\Users\dev\main.rs",
        "key": "sk-ant-ccgmask-11112222"
    }))
    .unwrap();
    let mut unmasker = SseUnmasker::new(Protocol::AnthropicMessages, resolver.clone());
    let mut raw_out = Vec::new();
    for piece in full_args.as_bytes().chunks(7) {
        let s = std::str::from_utf8(piece).unwrap();
        let ev = json!({
            "type": "content_block_delta",
            "index": 0,
            "delta": { "type": "input_json_delta", "partial_json": s }
        });
        let raw = format!("event: content_block_delta\ndata: {}\n\n", ev);
        raw_out.extend_from_slice(&unmasker.process_event(raw.as_bytes()));
    }
    raw_out.extend_from_slice(&unmasker.process_event(
        b"event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
    ));
    let mut json_acc = String::new();
    for block in String::from_utf8(raw_out).unwrap().split("\n\n") {
        if let Some(data) = block.lines().find_map(|l| l.strip_prefix("data: ")) {
            if let Ok(v) = serde_json::from_str::<Value>(data) {
                if v["delta"]["type"] == "input_json_delta" {
                    json_acc.push_str(v["delta"]["partial_json"].as_str().unwrap());
                }
            }
        }
    }
    let parsed: Value = serde_json::from_str(&json_acc).unwrap();
    assert_eq!(parsed["pem"], pem_real);
    assert_eq!(parsed["path"], r"C:\Users\mos\main.rs");
    assert_eq!(parsed["key"], "sk-ant-api03-realsecret0000");

    // 同步验证非合法 JSON 字符串回退分支（unmask_json_arguments_string）
    let mut broken_arg = Value::String(format!(r#"{{"pem":"{}"#, super::engine::json_escape_inner(pem_placeholder)));
    assert!(super::protocol_json::unmask_json_arguments_string(&mut broken_arg, &resolver));
    assert!(broken_arg.as_str().unwrap().contains("REALKEYDATA"));

    // 验证 OpenAI Chat 与 OpenAI Responses 流式工具参数同样完整还原
    let mut chat_unmasker = SseUnmasker::new(Protocol::OpenaiChat, resolver.clone());
    let chat_ev = format!(
        "data: {}\n\n",
        json!({
            "choices": [{
                "index": 0,
                "delta": { "tool_calls": [{ "index": 0, "function": { "arguments": full_args } }] },
                "finish_reason": "tool_calls"
            }]
        })
    );
    let chat_out = String::from_utf8(chat_unmasker.process_event(chat_ev.as_bytes())).unwrap();
    let chat_data = chat_out.lines().find_map(|l| l.strip_prefix("data: ")).unwrap();
    let chat_val: Value = serde_json::from_str(chat_data).unwrap();
    let chat_args: Value = serde_json::from_str(
        chat_val["choices"][0]["delta"]["tool_calls"][0]["function"]["arguments"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(chat_args["pem"], pem_real);
    assert_eq!(chat_args["path"], r"C:\Users\mos\main.rs");
    assert_eq!(chat_args["key"], "sk-ant-api03-realsecret0000");

    let mut resp_unmasker = SseUnmasker::new(Protocol::OpenaiResponses, resolver);
    let half = full_args.len() / 2;
    let r1 = format!(
        "event: response.function_call_arguments.delta\ndata: {}\n\n",
        json!({ "type": "response.function_call_arguments.delta", "output_index": 0, "delta": &full_args[..half] })
    );
    let r2 = format!(
        "event: response.function_call_arguments.delta\ndata: {}\n\n",
        json!({ "type": "response.function_call_arguments.delta", "output_index": 0, "delta": &full_args[half..] })
    );
    let r3 = "event: response.function_call_arguments.done\ndata: {\"type\":\"response.function_call_arguments.done\",\"output_index\":0,\"arguments\":\"\"}\n\n";
    let mut r_out = Vec::new();
    r_out.extend_from_slice(&resp_unmasker.process_event(r1.as_bytes()));
    r_out.extend_from_slice(&resp_unmasker.process_event(r2.as_bytes()));
    r_out.extend_from_slice(&resp_unmasker.process_event(r3.as_bytes()));
    let mut resp_acc = String::new();
    for block in String::from_utf8(r_out).unwrap().split("\n\n") {
        if let Some(data) = block.lines().find_map(|l| l.strip_prefix("data: ")) {
            if let Ok(v) = serde_json::from_str::<Value>(data) {
                if v["type"] == "response.function_call_arguments.delta" {
                    resp_acc.push_str(v["delta"].as_str().unwrap());
                }
            }
        }
    }
    let resp_args: Value = serde_json::from_str(&resp_acc).unwrap();
    assert_eq!(resp_args["pem"], pem_real);
    assert_eq!(resp_args["path"], r"C:\Users\mos\main.rs");
    assert_eq!(resp_args["key"], "sk-ant-api03-realsecret0000");
}

#[test]
fn openai_chat_same_chunk_finish_preserves_order_and_flushes_other_slots() {
    let mut map = RedactionMap::new();
    map.insert("CCGMASK_END".to_string(), "DONE_VAL".to_string());
    let resolver = Arc::new(UnmaskResolver::from_map(&map).unwrap());

    // 1. 正文与 finish_reason 同帧不得倒序
    let mut unmasker = SseUnmasker::new(Protocol::OpenaiChat, resolver.clone());
    let same_chunk = format!(
        "data: {}\n\n",
        json!({
            "id": "chatcmpl-1",
            "model": "gpt-5",
            "created": 1,
            "choices": [{ "index": 0, "delta": { "content": "hello CCG" }, "finish_reason": "stop" }]
        })
    );
    let out = String::from_utf8(unmasker.process_event(same_chunk.as_bytes())).unwrap();
    let mut acc = String::new();
    for block in out.split("\n\n").filter(|b| !b.trim().is_empty()) {
        let data = block.lines().find_map(|l| l.strip_prefix("data: ")).unwrap();
        let v: Value = serde_json::from_str(data).unwrap();
        if let Some(c) = v["choices"][0]["delta"]["content"].as_str() {
            acc.push_str(c);
        }
    }
    assert_eq!(acc, "hello CCG");

    // 2. tool_idx=0 上一帧遗留尾巴 + 终结帧携带 tool_idx=1 与 finish_reason
    let mut unmasker2 = SseUnmasker::new(Protocol::OpenaiChat, resolver);
    let t1 = format!(
        "data: {}\n\n",
        json!({
            "choices": [{
                "index": 0,
                "delta": { "tool_calls": [{ "index": 0, "function": { "arguments": "{\"a\":\"CCG" } }] },
                "finish_reason": null
            }]
        })
    );
    let t2 = format!(
        "data: {}\n\n",
        json!({
            "choices": [{
                "index": 0,
                "delta": { "tool_calls": [{ "index": 1, "function": { "arguments": "{\"b\":\"end CCG" } }] },
                "finish_reason": "tool_calls"
            }]
        })
    );
    let mut out2 = Vec::new();
    out2.extend_from_slice(&unmasker2.process_event(t1.as_bytes()));
    out2.extend_from_slice(&unmasker2.process_event(t2.as_bytes()));
    let mut arg0 = String::new();
    let mut arg1 = String::new();
    for block in String::from_utf8(out2).unwrap().split("\n\n").filter(|b| !b.trim().is_empty()) {
        let data = block.lines().find_map(|l| l.strip_prefix("data: ")).unwrap();
        let v: Value = serde_json::from_str(data).unwrap();
        if let Some(calls) = v["choices"][0]["delta"]["tool_calls"].as_array() {
            for tc in calls {
                let s = tc["function"]["arguments"].as_str().unwrap_or("");
                if tc["index"] == 0 {
                    arg0.push_str(s);
                } else if tc["index"] == 1 {
                    arg1.push_str(s);
                }
            }
        }
    }
    assert_eq!(arg0, "{\"a\":\"CCG");
    assert_eq!(arg1, "{\"b\":\"end CCG");
}

#[test]
fn responses_compact_unmasks_input_text_and_tool_outputs() {
    let mut map = RedactionMap::new();
    map.insert("CCGMASK_SEC".to_string(), "real-secret".to_string());
    let resolver = UnmaskResolver::from_map(&map).unwrap();

    let mut compact_resp = json!({
        "output": [
            { "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "u CCGMASK_SEC" }] },
            { "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": "a CCGMASK_SEC" }] },
            { "type": "function_call_output", "call_id": "c1", "output": "out CCGMASK_SEC" },
            { "type": "custom_tool_call_output", "call_id": "c2", "output": [{ "type": "input_text", "text": "cout CCGMASK_SEC" }] }
        ]
    });
    assert!(unmask_response_json(
        Protocol::OpenaiResponses,
        &mut compact_resp,
        &resolver
    ));
    assert_eq!(compact_resp["output"][0]["content"][0]["text"], "u real-secret");
    assert_eq!(compact_resp["output"][1]["content"][0]["text"], "a real-secret");
    assert_eq!(compact_resp["output"][2]["output"], "out real-secret");
    assert_eq!(
        compact_resp["output"][3]["output"][0]["text"],
        "cout real-secret"
    );
}

#[tokio::test]
async fn streaming_decompress_brotli_truncated_returns_error() {
    let full = encode_brotli(&b"data: {\"text\":\"hello world brotli payload\"}\n\n".repeat(4));
    let truncated = full[..full.len() / 2].to_vec();
    let chunks: Vec<Result<Bytes, reqwest::Error>> = vec![Ok(Bytes::from(truncated))];
    let (mut decoded, was_decoded) =
        decompress_response_stream(stream::iter(chunks), Some("br")).unwrap();
    assert!(was_decoded);
    let mut saw_err = false;
    while let Some(item) = decoded.next().await {
        if item.is_err() {
            saw_err = true;
            break;
        }
    }
    assert!(saw_err, "truncated brotli stream must report error via dec.close()");
}
