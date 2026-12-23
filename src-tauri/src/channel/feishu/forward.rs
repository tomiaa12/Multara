//! 飞书合并转发：事件只带占位，子消息用「获取指定消息」展开。

use std::collections::{HashMap, HashSet};

use serde_json::Value;
use tauri::AppHandle;

use super::super::{InboundEvent, InboundMessage, Installation, MediaRef};
use super::api::FeishuApi;
use super::decode::{decode_typed_content, parse_content, replace_mentions};

const MAX_DEPTH: usize = 4;
const MAX_CHILDREN: usize = 100;

pub fn expand_event(
    app: &AppHandle,
    installation: &Installation,
    event: InboundEvent,
) -> InboundEvent {
    match event {
        InboundEvent::Message(mut message) if message.merge_forward => {
            expand_message(app, installation, &mut message);
            InboundEvent::Message(message)
        }
        other => other,
    }
}

fn expand_message(app: &AppHandle, installation: &Installation, message: &mut InboundMessage) {
    let Ok((_, api)) = super::api_for(app, &installation.id) else {
        message.text = tr!("（合并转发消息读取失败）");
        return;
    };
    match expand_with_api(&api, &message.message_id) {
        Ok((text, media)) if !text.trim().is_empty() || !media.is_empty() => {
            message.text = text;
            message.media = media;
        }
        Ok(_) => {
            message.text = tr!("（合并转发消息没有读到内容）");
        }
        Err(error) => {
            crate::diag::write(&format!(
                "CHANNEL feishu {} 合并转发 {} 展开失败：{error}",
                installation.id, message.message_id
            ));
            message.text = tr!("（合并转发消息读取失败）");
        }
    }
}

fn expand_with_api(api: &FeishuApi, message_id: &str) -> Result<(String, Vec<MediaRef>), String> {
    let mut names = HashMap::new();
    let mut visited = HashSet::new();
    let mut media = Vec::new();
    let text = render_forward(api, message_id, 0, &mut names, &mut visited, &mut media)?;
    Ok((text, media))
}

fn render_forward(
    api: &FeishuApi,
    message_id: &str,
    depth: usize,
    names: &mut HashMap<String, String>,
    visited: &mut HashSet<String>,
    media: &mut Vec<MediaRef>,
) -> Result<String, String> {
    if depth >= MAX_DEPTH || !visited.insert(message_id.to_string()) {
        return Ok(tr!("（嵌套的合并转发未继续展开）"));
    }
    let items = api.get_message_items(message_id)?;
    Ok(render_items(
        &items,
        message_id,
        depth,
        names,
        visited,
        media,
        &|id| api.get_message_items(id),
        &mut |open_id| api.user_name(open_id).unwrap_or_default(),
    ))
}

fn render_items(
    items: &[Value],
    root_id: &str,
    depth: usize,
    names: &mut HashMap<String, String>,
    visited: &mut HashSet<String>,
    media: &mut Vec<MediaRef>,
    fetch: &dyn Fn(&str) -> Result<Vec<Value>, String>,
    mut lookup_name: &mut dyn FnMut(&str) -> String,
) -> String {
    let mut children: Vec<&Value> = items
        .iter()
        .filter(|item| item_id(item) != root_id)
        .collect();
    children.sort_by_key(|item| item_time(item));
    let hidden = children.len().saturating_sub(MAX_CHILDREN);
    if hidden > 0 {
        children.truncate(MAX_CHILDREN);
    }

    let mut lines = vec![tr!("合并转发的消息：")];
    if children.is_empty() {
        lines.push(tr!("（合并转发消息没有读到内容）"));
        return lines.join("\n");
    }

    for child in children {
        let child_id = item_id(child);
        let msg_type = child.get("msg_type").and_then(Value::as_str).unwrap_or("");
        let sender_id = child
            .pointer("/sender/id")
            .and_then(Value::as_str)
            .unwrap_or("");
        let speaker = speaker_label(sender_id, names, &mut lookup_name);
        if child.get("deleted").and_then(Value::as_bool) == Some(true) {
            lines.push(format!("{speaker}{}", tr!("（消息已撤回）")));
            continue;
        }
        if msg_type == "merge_forward" {
            let nested = if depth + 1 >= MAX_DEPTH || child_id.is_empty() {
                tr!("（嵌套的合并转发未继续展开）")
            } else if !visited.insert(child_id.clone()) {
                tr!("（嵌套的合并转发未继续展开）")
            } else {
                match fetch(&child_id) {
                    Ok(nested_items) => render_items(
                        &nested_items,
                        &child_id,
                        depth + 1,
                        names,
                        visited,
                        media,
                        &fetch,
                        &mut lookup_name,
                    ),
                    Err(_) => tr!("（嵌套的合并转发未继续展开）"),
                }
            };
            lines.push(format!("{speaker}{nested}"));
            continue;
        }
        let body = flatten_item(child, &child_id, media);
        lines.push(format!("{speaker}{body}"));
    }
    if hidden > 0 {
        lines.push(tr!("还有 {n} 条未展开", n = hidden));
    }
    lines.join("\n")
}

fn flatten_item(item: &Value, message_id: &str, media: &mut Vec<MediaRef>) -> String {
    let msg_type = item.get("msg_type").and_then(Value::as_str).unwrap_or("");
    let content = item
        .pointer("/body/content")
        .and_then(Value::as_str)
        .unwrap_or("");
    let parsed = parse_content(content);
    let before = media.len();
    let mut text = decode_typed_content(msg_type, &parsed, message_id, media);
    let mentions = item
        .get("mentions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    text = replace_mentions(&text, &mentions, None, None);
    if !text.trim().is_empty() {
        return text.trim().to_string();
    }
    if media.len() > before {
        return match msg_type {
            "image" => tr!("[图片]"),
            "audio" => tr!("[语音]"),
            "media" => tr!("[视频]"),
            _ => tr!("[文件]"),
        };
    }
    match msg_type {
        "image" => tr!("[图片]"),
        "file" => tr!("[文件]"),
        "audio" => tr!("[语音]"),
        "media" => tr!("[视频]"),
        "sticker" => tr!("[表情]"),
        "interactive" => tr!("[卡片]"),
        "share_chat" => tr!("[分享的群]"),
        "share_user" => tr!("[分享的名片]"),
        _ => tr!("[无法读取的内容]"),
    }
}

fn speaker_label(
    sender_id: &str,
    names: &mut HashMap<String, String>,
    lookup_name: &mut impl FnMut(&str) -> String,
) -> String {
    if sender_id.is_empty() {
        return format!("{}：", tr!("成员"));
    }
    if !names.contains_key(sender_id) {
        names.insert(sender_id.to_string(), lookup_name(sender_id));
    }
    let name = names.get(sender_id).map(String::as_str).unwrap_or("");
    if name.trim().is_empty() {
        format!("{}：", tr!("成员"))
    } else {
        format!("{}：", name.trim())
    }
}

fn item_id(item: &Value) -> String {
    item.get("message_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn item_time(item: &Value) -> i64 {
    item.get("create_time")
        .and_then(Value::as_str)
        .and_then(|value| value.parse().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::render_items;
    use crate::channel::MediaRef;
    use std::collections::{HashMap, HashSet};

    fn item(
        id: &str,
        msg_type: &str,
        content: &str,
        sender: &str,
        time: &str,
    ) -> serde_json::Value {
        serde_json::json!({
            "message_id": id,
            "msg_type": msg_type,
            "create_time": time,
            "sender": { "id": sender },
            "body": { "content": content },
        })
    }

    #[test]
    fn expands_text_and_image_children() {
        let items = vec![
            item(
                "om_root",
                "merge_forward",
                "Merged and Forwarded Message",
                "ou_a",
                "1",
            ),
            item("om_img", "image", r#"{"image_key":"img_1"}"#, "ou_b", "2"),
            item("om_txt", "text", r#"{"text":"帮忙看下"}"#, "ou_b", "3"),
        ];
        let mut names = HashMap::from([("ou_b".to_string(), "李四".to_string())]);
        let mut visited = HashSet::new();
        let mut media = Vec::<MediaRef>::new();
        let text = render_items(
            &items,
            "om_root",
            0,
            &mut names,
            &mut visited,
            &mut media,
            &|_| Ok(Vec::new()),
            &mut |_| String::new(),
        );
        assert!(text.contains("合并转发的消息："));
        assert!(text.contains("李四：[图片]"));
        assert!(text.contains("李四：帮忙看下"));
        assert_eq!(media.len(), 1);
        assert_eq!(media[0].file_key, "img_1");
        assert_eq!(media[0].message_id, "om_img");
    }
}
