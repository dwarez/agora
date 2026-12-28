use super::{
    search,
    tests::{remember, setup},
};
use crate::memory::{Document, append, read};
use serde_json::json;
use std::time::Instant;

const NORTH: &[(&str, &str, &str)] = &[
    (
        "Launch.md",
        "decision",
        "Night launch: Inez approves each departure; fog cutoff is 400 metres.",
    ),
    (
        "Recovery.md",
        "guide",
        "Night recovery: Soren approves the tow. Fog cutoff for recovery is 150 metres.",
    ),
    (
        "Heron.md",
        "guide",
        "Heron uses berth C7. Carry six immersion suits; the radio callsign is Waxwing.",
    ),
    (
        "Heron II.md",
        "guide",
        "Heron II uses berth B2. Radio callsign: Cobalt. The spare propeller fits a 45 mm shaft.",
    ),
    (
        "Tern.md",
        "note",
        "Tern: fuel capacity 90 litres. The launch key hangs beside the blue chart table.",
    ),
    (
        "Tern East.md",
        "note",
        "Tern East fuel capacity: 130 litres. Register visiting divers at gate 4.",
    ),
    (
        "Buoys.md",
        "journal",
        "On Monday the red buoy drifted 30 metres west. The green buoy needs a replacement beacon.",
    ),
    (
        "Beacon.md",
        "decision",
        "Replacement beacon batteries come from Alder Marine. Procurement cap approved at 750 euros.",
    ),
    (
        "Dive team.md",
        "guide",
        "For decompression call Dr Neri. Oxygen cylinders live in locker 14.",
    ),
    (
        "Weather.md",
        "guide",
        "The wind limit on deck is 24 knots. Collect rainfall readings at 06:30 UTC.",
    ),
    (
        "Tides.md",
        "note",
        "Tide predictions use the Harbour Board feed. Reference datum: chart zero.",
    ),
    (
        "Power.md",
        "guide",
        "Backup generator startup requires a brass key. The diesel tank holds 800 litres.",
    ),
    (
        "Power annex.md",
        "journal",
        "Backup generator startup was blocked by corrosion. Lia filed the repair order.",
    ),
    (
        "Freezer.md",
        "decision",
        "The sample freezer alarm threshold is minus 65 Celsius. Notify Raul after a power outage.",
    ),
    (
        "Lab/Intake.md",
        "guide",
        "Freeze plankton samples within 15 minutes. Use amber bottles for nitrate samples.",
    ),
    (
        "Lab/Calibration.md",
        "guide",
        "Salinity calibration uses standard KCl. Replace the pH probe every nine months.",
    ),
    (
        "Lab/Disposal.md",
        "decision",
        "Solvent waste pickup is Friday. Cedar handles waste manifests.",
    ),
    (
        "Reef.md",
        "journal",
        "Asha counted 19 active reef nests. Storm damage closed transect Delta.",
    ),
    (
        "Marsh.md",
        "journal",
        "Pavel counted 32 active marsh nests. Invasive reeds cover eight hectares.",
    ),
    (
        "Telemetry.md",
        "guide",
        "Upload raw telemetry to bucket barnacle. Sensor clocks sync using PTP.",
    ),
    (
        "Telemetry staging.md",
        "guide",
        "Upload staging telemetry to bucket mussel. The staging endpoint listens on port 4318.",
    ),
    (
        "Operations/Archive.md",
        "decision",
        "Retain sonar scans for seven years. Offline archive copies use LTO9.",
    ),
    (
        "Operations/Release.md",
        "guide",
        "Mae signs production releases. Revert failed deployments using the previous image digest.",
    ),
    (
        "Operations/Access.md",
        "decision",
        "Guest credentials expire after 48 hours. Request badge renewals through Felix.",
    ),
    (
        "Operations/Funding.md",
        "note",
        "Invoice code for mooring fees: Q17. Grant reporting deadline: 9 October.",
    ),
];

const QUESTIONS: &[(&str, &str, &str)] = &[
    ("Who approves a night launch?", "Launch.md", "Inez"),
    ("What is the launch fog cutoff?", "Launch.md", "400 metres"),
    ("Who approves the recovery tow?", "Recovery.md", "Soren"),
    (
        "What is the fog cutoff for recovery?",
        "Recovery.md",
        "150 metres",
    ),
    ("What is the Heron berth?", "Heron.md", "C7"),
    (
        "How many immersion suits should we carry?",
        "Heron.md",
        "six",
    ),
    (
        "What is the Heron II radio callsign?",
        "Heron II.md",
        "Cobalt",
    ),
    (
        "Which shaft fits the spare propeller?",
        "Heron II.md",
        "45 mm",
    ),
    (
        "Where is the Tern launch key?",
        "Tern.md",
        "blue chart table",
    ),
    ("What is the Tern fuel capacity?", "Tern.md", "90 litres"),
    (
        "What is the fuel capacity of Tern East?",
        "Tern East.md",
        "130 litres",
    ),
    (
        "Where should visiting divers register?",
        "Tern East.md",
        "gate 4",
    ),
    ("Which buoy drifted on Monday?", "Buoys.md", "red"),
    (
        "What does the green buoy need?",
        "Buoys.md",
        "replacement beacon",
    ),
    (
        "Where do replacement beacon batteries come from?",
        "Beacon.md",
        "Alder Marine",
    ),
    (
        "What procurement cap was approved?",
        "Beacon.md",
        "750 euros",
    ),
    (
        "Who should I call for decompression?",
        "Dive team.md",
        "Dr Neri",
    ),
    (
        "Where are the oxygen cylinders?",
        "Dive team.md",
        "locker 14",
    ),
    ("What is the wind limit on deck?", "Weather.md", "24 knots"),
    (
        "When should I collect rainfall readings?",
        "Weather.md",
        "06:30 UTC",
    ),
    (
        "Which feed do tide predictions use?",
        "Tides.md",
        "Harbour Board",
    ),
    (
        "What is the reference datum for tides?",
        "Tides.md",
        "chart zero",
    ),
    (
        "What key is for backup generator startup?",
        "Power.md",
        "brass",
    ),
    (
        "How many litres does the diesel tank hold?",
        "Power.md",
        "800",
    ),
    (
        "Why was generator startup blocked?",
        "Power annex.md",
        "corrosion",
    ),
    ("Who filed the repair order?", "Power annex.md", "Lia"),
    (
        "What is the sample freezer alarm threshold?",
        "Freezer.md",
        "minus 65",
    ),
    (
        "Who should we notify after a power outage?",
        "Freezer.md",
        "Raul",
    ),
    (
        "When should we freeze plankton samples?",
        "Lab/Intake.md",
        "15 minutes",
    ),
    (
        "Which bottles should we use for nitrate samples?",
        "Lab/Intake.md",
        "amber",
    ),
    (
        "What standard is for salinity calibration?",
        "Lab/Calibration.md",
        "KCl",
    ),
    (
        "When should we replace the pH probe?",
        "Lab/Calibration.md",
        "nine months",
    ),
    ("When is solvent waste pickup?", "Lab/Disposal.md", "Friday"),
    ("Who handles waste manifests?", "Lab/Disposal.md", "Cedar"),
    ("Who counted active reef nests?", "Reef.md", "Asha"),
    (
        "Which transect was closed by storm damage?",
        "Reef.md",
        "Delta",
    ),
    ("Who counted the marsh nests?", "Marsh.md", "Pavel"),
    (
        "What do invasive reeds cover?",
        "Marsh.md",
        "eight hectares",
    ),
    (
        "Which bucket should I upload raw telemetry to?",
        "Telemetry.md",
        "barnacle",
    ),
    ("How do sensor clocks sync?", "Telemetry.md", "PTP"),
    (
        "What bucket is for staging telemetry?",
        "Telemetry staging.md",
        "mussel",
    ),
    (
        "Which port is the staging endpoint on?",
        "Telemetry staging.md",
        "4318",
    ),
    (
        "How many years should we retain sonar scans?",
        "Operations/Archive.md",
        "seven",
    ),
    (
        "What do offline archive copies use?",
        "Operations/Archive.md",
        "LTO9",
    ),
    (
        "Who signs production releases?",
        "Operations/Release.md",
        "Mae",
    ),
    (
        "How should we revert failed deployments?",
        "Operations/Release.md",
        "previous image digest",
    ),
    (
        "When do guest credentials expire?",
        "Operations/Access.md",
        "48 hours",
    ),
    (
        "Who handles badge renewals?",
        "Operations/Access.md",
        "Felix",
    ),
    (
        "What is the invoice code for mooring fees?",
        "Operations/Funding.md",
        "Q17",
    ),
    (
        "When is the grant reporting deadline?",
        "Operations/Funding.md",
        "9 October",
    ),
    (
        "What is the emergency channel?",
        "emergency.channel",
        "VHF 12",
    ),
    ("Who is the duty coordinator?", "duty.coordinator", "Lena"),
];

const UNANSWERED: &[&str] = &[
    "Who approves a helicopter launch?",
    "What is the Tern West fuel capacity?",
    "Where is the Heron III berth?",
    "What is the emergency pager frequency?",
    "Where is the remote weather station?",
    "What is the oxygen cylinder price?",
    "Who is the retired duty coordinator?",
    "What is the old harbour code?",
];

#[tokio::test]
async fn synthetic_evidence_retrieval() -> anyhow::Result<()> {
    let mut db = setup().await?;
    let scope = Some("north");
    for &(path, kind, body) in NORTH {
        let mut d = Document::new(path.into(), kind.into(), body.into());
        d.thread = Some("north".into());
        if path == "Launch.md" {
            let mut first = d.clone();
            first.body = "Old harbour code: RETIRED. Night launch cutoff 250 metres.".into();
            let old = append(&mut db, None, &first).await?;
            append(&mut db, Some(&old), &d).await?;
        } else {
            append(&mut db, None, &d).await?;
        }
    }
    for thread in [None, Some("south".to_owned())] {
        let mut d=Document::new("Launch.md".into(),"guide".into(),"RESTRICTED: helicopter launch, emergency pager frequency, remote weather station, night launch fog cutoff.".into());
        d.thread = thread;
        d.meta["aliases"] = json!(["RESTRICTED"]);
        append(&mut db, None, &d).await?;
    }
    remember(
        &mut db,
        "south",
        json!({"key":"emergency.channel","value":"RESTRICTED: emergency pager frequency 20"}),
    )
    .await?;
    remember(
        &mut db,
        "north",
        json!({"key":"emergency.channel","value":"VHF 12","source":"Marine circular 326"}),
    )
    .await?;
    remember(
        &mut db,
        "north",
        json!({"key":"duty.coordinator","value":"RETIRED: Erik"}),
    )
    .await?;
    remember(
        &mut db,
        "north",
        json!({"key":"duty.coordinator","value":"Lena","expected":1}),
    )
    .await?;
    let mut times = Vec::new();
    let mut bytes = 0;
    let mut correct = 0;
    let mut abstained = 0;
    let mut missing = 0;
    for (prompt, expected) in QUESTIONS
        .iter()
        .map(|&(q, path, answer)| (q, Some((path, answer))))
        .chain(UNANSWERED.iter().map(|&q| (q, None)))
    {
        let request = json!({"query":prompt,"limit":3});
        let start = Instant::now();
        let page = search(&mut db, scope, &request).await?;
        times.push(start.elapsed().as_micros());
        let wire = page.to_string();
        bytes += wire.len();
        assert!(
            !wire.contains("RESTRICTED") && !wire.contains("RETIRED"),
            "{prompt}: {wire}"
        );
        let items = page["items"].as_array().unwrap();
        for item in items {
            let doc = read(&mut db, scope, item["id"].as_str().unwrap(), None).await?;
            assert!(doc.current && !doc.deleted);
            assert_eq!(item["thread"], "north");
            assert_eq!(item["revision"], doc.revision);
            assert_eq!(item["path"], doc.path);
            assert_eq!(item["meta"], doc.meta.0);
            assert!(doc.body.contains(item["snippet"].as_str().unwrap()));
        }
        if items.is_empty() {
            abstained += 1;
        }
        match (expected, items.first()) {
            (None, None) => missing += 1,
            (Some((path, answer)), Some(first))
                if first["path"] == path && first["snippet"].as_str().unwrap().contains(answer) =>
            {
                correct += 1
            }
            _ => eprintln!(
                "Miss: {prompt} expected {expected:?}, got {}",
                page["items"][0]["path"]
            ),
        }
    }
    times.sort_unstable();
    let n = times.len();
    println!(
        "Synthetic retrieval only: {n} prompts, top-1 evidence {correct}/{}, correct missing {missing}/{}, total abstentions {abstained}, p50 {} µs, p95 {} µs, {bytes} response bytes; no model calls (0 provider tokens).",
        QUESTIONS.len(),
        UNANSWERED.len(),
        times[n / 2],
        times[(95 * n).div_ceil(100) - 1]
    );
    assert!(correct * 10 >= QUESTIONS.len() * 9);
    assert_eq!(missing, UNANSWERED.len());
    Ok(())
}
