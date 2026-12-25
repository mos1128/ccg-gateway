pub mod custom_rules;
pub mod engine;
pub mod presets;
pub mod protocol_json;
pub mod stream;

pub use custom_rules::{format_custom_rules_text, parse_custom_rules_text, ParsedCustomRule};
pub use engine::{
    is_active_for_provider, RedactionEngine, RedactionMap, RedactionRuntime, UnmaskResolver,
};
pub use presets::{ensure_builtin_rules, BuiltinRuleDef, BUILTIN_RULES};
pub use protocol_json::{mask_request_json, unmask_response_json};
pub use stream::{decompress_response_stream, filter_supported_accept_encoding, SseUnmasker};

#[cfg(test)]
mod tests;
