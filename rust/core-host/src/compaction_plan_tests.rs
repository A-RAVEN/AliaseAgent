use super::*;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../tests/fixtures/compaction_plan.json")).unwrap()
}

fn ask(method: &str, args: &Value) -> Value {
    decide(method, args).unwrap()
}

#[test]
fn same_render_and_projection_as_frozen_baseline() {
    let f = fixture();
    let tree = &f["tree"]["args"];
    assert_eq!(
        ask("plan.budget", &f["budget"]["args"]),
        f["budget"]["result"]
    );
    assert_eq!(ask("plan.tree", tree), f["tree"]["result"]);
    assert_eq!(ask("plan.seam", tree), f["seam"]);
    assert_eq!(ask("plan.bands", tree), f["bands"]);
    assert_eq!(
        ask("plan.safe", tree)["indexes"],
        json!([1, 2, 3, 5, 6, 7, 8, 9])
    );
}

#[test]
fn wait_and_fit_are_independent_strict_boundaries() {
    let mut b = json!({
        "contextWindow":8192,"thinkingMode":"disabled","systemUnits":7780*4,
        "toolUnits":2,"messageUnits":2,"imageCount":0,"imageTokensPerImage":1024,
        "measuredSummaryAdjustment":0
    });
    let exact = ask("plan.budget", &b);
    assert_eq!(exact["inputTokens"], 7782);
    assert_eq!(exact["fits"], true);
    b["systemUnits"] = json!(7780 * 4 + 1);
    let over = ask("plan.budget", &b);
    assert_eq!(over["excessTokens"], 1);
    assert_eq!(over["fits"], false);
    for (window, projected, percent, wait) in [
        (8193, 6144, 75, false),
        (8193, 6145, 0, true),
        (8193, 6144, 101, false),
        (0, 999, 90, false),
        (100, 50, 50, false),
    ] {
        assert_eq!(
            ask(
                "plan.wait",
                &json!({"window":window,"projected":projected,"percent":percent})
            )["wait"],
            wait
        );
    }
    b["measuredSummaryAdjustment"] = json!(-100);
    b["thinkingMode"] = json!("adaptive");
    assert_eq!(ask("plan.budget", &b)["reservedOutputTokens"], 410);
    b["catalogMaxOutputTokens"] = json!(393216);
    assert_eq!(ask("plan.budget", &b)["reservedOutputTokens"], 410);
    b["catalogMaxOutputTokens"] = json!(120);
    assert_eq!(ask("plan.budget", &b)["reservedOutputTokens"], 120);
    b["catalogMaxOutputTokens"] = Value::Null;
    b["thinkingMode"] = json!("summary");
    b["effectiveDefaultMaxTokens"] = json!(1536);
    let verified = ask("plan.budget", &b);
    assert_eq!(verified["reservedOutputTokens"], 1536);
    assert_eq!(verified["outputSource"], "effectiveDefault");
    assert_eq!(verified["messageTokens"], 1);
    b["imageCount"] = json!(u32::MAX);
    b["imageTokensPerImage"] = json!(u32::MAX);
    assert_eq!(decide("plan.budget", &b), Err(INVALID));
}

#[test]
fn whole_seam_suggestion_is_rejected_when_unsafe_misordered_or_too_far() {
    let f = fixture();
    let mut args = f["tree"]["args"].clone();
    for cuts in [
        json!([2, 5]),
        json!([3, 3]),
        json!([1, 5]),
        json!([3]),
        json!([3, 7]),
        json!([-1, 5]),
    ] {
        args["proposals"] = json!([{"start":2,"cuts":cuts}]);
        assert_eq!(ask("plan.tree", &args), f["tree"]["result"]);
    }
    args["proposals"] = json!([{"start":2,"cuts":[3,6]}]);
    let mut adjusted = f["tree"]["result"].clone();
    adjusted["segments"][2]["end"] = json!(8);
    adjusted["segments"][3]["start"] = json!(8);
    assert_eq!(ask("plan.tree", &args), adjusted);
    args["generate"] = json!(false);
    let projection = ask("plan.tree", &args);
    assert_eq!(projection["segments"][0]["reuse"], 0);
    assert!(
        projection["segments"].as_array().unwrap()[1..]
            .iter()
            .all(|s| s["summary"] == false)
    );
}

fn rows(raw: &[u32]) -> Vec<Row> {
    raw.iter()
        .map(|&raw| Row {
            seq: None,
            raw,
            role: "user".into(),
            tools: false,
        })
        .collect()
}

#[test]
fn oldest_first_batches_respect_threshold_capacity_and_safe_tail() {
    assert_eq!(Fold::new(&rows(&[5, 5]), 40, 10).end, 0);
    assert_eq!(Fold::new(&rows(&[5, 6]), 40, 10).end, 2);
    assert_eq!(Fold::new(&rows(&[5, 5]), 5, 10).end, 1);
    assert_eq!(Fold::new(&rows(&[6]), 5, 10).end, 1);
    let tiny = rows(&[1, 10, 6, 6]);
    let f = Fold::new(&tiny, 40, 10);
    assert_eq!(f.cuts, [2]);
    assert!(!f.accepts(&tiny, 10, &[1]));
    let mut history = rows(&[11, 11, 14, 5]);
    history[2].role = "assistant".into();
    history[2].tools = true;
    assert_eq!(Fold::new(&history, 80, 20).end, 3);
}

#[test]
fn frozen_children_survive_reload_until_l2_is_far_enough() {
    let mut p = fixture()["tree"]["args"].clone();
    p["history"].as_array_mut().unwrap().truncate(5);
    p["history"][4]["raw"] = json!(14);
    p["closed"] = json!([
        {"lo":3,"hi":5,"level":1,"cost":4},
        {"lo":1,"hi":5,"level":2,"cost":6},
        {"lo":1,"hi":1,"level":1,"cost":3}
    ]);
    // Newer raw cost at seq 5 is exactly 2T (6+14).
    assert_eq!(
        ask("plan.closed", &p)["picked"],
        json!([
            {"index":2,"covered":true},{"index":0,"covered":true}
        ])
    );
    p["history"][3]["raw"] = json!(7);
    assert_eq!(
        ask("plan.closed", &p)["picked"],
        json!([{"index":1,"covered":true}])
    );
}

#[test]
fn stale_holes_only_rebuild_inside_the_frozen_prefix() {
    let mut p = fixture()["tree"]["args"].clone();
    p["closed"] = json!([
        {"lo":1,"hi":3,"level":1,"cost":3},
        {"lo":9,"hi":11,"level":1,"cost":3}
    ]);
    p["stale"] = json!([[3, 7], [9, 11], [13, 15]]);
    let selection = ask("plan.closed", &p);
    assert_eq!(selection["rebuild"], json!([5, 7]));
    p["floor"] = selection["coveredThrough"].clone();
    p["rebuild"] = selection["rebuild"].clone();
    let tree = ask("plan.tree", &p);
    assert_eq!(tree["projectedTokens"], 50);
    assert_eq!(
        tree["segments"],
        json!([
            {"start":0,"end":2,"summary":true,"reuse":0},
            {"start":2,"end":4,"summary":true,"reuse":null},
            {"start":4,"end":5,"summary":false,"reuse":null},
            {"start":5,"end":7,"summary":true,"reuse":1},
            {"start":7,"end":9,"summary":true,"reuse":null},
            {"start":9,"end":10,"summary":false,"reuse":null}
        ])
    );
}

#[test]
fn l2_uses_only_adjacent_eligible_measured_children() {
    let entry = |i: usize, tokens: u32| {
        json!({
            "level":1,"summary":true,"covered":false,"verbatim":false,
            "attempted":false,"oldest":i,"newest":i,"tokens":tokens,
        })
    };
    let ask_group = |entries: Vec<Value>| {
        ask("plan.l2", &json!({"entries":entries,"threshold":10}))["group"].clone()
    };
    assert!(ask_group(vec![entry(0, 5), entry(1, 5)]).is_null());
    assert_eq!(ask_group(vec![entry(0, 11)]), json!({"start":0,"count":1}));
    assert_eq!(
        ask_group(vec![entry(0, 6), entry(2, 6), entry(3, 5), entry(4, 6)]),
        json!({"start":1,"count":2})
    );
    for (key, value) in [
        ("level", json!(2)),
        ("verbatim", json!(true)),
        ("covered", json!(true)),
        ("attempted", json!(true)),
        ("summary", json!(false)),
    ] {
        let mut gap = entry(1, 100);
        gap[key] = value;
        assert!(ask_group(vec![entry(0, 7), gap, entry(2, 8)]).is_null());
    }
}

#[test]
fn usage_calibration_window_boundaries() {
    for c in [500000i64, 1000000, 1048576] {
        let t = c / 4;
        let w = c * 3 / 4;
        for delta in [0, 1] {
            let raw = rows(&[(t - 1) as u32, (1 + delta) as u32, 0]);
            assert_eq!(Fold::new(&raw, c, t).end, if delta == 0 { 0 } else { 2 });
            assert_eq!(
                ask(
                    "plan.wait",
                    &json!({"window":c,"projected":w+delta,"percent":null})
                )["wait"],
                delta > 0
            );
            let b = ask(
                "plan.budget",
                &json!({"contextWindow":c,"thinkingMode":"disabled","systemUnits":(c-(c+19)/20-1+delta)*4,"messageUnits":4,"toolUnits":0,"imageCount":0,"imageTokensPerImage":1024,"measuredSummaryAdjustment":0}),
            );
            assert_eq!(b["fits"], delta == 0);
            let l = ask(
                "plan.l2",
                &json!({"threshold":t,"entries":[{"level":1,"summary":true,"covered":false,"verbatim":false,"attempted":false,"oldest":0,"newest":0,"tokens":t+delta}]}),
            );
            assert_eq!(l["group"].is_object(), delta == 1);
        }
    }
}
