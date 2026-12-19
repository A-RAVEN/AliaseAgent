use super::*;

// Never persist plaintext to prove equality of an old input. A single
// digest of the prefix suffices; hashing the new append alone does not.
pub(in crate::native::chat) struct Previous {
    pub id: String,
    pub total: Option<i64>,
    pub approved: bool,
    pub base: i64,
    pub scope: String,
    pub length: usize,
    pub hash: String,
}

fn signature(messages: &[Value]) -> String {
    let mut h = Sha256::new();
    for m in messages {
        // Message boundaries are part of the signature.
        h.update(m.to_string().as_bytes());
        h.update([0]);
    }
    format!("{h:x}", h = h.finalize())
}

fn predict(
    previous: Option<&Previous>,
    scope: &str,
    messages: &[Value],
    base: i64,
) -> Result<i64, &'static str> {
    let p = previous.ok_or("no_history")?;
    let actual = p.total.ok_or("unconfirmed_previous")?;
    if p.scope != scope {
        return Err("scope_changed");
    }
    if messages.len() < p.length || signature(&messages[..p.length]) != p.hash {
        return Err("prefix_changed");
    }
    actual
        .checked_add(base - p.base)
        .filter(|n| *n > 0)
        .ok_or("invalid_prediction")
}

fn apply(b: &mut Value, window: i64, candidate: Option<i64>, enabled: bool) {
    let base = b["inputTokens"].as_i64().unwrap();
    let adopted = if enabled {
        candidate.unwrap_or(base).max(base)
    } else {
        base
    };
    let excess = (i128::from(adopted) + i128::from(b["reservedOutputTokens"].as_i64().unwrap())
        - i128::from(window))
    .max(0);
    b["localInputTokens"] = json!(base);
    b["candidateTokens"] = json!(candidate);
    b["inputTokens"] = json!(adopted);
    b["adjustment"] = json!(adopted - base);
    b["fits"] = json!(excess == 0);
    b["excessTokens"] = json!(excess.min(i128::from(i64::MAX)) as i64);
}

// Route-specific evidence: calibrate-gateway-context-usage/evidence/comparison.md.
// Removing the entry withdraws the rule; no per-user setting or stored factor.
pub(super) fn verified_route(cfg: &model::Config) -> bool {
    cfg.template["provider"] == "field"
        && cfg.model == "deepseek/deepseek-flash"
        && cfg.provider["base_url"]
            .as_str()
            .is_some_and(|url| url.trim_end_matches('/') == "http://127.0.0.1:3425")
}

pub(in crate::native::chat) fn prepare(
    turn: &Turn,
    cfg: &model::Config,
    system: &str,
    messages: &[Value],
    defs: &Value,
    b: &mut Value,
    purpose: &str,
    retry: bool,
) {
    let roles = cfg
        .members
        .iter()
        .map(|m| (&m.id, &m.revision))
        .collect::<Vec<_>>();
    let scope = digest(&json!([
        1,
        turn.core.root,
        turn.sid,
        turn.member(),
        turn.mode(),
        turn.lease["configRevision"],
        cfg.template["provider"],
        cfg.provider["base_url"],
        cfg.model,
        cfg.window,
        cfg.thinking,
        cfg.effort,
        system,
        defs,
        roles,
        turn.work_execution
    ]));
    let history = turn.state.previous.lock().unwrap();
    let prev = history.get(turn.member().unwrap_or(""));
    let result = predict(prev, &scope, messages, b["inputTokens"].as_i64().unwrap());

    b["scope"] = json!(scope);
    b["messageHash"] = json!(signature(messages));
    b["messageCount"] = json!(messages.len());
    b["class"] = json!(purpose);
    if let Some(p) = prev {
        b["previous"] = json!({"attemptId":p.id,"local":p.base,"actual":p.total});
    }
    let decision = match result {
        Err(reason) => reason,
        Ok(_) if !verified_route(cfg) => "unverified_route",
        Ok(_) if retry || purpose != "tool" || b["imageCount"] != 0 || b["videoReserveTokens"].is_number() => "unverified_class",
        Ok(_) if !prev.is_some_and(|p| p.approved) => "unverified_source",
        Ok(_) => "messages.tool.v1",
    };
    let enabled = decision == "messages.tool.v1";
    b["decision"] = json!(decision);
    apply(b, cfg.window, result.ok(), enabled);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn usage_prefix_and_fallback() {
        let mut m = vec![json!({"role":"user","content":"原文"})];
        let mut p = Previous {
            id: "first".into(),
            total: Some(2200),
            approved: true,
            base: 1800,
            scope: "a".into(),
            length: 1,
            hash: signature(&m),
        };
        m.push(json!({"role":"assistant","content":"答复"}));
        assert_eq!(predict(Some(&p), "a", &m, 2100), Ok(2500));
        assert_eq!(predict(Some(&p), "b", &m, 2100), Err("scope_changed"));
        assert!(predict(None, "a", &m, 2100).is_err());
        m[0]["content"] = json!("摘要");
        assert_eq!(predict(Some(&p), "a", &m, 2100), Err("prefix_changed"));
        p.total = None;
        assert_eq!(
            predict(Some(&p), "a", &m, 2100),
            Err("unconfirmed_previous")
        );
        for (enabled, proposal, expected) in
            [(true, 2500, 2500), (false, 2500, 2100), (true, 1900, 2100)]
        {
            let mut b = json!({"inputTokens":2100,"reservedOutputTokens":300});
            apply(&mut b, 2400, Some(proposal), enabled);
            assert_eq!(b["inputTokens"], expected);
            assert_eq!(b["fits"], expected == 2100);
        }
    }
}
