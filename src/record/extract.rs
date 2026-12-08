//! Reads the prompt that a person typed out of a request body.
//!
//! The recorder keeps the text blocks of the newest user message. It drops
//! every other block: tool results, images and the text that a tool injects,
//! such as a `system-reminder`. A long agent turn sends many requests with the
//! same newest prompt, so the caller keeps one entry for each distinct text.
//!
//! The reading is a best effort. The review before an upload is the control.

use serde_json::Value;

/// The most characters that one prompt keeps.
pub const MAX_PROMPT_CHARS: usize = 8_000;

/// The paths whose bodies hold a prompt. Every other path is not read.
pub fn is_prompt_path(path: &str) -> bool {
    let path = path.split('?').next().unwrap_or(path);
    ["/v1/chat/completions", "/v1/messages", "/v1/responses"].contains(&path)
}

/// The tags that a coding tool wraps around text that the person did not type.
const INJECTED: &[&str] = &[
    "<system-reminder",
    "<command-name",
    "<command-message",
    "<command-args",
    "<local-command",
    "<user-prompt-submit-hook",
    "<ide_",
    "<task-notification",
    "<environment_context",
    "<user_instructions",
    "<permissions",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    pub text: String,
    /// The text was longer than [`MAX_PROMPT_CHARS`] and the recorder cut it.
    pub truncated: bool,
    pub model: Option<String>,
    /// Tool results that the request carries after the prompt. Each request of
    /// a turn repeats the earlier ones, so the newest request holds the count
    /// of the turn so far. Only the count is kept, never a result.
    pub tool_results: u32,
}

/// The newest prompt that the person typed in `body`, if there is one.
pub fn user_prompt(body: &[u8]) -> Option<Prompt> {
    let value: Value = serde_json::from_slice(body).ok()?;
    // A probe that asks for one token is not a prompt.
    if value
        .get("max_tokens")
        .and_then(Value::as_u64)
        .is_some_and(|max| max <= 1)
    {
        return None;
    }
    let items = value
        .get("messages")
        .or_else(|| value.get("input"))
        .map(|items| match items {
            Value::String(text) => vec![serde_json::json!({
                "role": "user",
                "content": text,
            })],
            Value::Array(items) => items.clone(),
            _ => vec![],
        })?;
    let (at, text) = items
        .iter()
        .enumerate()
        .rev()
        .find_map(|(at, item)| user_text(item).map(|text| (at, text)))?;
    let (text, truncated) = cut(&text);
    let tool_results = items[at + 1..].iter().map(count_tool_results).sum();
    Some(Prompt {
        text,
        truncated,
        tool_results,
        model: value
            .get("model")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

/// The typed text of one message, or `None` when it is not a user message or
/// holds no typed text.
fn user_text(message: &Value) -> Option<String> {
    if message.get("role").and_then(Value::as_str) != Some("user") {
        return None;
    }
    let blocks = match message.get("content")? {
        Value::String(text) => vec![text.as_str()],
        Value::Array(blocks) => blocks
            .iter()
            .filter(|block| {
                matches!(
                    block.get("type").and_then(Value::as_str),
                    Some("text" | "input_text")
                )
            })
            .filter_map(|block| block.get("text").and_then(Value::as_str))
            .collect(),
        _ => return None,
    };
    let text = blocks
        .into_iter()
        .map(str::trim)
        .filter(|text| !text.is_empty() && !is_injected(text))
        .collect::<Vec<_>>()
        .join("\n\n");
    (!text.is_empty()).then_some(text)
}

/// The results of tool calls in one message or item.
fn count_tool_results(item: &Value) -> u32 {
    let kind = |value: &Value| {
        value
            .get("type")
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    if item.get("role").and_then(Value::as_str) == Some("tool")
        || kind(item).as_deref() == Some("function_call_output")
    {
        return 1;
    }
    let Some(Value::Array(blocks)) = item.get("content") else {
        return 0;
    };
    let found = blocks
        .iter()
        .filter(|block| kind(block).as_deref() == Some("tool_result"))
        .count();
    u32::try_from(found).unwrap_or(u32::MAX)
}

fn is_injected(text: &str) -> bool {
    INJECTED.iter().any(|tag| text.starts_with(tag))
}

fn cut(text: &str) -> (String, bool) {
    match text.char_indices().nth(MAX_PROMPT_CHARS) {
        Some((end, _)) => (text[..end].to_string(), true),
        None => (text.to_string(), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn prompt(body: Value) -> Option<String> {
        user_prompt(body.to_string().as_bytes()).map(|p| p.text)
    }

    #[test]
    fn the_same_prompt_is_found_in_each_request_of_a_turn() {
        let first = json!({"messages": [{"role": "user", "content": "add a boss"}]});
        let later = json!({"messages": [
            {"role": "user", "content": "add a boss"},
            {"role": "assistant", "content": "ok"},
            {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t", "content": "done"}]},
        ]});
        assert_eq!(prompt(first), prompt(later));
    }

    #[test]
    fn tool_results_after_the_prompt_are_counted_and_never_read() {
        let result =
            |id: &str| json!({"type": "tool_result", "tool_use_id": id, "content": "body"});
        let body = json!({"messages": [
            {"role": "user", "content": "fix the bug"},
            {"role": "assistant", "content": [{"type": "tool_use", "id": "a", "name": "x", "input": {}}]},
            {"role": "user", "content": [result("a")]},
            {"role": "assistant", "content": [{"type": "tool_use", "id": "b", "name": "x", "input": {}}]},
            {"role": "user", "content": [result("b"), result("c")]},
        ]});
        let found = user_prompt(body.to_string().as_bytes()).unwrap();
        assert_eq!(found.tool_results, 3);
        let chat = json!({"messages": [
            {"role": "user", "content": "go"},
            {"role": "tool", "tool_call_id": "a", "content": "out"},
        ]});
        assert_eq!(
            user_prompt(chat.to_string().as_bytes())
                .unwrap()
                .tool_results,
            1
        );
        let responses = json!({"input": [
            {"role": "user", "content": "go"},
            {"type": "function_call_output", "call_id": "c", "output": "out"},
        ]});
        assert_eq!(
            user_prompt(responses.to_string().as_bytes())
                .unwrap()
                .tool_results,
            1
        );
        let earlier = json!({"messages": [
            {"role": "user", "content": [result("old")]},
            {"role": "user", "content": "new prompt"},
        ]});
        assert_eq!(
            user_prompt(earlier.to_string().as_bytes())
                .unwrap()
                .tool_results,
            0
        );
    }

    #[test]
    fn a_probe_and_an_unreadable_body_are_not_prompts() {
        assert_eq!(
            prompt(json!({"max_tokens": 1, "messages": [{"role": "user", "content": "quota"}]})),
            None
        );
        assert_eq!(user_prompt(b"not json"), None);
        assert_eq!(prompt(json!({"messages": []})), None);
    }

    #[test]
    fn a_long_prompt_is_cut_on_a_character_boundary() {
        let long = "é".repeat(MAX_PROMPT_CHARS + 5);
        let found = user_prompt(
            json!({"messages": [{"role": "user", "content": long}]})
                .to_string()
                .as_bytes(),
        )
        .unwrap();
        assert!(found.truncated);
        assert_eq!(found.text.chars().count(), MAX_PROMPT_CHARS);
    }
}
