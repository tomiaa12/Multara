use serde_json::{json, Value};

use super::transform::{CanonicalRequest, CanonicalResponse, Message, Part, Tool};

pub(super) fn render_lmstudio_request(request: &CanonicalRequest, model: &str) -> Value {
    let mut body = json!({
        "model": model,
        "input": conversation_text(request),
        "stream": false,
    });
    insert_text(&mut body, "system_prompt", &request.system);
    insert_u64(&mut body, "max_output_tokens", request.max_tokens);
    insert_f64(&mut body, "temperature", request.temperature);
    insert_f64(&mut body, "top_p", request.top_p);
    if !request.tools.is_empty() {
        body["tools"] = json!(request.tools.iter().map(openai_tool).collect::<Vec<_>>());
    }
    body
}

pub(super) fn parse_lmstudio_response(body: Value) -> Result<CanonicalResponse, String> {
    let output = body.get("output").and_then(Value::as_array);
    let mut text = String::new();
    let mut reasoning = String::new();
    let mut tool_calls = Vec::new();
    for item in output.into_iter().flatten() {
        match item.get("type").and_then(Value::as_str).unwrap_or_default() {
            "message" => text.push_str(&content_text(item.get("content"))),
            "reasoning" => reasoning.push_str(&content_text(item.get("content"))),
            "tool_call" | "function_call" => {
                tool_calls.push((
                    string_at(item, "id"),
                    string_at(item, "name"),
                    item.get("arguments").cloned().unwrap_or_else(|| json!({})),
                ));
            }
            _ => {
                if text.is_empty() {
                    text.push_str(&content_text(item.get("content")));
                }
            }
        }
    }
    if text.is_empty() {
        text = string_at(&body, "output_text");
    }
    Ok(CanonicalResponse {
        id: first_string(&body, &["response_id", "id"]),
        model: string_at(&body, "model"),
        text,
        tool_calls,
        input_tokens: u64_at(&body, "/stats/input_tokens")
            .max(u64_at(&body, "/usage/input_tokens")),
        output_tokens: u64_at(&body, "/stats/output_tokens")
            .max(u64_at(&body, "/usage/output_tokens")),
        stop_reason: first_string(&body, &["stop_reason", "finish_reason"]),
        reasoning_text: reasoning,
        ..CanonicalResponse::default()
    })
}

pub(super) fn render_ollama_request(request: &CanonicalRequest, model: &str) -> Value {
    let mut messages = Vec::new();
    if !request.system.is_empty() {
        messages.push(json!({ "role": "system", "content": request.system }));
    }
    for message in &request.messages {
        messages.push(ollama_message(message));
    }
    let mut body = json!({
        "model": model,
        "messages": messages,
        "stream": false,
    });
    let mut options = json!({});
    insert_u64(&mut options, "num_predict", request.max_tokens);
    insert_f64(&mut options, "temperature", request.temperature);
    insert_f64(&mut options, "top_p", request.top_p);
    if options.as_object().is_some_and(|object| !object.is_empty()) {
        body["options"] = options;
    }
    if !request.tools.is_empty() {
        body["tools"] = json!(request.tools.iter().map(openai_tool).collect::<Vec<_>>());
    }
    body
}

pub(super) fn parse_ollama_response(body: Value) -> Result<CanonicalResponse, String> {
    let message = body.get("message").unwrap_or(&Value::Null);
    Ok(CanonicalResponse {
        id: string_at(&body, "id"),
        model: string_at(&body, "model"),
        text: content_text(message.get("content")),
        tool_calls: openai_tool_calls(message.get("tool_calls")),
        input_tokens: body
            .get("prompt_eval_count")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        output_tokens: body.get("eval_count").and_then(Value::as_u64).unwrap_or(0),
        stop_reason: string_at(&body, "done_reason"),
        reasoning_text: content_text(message.get("thinking")),
        ..CanonicalResponse::default()
    })
}

pub(super) fn render_completions_request(request: &CanonicalRequest, model: &str) -> Value {
    let mut body = json!({
        "model": model,
        "prompt": conversation_prompt(request),
        "stream": false,
    });
    insert_u64(&mut body, "max_tokens", request.max_tokens);
    insert_f64(&mut body, "temperature", request.temperature);
    insert_f64(&mut body, "top_p", request.top_p);
    if let Some(stop) = &request.stop {
        body["stop"] = stop.clone();
    }
    body
}

pub(super) fn parse_completions_response(body: Value) -> Result<CanonicalResponse, String> {
    Ok(CanonicalResponse {
        id: string_at(&body, "id"),
        model: string_at(&body, "model"),
        text: body
            .pointer("/choices/0/text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        input_tokens: u64_at(&body, "/usage/prompt_tokens"),
        output_tokens: u64_at(&body, "/usage/completion_tokens"),
        stop_reason: body
            .pointer("/choices/0/finish_reason")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        ..CanonicalResponse::default()
    })
}

pub(super) fn render_cohere_request(request: &CanonicalRequest, model: &str) -> Value {
    let mut messages = Vec::new();
    if !request.system.is_empty() {
        messages.push(json!({ "role": "system", "content": request.system }));
    }
    for message in &request.messages {
        messages.push(cohere_message(message));
    }
    let mut body = json!({
        "model": model,
        "messages": messages,
        "stream": false,
    });
    insert_u64(&mut body, "max_tokens", request.max_tokens);
    insert_f64(&mut body, "temperature", request.temperature);
    insert_f64(&mut body, "p", request.top_p);
    if !request.tools.is_empty() {
        body["tools"] = json!(request.tools.iter().map(openai_tool).collect::<Vec<_>>());
    }
    body
}

pub(super) fn parse_cohere_response(body: Value) -> Result<CanonicalResponse, String> {
    let message = body.get("message").unwrap_or(&Value::Null);
    Ok(CanonicalResponse {
        id: first_string(&body, &["id", "generation_id"]),
        model: string_at(&body, "model"),
        text: content_text(message.get("content")),
        tool_calls: cohere_tool_calls(message.get("tool_calls")),
        input_tokens: u64_at(&body, "/usage/tokens/input_tokens")
            .max(u64_at(&body, "/usage/billed_units/input_tokens")),
        output_tokens: u64_at(&body, "/usage/tokens/output_tokens")
            .max(u64_at(&body, "/usage/billed_units/output_tokens")),
        stop_reason: first_string(&body, &["finish_reason", "finishReason"]),
        ..CanonicalResponse::default()
    })
}

pub(super) fn render_bedrock_request(request: &CanonicalRequest, _model: &str) -> Value {
    let mut body = json!({
        "messages": request.messages.iter().map(bedrock_message).collect::<Vec<_>>(),
    });
    if !request.system.is_empty() {
        body["system"] = json!([{ "text": request.system }]);
    }
    let mut inference = json!({});
    insert_u64(&mut inference, "maxTokens", request.max_tokens);
    insert_f64(&mut inference, "temperature", request.temperature);
    insert_f64(&mut inference, "topP", request.top_p);
    if inference
        .as_object()
        .is_some_and(|object| !object.is_empty())
    {
        body["inferenceConfig"] = inference;
    }
    if !request.tools.is_empty() {
        body["toolConfig"] = json!({
            "tools": request.tools.iter().map(|tool| json!({
                "toolSpec": {
                    "name": tool.name,
                    "description": tool.description,
                    "inputSchema": { "json": tool.parameters }
                }
            })).collect::<Vec<_>>()
        });
    }
    body
}

pub(super) fn parse_bedrock_response(body: Value) -> Result<CanonicalResponse, String> {
    let content = body.pointer("/output/message/content");
    let mut text = String::new();
    let mut tool_calls = Vec::new();
    for item in content.and_then(Value::as_array).into_iter().flatten() {
        if let Some(value) = item.get("text").and_then(Value::as_str) {
            text.push_str(value);
        }
        if let Some(call) = item.get("toolUse") {
            tool_calls.push((
                string_at(call, "toolUseId"),
                string_at(call, "name"),
                call.get("input").cloned().unwrap_or_else(|| json!({})),
            ));
        }
    }
    Ok(CanonicalResponse {
        model: string_at(&body, "model"),
        text,
        tool_calls,
        input_tokens: u64_at(&body, "/usage/inputTokens"),
        output_tokens: u64_at(&body, "/usage/outputTokens"),
        stop_reason: string_at(&body, "stopReason"),
        ..CanonicalResponse::default()
    })
}

pub(super) fn render_llamacpp_request(request: &CanonicalRequest, model: &str) -> Value {
    let mut body = json!({
        "model": model,
        "prompt": conversation_prompt(request),
        "stream": false,
    });
    insert_u64(&mut body, "n_predict", request.max_tokens);
    insert_f64(&mut body, "temperature", request.temperature);
    insert_f64(&mut body, "top_p", request.top_p);
    body
}

pub(super) fn parse_llamacpp_response(body: Value) -> Result<CanonicalResponse, String> {
    Ok(CanonicalResponse {
        model: string_at(&body, "model"),
        text: first_string(&body, &["content", "response"]),
        input_tokens: body
            .get("tokens_evaluated")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        output_tokens: body
            .get("tokens_predicted")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        stop_reason: if body.get("stop").and_then(Value::as_bool) == Some(true) {
            "stop".into()
        } else {
            String::new()
        },
        ..CanonicalResponse::default()
    })
}

fn ollama_message(message: &Message) -> Value {
    let tool_results = message
        .parts
        .iter()
        .filter_map(|part| match part {
            Part::ToolResult { output, .. } => Some(content_text(Some(output))),
            _ => None,
        })
        .collect::<Vec<_>>();
    if !tool_results.is_empty() {
        return json!({ "role": "tool", "content": tool_results.join("\n") });
    }
    let tool_calls = message
        .parts
        .iter()
        .filter_map(|part| match part {
            Part::ToolCall {
                id,
                name,
                arguments,
                ..
            } => Some(json!({
                "id": id,
                "type": "function",
                "function": { "name": name, "arguments": arguments }
            })),
            _ => None,
        })
        .collect::<Vec<_>>();
    let mut body = json!({
        "role": message.role,
        "content": parts_text(&message.parts),
    });
    if !tool_calls.is_empty() {
        body["tool_calls"] = json!(tool_calls);
    }
    body
}

fn cohere_message(message: &Message) -> Value {
    let tool_results = message
        .parts
        .iter()
        .filter_map(|part| match part {
            Part::ToolResult { id, output, .. } => Some(json!({
                "role": "tool",
                "tool_call_id": id,
                "content": content_text(Some(output)),
            })),
            _ => None,
        })
        .collect::<Vec<_>>();
    if let Some(first) = tool_results.first() {
        return first.clone();
    }
    json!({
        "role": message.role,
        "content": parts_text(&message.parts),
    })
}

fn bedrock_message(message: &Message) -> Value {
    let mut content = Vec::new();
    for part in &message.parts {
        match part {
            Part::Text(text) => content.push(json!({ "text": text })),
            Part::ToolCall { id, name, arguments, .. } => content.push(json!({
                "toolUse": { "toolUseId": id, "name": name, "input": arguments }
            })),
            Part::ToolResult { id, output, .. } => content.push(json!({
                "toolResult": { "toolUseId": id, "content": [{ "text": content_text(Some(output)) }] }
            })),
            _ => {}
        }
    }
    json!({
        "role": if message.role == "assistant" { "assistant" } else { "user" },
        "content": content,
    })
}

fn conversation_text(request: &CanonicalRequest) -> String {
    request
        .messages
        .iter()
        .map(|message| format!("{}: {}", message.role, parts_text(&message.parts)))
        .collect::<Vec<_>>()
        .join("\n")
}

fn conversation_prompt(request: &CanonicalRequest) -> String {
    let mut lines = Vec::new();
    if !request.system.is_empty() {
        lines.push(request.system.clone());
    }
    for message in &request.messages {
        lines.push(format!("{}: {}", message.role, parts_text(&message.parts)));
    }
    lines.push("assistant:".into());
    lines.join("\n")
}

fn parts_text(parts: &[Part]) -> String {
    parts
        .iter()
        .filter_map(|part| match part {
            Part::Text(text) => Some(text.as_str()),
            Part::Reasoning { text, .. } => Some(text.as_str()),
            Part::ToolResult { output, .. } => Some(output.as_str().unwrap_or("")),
            _ => None,
        })
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn openai_tool(tool: &Tool) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": tool.name,
            "description": tool.description,
            "parameters": tool.parameters,
        }
    })
}

fn openai_tool_calls(value: Option<&Value>) -> Vec<(String, String, Value)> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|call| {
            (
                string_at(call, "id"),
                call.pointer("/function/name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                call.pointer("/function/arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
            )
        })
        .collect()
}

fn cohere_tool_calls(value: Option<&Value>) -> Vec<(String, String, Value)> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|call| {
            (
                string_at(call, "id"),
                call.pointer("/function/name")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| call.get("name").and_then(Value::as_str).unwrap_or_default())
                    .to_string(),
                call.pointer("/function/arguments")
                    .cloned()
                    .or_else(|| call.get("parameters").cloned())
                    .unwrap_or_else(|| json!({})),
            )
        })
        .collect()
}

fn content_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.get("text")
                    .and_then(Value::as_str)
                    .or_else(|| item.as_str())
                    .unwrap_or_default()
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join(""),
        Some(Value::Object(object)) => {
            content_text(object.get("text").or_else(|| object.get("content")))
        }
        _ => String::new(),
    }
}

fn insert_text(body: &mut Value, key: &str, value: &str) {
    if !value.is_empty() {
        body[key] = Value::String(value.to_string());
    }
}

fn insert_u64(body: &mut Value, key: &str, value: Option<u64>) {
    if let Some(value) = value {
        body[key] = json!(value);
    }
}

fn insert_f64(body: &mut Value, key: &str, value: Option<f64>) {
    if let Some(value) = value {
        body[key] = json!(value);
    }
}

fn string_at(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn first_string(value: &Value, keys: &[&str]) -> String {
    keys.iter()
        .map(|key| string_at(value, key))
        .find(|text| !text.is_empty())
        .unwrap_or_default()
}

fn u64_at(value: &Value, pointer: &str) -> u64 {
    value.pointer(pointer).and_then(Value::as_u64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gateway_proxy::transform::{CanonicalRequest, Message, Part};

    #[test]
    fn renders_ollama_chat_and_reads_native_response() {
        let request = CanonicalRequest {
            system: "sys".into(),
            messages: vec![Message {
                role: "user".into(),
                parts: vec![Part::Text("hi".into())],
            }],
            ..CanonicalRequest::default()
        };
        let rendered = render_ollama_request(&request, "qwen");
        assert_eq!(rendered["model"], "qwen");
        assert_eq!(rendered["messages"][0]["role"], "system");
        let parsed = parse_ollama_response(json!({
            "model": "qwen",
            "message": { "role": "assistant", "content": "ok" },
            "done_reason": "stop",
            "prompt_eval_count": 2,
            "eval_count": 1
        }))
        .unwrap();
        assert_eq!(parsed.text, "ok");
        assert_eq!(parsed.output_tokens, 1);
    }

    #[test]
    fn reads_lmstudio_and_bedrock_text() {
        let lmstudio = parse_lmstudio_response(json!({
            "model": "local",
            "output": [{ "type": "message", "content": "hello" }]
        }))
        .unwrap();
        assert_eq!(lmstudio.text, "hello");
        let bedrock = parse_bedrock_response(json!({
            "output": { "message": { "content": [{ "text": "hello" }] } },
            "stopReason": "end_turn",
            "usage": { "inputTokens": 3, "outputTokens": 2 }
        }))
        .unwrap();
        assert_eq!(bedrock.text, "hello");
        assert_eq!(bedrock.input_tokens, 3);
    }
}
