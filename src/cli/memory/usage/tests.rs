use std::{fs, path::Path};

use super::*;

fn file(dir: &Path, id: &str, entries: &[Value]) -> PathBuf {
    let path = dir.join(format!("private-marker-{id}.jsonl"));
    let mut data = format!(
        "{}\n{}\n",
        json!({"type":"title","v":1,"title":"private-marker"}),
        json!({"type":"session","version":3,"id":id,"cwd":"/private-marker"})
    );
    for entry in entries {
        data.push_str(&entry.to_string());
        data.push('\n');
    }
    fs::write(&path, data).unwrap();
    path
}

fn call(model: &str, input: u64) -> Value {
    json!({"type":"message","message":{
        "role":"assistant","provider":"private-marker","model":model,"stopReason":"stop",
        "content":[{"type":"text","text":"private-marker"}],"duration":64,"ttft":8,
        "usage":{"input":input,"output":3,"cacheRead":20,"cacheWrite":7,"totalTokens":input+32,
            "orchestration":{"output":2},"cost":{"input":0.25,"output":0.125,"cacheRead":0.0625,"cacheWrite":0.0625,"total":0.5}}
    }})
}

fn user(text: &str) -> Value {
    json!({"type":"message","message":{"role":"user","content":text}})
}

fn pair(a: PathBuf, b: PathBuf) -> Usage {
    Usage {
        baseline: vec![a],
        trial: vec![b],
        kb_root: None,
    }
}

#[test]
fn matching_work_counts_retrieval_loops_and_side_spend_not_just_the_first_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let route = "<kb-context mode=\"lean\">private-marker</kb-context>";
    let snapshot = |blocks: Value| json!({"type":"custom","customType":"committed-head","data":{"systemPrompt":blocks}});
    let mut side = call("other", 1)["message"].take();
    side["type"] = json!("model_usage");
    let base = file(
        dir.path(),
        "a",
        &[
            snapshot(json!([route])),
            user("private-marker"),
            call("m", 100),
            side.clone(),
        ],
    );
    let mut retrieval = call("m", 5);
    retrieval["message"]["stopReason"] = json!("toolUse");
    retrieval["message"]["content"] = json!([{
        "type":"toolCall","id":"r","name":"agora_memory_get","arguments":{}
    }]);
    let trial = file(
        dir.path(),
        "b",
        &[
            snapshot(json!(["policy"])),
            json!({"type":"message","message":{"role":"user","content":[{"type":"text","text":"private-marker"}]}}),
            retrieval,
            json!({"type":"message","message":{"role":"toolResult","toolName":"agora_memory_get","toolCallId":"r","isError":false,"content":[{"type":"text","text":"private-marker"}]}}),
            call("m", 4),
            side,
        ],
    );
    let report = pair(base, trial).run().unwrap();
    assert!(!report.to_string().contains("private-marker"));
    let comparison = &report["comparison"];
    assert_eq!(comparison["task_quality_verified"], false);
    assert_eq!(comparison["cost_comparable"], true);
    let aligned = &comparison["pairs"][0];
    assert_eq!(aligned["turn_count_match"], true);
    assert_eq!(aligned["trial"]["user_turns"], 1);
    assert_eq!(aligned["trial"]["assistant_requests"], 2);
    assert_eq!(aligned["trial"]["total"]["estimated_usd"]["total"], 1.5);
    let delta = &report["trial_minus_baseline"];
    assert_eq!(delta["first_request"]["prompt_tokens"], -95);
    assert_eq!(delta["total"]["estimated_usd"], 0.5);
    assert_eq!(delta["context"]["retrieval_results"], 1);
    assert_eq!(
        delta["context"]["routed_snapshot_bytes"],
        -(route.len() as i64)
    );
}

#[test]
fn ordered_user_tasks_gate_each_pair_and_the_batch_without_pooling_turns() {
    let dir = tempfile::tempdir().unwrap();
    let save = |id, tasks: &[&str]| {
        let entries: Vec<_> = tasks
            .iter()
            .flat_map(|text| [user(text), call("m", 3)])
            .collect();
        file(dir.path(), id, &entries)
    };
    let mut cmd = pair(
        save("a", &["first", "ab", "c"]),
        save("b", &["first", "a", "bc"]),
    );
    cmd.baseline.push(save("c", &["first"]));
    cmd.trial.push(save("d", &["first", "second"]));
    cmd.baseline.push(save("e", &["first", "second"]));
    cmd.trial.push(save("f", &["first"]));
    cmd.baseline.push(save("g", &["valid"]));
    cmd.trial.push(save("h", &["valid"]));
    let report = cmd.run().unwrap();
    let pairs = &report["comparison"]["pairs"];
    assert_eq!(pairs[0]["turn_count_match"], true);
    assert_eq!(pairs[0]["task_match"], false);
    assert_eq!(pairs[1]["turn_count_match"], false);
    assert_eq!(pairs[2]["turn_count_match"], false);
    assert_eq!(pairs[3]["trial_minus_baseline"]["estimated_usd"], 0.0);
    assert_eq!(report["comparison"]["usage_comparable"], false);
    assert_eq!(
        report["trial_minus_baseline"]["total"]["estimated_usd"],
        Value::Null
    );
}

#[test]
fn unverified_child_and_side_models_block_total_deltas_even_when_usage_is_known() {
    let dir = tempfile::tempdir().unwrap();
    let mut ask = call("main", 7);
    ask["message"]["stopReason"] = json!("toolUse");
    ask["message"]["content"] = json!([{"type":"toolCall","name":"task","id":"t","arguments":{}}]);
    let result = json!({"type":"message","message":{
        "role":"toolResult","toolName":"task","toolCallId":"t",
        "details":{"usage":call("child", 4)["message"]["usage"]}
    }});
    let base = file(dir.path(), "a", &[user("q"), call("main", 7)]);
    let child = file(dir.path(), "b", &[user("q"), ask, result, call("main", 3)]);
    let report = pair(base.clone(), child).run().unwrap();
    let row = &report["comparison"]["pairs"][0];
    assert_eq!(row["trial"]["unverified_task_rollups"], 1);
    assert_eq!(row["trial"]["total"]["estimated_usd"]["total"], 1.5);
    assert_eq!(row["cost_comparable"], false);
    let mut side = call("other", 1)["message"].take();
    side["type"] = json!("model_usage");
    let trial = file(dir.path(), "c", &[user("q"), call("main", 7), side]);
    let report = pair(base, trial).run().unwrap();
    assert_eq!(
        report["comparison"]["pairs"][0]["side_model_set_match"],
        false
    );
    assert_eq!(report["comparison"]["cost_comparable"], false);
}

#[test]
fn zero_cost_or_missing_billing_on_one_record_blocks_even_positive_totals() {
    let dir = tempfile::tempdir().unwrap();
    let save = |id, second| file(dir.path(), id, &[user("q"), call("m", 3), second]);
    let base = save("a", call("m", 5));
    for (key, value, counter) in [
        ("cost", json!({"total":0}), "unpriced_records"),
        ("cost", Value::Null, "unpriced_records"),
        ("aiuMissing", json!(true), "missing_billing_records"),
        ("tokensMissing", json!(true), "missing_usage_records"),
        ("totalTokens", Value::Null, "missing_usage_records"),
    ] {
        let mut second = call("m", 1);
        second["message"]["usage"][key] = value;
        let report = pair(base.clone(), save("b", second)).run().unwrap();
        assert_eq!(report["trial"]["total"][counter], 1);
        assert_eq!(report["comparison"]["cost_comparable"], false);
        assert_eq!(
            report["trial_minus_baseline"]["first_request"]["estimated_usd"],
            Value::Null
        );
        assert_eq!(
            report["trial_minus_baseline"]["total"]["estimated_usd"],
            Value::Null
        );
    }
}

#[test]
fn synthetic_or_unverifiable_tasks_and_failed_or_rerouted_answers_do_not_qualify() {
    let dir = tempfile::tempdir().unwrap();
    let base = file(dir.path(), "a", &[user("q"), call("m", 1)]);
    let compare = |entries: &[Value]| {
        let report = pair(base.clone(), file(dir.path(), "b", entries))
            .run()
            .unwrap();
        assert_eq!(report["comparison"]["cost_comparable"], false);
        report["comparison"]["pairs"][0].clone()
    };
    let mut synthetic = user("q");
    synthetic["message"]["synthetic"] = json!(true);
    assert_eq!(
        compare(&[synthetic, call("m", 1)])["task_match"],
        Value::Null
    );
    let mut media = user("q");
    media["message"]["content"] =
        json!([{"type":"text","text":"q"},{"type":"image","data":"private-marker"}]);
    assert_eq!(compare(&[media, call("m", 1)])["task_match"], Value::Null);
    let mut failed = call("m", 1);
    failed["message"]["stopReason"] = json!("aborted");
    assert_eq!(compare(&[user("q"), failed])["trial"]["completed"], false);
    for field in ["upstreamModel", "serviceTier"] {
        let mut rerouted = call("m", 1);
        rerouted["message"][field] = json!("different");
        assert_eq!(compare(&[user("q"), rerouted])["model_match"], false);
    }
    let mut unknown = call("m", 1);
    unknown["message"]["model"] = Value::Null;
    assert_eq!(compare(&[user("q"), unknown])["model_match"], Value::Null);
}

#[test]
fn ephemeral_briefing_metrics_include_repeated_utf8_bytes_without_text() {
    let dir = tempfile::tempdir().unwrap();
    let brief = json!({"type":"custom","customType":"agora.brief","data":{"customType":"agora.personal","bytes":42,"chars":39}});
    let trial = file(
        dir.path(),
        "trial",
        &[brief.clone(), call("m", 12), brief, call("m", 14)],
    );
    let base = file(dir.path(), "base", &[call("m", 100)]);
    let report = pair(base, trial).run().unwrap();
    let recorded = &report["trial"]["context"]["personal"];
    assert_eq!(recorded["text"], json!({"bytes":84,"chars":78}));
    assert_eq!(recorded["repeated_text"], json!({"bytes":42,"chars":39}));
    assert_eq!(report["trial"]["after_repeated_brief"]["records"], 1);
}

#[test]
fn first_request_resets_per_pair_and_personal_data_never_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let save = |id, entries: &[Value]| file(dir.path(), id, entries);
    let mut retrieve = call("private-marker", 18);
    retrieve["message"]["content"] = json!([
        {"type":"toolCall","id":"call-1","name":"agora_memory_get","arguments":{"id":"private-marker"}},
        {"type":"toolCall","id":"call-2","name":"read","arguments":{"path":"/private-marker/doc.md:3-8"}},
        {"type":"toolCall","id":"call-3","name":"read","arguments":{"path":"/private-marker-other/doc.md"}}
    ]);
    let brief = json!({"type":"custom_message","customType":"agora.thread","content":"ü"});
    let a = save(
        "a",
        &[
            brief.clone(),
            retrieve,
            json!({"type":"message","message":{"role":"toolResult","toolName":"agora_memory_get","toolCallId":"call-1","isError":false,"content":[{"type":"text","text":"é!"}]}}),
            brief.clone(),
            call("private-marker", 11),
        ],
    );
    let b = save("b", &[call("private-marker", 9)]);
    let mut cmd = pair(a, b);
    cmd.baseline.push(save("c", &[brief, call("second", 10)]));
    cmd.trial.push(save("d", &[call("second", 6)]));
    cmd.kb_root = Some("/private-marker".into());
    let report = cmd.run().unwrap();
    assert!(!report.to_string().contains("private-marker"));
    assert_eq!(report["model_match"], true);
    let arm = &report["baseline"];
    assert_eq!(arm["first_request"]["prompt_tokens"], 82);
    assert_eq!(arm["later_requests"]["tokens"]["input"], 11);
    assert_eq!(arm["total"]["tokens"]["total"], 135);
    assert_eq!(arm["total"]["estimated_usd"]["cache_read"], 0.1875);
    assert_eq!(arm["total"]["duration_ms"], 192.0);
    assert_eq!(arm["total"]["ttft_ms"], 24.0);
    assert_eq!(arm["after_retrieval"]["records"], 1);
    assert_eq!(arm["after_repeated_brief"]["estimated_usd"]["total"], 0.5);
    assert_eq!(
        arm["context"]["thread"]["repeated_text"],
        json!({"chars":1,"bytes":2})
    );
    assert_eq!(arm["context"]["memory_reads"], 1);
    assert_eq!(arm["context"]["kb_reads"], 1);
    assert_eq!(
        arm["context"]["recorded_result_text"],
        json!({"bytes":3,"chars":2})
    );
    assert_eq!(report["comparison"]["pairs"][0]["task_match"], Value::Null);
    assert_eq!(
        report["trial_minus_baseline"]["total"]["estimated_usd"],
        Value::Null
    );
    let context = &report["trial_minus_baseline"]["context"];
    assert_eq!(context["memory_reads"], -1);
    assert_eq!(context["kb_reads"], -1);
    assert_eq!(context["recorded_result_bytes"], -3);
    assert_eq!(
        report["trial_minus_baseline"]["first_request"]["prompt_tokens"],
        -13
    );
}

#[test]
fn model_comparison_is_paired_not_pooled_and_unknowns_propagate() {
    let dir = tempfile::tempdir().unwrap();
    let save = |id, entries: &[Value]| file(dir.path(), id, entries);
    let mut missing = call("x", 0);
    missing["message"]["usage"]["tokensMissing"] = json!(true);
    missing["message"]["duration"] = Value::Null;
    let mut cmd = pair(
        save("a", &[call("x", 7), missing]),
        save("b", &[call("y", 9)]),
    );
    cmd.baseline.push(save("c", &[call("y", 8)]));
    cmd.trial.push(save("d", &[call("x", 6)]));
    let report = cmd.run().unwrap();
    assert_eq!(report["model_match"], false);
    assert_eq!(report["model_mismatch_pairs"], 2);
    assert_eq!(report["baseline"]["total"]["tokens"]["total"], Value::Null);
    assert_eq!(report["baseline"]["total"]["duration_ms"], Value::Null);
    assert_eq!(
        report["trial_minus_baseline"]["total"]["estimated_usd"],
        Value::Null
    );
    let mut partial = call("x", 0);
    partial["message"]["provider"] = Value::Null;
    partial["message"]["usage"] = json!({"input":0,"output":2});
    let report = pair(save("e", &[partial]), save("f", &[call("x", 2)]))
        .run()
        .unwrap();
    assert_eq!(report["model_match"], Value::Null);
    assert_eq!(report["baseline"]["first_request"]["tokens"]["input"], 0);
    assert_eq!(
        report["baseline"]["first_request"]["prompt_tokens"],
        Value::Null
    );
    assert_eq!(report["baseline"]["context"]["kb_reads"], Value::Null);
}

#[test]
fn task_rollups_and_auxiliary_usage_count_once_outside_turns() {
    let dir = tempfile::tempdir().unwrap();
    let mut ask = call("main", 7);
    ask["message"]["content"] = json!([{"type":"toolCall","name":"task","id":"t","arguments":{}}]);
    let mut side = call("small", 1)["message"].take();
    side["type"] = json!("model_usage");
    let result = json!({"type":"message","message":{"role":"toolResult","toolName":"task","toolCallId":"t","details":{"usage":side["usage"]}}});
    let a = file(dir.path(), "a", &[side, ask.clone(), result]);
    let b = file(dir.path(), "b", &[ask]);
    let report = pair(a, b).run().unwrap();
    assert_eq!(report["model_match"], true);
    assert_eq!(report["side_model_set_mismatch_pairs"], 1);
    assert_eq!(report["baseline"]["later_requests"]["records"], 0);
    assert_eq!(report["baseline"]["total"]["tokens"]["total"], 105);
    assert_eq!(report["baseline"]["total"]["estimated_usd"]["total"], 1.5);
    assert_eq!(
        report["trial"]["total"]["estimated_usd"]["total"],
        Value::Null
    );
}

#[test]
fn only_structured_prompt_blocks_are_measured_by_section() {
    let dir = tempfile::tempdir().unwrap();
    let guide = "\n\n<note path=\"private-marker\">\nA\n</note>";
    let note = "\n\n<note path=\"x\">\nβ\n</note>";
    let siblings = "\n\nOther notes in /private-marker:\n- [[Name]]";
    let block = format!(
        "<kb-context vault=\"/private-marker\">\n\nintro{guide}{note}{siblings}\n\n</kb-context>"
    );
    let prompt =
        json!({"type":"custom","customType":"committed-head","data":{"systemPrompt":[block]}});
    let a = file(dir.path(), "a", &[prompt, call("m", 4)]);
    let b = file(
        dir.path(),
        "b",
        &[
            json!({"type":"message","message":{"role":"user","content":block}}),
            call("m", 4),
        ],
    );
    let report = pair(a, b).run().unwrap();
    let routed = &report["baseline"]["context"]["routed_snapshots"];
    assert_eq!(routed["guides"]["bytes"], guide.len());
    assert_eq!(routed["note"]["bytes"], note.len());
    assert_eq!(routed["siblings"]["bytes"], siblings.len());
    assert_eq!(
        routed["frame"]["bytes"],
        block.len() - guide.len() - note.len() - siblings.len()
    );
    assert_eq!(report["trial"]["context"]["routed_snapshots"], Value::Null);
    assert!(!report.to_string().contains("private-marker"));
}

#[test]
fn malformed_foreign_forked_or_duplicated_input_fails_without_excerpts_or_paths() {
    let dir = tempfile::tempdir().unwrap();
    let a = file(dir.path(), "a", &[call("m", 4)]);
    let b = dir.path().join("private-marker.jsonl");
    for raw in [
        "private-marker",
        "{\"type\":\"session\",\"version\":4,\"id\":\"b\"}",
        "{\"type\":\"session\",\"version\":3,\"id\":\"b\",\"forkTrigger\":\"fork\"}",
        "{\"type\":\"session\",\"version\":3,\"id\":\"b\"}\n{\"type\":\"private-marker\"}",
        "{\"type\":\"session\",\"version\":3,\"id\":\"b\"}\n{\"type\":\"custom\",\"customType\":\"agora.brief\",\"data\":{\"customType\":\"agora.thread\",\"bytes\":\"private-marker\",\"chars\":1}}",
    ] {
        fs::write(&b, format!("{raw}\n{}\n", call("m", 4))).unwrap();
        let error = pair(a.clone(), b.clone()).run().unwrap_err();
        assert!(!format!("{error:#}").contains("private-marker"));
    }
    let mut bad = call("m", 4);
    bad["message"]["usage"]["cost"]["total"] = json!(-1);
    assert!(
        pair(a.clone(), file(dir.path(), "b", &[bad]))
            .run()
            .is_err()
    );
    assert!(pair(a.clone(), a).run().is_err());
}
