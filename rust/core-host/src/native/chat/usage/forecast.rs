use super::*;

// Never persist plaintext to prove equality of an old input. A single
// digest of the prefix suffices; hashing the new append alone does not.
pub(in crate::native::chat) struct Previous {
    pub id: String,
    pub total: Option<i64>,
    pub comparable: bool,
    pub base: i64,
    pub scope: String,
    pub length: usize,
    pub hash: String,
    pub prefix_hash: String,
    pub config_hash: String,
    pub prompt_layers_hash: String,
    pub auth_key: String,
    pub constrained: bool,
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

pub(super) fn text_only(b: &Value) -> bool {
    b["imageCount"] == 0
        && !b["videoReserveTokens"].is_number()
        && !b["audioReserveTokens"].is_number()
}

// These identify a *local* authorization, not an upstream. A display
// name lookup has already happened in Config::load_from.
pub(super) fn binding(provider: &Value) -> Option<(&str, i64, &str)> {
    let id = provider["provider_id"].as_str()?.trim();
    let endpoint = provider["base_url"].as_str()?.trim().trim_end_matches('/');
    let revision = provider
        .get("credential_revision")
        .map_or(Some(0), Value::as_i64)?;
    (!id.is_empty() && !endpoint.is_empty() && revision >= 0).then_some((id, revision, endpoint))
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
    let local = binding(&cfg.provider);
    let scope = digest(&json!([
        2,
        turn.run_id,
        "messages",
        turn.core.root,
        turn.sid,
        turn.member(),
        turn.mode(),
        turn.lease["configRevision"],
        local,
        cfg.model,
        cfg.window,
        cfg.catalog_output(),
        cfg.thinking,
        cfg.effort,
        system,
        defs,
        roles,
        turn.work_execution
    ]));
    let history = turn.state.previous.lock().unwrap();
    let prev = history.get(turn.member().unwrap_or(""));
    let result = match predict(prev, &scope, messages, b["inputTokens"].as_i64().unwrap()) {
        Err(reason) => Err(reason),
        Ok(_) if local.is_none() => Err("unverified_authorization"),
        Ok(_) if retry || purpose != "tool" || !text_only(b) => Err("unverified_class"),
        Ok(_) if !prev.is_some_and(|p| p.comparable) => Err("unverified_source"),
        Ok(value) => Ok(value),
    };
    b["scope"] = json!(scope);
    b["prefixHash"] = json!(super::prefix_hash(defs, system));
    b["messageHash"] = json!(signature(messages));
    b["messageCount"] = json!(messages.len());
    b["class"] = json!(purpose);
    if let Some(p) = prev.filter(|p| p.scope == scope && local.is_some()) {
        b["previous"] = json!({"attemptId":p.id,"local":p.base,"actual":p.total});
    }
    // The transport reports token fields but has no pre-send proof of
    // the upstream behind a proxy. Keep the original conservative projection
    // as a shadow comparison only, never as an authorization to reject a send.
    let decision = match result {
        Err(reason) => reason,
        Ok(candidate) => {
            let mut shadow = b.clone();
            apply(&mut shadow, cfg.window, Some(candidate), true);
            cfg.resolve_output(&mut shadow, false);
            b["shadow"] = json!({"reservedOutputTokens":shadow["reservedOutputTokens"],"inputTokens":shadow["inputTokens"],"fits":shadow["fits"],"excessTokens":shadow["excessTokens"]});
            "unverified_upstream"
        }
    };
    b["decision"] = json!(decision);
    b["calibrationVersion"] = json!("messages.prefix.shadow.v2");
    apply(b, cfg.window, result.ok(), false);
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
            comparable: true,
            base: 1800,
            scope: "a".into(),
            length: 1,
            hash: signature(&m),
            prefix_hash: String::new(),
            config_hash: String::new(),
            prompt_layers_hash: String::new(),
            auth_key: String::new(),
            constrained: false,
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
