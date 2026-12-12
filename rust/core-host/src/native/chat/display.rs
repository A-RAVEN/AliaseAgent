//! A single user message owns one display order across model requests. Protocol
//! item IDs address updates, whereas a display ID identifies one visible segment.
use super::*;

#[derive(Default)]
pub(super) struct Positions {
    next: usize,
    tools: HashMap<String, usize>,
}

impl Positions {
    fn allocate(&mut self) -> usize {
        let order = self.next;
        self.next += 1;
        order
    }
}

fn part(turn: &Turn, kind: &str, order: usize) -> Value {
    json!({"turnId":turn.run_id,"id":format!("{kind}:{order}"),"order":order,"kind":kind})
}

pub(super) fn tool(turn: &Turn, id: &str) -> Value {
    let mut positions = turn.positions.lock().unwrap();
    let order = if let Some(order) = positions.tools.get(id) {
        *order
    } else {
        let order = positions.allocate();
        positions.tools.insert(id.to_owned(), order);
        order
    };
    let mut value = part(turn, "tool", order);
    value["toolId"] = json!(id);
    value
}

pub(super) fn for_row(turn: &Turn, reply: &Reply, calls: &[Value]) -> Option<Value> {
    if turn.member().is_some() {
        return None;
    }
    let mut parts = reply.parts.clone();
    parts.extend(
        calls
            .iter()
            .filter_map(|call| Some(tool(turn, call["id"].as_str()?))),
    );
    parts.sort_by_key(|p| p["order"].as_u64());
    (!parts.is_empty()).then_some(Value::Array(parts))
}

/// Buffers one gateway request or one external exchange. Tool results can be
/// written earlier than surrounding text, which remains editable until final.
#[derive(Default)]
pub(super) struct Parts {
    text: Vec<Value>,
    items: HashMap<String, Vec<usize>>,
    thoughts: Vec<Value>,
    thinking_items: HashMap<String, usize>,
}

fn emit_text(turn: &Turn, delta: &str, value: &Value) {
    turn.event("assistant.chunk", json!({"text":delta,"displayPart":value}));
}

impl Parts {
    pub fn chunk(&mut self, turn: &Turn, item: &str, delta: &str) {
        if turn.member().is_some() {
            turn.event("assistant.chunk", json!({"text":delta}));
            return;
        }
        let indices = self.items.entry(item.to_owned()).or_default();
        let mut positions = turn.positions.lock().unwrap();
        let index = if let Some(&last) = indices.last()
            && self.text[last]["order"].as_u64() == positions.next.checked_sub(1).map(|n| n as u64)
        {
            last
        } else {
            let mut value = part(turn, "text", positions.allocate());
            value["text"] = json!("");
            indices.push(self.text.len());
            self.text.push(value);
            self.text.len() - 1
        };
        drop(positions);
        if let Value::String(text) = &mut self.text[index]["text"] {
            text.push_str(delta);
        }
        emit_text(turn, delta, &self.text[index]);
    }

    pub fn received(&self, item: &str) -> String {
        self.items
            .get(item)
            .into_iter()
            .flatten()
            .filter_map(|&i| self.text[i]["text"].as_str())
            .collect()
    }

    pub fn complete(&mut self, turn: &Turn, item: &str, text: &str) {
        let received = self.received(item);
        if let Some(suffix) = text.strip_prefix(&received) {
            if !suffix.is_empty() {
                self.chunk(turn, item, suffix);
            }
            return;
        }
        // A provider can correct a streamed item spanning several tool calls.
        // Preserve persisted UTF-16 boundaries without splitting a surrogate pair.
        let Some(indices) = self.items.get(item) else {
            return;
        };
        let mut rest = text;
        for (i, &index) in indices.iter().enumerate() {
            let value = &mut self.text[index];
            let before = value["text"].as_str().unwrap_or_default();
            let mut end = rest.len();
            if i + 1 != indices.len() {
                let size = before.encode_utf16().count();
                let mut units = 0;
                for (offset, ch) in rest.char_indices() {
                    if units >= size {
                        end = offset;
                        break;
                    }
                    units += ch.len_utf16();
                }
            }
            let (updated, tail) = rest.split_at(end);
            rest = tail;
            if updated != before {
                let delta = updated.strip_prefix(before).unwrap_or("");
                value["text"] = json!(updated);
                emit_text(turn, delta, value);
            }
        }
    }

    pub fn thinking(
        &mut self,
        turn: &Turn,
        item: &str,
        index: usize,
        text: &str,
        signature: &Value,
        append: bool,
    ) {
        let (kind, mut data) = if append {
            ("thinking.delta", json!({"index":index,"delta":text}))
        } else {
            (
                "thinking.block",
                json!({"index":index,"thinking":text,"signature":signature}),
            )
        };
        if turn.member().is_none() {
            let slot = self
                .thinking_items
                .entry(item.to_owned())
                .or_insert_with(|| {
                    let order = turn.positions.lock().unwrap().allocate();
                    let mut value = part(turn, "thinking", order);
                    value["index"] = json!(index);
                    value["text"] = json!("");
                    self.thoughts.push(value);
                    self.thoughts.len() - 1
                });
            let value = &mut self.thoughts[*slot];
            if let Value::String(s) = &mut value["text"] {
                if !append {
                    s.clear();
                }
                s.push_str(text);
            }
            data["displayPart"] = value.clone();
        }
        turn.event(kind, data);
    }

    pub fn take_thinking(&mut self) -> Vec<Value> {
        self.thinking_items.clear();
        std::mem::take(&mut self.thoughts)
    }

    pub fn finish(mut self) -> Vec<Value> {
        self.text.append(&mut self.thoughts);
        self.text.sort_by_key(|p| p["order"].as_u64());
        self.text
    }
}
