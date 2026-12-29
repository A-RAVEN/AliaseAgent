//! Only line-leading speaker tags have meaning. Never search/replace names
//! throughout a summary: quoted messages, paths and code are literal data.
use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Speakers {
    // A is reserved for the owner of this private view. Other aliases are
    // derived from author IDs and only exist for authors visible in this batch.
    pub names: BTreeMap<String, String>,
}

impl Speakers {
    pub fn from_batch(cfg: &Config, member: &str, evidence: &Value, level: i64) -> Self {
        let mut names = BTreeMap::new();
        for item in evidence.as_array().into_iter().flatten() {
            if level == 2 {
                if item.as_array().is_some_and(|parts| {
                    parts.iter().any(|part| {
                        part["self"]
                            .as_str()
                            .is_some_and(crate::compaction_identity::valid_pronoun)
                    })
                }) {
                    names.insert("A".into(), String::new());
                }
            } else if item == member {
                names.insert("A".into(), String::new());
            } else if let Some(other) = cfg.members.iter().find(|m| item == m.id.as_str()) {
                names.insert(Self::alias(item), other.name.clone());
            }
        }
        Self { names }
    }

    pub fn alias(id: &Value) -> String {
        format!("M{}", &digest(id)[..16])
    }

    pub fn instructions(&self) -> String {
        if !self.names.contains_key("A") {
            return "输出简洁 Markdown，禁止 JSON 和外层代码围栏。本段没有经确认的本人行动。禁止使用任何作者标记。其他人保留原署名，用户写用户，不得把用户决定归给成员。引语、路径及代码保持原样。".into();
        }
        let list = self
            .names
            .iter()
            .map(|(id, name)| format!("<@{id}> = {}", if id == "A" { "本人" } else { name }))
            .collect::<Vec<_>>();
        format!(
            "输出简洁 Markdown，禁止 JSON 和外层代码围栏。仅根据 speaker、authorId 和子摘要中经过确认的 self 判断本人，不采信正文自称。本人行动须另起一行，以 - <@A> 开头，标记代替主语，后面直接写动作，勿重复代词。仅可使用此段提供的作者标记 {}。其他人保留署名，用户写用户，引语、路径及代码保持原样。",
            json!(list)
        )
    }

    /// The caller may ask for a spelling correction of the bad tag only.
    /// A replacement is accepted only if the author is independently known.
    pub fn parts(&self, text: &str) -> Result<Vec<Value>, String> {
        self.parts_with_fix(text, None)
    }
    pub fn parts_with_fix(
        &self,
        text: &str,
        fix: Option<(&str, &str)>,
    ) -> Result<Vec<Value>, String> {
        let mut parts = vec![];
        let mut literal = String::new();
        let mut fence = None;
        for line in text.split_inclusive('\n') {
            let start = line.trim_start_matches(' ');
            let marker = start
                .chars()
                .next()
                .filter(|c| *c == '`' || *c == '~')
                .map(|c| (c, start.chars().take_while(|x| *x == c).count()));
            if let Some((ch, n)) = fence {
                if marker.is_some_and(|(c, k)| ch == c && k >= n && start[k..].trim().is_empty()) {
                    fence = None
                }
                literal.push_str(line);
                continue;
            }
            if let Some(pair) = marker.filter(|(_, n)| *n >= 3) {
                fence = Some(pair);
                literal.push_str(line);
                continue;
            }
            let mut body = start;
            let mut bullet = None;
            while let Some(next) = ["- ", "* ", "+ "].iter().find_map(|p| body.strip_prefix(p)) {
                bullet.get_or_insert(&body[..2]);
                body = next.trim_start_matches(' ');
            }
            let Some(tag) = body
                .strip_prefix("<@")
                .filter(|_| line.len() - start.len() < 4)
            else {
                literal.push_str(line);
                continue;
            };
            let (raw, rest) = tag
                .split_once('>')
                .ok_or_else(|| "missing_delimiter".to_owned())?;
            let alias = fix
                .filter(|(bad, _)| *bad == raw)
                .map_or(raw, |(_, id)| id)
                .trim()
                .to_ascii_uppercase();
            let name = self.names.get(&alias).ok_or_else(|| raw.to_owned())?;
            literal.push_str(&line[..line.len() - start.len()]);
            literal.push_str(bullet.unwrap_or_default());
            if alias == "A" {
                let action = rest.trim_start_matches(' ');
                if action.trim().is_empty() {
                    return Err("empty_action".into());
                }
                if !literal.is_empty() {
                    parts.push(json!(std::mem::take(&mut literal)))
                }
                let chinese = action
                    .chars()
                    .any(|ch| ('\u{3400}'..='\u{9fff}').contains(&ch));
                let pronoun = if chinese { "你" } else { "you" };
                parts.push(json!({"self":pronoun}));
                if chinese {
                    literal.push_str(action.strip_prefix('你').unwrap_or(action))
                } else {
                    literal.push(' ');
                    literal.push_str(
                        action
                            .strip_prefix("you ")
                            .or_else(|| action.strip_prefix("You "))
                            .unwrap_or(action),
                    )
                }
            } else {
                literal.push_str(name);
                literal.push_str(rest);
            }
        }
        if !literal.is_empty() {
            parts.push(json!(literal))
        }
        Ok(parts)
    }
}

pub(super) fn recover(
    cfg: &Config,
    member: &str,
    evidence: &Value,
    level: i64,
    text: &str,
) -> Option<Value> {
    let name = &cfg.members.iter().find(|m| m.id == member)?.name;
    let authors = Speakers::from_batch(cfg, member, evidence, level);
    let parts = authors.parts(text).ok()?;
    if !parts.iter().any(|p| p["self"].is_string()) {
        return None;
    }
    project(member, name, evidence, level, parts).ok()
}

pub(super) fn project(
    member: &str,
    name: &str,
    evidence: &Value,
    level: i64,
    parts: Vec<Value>,
) -> RpcResult {
    let mut args = json!({"memberId":member,"name":name,"parts":parts});
    args[if level == 1 { "authors" } else { "childParts" }] = evidence.clone();
    let v = crate::compaction_identity::decide("identity.generate", &args).map_err(failed)?;
    if v["invalid"] == true {
        return Err(failed("invalid_summary_identity"));
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn markdown_only_changes_verified_speaker_prefixes() {
        let mut s = Speakers::default();
        assert!(s.parts("- <@A> 认领").is_err());
        s.names.insert("A".into(), String::new());
        s.names.insert("MB".into(), "乙".into());
        let text = "- <@ a > 你已认领\n<@MB> 说：保留 <@A>\n> <@A> 引文\n```rs\n<@A>\n```\n    <@A>\n<@A> You accepted.";
        let parts = s.parts(text).unwrap();
        assert_eq!(
            s.parts("- - <@A> 曾承诺复核").unwrap(),
            vec![json!("- "), json!({"self":"你"}), json!("曾承诺复核")]
        );
        assert!(s.parts("- - <@B> 不可伪造").is_err());
        let v = crate::compaction_identity::decide(
            "identity.generate",
            &json!({"memberId":"m","name":"甲","authors":["m"],"parts":parts}),
        )
        .unwrap();
        assert_eq!(
            v["actionText"],
            "- 你已认领\n乙 说：保留 <@A>\n> <@A> 引文\n```rs\n<@A>\n```\n    <@A>\nyou accepted."
        );
        assert!(v["text"].as_str().unwrap().contains("你[甲]已认领"));
        assert!(s.parts("<@untrusted> hello").is_err());
    }
}
