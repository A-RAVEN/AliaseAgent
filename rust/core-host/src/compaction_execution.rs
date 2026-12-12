//! Decisions on an already-authorized member projection. Publication is a
//! two-way operation: only the database owner can confirm the committed ID.
use crate::execution::{ExecCommand, ExecInput, ExecSink};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::Duration;

const INVALID: &str = "invalid_compaction_arguments";
type Decision = Result<Value, &'static str>;

fn references(args: &Value) -> Decision {
    let oldest = args["oldest"].as_i64().ok_or(INVALID)?;
    let nodes: Vec<[i64; 3]> =
        serde_json::from_value(args["nodes"].clone()).map_err(|_| INVALID)?;
    let mut latest: Option<usize> = None;
    let mut coarsest: Option<usize> = None;
    for (i, &[level, lo, hi]) in nodes.iter().enumerate() {
        if level < 1 || lo <= 0 || lo > hi {
            return Err(INVALID);
        }
        if hi >= oldest {
            continue;
        }
        if level == 1 && latest.is_none_or(|j| hi > nodes[j][2]) {
            latest = Some(i);
        }
        if coarsest.is_none_or(|j| (level, hi) > (nodes[j][0], nodes[j][2])) {
            coarsest = Some(i);
        }
    }
    let covers = |a: usize, b: usize| nodes[a][1] <= nodes[b][1] && nodes[a][2] >= nodes[b][2];
    let indexes = match (latest, coarsest) {
        (_, None) => vec![],
        (None, Some(b)) => vec![b],
        (Some(a), Some(b)) if covers(b, a) => vec![b],
        (Some(a), Some(b)) if covers(a, b) => vec![a],
        (Some(a), Some(b)) if nodes[a][2] < nodes[b][2] => vec![a, b],
        (Some(a), Some(b)) => vec![b, a],
    };
    Ok(json!({"indexes": indexes}))
}

fn decide(method: &str, args: &Value) -> Decision {
    match method {
        "shorter" => {
            let before = args["before"].as_u64().ok_or(INVALID)?;
            let after: Option<u64> =
                serde_json::from_value(args["after"].clone()).map_err(|_| INVALID)?;
            Ok(json!({"wins":after.is_some_and(|n| n < before)}))
        }
        "references" => references(args),
        "recovery" => {
            let window = args["window"].as_u64().ok_or(INVALID)?;
            let input = args["input"].as_u64().ok_or(INVALID)?;
            let reserve = args["reserve"].as_u64().ok_or(INVALID)?;
            let rejected: Option<u64> =
                serde_json::from_value(args["rejected"].clone()).map_err(|_| INVALID)?;
            let levels = args["levels"].as_array().ok_or(INVALID)?;
            let needed = input.checked_add(reserve).is_none_or(|n| n > window)
                || rejected.is_some_and(|n| input >= n);
            let omit = if needed {
                levels
                    .iter()
                    .position(|n| n.as_u64() == Some(2))
                    .map_or(-1, |i| i as i64)
            } else {
                -1
            };
            Ok(json!({"needed":needed,"omitIndex":omit}))
        }
        _ if method.starts_with("plan.") => crate::compaction_plan::decide(method, args),
        _ if method.starts_with("identity.") => crate::compaction_identity::decide(method, args),
        _ => Err("unknown_compaction_method"),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Publication {
    session_id: String,
    member_id: Option<String>,
    level: u8,
    seqs: Vec<u64>,
    dependencies: Vec<u64>,
    tokens: u64,
    digest: String,
}

impl Publication {
    fn parse(data: Value) -> Result<Self, &'static str> {
        let p: Self = serde_json::from_value(data).map_err(|_| INVALID)?;
        if p.session_id.is_empty()
            || p.member_id.as_ref().is_some_and(String::is_empty)
            || !matches!(p.level, 1 | 2)
            || p.seqs.first().is_none_or(|n| *n == 0)
            || p.seqs.windows(2).any(|pair| pair[0] >= pair[1])
            || p.dependencies.contains(&0)
            || (p.level == 2 && p.dependencies.is_empty())
            || p.tokens == 0
            || p.digest.len() != 64
            || !p.digest.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return Err(INVALID);
        }
        Ok(p)
    }

    fn confirm(&self, permit: &str, receipt: &Value) -> Decision {
        let bad = "invalid_compaction_receipt";
        let node = receipt["nodeId"].as_u64().filter(|n| *n > 0).ok_or(bad)?;
        if receipt["permit"] != permit
            || receipt["sessionId"] != self.session_id
            || receipt.get("memberId") != Some(&json!(self.member_id))
            || receipt["level"] != self.level
            || receipt["lo"].as_u64() != self.seqs.first().copied()
            || receipt["hi"].as_u64() != self.seqs.last().copied()
            || self.dependencies.contains(&node)
        {
            return Err(bad);
        }
        Ok(json!({"kind":"compactionPublished","permit":permit,"nodeId":node}))
    }
}

pub(crate) async fn run(
    publish: bool,
    data: Value,
    mut input: ExecInput,
    sink: &ExecSink,
    run: &str,
) -> Result<(), &'static str> {
    if !publish {
        let method = data["method"].as_str().ok_or(INVALID)?;
        let result = decide(method, &data["args"])?;
        return sink
            .emit(json!({"kind":"compactionResult","result":result}))
            .await;
    }
    // Generation and run are checked by Executions before delivering any command.
    let permit = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(run, &data)).map_err(|_| INVALID)?)
    );
    let publication = Publication::parse(data)?;
    sink.emit(json!({"kind":"compactionPermit","permit":permit}))
        .await?;
    let command = tokio::time::timeout(Duration::from_secs(30), input.recv())
        .await
        .map_err(|_| "compaction_commit_timeout")?;
    let receipt = match command {
        Some(ExecCommand::Action { action, payload }) if action == "published" => payload,
        None | Some(ExecCommand::Cancel) => return Err("cancelled"),
        _ => return Err("invalid_compaction_receipt"),
    };
    let result = publication.confirm(&permit, &receipt)?;
    eprintln!(
        "[rust-core] host_execution=v1 compaction_published run={run} level={} sources={} node={}",
        publication.level,
        publication.seqs.len(),
        result["nodeId"]
    );
    sink.emit(result).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_references_are_bounded_deduplicated_and_ordered() {
        let nodes = json!([[1, 13, 14], [1, 6, 8], [2, 1, 9], [2, 3, 15], [1, 10, 12]]);
        let pick = |oldest| {
            references(&json!({"nodes":nodes,"oldest":oldest})).unwrap()["indexes"].clone()
        };
        assert_eq!(pick(1), json!([]));
        assert_eq!(pick(10), json!([2]));
        assert_eq!(pick(14), json!([2, 4]));
        assert_eq!(pick(16), json!([3]));
    }

    #[test]
    fn strict_shortening_and_rejection_recovery() {
        for (after, wins) in [(None, false), (Some(80), false), (Some(79), true)] {
            assert_eq!(
                decide("shorter", &json!({"before":80,"after":after})).unwrap()["wins"],
                wins
            );
        }
        let mut args = json!({"input":80,"reserve":20,"window":100,"levels":[1,0,2,2]});
        assert_eq!(
            decide("recovery", &args).unwrap(),
            json!({"needed":false,"omitIndex":-1})
        );
        args["rejected"] = json!(80);
        assert_eq!(
            decide("recovery", &args).unwrap(),
            json!({"needed":true,"omitIndex":2})
        );
        args["levels"] = json!([0, 1]);
        assert_eq!(
            decide("recovery", &args).unwrap(),
            json!({"needed":true,"omitIndex":-1})
        );
    }

    #[test]
    fn confirmation_binds_member_span_and_request_but_allows_private_seq_gaps() {
        let mut args = json!({"sessionId":"g","memberId":"m","level":2,"seqs":[4,7,10],
            "dependencies":[2,3],"tokens":6,"digest":"f".repeat(64)});
        let p = Publication::parse(args.clone()).unwrap();
        let receipt = json!({"sessionId":"g","memberId":"m","level":2,"lo":4,"hi":10,"permit":"ticket","nodeId":5});
        assert_eq!(p.confirm("ticket", &receipt).unwrap()["nodeId"], 5);
        for (key, value) in [
            ("sessionId", json!("x")),
            ("memberId", Value::Null),
            ("nodeId", json!(3)),
            ("hi", json!(9)),
            ("permit", json!("expired")),
        ] {
            let mut invalid = receipt.clone();
            invalid[key] = value;
            assert!(p.confirm("ticket", &invalid).is_err());
        }
        args["seqs"] = json!([1, 1]);
        assert!(Publication::parse(args).is_err());
    }
}
