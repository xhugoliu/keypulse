use keypulse_core::{known_profiles, parse_legacy_ks_report, SummaryAggregator};

fn legacy_ks_report(
    sequence: u32,
    qmk_time_ms: u32,
    row: u8,
    col: u8,
    pressed: bool,
    layer: u8,
    keycode: u16,
) -> [u8; 32] {
    let mut report = [0_u8; 32];
    report[0..2].copy_from_slice(b"KS");
    report[2] = 1;
    report[3] = 1;
    report[4] = row;
    report[5] = col;
    report[6] = u8::from(pressed);
    report[7] = layer;
    report[8..12].copy_from_slice(&qmk_time_ms.to_le_bytes());
    report[12..14].copy_from_slice(&keycode.to_le_bytes());
    report[14..18].copy_from_slice(&sequence.to_le_bytes());
    report
}

#[test]
fn imports_minix_legacy_events_into_summary() {
    let profile = known_profiles::xtips_minix();
    let reports = [
        legacy_ks_report(1, 100, 0, 0, true, 0, 0x0004),
        legacy_ks_report(2, 140, 0, 0, false, 0, 0x0004),
        legacy_ks_report(3, 200, 3, 0, true, 1, 0x0005),
    ];

    let mut aggregator = SummaryAggregator::new(profile.clone());
    for report in reports {
        let packet = parse_legacy_ks_report(&report).unwrap();
        let position = profile.position_for_matrix(packet.row, packet.col).unwrap();
        aggregator.ingest(packet.into_key_event(position));
    }

    let summary = aggregator.summary();

    assert_eq!(summary.total_presses, 2);
    assert_eq!(summary.left_presses, 1);
    assert_eq!(summary.right_presses, 1);
    assert_eq!(summary.completed_holds, 1);
    assert_eq!(summary.total_hold_ms, 40);
    assert_eq!(summary.active_positions, vec![5]);
    assert_eq!(summary.heatmap, vec![(0, 1), (5, 1)]);
}
