use super::*;

#[test]
fn coverage_and_recovery_use_distinct_denominators() -> Result<()> {
    let mut rows = Vec::new();
    for i in 0..10 {
        let mut baseline = Arm::default();
        baseline.context.live_vault = true;
        let mut trial = Arm::default();
        trial.context.brief(
            &json!({"type":"custom","customType":"agora.brief","data":{"customType":"agora.personal","bytes":10,"chars":10}}),
            &mut Default::default(),
        )?;
        let observation = || Observation {
            decision: Some(true),
            evidence: Some(true),
            owner: Some(true),
            next: Some(true),
            catchup_ms: std::num::NonZeroU32::new(if i < 5 { 119_000 } else { 121_000 }),
            relays: Some(0),
            ..Default::default()
        };
        let mut review = Review {
            baseline: observation(),
            trial: observation(),
            independent: Some(true),
            equivalent_conditions: Some(true),
            no_vault: Some(true),
            ..Default::default()
        };
        review.trial.relays = Some(u32::from(i < 2));
        rows.push(Attempt {
            id: i.to_string(),
            day: (i / 2).to_string(),
            project: vec![i % 2],
            opened: 0,
            result: Some(Json(ResultRow {
                review,
                baseline: Some(baseline),
                trial: Some(trial),
                alignment: Some(Alignment {
                    task_match: Some(true),
                    model_match: Some(true),
                    side_model_set_match: Some(true),
                    usage_comparable: true,
                    cost_comparable: false,
                }),
            })),
        });
    }
    let report = report::evaluate(&rows, false)?;
    assert_eq!(report["trial"]["without_relay"], 8);
    for gate in [
        "ten_pairs",
        "five_working_days",
        "two_repositories",
        "independent_recovery_80pct",
    ] {
        assert_eq!(report["gates"][gate], true, "{gate}");
    }
    assert_eq!(report["trial"]["catchup_ms"]["median"], 120000.0);
    assert_eq!(report["gates"]["median_under_two_minutes"], false);
    assert_eq!(report["gates"]["no_incidents"], Value::Null);
    rows[8].result = None;
    rows[9].result.as_mut().unwrap().review.independent = None;
    let incomplete = report::evaluate(&rows, false)?;
    assert_eq!(incomplete["attempts"], 10);
    assert_eq!(incomplete["comparable_pairs"], 8);
    for gate in [
        "ten_pairs",
        "five_working_days",
        "independent_recovery_80pct",
    ] {
        assert_eq!(incomplete["gates"][gate], false, "{gate}");
    }
    Ok(())
}
