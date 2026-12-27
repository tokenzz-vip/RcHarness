use super::*;

fn device(key: &str, description: &str, container: u128) -> Device {
    Device {
        key: key.into(),
        name: format!("{description} (VB-Audio Virtual Cable)"),
        port: Port::detect("VB-Audio Virtual Cable", description),
        container: Some(container),
        active: true,
        disabled: false,
    }
}

#[test]
fn recommends_standard_pair_but_allows_explicit_16ch_and_legacy_names() {
    let renders = [
        device("aux", "CABLE In 16ch", 1),
        device("main", "CABLE Input", 1),
    ];
    let capture = [device("mic", "CABLE Output", 1)];
    let devices = resolve(&renders, &capture);
    assert_eq!(devices.cable_status, CableStatus::Ready);
    assert_eq!(devices.recommended().unwrap().key, "main");
    for render in &renders {
        let old: String = render.name.chars().take(31).collect();
        for key in [&render.key, &render.name, &old] {
            let output = devices.selected(key).unwrap();
            assert_eq!(output.key, render.key);
            assert_eq!(output.capture_key.as_deref(), Some("mic"));
            assert_eq!(output.capture.as_ref(), Some(&capture[0].name));
        }
    }
    assert!(devices.selected("CABLE In").is_none());
    assert!(devices.selected("").is_none());
    assert!(devices.selected("removed").is_none());
    assert_eq!(
        resolve(&renders[..1], &capture).recommended().unwrap().key,
        "aux"
    );
}

#[test]
fn default_input_is_compared_by_id_even_when_names_match() {
    let mut devices = resolve(
        &[device("main", "CABLE Input", 1)],
        &[device("mic", "CABLE Output", 1)],
    );
    let output = devices.recommended().unwrap().clone();
    assert!(output.available());
    assert!(devices.verify_pair("main", "mic").is_ok());
    assert!(devices.verify_pair("main", "changed").is_err());
    assert!(devices.verify_pair(&output.name, "mic").is_err());
    assert_eq!(devices.matches_default_input(&output), None);
    devices.default_input = output.capture.clone();
    devices.default_input_key = Some("other".into());
    assert_eq!(devices.matches_default_input(&output), Some(false));
    devices.default_input_key = Some("mic".into());
    assert_eq!(devices.matches_default_input(&output), Some(true));
}

#[test]
fn no_recommendation_across_cables_or_guessing_from_a_truncated_name() {
    let renders = [device("a", "CABLE Input", 1), device("b", "CABLE Input", 2)];
    let captures = [
        device("m1", "CABLE Output", 1),
        device("m2", "CABLE Output", 2),
    ];
    let devices = resolve(&renders, &captures);
    assert_eq!(devices.cable_status, CableStatus::Ambiguous);
    assert!(devices.recommended().is_none());
    assert!(devices.selected(&renders[0].name).is_none());
    assert!(
        devices
            .selected("CABLE Input (VB-Audio Virtual C")
            .is_none()
    );
    assert_eq!(
        devices.selected("b").unwrap().capture_key.as_deref(),
        Some("m2")
    );
}

#[test]
fn legacy_names_use_utf16_units_and_must_be_unique_even_against_full_names() {
    let prefix = format!("🔊{}", "a".repeat(29));
    let mut a = device("a", "CABLE Input", 1);
    a.name = format!("{prefix} extra");
    let mut b = device("b", "CABLE Input", 2);
    b.name = prefix.clone();
    let renders = [a, b];
    let single = resolve(&renders[..1], &[]);
    assert_eq!(single.selected(&prefix).unwrap().key, "a");
    let both = resolve(&renders, &[]);
    assert!(both.selected(&prefix).is_none());
    assert_eq!(both.selected("b").unwrap().name, prefix);
}

#[test]
fn disabled_renders_are_hidden_and_duplicates_cannot_be_paired() {
    let mut renders = [device("a", "CABLE Input", 1), device("b", "CABLE Input", 1)];
    let captures = [device("mic", "CABLE Output", 1)];
    let devices = resolve(&renders, &captures);
    assert_eq!(devices.cable_status, CableStatus::Ambiguous);
    assert!(devices.outputs.iter().all(|d| d.capture.is_none()));
    renders[0].active = false;
    renders[0].disabled = true;
    let devices = resolve(&renders[..1], &captures);
    assert_eq!(devices.cable_status, CableStatus::Disabled);
    assert!(devices.outputs.is_empty());
    assert_eq!(resolve(&renders, &captures).recommended().unwrap().key, "b");
}

#[test]
fn physical_devices_are_manual_only_even_if_renamed() {
    assert_eq!(
        Port::detect("2- VB-Audio Virtual Cable", "Cable Input"),
        Some(Port::Primary)
    );
    let mut render = device("speaker", "CABLE Input", 1);
    render.port = Port::detect("Speakers", "CABLE Input");
    let devices = resolve(&[render], &[]);
    assert_eq!(devices.cable_status, CableStatus::Missing);
    assert!(!devices.selected("speaker").unwrap().is_cable);
    assert!(devices.recommended().is_none());
}

#[test]
fn only_an_active_unambiguous_matching_capture_can_be_read() {
    let renders = [device("main", "CABLE Input", 1)];
    let mic = || device("mic", "CABLE Output", 1);
    let mut disabled = mic();
    disabled.active = false;
    disabled.disabled = true;
    let mut physical = mic();
    physical.port = Port::detect("USB Microphone", "CABLE Output");
    for (inputs, status) in [
        (vec![], CableStatus::Incomplete),
        (vec![physical], CableStatus::Incomplete),
        (
            vec![device("wrong", "CABLE In 16ch", 1)],
            CableStatus::Incomplete,
        ),
        (
            vec![device("other", "CABLE Output", 2)],
            CableStatus::Incomplete,
        ),
        (vec![disabled], CableStatus::Disabled),
        (
            vec![mic(), device("second", "CABLE Output", 1)],
            CableStatus::Ambiguous,
        ),
    ] {
        let devices = resolve(&renders, &inputs);
        assert_eq!(devices.cable_status, status);
        assert!(devices.recommended().is_none());
        let output = devices.selected("main").unwrap();
        assert!(!output.available());
        assert!(output.is_cable && output.capture.is_none() && output.capture_key.is_none());
    }
    let devices = resolve(
        &[device("main", "CABLE Input", 0)],
        &[device("mic", "CABLE Output", 0)],
    );
    assert!(devices.selected("main").unwrap().capture.is_none());
}

#[cfg(windows)]
#[test]
#[ignore = "read-only inspection of local audio endpoints"]
fn inspect_local_endpoints() {
    let devices = super::super::with_mta(scan).unwrap();
    println!(
        "VB-CABLE {:?}, recommended {:?}, default input {:?}",
        devices.cable_status,
        devices.recommended().map(|output| &output.name),
        devices.default_input
    );
    for output in devices.outputs.iter().filter(|x| x.is_cable) {
        println!("{} -> {:?}", output.name, output.capture);
    }
}
