use std::collections::HashMap;
use std::io::{self, Write};
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use flate2::write::{DeflateDecoder, MultiGzDecoder, ZlibDecoder};
use futures_util::{Stream, StreamExt};
use serde_json::{json, Value};

use crate::db::models::Protocol;

use super::engine::{TextUnmaskBuffer, UnmaskResolver};
use super::protocol_json::{unmask_json_arguments_string, unmask_responses_output_item};

const SUPPORTED_ENCODINGS: &[&str] = &["gzip", "x-gzip", "deflate", "br", "zstd", "zst"];

/// 过滤 Accept-Encoding，仅保留网关能流式解压的编码算法与 identity。
pub fn filter_supported_accept_encoding(raw: &str) -> String {
    let kept: Vec<&str> = raw
        .split(',')
        .map(str::trim)
        .filter(|part| {
            let name = part
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            name == "identity" || SUPPORTED_ENCODINGS.contains(&name.as_str())
        })
        .collect();
    if kept.is_empty() {
        "identity".to_string()
    } else {
        kept.join(", ")
    }
}

#[derive(Clone, Default)]
struct SharedBuf(Arc<Mutex<Vec<u8>>>);

impl SharedBuf {
    fn take(&self) -> Vec<u8> {
        let mut buf = self.0.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *buf)
    }
}

impl Write for SharedBuf {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

enum DeflateState {
    Undecided(Vec<u8>),
    Zlib(ZlibDecoder<SharedBuf>),
    Raw(DeflateDecoder<SharedBuf>),
}

enum StreamDecoderInner {
    Gzip(MultiGzDecoder<SharedBuf>),
    Deflate(DeflateState),
    Brotli(Box<brotli::DecompressorWriter<SharedBuf>>),
    Zstd(Box<zstd::stream::write::Decoder<'static, SharedBuf>>),
}

struct StreamDecoder {
    inner: StreamDecoderInner,
    out: SharedBuf,
}

impl StreamDecoder {
    fn new(encoding: &str) -> Result<Self, String> {
        let out = SharedBuf::default();
        let inner = match encoding {
            "gzip" | "x-gzip" => StreamDecoderInner::Gzip(MultiGzDecoder::new(out.clone())),
            "deflate" => StreamDecoderInner::Deflate(DeflateState::Undecided(Vec::new())),
            "br" => StreamDecoderInner::Brotli(Box::new(brotli::DecompressorWriter::new(
                out.clone(),
                4096,
            ))),
            "zstd" | "zst" => {
                let decoder = zstd::stream::write::Decoder::new(out.clone())
                    .map_err(|e| format!("zstd decoder init failed: {}", e))?;
                StreamDecoderInner::Zstd(Box::new(decoder))
            }
            other => return Err(other.to_string()),
        };
        Ok(Self { inner, out })
    }

    fn push(&mut self, input: &[u8]) -> io::Result<Vec<u8>> {
        if input.is_empty() {
            return Ok(Vec::new());
        }
        match &mut self.inner {
            StreamDecoderInner::Gzip(dec) => {
                dec.write_all(input)?;
                dec.flush()?;
            }
            StreamDecoderInner::Deflate(state) => match state {
                DeflateState::Undecided(pending) => {
                    pending.extend_from_slice(input);
                    if pending.len() >= 2 {
                        let data = std::mem::take(pending);
                        if looks_like_zlib(&data[0], &data[1]) {
                            let mut dec = ZlibDecoder::new(self.out.clone());
                            dec.write_all(&data)?;
                            dec.flush()?;
                            *state = DeflateState::Zlib(dec);
                        } else {
                            let mut dec = DeflateDecoder::new(self.out.clone());
                            dec.write_all(&data)?;
                            dec.flush()?;
                            *state = DeflateState::Raw(dec);
                        }
                    }
                }
                DeflateState::Zlib(dec) => {
                    dec.write_all(input)?;
                    dec.flush()?;
                }
                DeflateState::Raw(dec) => {
                    dec.write_all(input)?;
                    dec.flush()?;
                }
            },
            StreamDecoderInner::Brotli(dec) => {
                dec.write_all(input)?;
                dec.flush()?;
            }
            StreamDecoderInner::Zstd(dec) => {
                dec.write_all(input)?;
                dec.flush()?;
            }
        }
        Ok(self.out.take())
    }

    fn finish(self) -> io::Result<Vec<u8>> {
        let out = self.out;
        match self.inner {
            StreamDecoderInner::Gzip(dec) => {
                let _ = dec.finish()?;
            }
            StreamDecoderInner::Deflate(state) => match state {
                DeflateState::Undecided(pending) => {
                    if !pending.is_empty() {
                        let mut dec = DeflateDecoder::new(out.clone());
                        dec.write_all(&pending)?;
                        let _ = dec.finish()?;
                    }
                }
                DeflateState::Zlib(dec) => {
                    let _ = dec.finish()?;
                }
                DeflateState::Raw(dec) => {
                    let _ = dec.finish()?;
                }
            },
            StreamDecoderInner::Brotli(mut dec) => {
                dec.close()?;
            }
            StreamDecoderInner::Zstd(mut dec) => {
                dec.flush()?;
                drop(dec);
            }
        }
        Ok(out.take())
    }
}

fn looks_like_zlib(b0: &u8, b1: &u8) -> bool {
    (*b0 & 0x0f) == 8 && (*b0 >> 4) <= 7 && (((*b0 as u16) << 8) | (*b1 as u16)) % 31 == 0
}

fn push_through_pipeline(decoders: &mut [StreamDecoder], chunk: &[u8]) -> io::Result<Vec<u8>> {
    let mut current = chunk.to_vec();
    for decoder in decoders.iter_mut() {
        if current.is_empty() {
            break;
        }
        current = decoder.push(&current)?;
    }
    Ok(current)
}

fn finish_pipeline(decoders: Vec<StreamDecoder>) -> io::Result<Vec<u8>> {
    let mut current = Vec::new();
    for mut decoder in decoders {
        if !current.is_empty() {
            let mut next = decoder.push(&current)?;
            next.extend_from_slice(&decoder.finish()?);
            current = next;
        } else {
            current = decoder.finish()?;
        }
    }
    Ok(current)
}

/// 将上游压缩字节流实时解压为明文流；支持逗号分隔的多层嵌套编码（逆序解压）。
/// 若编码不受支持或解码器初始化失败，将未消费的 `upstream` 流一并归还调用方以便直通降级。
pub fn decompress_response_stream<S>(
    upstream: S,
    content_encoding: Option<&str>,
) -> Result<(Pin<Box<dyn Stream<Item = io::Result<Bytes>> + Send>>, bool), (S, String)>
where
    S: Stream<Item = Result<Bytes, reqwest::Error>> + Send + 'static,
{
    let encodings: Vec<String> = content_encoding
        .map(|raw| {
            raw.split(',')
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty() && s != "identity")
                .collect()
        })
        .unwrap_or_default();

    if encodings.is_empty() {
        let mapped = upstream.map(|item| item.map_err(io::Error::other));
        return Ok((Box::pin(mapped), false));
    }

    let mut decoders = Vec::with_capacity(encodings.len());
    for encoding in encodings.iter().rev() {
        match StreamDecoder::new(encoding) {
            Ok(decoder) => decoders.push(decoder),
            Err(unsupported) => return Err((upstream, unsupported)),
        }
    }

    let stream = async_stream::stream! {
        let mut upstream = Box::pin(upstream);
        while let Some(item) = upstream.next().await {
            let chunk = match item {
                Ok(chunk) => chunk,
                Err(error) => {
                    yield Err(io::Error::other(error));
                    return;
                }
            };
            match push_through_pipeline(&mut decoders, &chunk) {
                Ok(decoded) if !decoded.is_empty() => yield Ok(Bytes::from(decoded)),
                Ok(_) => {}
                Err(error) => {
                    yield Err(error);
                    return;
                }
            }
        }
        match finish_pipeline(decoders) {
            Ok(tail) if !tail.is_empty() => yield Ok(Bytes::from(tail)),
            Ok(_) => {}
            Err(error) => yield Err(error),
        }
    };

    Ok((Box::pin(stream), true))
}

// ==================== SSE 流式占位符还原器 ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum BufferKind {
    Text,
    JsonArg,
    CustomInput,
}

struct BufferSlot {
    buf: TextUnmaskBuffer,
    item_id: Option<String>,
}

/// 协议感知 SSE 帧占位符还原器（按内容块维护独立滑动前缀缓冲）。
pub struct SseUnmasker {
    protocol: Protocol,
    resolver: Arc<UnmaskResolver>,
    buffers: HashMap<(u64, u64, BufferKind), BufferSlot>,
    chat_meta: Option<(String, String, i64)>,
}

impl SseUnmasker {
    pub fn new(protocol: Protocol, resolver: Arc<UnmaskResolver>) -> Self {
        Self {
            protocol,
            resolver,
            buffers: HashMap::new(),
            chat_meta: None,
        }
    }

    fn slot_mut(&mut self, primary: u64, secondary: u64, kind: BufferKind) -> &mut BufferSlot {
        self.buffers
            .entry((primary, secondary, kind))
            .or_insert_with(|| BufferSlot {
                buf: TextUnmaskBuffer::new(kind == BufferKind::JsonArg),
                item_id: None,
            })
    }

    fn flush_slot(
        &mut self,
        primary: u64,
        secondary: u64,
        kind: BufferKind,
        fallback_item_id: Option<&str>,
    ) -> (String, Option<String>) {
        match self.buffers.remove(&(primary, secondary, kind)) {
            Some(mut slot) => {
                let text = slot.buf.flush(&self.resolver);
                let item_id = slot
                    .item_id
                    .or_else(|| fallback_item_id.map(str::to_string));
                (text, item_id)
            }
            None => (String::new(), fallback_item_id.map(str::to_string)),
        }
    }

    fn flush_primary(&mut self, primary: u64, fallback_item_id: Option<&str>) -> Vec<u8> {
        let mut keys: Vec<(u64, u64, BufferKind)> = self
            .buffers
            .keys()
            .copied()
            .filter(|(p, _, _)| *p == primary)
            .collect();
        keys.sort_by_key(|(_, s, kind)| (*s, *kind as u8));
        let mut out = Vec::new();
        for key in keys {
            let (text, item_id) = self.flush_slot(key.0, key.1, key.2, fallback_item_id);
            if !text.is_empty() {
                out.extend_from_slice(&self.render_synthetic_delta(
                    key.0,
                    key.1,
                    key.2,
                    item_id.as_deref(),
                    &text,
                ));
            }
        }
        out
    }

    fn flush_all_sorted(&mut self) -> Vec<(u64, u64, BufferKind, Option<String>, String)> {
        let mut keys: Vec<(u64, u64, BufferKind)> = self.buffers.keys().copied().collect();
        keys.sort_by_key(|(p, s, kind)| (*p, *s, *kind as u8));
        let mut flushed = Vec::new();
        for key in keys {
            if let Some(mut slot) = self.buffers.remove(&key) {
                let text = slot.buf.flush(&self.resolver);
                if !text.is_empty() {
                    flushed.push((key.0, key.1, key.2, slot.item_id, text));
                }
            }
        }
        flushed
    }

    /// 处理一条完整 SSE 事件帧（含末尾空行分隔符），返回需发往客户端的字节。
    pub fn process_event(&mut self, event_bytes: &[u8]) -> Vec<u8> {
        let raw = String::from_utf8_lossy(event_bytes);
        let (event_name, data) = parse_sse_frame(&raw);
        if data.is_empty() {
            return event_bytes.to_vec();
        }
        if data.trim() == "[DONE]" {
            let mut out = self.render_flushed_all();
            out.extend_from_slice(event_bytes);
            return out;
        }
        let Ok(mut json) = serde_json::from_str::<Value>(&data) else {
            return event_bytes.to_vec();
        };

        match self.protocol {
            Protocol::AnthropicMessages => {
                self.process_anthropic_event(event_name.as_deref(), &mut json, event_bytes)
            }
            Protocol::OpenaiChat => self.process_openai_chat_event(&mut json, event_bytes),
            Protocol::OpenaiResponses => {
                self.process_openai_responses_event(event_name.as_deref(), &mut json, event_bytes)
            }
            Protocol::GeminiGenerateContent => self.process_gemini_event(&mut json, event_bytes),
        }
    }

    /// 流结束时冲刷所有残留缓冲区（应对上游异常未发送终结事件的截断流）。
    pub fn finish(&mut self) -> Vec<u8> {
        self.render_flushed_all()
    }

    fn render_flushed_all(&mut self) -> Vec<u8> {
        let flushed = self.flush_all_sorted();
        let mut out = Vec::new();
        for (primary, secondary, kind, item_id, text) in flushed {
            out.extend_from_slice(&self.render_synthetic_delta(
                primary,
                secondary,
                kind,
                item_id.as_deref(),
                &text,
            ));
        }
        out
    }

    fn render_synthetic_delta(
        &self,
        primary: u64,
        secondary: u64,
        kind: BufferKind,
        item_id: Option<&str>,
        text: &str,
    ) -> Vec<u8> {
        match self.protocol {
            Protocol::AnthropicMessages => {
                let delta = match kind {
                    BufferKind::Text | BufferKind::CustomInput => {
                        json!({ "type": "text_delta", "text": text })
                    }
                    BufferKind::JsonArg => {
                        json!({ "type": "input_json_delta", "partial_json": text })
                    }
                };
                let payload = json!({
                    "type": "content_block_delta",
                    "index": primary,
                    "delta": delta,
                });
                format_sse(Some("content_block_delta"), &payload)
            }
            Protocol::OpenaiChat => {
                let mut payload = match kind {
                    BufferKind::Text | BufferKind::CustomInput => json!({
                        "choices": [{
                            "index": primary,
                            "delta": { "content": text },
                            "finish_reason": Value::Null,
                        }]
                    }),
                    BufferKind::JsonArg => json!({
                        "choices": [{
                            "index": primary,
                            "delta": {
                                "tool_calls": [{
                                    "index": secondary,
                                    "function": { "arguments": text },
                                }]
                            },
                            "finish_reason": Value::Null,
                        }]
                    }),
                };
                if let (Some((id, model, created)), Some(obj)) =
                    (&self.chat_meta, payload.as_object_mut())
                {
                    obj.insert("id".to_string(), Value::String(id.clone()));
                    obj.insert(
                        "object".to_string(),
                        Value::String("chat.completion.chunk".to_string()),
                    );
                    obj.insert("created".to_string(), json!(*created));
                    obj.insert("model".to_string(), Value::String(model.clone()));
                }
                format_sse(None, &payload)
            }
            Protocol::OpenaiResponses => {
                let (event_name, mut payload) = match kind {
                    BufferKind::Text => (
                        "response.output_text.delta",
                        json!({
                            "type": "response.output_text.delta",
                            "output_index": primary,
                            "content_index": secondary,
                            "delta": text,
                        }),
                    ),
                    BufferKind::JsonArg => (
                        "response.function_call_arguments.delta",
                        json!({
                            "type": "response.function_call_arguments.delta",
                            "output_index": primary,
                            "delta": text,
                        }),
                    ),
                    BufferKind::CustomInput => (
                        "response.custom_tool_call_input.delta",
                        json!({
                            "type": "response.custom_tool_call_input.delta",
                            "output_index": primary,
                            "delta": text,
                        }),
                    ),
                };
                if let (Some(id), Some(obj)) = (item_id, payload.as_object_mut()) {
                    obj.insert("item_id".to_string(), Value::String(id.to_string()));
                }
                format_sse(Some(event_name), &payload)
            }
            Protocol::GeminiGenerateContent => {
                let payload = json!({
                    "candidates": [{
                        "index": primary,
                        "content": {
                            "role": "model",
                            "parts": [{ "text": text }],
                        }
                    }]
                });
                format_sse(None, &payload)
            }
        }
    }

    // ---------- Anthropic Messages ----------

    fn process_anthropic_event(
        &mut self,
        event_name: Option<&str>,
        json: &mut Value,
        raw_bytes: &[u8],
    ) -> Vec<u8> {
        let msg_type = json
            .get("type")
            .and_then(Value::as_str)
            .or(event_name)
            .unwrap_or("");
        match msg_type {
            "content_block_delta" => {
                let index = json.get("index").and_then(Value::as_u64).unwrap_or(0);
                let delta_type = json
                    .get("delta")
                    .and_then(|d| d.get("type"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                match delta_type {
                    "text_delta" => {
                        let Some(orig) = json
                            .get("delta")
                            .and_then(|d| d.get("text"))
                            .and_then(Value::as_str)
                            .map(str::to_string)
                        else {
                            return raw_bytes.to_vec();
                        };
                        let resolver = self.resolver.clone();
                        let emitted = self
                            .slot_mut(index, 0, BufferKind::Text)
                            .buf
                            .push(&orig, &resolver);
                        if emitted.is_empty() {
                            return Vec::new();
                        }
                        if emitted == orig {
                            return raw_bytes.to_vec();
                        }
                        if let Some(d) = json.get_mut("delta").and_then(Value::as_object_mut) {
                            d.insert("text".to_string(), Value::String(emitted));
                        }
                        format_sse(event_name, json)
                    }
                    "input_json_delta" => {
                        let Some(orig) = json
                            .get("delta")
                            .and_then(|d| d.get("partial_json"))
                            .and_then(Value::as_str)
                            .map(str::to_string)
                        else {
                            return raw_bytes.to_vec();
                        };
                        let resolver = self.resolver.clone();
                        let emitted = self
                            .slot_mut(index, 0, BufferKind::JsonArg)
                            .buf
                            .push(&orig, &resolver);
                        if emitted.is_empty() {
                            return Vec::new();
                        }
                        if emitted == orig {
                            return raw_bytes.to_vec();
                        }
                        if let Some(d) = json.get_mut("delta").and_then(Value::as_object_mut) {
                            d.insert("partial_json".to_string(), Value::String(emitted));
                        }
                        format_sse(event_name, json)
                    }
                    _ => raw_bytes.to_vec(),
                }
            }
            "content_block_stop" => {
                let index = json.get("index").and_then(Value::as_u64).unwrap_or(0);
                let mut out = self.flush_primary(index, None);
                out.extend_from_slice(raw_bytes);
                out
            }
            "message_stop" => {
                let mut out = self.render_flushed_all();
                out.extend_from_slice(raw_bytes);
                out
            }
            _ => raw_bytes.to_vec(),
        }
    }

    // ---------- OpenAI Chat Completions ----------

    fn process_openai_chat_event(&mut self, json: &mut Value, raw_bytes: &[u8]) -> Vec<u8> {
        if self.chat_meta.is_none() {
            if let Some(id) = json.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                let model = json
                    .get("model")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let created = json.get("created").and_then(Value::as_i64).unwrap_or(0);
                self.chat_meta = Some((id.to_string(), model, created));
            }
        }
        let has_usage = json.get("usage").is_some_and(|u| !u.is_null());
        let Some(choices) = json.get_mut("choices").and_then(Value::as_array_mut) else {
            return raw_bytes.to_vec();
        };
        let mut modified = false;
        let mut suppressed_all = true;
        let mut pre_flushed = Vec::new();

        for (arr_idx, choice) in choices.iter_mut().enumerate() {
            let choice_idx = choice
                .get("index")
                .and_then(Value::as_u64)
                .unwrap_or(arr_idx as u64);
            let finish_present = choice
                .get("finish_reason")
                .is_some_and(|v| !v.is_null());
            let mut choice_has_payload = finish_present;

            if let Some(delta) = choice.get_mut("delta").and_then(Value::as_object_mut) {
                if delta.get("role").is_some_and(|v| !v.is_null())
                    || delta
                        .get("reasoning_content")
                        .is_some_and(|v| !v.is_null())
                    || delta.get("reasoning").is_some_and(|v| !v.is_null())
                {
                    choice_has_payload = true;
                }

                if let Some(content) = delta.get("content").and_then(Value::as_str) {
                    let orig = content.to_string();
                    let resolver = self.resolver.clone();
                    let slot = self.slot_mut(choice_idx, 0, BufferKind::Text);
                    let mut emitted = slot.buf.push(&orig, &resolver);
                    if finish_present {
                        emitted.push_str(&slot.buf.flush(&resolver));
                    }
                    if emitted != orig {
                        modified = true;
                        delta.insert("content".to_string(), Value::String(emitted.clone()));
                    }
                    if !emitted.is_empty() {
                        choice_has_payload = true;
                    }
                }

                if let Some(tool_calls) = delta.get_mut("tool_calls").and_then(Value::as_array_mut)
                {
                    let mut kept_calls = Vec::with_capacity(tool_calls.len());
                    for (tc_arr_idx, mut tc) in tool_calls.drain(..).enumerate() {
                        let tool_idx = tc
                            .get("index")
                            .and_then(Value::as_u64)
                            .unwrap_or(tc_arr_idx as u64);
                        let has_meta = tc.get("id").is_some_and(|v| !v.is_null())
                            || tc
                                .get("function")
                                .and_then(|f| f.get("name"))
                                .is_some_and(|v| !v.is_null());
                        let mut keep_tc = has_meta;
                        if let Some(orig) = tc
                            .get("function")
                            .and_then(|f| f.get("arguments"))
                            .and_then(Value::as_str)
                            .map(str::to_string)
                        {
                            let resolver = self.resolver.clone();
                            let slot = self.slot_mut(choice_idx, tool_idx, BufferKind::JsonArg);
                            let mut emitted = slot.buf.push(&orig, &resolver);
                            if finish_present {
                                emitted.push_str(&slot.buf.flush(&resolver));
                            }
                            if emitted != orig {
                                modified = true;
                                if let Some(func) =
                                    tc.get_mut("function").and_then(Value::as_object_mut)
                                {
                                    func.insert(
                                        "arguments".to_string(),
                                        Value::String(emitted.clone()),
                                    );
                                }
                            }
                            if !emitted.is_empty() {
                                keep_tc = true;
                            }
                        } else if tc.get("function").and_then(|f| f.get("arguments")).is_none() {
                            keep_tc = true;
                        }
                        if keep_tc {
                            choice_has_payload = true;
                            kept_calls.push(tc);
                        } else {
                            modified = true;
                        }
                    }
                    if kept_calls.is_empty() {
                        delta.remove("tool_calls");
                    } else {
                        delta.insert("tool_calls".to_string(), Value::Array(kept_calls));
                    }
                }
            }

            if finish_present {
                pre_flushed.extend_from_slice(&self.flush_primary(choice_idx, None));
            }

            if choice_has_payload {
                suppressed_all = false;
            }
        }

        if suppressed_all && !has_usage {
            return pre_flushed;
        }
        if !modified && pre_flushed.is_empty() {
            return raw_bytes.to_vec();
        }
        pre_flushed.extend_from_slice(&if modified {
            format_sse(None, json)
        } else {
            raw_bytes.to_vec()
        });
        pre_flushed
    }

    // ---------- OpenAI Responses ----------

    fn process_openai_responses_event(
        &mut self,
        event_name: Option<&str>,
        json: &mut Value,
        raw_bytes: &[u8],
    ) -> Vec<u8> {
        let ev_type = json
            .get("type")
            .and_then(Value::as_str)
            .or(event_name)
            .unwrap_or("");
        match ev_type {
            "response.output_text.delta" => {
                let output_idx = json.get("output_index").and_then(Value::as_u64).unwrap_or(0);
                let content_idx = json
                    .get("content_index")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let item_id = json
                    .get("item_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let Some(orig) = json.get("delta").and_then(Value::as_str).map(str::to_string)
                else {
                    return raw_bytes.to_vec();
                };
                let resolver = self.resolver.clone();
                let slot = self.slot_mut(output_idx, content_idx, BufferKind::Text);
                if item_id.is_some() {
                    slot.item_id = item_id;
                }
                let emitted = slot.buf.push(&orig, &resolver);
                if emitted.is_empty() {
                    return Vec::new();
                }
                if emitted == orig {
                    return raw_bytes.to_vec();
                }
                if let Some(obj) = json.as_object_mut() {
                    obj.insert("delta".to_string(), Value::String(emitted));
                }
                format_sse(event_name, json)
            }
            "response.output_text.done" => {
                let output_idx = json.get("output_index").and_then(Value::as_u64).unwrap_or(0);
                let content_idx = json
                    .get("content_index")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let fallback_id = json
                    .get("item_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let mut out = Vec::new();
                let (flushed, item_id) = self.flush_slot(
                    output_idx,
                    content_idx,
                    BufferKind::Text,
                    fallback_id.as_deref(),
                );
                if !flushed.is_empty() {
                    out.extend_from_slice(&self.render_synthetic_delta(
                        output_idx,
                        content_idx,
                        BufferKind::Text,
                        item_id.as_deref(),
                        &flushed,
                    ));
                }
                let mut modified = false;
                if let Some(text) = json.get("text").and_then(Value::as_str) {
                    let (replaced, changed) = self.resolver.replace_complete(text, false);
                    if changed {
                        modified = true;
                        if let Some(obj) = json.as_object_mut() {
                            obj.insert("text".to_string(), Value::String(replaced));
                        }
                    }
                }
                if modified {
                    out.extend_from_slice(&format_sse(event_name, json));
                } else {
                    out.extend_from_slice(raw_bytes);
                }
                out
            }
            "response.content_part.done" => {
                let output_idx = json.get("output_index").and_then(Value::as_u64).unwrap_or(0);
                let content_idx = json
                    .get("content_index")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let fallback_id = json
                    .get("item_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let mut out = Vec::new();
                let (flushed, item_id) = self.flush_slot(
                    output_idx,
                    content_idx,
                    BufferKind::Text,
                    fallback_id.as_deref(),
                );
                if !flushed.is_empty() {
                    out.extend_from_slice(&self.render_synthetic_delta(
                        output_idx,
                        content_idx,
                        BufferKind::Text,
                        item_id.as_deref(),
                        &flushed,
                    ));
                }
                let mut modified = false;
                if let Some(part) = json.get_mut("part").and_then(Value::as_object_mut) {
                    let pt = part.get("type").and_then(Value::as_str).unwrap_or("");
                    if matches!(pt, "output_text" | "text") {
                        if let Some(text) = part.get("text").and_then(Value::as_str) {
                            let (replaced, changed) = self.resolver.replace_complete(text, false);
                            if changed {
                                modified = true;
                                part.insert("text".to_string(), Value::String(replaced));
                            }
                        }
                    }
                }
                if modified {
                    out.extend_from_slice(&format_sse(event_name, json));
                } else {
                    out.extend_from_slice(raw_bytes);
                }
                out
            }
            "response.function_call_arguments.delta" => {
                let output_idx = json.get("output_index").and_then(Value::as_u64).unwrap_or(0);
                let item_id = json
                    .get("item_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let Some(orig) = json.get("delta").and_then(Value::as_str).map(str::to_string)
                else {
                    return raw_bytes.to_vec();
                };
                let resolver = self.resolver.clone();
                let slot = self.slot_mut(output_idx, 0, BufferKind::JsonArg);
                if item_id.is_some() {
                    slot.item_id = item_id;
                }
                let emitted = slot.buf.push(&orig, &resolver);
                if emitted.is_empty() {
                    return Vec::new();
                }
                if emitted == orig {
                    return raw_bytes.to_vec();
                }
                if let Some(obj) = json.as_object_mut() {
                    obj.insert("delta".to_string(), Value::String(emitted));
                }
                format_sse(event_name, json)
            }
            "response.function_call_arguments.done" => {
                let output_idx = json.get("output_index").and_then(Value::as_u64).unwrap_or(0);
                let fallback_id = json
                    .get("item_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let mut out = Vec::new();
                let (flushed, item_id) =
                    self.flush_slot(output_idx, 0, BufferKind::JsonArg, fallback_id.as_deref());
                if !flushed.is_empty() {
                    out.extend_from_slice(&self.render_synthetic_delta(
                        output_idx,
                        0,
                        BufferKind::JsonArg,
                        item_id.as_deref(),
                        &flushed,
                    ));
                }
                let mut modified = false;
                if let Some(args) = json.get_mut("arguments") {
                    modified = unmask_json_arguments_string(args, &self.resolver);
                }
                if modified {
                    out.extend_from_slice(&format_sse(event_name, json));
                } else {
                    out.extend_from_slice(raw_bytes);
                }
                out
            }
            "response.custom_tool_call_input.delta" => {
                let output_idx = json.get("output_index").and_then(Value::as_u64).unwrap_or(0);
                let item_id = json
                    .get("item_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let Some(orig) = json.get("delta").and_then(Value::as_str).map(str::to_string)
                else {
                    return raw_bytes.to_vec();
                };
                let resolver = self.resolver.clone();
                let slot = self.slot_mut(output_idx, 0, BufferKind::CustomInput);
                if item_id.is_some() {
                    slot.item_id = item_id;
                }
                let emitted = slot.buf.push(&orig, &resolver);
                if emitted.is_empty() {
                    return Vec::new();
                }
                if emitted == orig {
                    return raw_bytes.to_vec();
                }
                if let Some(obj) = json.as_object_mut() {
                    obj.insert("delta".to_string(), Value::String(emitted));
                }
                format_sse(event_name, json)
            }
            "response.custom_tool_call_input.done" => {
                let output_idx = json.get("output_index").and_then(Value::as_u64).unwrap_or(0);
                let fallback_id = json
                    .get("item_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let mut out = Vec::new();
                let (flushed, item_id) = self.flush_slot(
                    output_idx,
                    0,
                    BufferKind::CustomInput,
                    fallback_id.as_deref(),
                );
                if !flushed.is_empty() {
                    out.extend_from_slice(&self.render_synthetic_delta(
                        output_idx,
                        0,
                        BufferKind::CustomInput,
                        item_id.as_deref(),
                        &flushed,
                    ));
                }
                let mut modified = false;
                if let Some(input) = json.get("input").and_then(Value::as_str) {
                    let (replaced, changed) = self.resolver.replace_complete(input, false);
                    if changed {
                        modified = true;
                        if let Some(obj) = json.as_object_mut() {
                            obj.insert("input".to_string(), Value::String(replaced));
                        }
                    }
                }
                if modified {
                    out.extend_from_slice(&format_sse(event_name, json));
                } else {
                    out.extend_from_slice(raw_bytes);
                }
                out
            }
            "response.output_item.done" => {
                let output_idx = json.get("output_index").and_then(Value::as_u64).unwrap_or(0);
                let fallback_id = json
                    .pointer("/item/id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let mut out = self.flush_primary(output_idx, fallback_id.as_deref());
                let mut modified = false;
                if let Some(item) = json.get_mut("item") {
                    modified = unmask_responses_output_item(item, &self.resolver);
                }
                if modified {
                    out.extend_from_slice(&format_sse(event_name, json));
                } else {
                    out.extend_from_slice(raw_bytes);
                }
                out
            }
            "response.completed" | "response.incomplete" => {
                let mut out = self.render_flushed_all();
                let mut modified = false;
                if let Some(resp) = json.get_mut("response") {
                    modified = super::protocol_json::unmask_response_json(
                        Protocol::OpenaiResponses,
                        resp,
                        &self.resolver,
                    );
                }
                if modified {
                    out.extend_from_slice(&format_sse(event_name, json));
                } else {
                    out.extend_from_slice(raw_bytes);
                }
                out
            }
            _ => raw_bytes.to_vec(),
        }
    }

    // ---------- Gemini GenerateContent ----------

    fn process_gemini_event(&mut self, json: &mut Value, raw_bytes: &[u8]) -> Vec<u8> {
        let Some(candidates) = json.get_mut("candidates").and_then(Value::as_array_mut) else {
            return raw_bytes.to_vec();
        };
        if candidates.is_empty() {
            return raw_bytes.to_vec();
        }
        let mut modified = false;
        let mut suppressed_all = true;

        for (arr_idx, candidate) in candidates.iter_mut().enumerate() {
            let c_idx = candidate
                .get("index")
                .and_then(Value::as_u64)
                .unwrap_or(arr_idx as u64);
            let finish_present = candidate
                .get("finishReason")
                .and_then(Value::as_str)
                .is_some_and(|r| !r.is_empty());
            let mut candidate_has_content = finish_present;
            let mut remove_empty_content = false;

            if let Some(parts) = candidate
                .get_mut("content")
                .and_then(|c| c.get_mut("parts"))
                .and_then(Value::as_array_mut)
            {
                let mut kept = Vec::with_capacity(parts.len());
                for mut part in parts.drain(..) {
                    if part.get("thought").and_then(Value::as_bool) == Some(true) {
                        candidate_has_content = true;
                        kept.push(part);
                        continue;
                    }
                    let mut keep_part = true;
                    if let Some(orig) = part.get("text").and_then(Value::as_str).map(str::to_string)
                    {
                        let resolver = self.resolver.clone();
                        let emitted = self
                            .slot_mut(c_idx, 0, BufferKind::Text)
                            .buf
                            .push(&orig, &resolver);
                        if emitted != orig {
                            modified = true;
                            if let Some(obj) = part.as_object_mut() {
                                obj.insert("text".to_string(), Value::String(emitted.clone()));
                            }
                        }
                        if emitted.is_empty() && part.get("functionCall").is_none() {
                            keep_part = false;
                        }
                    }
                    if let Some(args) = part
                        .get_mut("functionCall")
                        .and_then(|f| f.get_mut("args"))
                    {
                        modified |= unmask_value_recursive_helper(args, &self.resolver);
                    }
                    if keep_part {
                        candidate_has_content = true;
                        kept.push(part);
                    } else {
                        modified = true;
                    }
                }
                if finish_present {
                    let (tail, _) = self.flush_slot(c_idx, 0, BufferKind::Text, None);
                    if !tail.is_empty() {
                        modified = true;
                        kept.push(json!({ "text": tail }));
                        candidate_has_content = true;
                    } else if kept.is_empty() {
                        remove_empty_content = true;
                    }
                }
                *parts = kept;
            } else if finish_present {
                let (tail, _) = self.flush_slot(c_idx, 0, BufferKind::Text, None);
                if !tail.is_empty() {
                    modified = true;
                    if let Some(obj) = candidate.as_object_mut() {
                        obj.insert(
                            "content".to_string(),
                            json!({ "role": "model", "parts": [{ "text": tail }] }),
                        );
                    }
                    candidate_has_content = true;
                }
            }

            if remove_empty_content {
                modified = true;
                if let Some(obj) = candidate.as_object_mut() {
                    obj.remove("content");
                }
            }

            if candidate_has_content {
                suppressed_all = false;
            }
        }

        if suppressed_all {
            return Vec::new();
        }
        if modified {
            format_sse(None, json)
        } else {
            raw_bytes.to_vec()
        }
    }
}

fn unmask_value_recursive_helper(value: &mut Value, resolver: &UnmaskResolver) -> bool {
    match value {
        Value::String(s) => {
            let (replaced, changed) = resolver.replace_complete(s, false);
            if changed {
                *s = replaced;
            }
            changed
        }
        Value::Array(items) => {
            let mut changed = false;
            for item in items {
                changed |= unmask_value_recursive_helper(item, resolver);
            }
            changed
        }
        Value::Object(obj) => {
            let mut changed = false;
            for (_, v) in obj.iter_mut() {
                changed |= unmask_value_recursive_helper(v, resolver);
            }
            changed
        }
        _ => false,
    }
}

fn parse_sse_frame(raw: &str) -> (Option<String>, String) {
    let mut event_name = None;
    let mut data = String::new();
    for line in raw.lines() {
        let trimmed = line.trim_end_matches('\r');
        if let Some(rest) = trimmed.strip_prefix("event:") {
            let name = rest.trim();
            if !name.is_empty() {
                event_name = Some(name.to_string());
            }
        } else if let Some(rest) = trimmed.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(rest.strip_prefix(' ').unwrap_or(rest));
        }
    }
    (event_name, data)
}

fn format_sse(event_name: Option<&str>, payload: &Value) -> Vec<u8> {
    let data = serde_json::to_string(payload).unwrap_or_default();
    match event_name {
        Some(name) if !name.is_empty() => {
            format!("event: {}\ndata: {}\n\n", name, data).into_bytes()
        }
        _ => format!("data: {}\n\n", data).into_bytes(),
    }
}
