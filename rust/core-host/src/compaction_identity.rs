//! Preserve v1 summary evidence across application versions. Offsets in SQLite are
//! UTF-16 code units. Only a verified structured mark may shorten a name.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[derive(Serialize, Deserialize)]
struct Mark {
    offset: usize,
    pronoun: String,
    name: String,
}

impl Mark {
    fn marked(&self) -> String {
        format!("{}[{}]", self.pronoun, self.name)
    }
}

pub(crate) fn valid_pronoun(word: &str) -> bool {
    const PRONOUNS: &[&str] = &[
        "你",
        "您",
        "妳",
        "you",
        "tu",
        "tú",
        "vous",
        "toi",
        "du",
        "usted",
        "vos",
        "você",
        "voi",
        "jij",
        "je",
        "u",
        "ni",
        "ty",
        "wy",
        "cię",
        "ciebie",
        "vy",
        "ты",
        "вы",
        "ти",
        "ви",
        "sen",
        "siz",
        "sinä",
        "te",
        "εσύ",
        "εσείς",
        "أنت",
        "أنتَ",
        "أنتِ",
        "אתה",
        "את",
        "तुम",
        "आप",
        "तू",
        "তুমি",
        "আপনি",
        "あなた",
        "君",
        "きみ",
        "貴方",
        "너",
        "당신",
        "bạn",
        "anda",
        "kamu",
        "awak",
        "คุณ",
        "เธอ",
        "ikaw",
        "kayo",
    ];
    matches!(word, "Sie" | "Lei") || PRONOUNS.contains(&word.to_lowercase().as_str())
}

fn digest(member: &str, text: &str, marks: &[Mark]) -> String {
    // The triples are individual elements of the outer array in the original
    // format. Serializing the metadata object would change existing hashes.
    let mut fields = vec![json!(member), json!(text)];
    fields.extend(marks.iter().map(|m| json!([m.offset, m.pronoun, m.name])));
    let bytes = serde_json::to_vec(&fields).expect("strings and integer offsets");
    format!("{:x}", Sha256::digest(bytes))
}

/// Advance from the previous verified mark in one pass. A position in the
/// middle of a surrogate pair or beyond the text is invalid.
fn utf8_offset(text: &str, mut units: usize) -> Option<usize> {
    let mut bytes = 0;
    for ch in text.chars() {
        if units == 0 {
            break;
        }
        units = units.checked_sub(ch.len_utf16())?;
        bytes += ch.len_utf8();
    }
    (units == 0).then_some(bytes)
}

fn project(member: &str, text: &str, marks: &[Mark]) -> Option<Value> {
    let mut parts = Vec::new();
    let mut action = String::new();
    let mut remaining = text;
    let mut consumed = 0;
    for mark in marks {
        if mark.name.is_empty() || !valid_pronoun(&mark.pronoun) {
            return None;
        }
        let start = utf8_offset(remaining, mark.offset.checked_sub(consumed)?)?;
        let (literal, rest) = remaining.split_at(start);
        let expected = mark.marked();
        remaining = rest.strip_prefix(&expected)?;
        consumed = mark.offset + expected.encode_utf16().count();
        if !literal.is_empty() {
            parts.push(json!(literal));
            action.push_str(literal);
        }
        parts.push(json!({"self": mark.pronoun}));
        action.push_str(&mark.pronoun);
    }
    if !remaining.is_empty() || parts.is_empty() {
        parts.push(json!(remaining));
        action.push_str(remaining);
    }
    Some(json!({
        "text": text, "actionText": action, "parts": parts,
        "metadata": {"version": 1, "memberId": member, "digest": digest(member, text, marks), "marks": marks},
    }))
}

fn restore(member: &str, text: &str, metadata: &Value) -> Option<(Vec<Mark>, Value)> {
    if member.is_empty() || metadata["version"] != 1 || metadata["memberId"] != member {
        return None;
    }
    // serde also accepts structs serialized as positional arrays. Legacy
    // metadata requires named fields and must reject that alternate shape.
    let entries = metadata["marks"].as_array()?;
    if !entries.iter().all(Value::is_object) {
        return None;
    }
    let marks: Vec<Mark> = serde_json::from_value(metadata["marks"].clone()).ok()?;
    let rendered = project(member, text, &marks)?;
    (metadata["digest"] == rendered["metadata"]["digest"]).then_some((marks, rendered))
}

fn generate(member: &str, args: &Value) -> Option<Value> {
    let name = args["name"].as_str()?;
    let parts = args["parts"].as_array()?;
    if member.is_empty() || name.is_empty() || parts.is_empty() {
        return None;
    }
    // These sources are restricted to the current batch. References and
    // transcript text supply no evidence, even when they quote a self object.
    let allows_self = match (args["authors"].as_array(), args["childParts"].as_array()) {
        (Some(authors), None) => authors.iter().any(|id| id == member),
        (None, Some(children)) => children.iter().any(|child| {
            child.as_array().is_some_and(|parts| {
                parts.iter().any(|part| {
                    part.as_object().is_some_and(|fields| fields.len() == 1)
                        && part["self"].as_str().is_some_and(valid_pronoun)
                })
            })
        }),
        _ => return None,
    };
    let mut text = String::new();
    let mut marks = Vec::new();
    let mut offset = 0;
    for part in parts {
        if let Some(literal) = part.as_str() {
            text.push_str(literal);
            offset += literal.encode_utf16().count();
        } else {
            if !allows_self || part.as_object()?.len() != 1 {
                return None;
            }
            let mark = Mark {
                offset,
                pronoun: part["self"].as_str()?.to_owned(),
                name: name.to_owned(),
            };
            let rendered = mark.marked();
            offset += rendered.encode_utf16().count();
            text.push_str(&rendered);
            marks.push(mark);
        }
    }
    if text
        .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
        .is_empty()
    {
        return None;
    }
    project(member, &text, &marks)
}

fn concatenate(member: &str, args: &Value) -> Option<Value> {
    let separator = args["separator"].as_str()?;
    let mut text = String::new();
    let mut marks = Vec::new();
    let mut offset = 0;
    for (index, child) in args["children"].as_array()?.iter().enumerate() {
        if index != 0 {
            text.push_str(separator);
            offset += separator.encode_utf16().count();
        }
        let body = child["text"].as_str()?;
        if let Some((mut verified, _)) = restore(member, body, &child["metadata"]) {
            for mark in &mut verified {
                mark.offset += offset;
            }
            marks.extend(verified);
        }
        text.push_str(body);
        offset += body.encode_utf16().count();
    }
    project(member, &text, &marks)
}

pub(crate) fn decide(method: &str, args: &Value) -> Result<Value, &'static str> {
    let member = args["memberId"].as_str().ok_or("invalid_identity_member")?;
    let result = match method {
        "identity.generate" => generate(member, args),
        "identity.restore" => {
            let text = args["text"].as_str().ok_or("invalid_identity_text")?;
            restore(member, text, &args["metadata"]).map(|(_, rendered)| rendered)
        }
        "identity.concatenate" => concatenate(member, args),
        _ => return Err("unknown_identity_method"),
    };
    Ok(result.unwrap_or_else(|| json!({"invalid": true})))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Value {
        json!({
            "memberId": "one",
            "text": "🐞 你[小林]。你[小林]答应。You[小林]",
            "metadata": {
                "version": 1, "memberId": "one",
                "digest": "475a11be967871ea452738c7f7a31ee29461ca77df12a003999a06b5bd92a3db",
                "marks": [
                    {"offset":9,"pronoun":"你","name":"小林"},
                    {"offset":17,"pronoun":"You","name":"小林"}
                ]
            }
        })
    }

    #[test]
    fn v1_snapshot_round_trips_non_bmp_offsets_and_quoted_markers() {
        let saved = fixture();
        let parts = json!(["🐞 你[小林]。", {"self":"你"}, "答应。", {"self":"You"}]);
        let generated = decide(
            "identity.generate",
            &json!({
                "memberId":"one", "name":"小林", "parts":parts, "authors":[null,"one"],
            }),
        )
        .unwrap();
        assert_eq!(generated["text"], saved["text"]);
        assert_eq!(generated["metadata"], saved["metadata"]);
        let restored = decide("identity.restore", &saved).unwrap();
        assert_eq!(restored, generated);
        assert_eq!(restored["parts"], parts);
        assert_eq!(restored["actionText"], "🐞 你[小林]。你答应。You");
    }

    #[test]
    fn reject_changed_text_scope_and_marker_positions() {
        let saved = fixture();
        for (pointer, value) in [
            ("/text", json!("changed")),
            ("/memberId", json!("other")),
            ("/metadata/version", json!(2)),
            ("/metadata/marks/0/offset", json!(3)), // identical quoted marker
            ("/metadata/marks/0/offset", json!(1)), // split surrogate pair
            ("/metadata/marks/1/offset", json!(9)), // overlap
            ("/metadata/marks/0", json!([9, "你", "小林"])),
        ] {
            let mut changed = saved.clone();
            *changed.pointer_mut(pointer).unwrap() = value;
            assert_eq!(
                decide("identity.restore", &changed).unwrap()["invalid"],
                true
            );
        }
    }

    #[test]
    fn only_current_batch_evidence_can_enable_a_self_mark() {
        let mut args = json!({
            "memberId":"one", "name":"小林", "parts":[{"self":"你"}],
            "authors":[null, "another"]
        });
        assert!(generate("one", &args).is_none());
        args["authors"] = Value::Null;
        args["childParts"] = json!([["你[小林]", "{\"self\":\"你\"}"]]);
        assert!(generate("one", &args).is_none());
        args["childParts"] = json!([[{"self":"You"}]]);
        assert_eq!(generate("one", &args).unwrap()["actionText"], "你");
        for parts in [
            json!([]),
            json!([" "]),
            json!([null]),
            json!([{"self":"sie"}]),
            json!([{"self":"you[Name]"}]),
            json!([{"self":"你","name":"other"}]),
        ] {
            args["parts"] = parts;
            assert!(generate("one", &args).is_none());
        }
    }

    #[test]
    fn concatenation_preserves_historical_names_and_foreign_literals() {
        let renamed = generate(
            "one",
            &json!({
                "name":"新🐈", "authors":["one"], "parts":[{"self":"你"}]
            }),
        )
        .unwrap();
        let foreign = generate(
            "two",
            &json!({
                "name":"小林", "authors":["two"], "parts":[{"self":"你"}]
            }),
        )
        .unwrap();
        let args = json!({
            "memberId":"one", "separator":" 🐾 ",
            "children":[fixture(), {"text":"legacy You[小林]"}, foreign, renamed]
        });
        let joined = decide("identity.concatenate", &args).unwrap();
        assert_eq!(
            joined["text"],
            "🐞 你[小林]。你[小林]答应。You[小林] 🐾 legacy You[小林] 🐾 你[小林] 🐾 你[新🐈]"
        );
        assert_eq!(
            joined["actionText"],
            "🐞 你[小林]。你答应。You 🐾 legacy You[小林] 🐾 你[小林] 🐾 你"
        );
        let (_, restored) =
            restore("one", joined["text"].as_str().unwrap(), &joined["metadata"]).unwrap();
        assert_eq!(restored, joined);
    }
}
