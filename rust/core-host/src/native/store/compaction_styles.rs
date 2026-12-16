//! Style names are shared references. An existing empty map is intentional.
use super::*;
use std::sync::LazyLock;

static INITIAL: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("compaction_styles.json")).expect("bundled memory styles")
});

const KEYS: [(&str, &str); 3] = [
    ("compactionInstructions", "compaction_instructions"),
    ("compactionL1Instructions", "compaction_l1_instructions"),
    ("compactionL2Instructions", "compaction_l2_instructions"),
];

fn catalog(cfg: &Value) -> Result<&serde_json::Map<String, Value>, RpcError> {
    cfg.get("compaction_styles")
        .unwrap_or(&INITIAL)
        .as_object()
        .ok_or_else(|| invalid("记忆风格配置必须是对象"))
}

fn fields(input: &Value, base: &Value) -> RpcResult {
    let mut value = json!({});
    for (key, _) in KEYS {
        let source = if input.get(key).is_some() {
            input
        } else {
            base
        };
        value[key] = json!(optional(source, key)?.unwrap_or_default().trim());
    }
    if KEYS.iter().all(|(key, _)| field(&value, key).is_empty()) {
        return Err(invalid("请至少填写一项记忆风格要求"));
    }
    Ok(value)
}

fn users(cfg: &Value, name: &str) -> Vec<String> {
    cfg["agent_types"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, t)| t["compaction_style"] == name)
        .map(|(key, _)| key.clone())
        .collect()
}

pub(super) fn list(cfg: &Value) -> RpcResult {
    let mut rows = vec![];
    for (name, style) in catalog(cfg)? {
        let mut item = fields(style, &Value::Null)?;
        item["name"] = json!(name);
        item["users"] = json!(users(cfg, name));
        rows.push(item);
    }
    Ok(Value::Array(rows))
}

fn copy_fields(template: &mut Value, style: &Value) {
    for (key, col) in KEYS {
        if field(style, key).is_empty() {
            template.as_object_mut().unwrap().remove(col);
        } else {
            template[col] = style[key].clone();
        }
    }
}

pub(super) fn resolve(cfg: &Value, template: &Value) -> RpcResult {
    let name = field(template, "compaction_style");
    if name.is_empty() {
        return Ok(template.clone());
    }
    let style = catalog(cfg)?
        .get(name)
        .ok_or_else(|| invalid(format!("记忆风格「{name}」不存在")))?;
    let mut effective = json!({});
    copy_fields(&mut effective, &fields(style, &Value::Null)?);
    Ok(effective)
}

pub(super) fn modify(cfg: &mut Value, method: &str, p: &Value) -> RpcResult {
    let name = text(p, "name")?.trim();
    let deleting = method == "compactionStyle.delete";
    let original = if deleting {
        Some(name)
    } else {
        optional(p, "originalName")?.map(str::trim)
    };
    let mut styles = catalog(cfg)?.clone();
    let old = match original {
        Some(k) => styles
            .remove(k)
            .ok_or_else(|| invalid(format!("记忆风格「{k}」不存在")))?,
        None => Value::Null,
    };
    let affected = original.map(|k| users(cfg, k)).unwrap_or_default();
    if deleting {
        let style = fields(&old, &Value::Null)?;
        for user in &affected {
            let t = &mut cfg["agent_types"][user];
            t.as_object_mut().unwrap().remove("compaction_style");
            copy_fields(t, &style);
        }
    } else {
        if styles.contains_key(name) {
            return Err(invalid(format!("记忆风格「{name}」已存在")));
        }
        for key in p.as_object().unwrap().keys() {
            if !matches!(key.as_str(), "name" | "originalName")
                && !KEYS.iter().any(|(k, _)| key == k)
            {
                return Err(invalid(format!("记忆风格不支持字段 {key}")));
            }
        }
        let value = fields(p, &old)?;
        styles.insert(name.to_owned(), value);
        for user in &affected {
            cfg["agent_types"][user]["compaction_style"] = json!(name);
        }
    }
    cfg["compaction_styles"] = Value::Object(styles);
    Ok(
        json!({"name":name,"deleted":deleting,"affectedTemplates":affected,"compactionStyles":list(cfg)?}),
    )
}
