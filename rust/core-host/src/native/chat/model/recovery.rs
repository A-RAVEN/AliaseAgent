//! Per member step. This state is independent of delivery corrections.
use super::*;

pub(in crate::native::chat) const BLOCKED: &str = "tool_recovery_blocked";

#[derive(Default)]
pub(in crate::native::chat) struct Recovery {
    failures: HashSet<String>,
    observations: HashSet<String>,
    uncertain: HashSet<String>,
    pub closing: bool,
    pub pending: bool,
    pub had_error: bool,
}

impl Recovery {
    pub fn observe(&mut self, name: &str, input: &Value, grant: &Value, outcome: &Value, error: bool) {
        self.batch(grant, [(name, input, outcome, error)]);
    }

    // Calls from a single response are simultaneous for recovery purposes.
    // Repetition is meaningful only after the model received an earlier result.
    pub fn batch<'a>(
        &mut self,
        grant: &Value,
        rows: impl IntoIterator<Item = (&'a str, &'a Value, &'a Value, bool)>,
    ) {
        if self.closing { return; }
        let mut failed = HashSet::new();
        let mut progress = false;
        for (name, input, outcome, error) in rows {
            if !error && self.failures.is_empty() { continue; }
            let registration=crate::native::mcp::registration_name(name);
            let operation = if registration {
                digest(&json!(["mcp_register",crate::native::mcp::operation(name,input)]))
            }else{digest(&json!([name,input]))};
            let key = if registration {
                // Shape, validation cause and effective configuration are already
                // in the operation token. Ignore varying response IDs and echoes.
                digest(&json!([operation,grant]))
            } else {digest(&json!([operation, grant, outcome]))};
            if error {
                if outcome["unknown"] == true || outcome["status"] == "unknown" {
                    self.uncertain.insert(Self::effect(name,input));
                }
                failed.insert(key);
            } else {
                progress |= self.observations.insert(key);
            }
        }
        self.pending = !failed.is_empty();
        self.had_error |= self.pending;
        if progress {
            self.failures.clear();
        }
        self.closing = !failed.is_disjoint(&self.failures);
        self.failures.extend(failed);
    }

    fn effect(name:&str,input:&Value)->String{
        if crate::native::mcp::registration_name(name){
            digest(&json!(["mcp_register",input["name"]]))
        }else{digest(&json!([name,input]))}
    }

    pub fn uncertain(&self, name: &str, input: &Value) -> bool {
        !self.uncertain.is_empty() && self.uncertain.contains(&Self::effect(name,input))
    }
}

// An empty submission cannot resolve a still-pending user request.
pub(in crate::native::chat) fn validate_close(turn: &Turn, mut reply: Reply) -> Result<Reply, String> {
    if !reply.routes.is_empty() || (!reply.pass && (!reply.text.trim().is_empty() || !reply.attachments.is_empty())) {
        return Ok(reply);
    }
    if work::command_pending(turn).map_err(|e| e.message)?
        || (turn.mode() == "reaction" && turn.speech.as_ref().and_then(|s| s.submitted()).is_some())
        || optional_end(turn).map_err(|e| e.message)? {
        reply.natural = true;
        reply.pass = true;
        return Ok(reply);
    }
    Err("请说明实际结果或无法继续的原因。".into())
}

// Live role and work admission are still checked by control() and manage().
pub(in crate::native::chat) fn restrict(defs: &mut Value, control: &str, active: bool) {
    if let Some(items) = defs.as_array_mut() {
        items.retain_mut(|d| {
            if d["name"] == control { return true; }
            if !active || d["name"] != "group_work" { return false; }
            let schema = if d.get("inputSchema").is_some() { "inputSchema" } else { "input_schema" };
            let Some(actions) = d[schema]["properties"]["action"]["enum"].as_array_mut() else {
                return false;
            };
            actions.retain(|v| v == "fail" || v == "cancel");
            !actions.is_empty()
        });
    }
}

pub(in crate::native::chat) fn closing_action(name: &str, input: &Value, control: &str, active: bool) -> bool {
    name == control || (active && name == "group_work" && matches!(input["action"].as_str(), Some("fail" | "cancel")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registration_recovery_uses_effective_inputs_before_redaction(){
        let mut r=Recovery::default();
        let observe=|r:&mut Recovery,v:Value|r.observe("mcp_register_stdio",&v,&json!("scope"),&json!({"ok":false}),true);
        observe(&mut r,json!({"name":"f"}));
        observe(&mut r,json!({"name":"f","command":1}));
        assert!(!r.closing);
        observe(&mut r,json!({"command":2,"name":"f","env":{"noise":"abc"}}));
        assert!(r.closing);
        let mut r=Recovery::default();
        observe(&mut r,json!({"name":"f","command":"old"}));
        observe(&mut r,json!({"name":"f","command":"new"}));
        assert!(!r.closing);
        observe(&mut r,json!({"name":"f","command":"new","enabled":true,"args":[]}));
        assert!(r.closing);
        let mut r=Recovery::default();
        r.observe("mcp_register",&json!({"name":"f","command":"p"}),&Value::Null,&json!({"unknown":true}),true);
        assert!(r.uncertain("mcp_register_stdio",&json!({"name":"f","command":"q"})));
    }

    #[test]
    fn simultaneous_results_never_count_as_retries_or_hide_progress() {
        let err = ("load_skill", &Value::Null, &Value::Null, true);
        let page = json!({"page":2});
        let success = ("read_file", &Value::Null, &page, false);
        for rows in [[err,success],[success,err]] {
            let mut state = Recovery::default();
            state.batch(&Value::Null, [err,err]);
            assert!(!state.closing);
            state.batch(&Value::Null, rows);
            assert!(!state.closing);
            state.batch(&Value::Null, rows);
            assert!(state.closing);
        }
    }

    #[test]
    fn recovery_progress_and_grants_are_step_local() {
        let mut r = Recovery::default();
        let denied = json!("denied");
        let a = json!({"path":"a"});
        let b = json!({"path":"b"});
        let scope = json!("grant");
        for input in [&a, &b] {
            r.observe("read_file",input,&scope,&denied,true);
        }
        r.observe("read_file",&a,&json!("renewed"),&denied,true);
        assert!(!r.closing);
        for page in 0..60 {
            r.observe("page",&json!({}),&scope,&json!(page),false);
            r.observe("read_file",&a,&scope,&denied,true);
            assert!(!r.closing);
        }
        r.observe("read_file",&b,&scope,&denied,true);
        r.observe("read_file",&a,&scope,&denied,true);
        assert!(r.closing);
        let mut next = Recovery::default();
        next.observe("generate_video",&a,&scope,&json!({"unknown":true}),true);
        assert!(next.uncertain("generate_video",&a));
        assert!(!next.uncertain("video_status",&a));
        assert!(!next.closing);
        let mut defs = json!([{"name":"group_route"},{"name":"group_react"},{"name":"group_work","input_schema":{"properties":{"action":{"enum":["fail","publish"]}}}},{"name":"generate_video"}]);
        restrict(&mut defs,"group_route",true);
        assert_eq!(defs.as_array().unwrap().len(),2);
        assert_eq!(defs[1]["input_schema"]["properties"]["action"]["enum"],json!(["fail"]));
        assert!(!closing_action("group_work",&json!({"action":"publish"}),"group_route",true));
    }
}
