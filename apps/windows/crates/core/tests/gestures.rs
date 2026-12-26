use rcharness_core::gestures::{Gesture, GestureRecognizer, Input};
use serde::Deserialize;
use std::collections::HashSet;

#[derive(Deserialize)]
struct Fixture {
    version: u32,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    mapping: Mapping,
    events: Vec<Event>,
    expected: Vec<Action>,
}

#[derive(Deserialize)]
struct Mapping {
    single: String,
    double: String,
    long: String,
}

#[derive(Deserialize)]
struct Event {
    at_ms: u64,
    key: String,
    pressed: Option<bool>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct Action {
    at_ms: u64,
    action: String,
    phase: String,
}

#[test]
fn shared_gestures() {
    let data = include_str!("../../../../../shared/fixtures/gestures.json");
    let fixture: Fixture = serde_json::from_str(data).unwrap();
    assert_eq!(fixture.version, 1);
    assert!(!fixture.cases.is_empty());
    let mut names = HashSet::new();
    for case in &fixture.cases {
        assert!(names.insert(&case.name), "duplicate case {}", case.name);
        let mapping = &case.mapping;
        let mut recognizer =
            GestureRecognizer::new(mapping.double != "disabled", mapping.long != "disabled");
        let mut outputs = Vec::new();
        let key = &case.events.first().expect("case needs input").key;
        let mut now = 0;
        for event in &case.events {
            assert_eq!(&event.key, key, "{}", case.name);
            assert!(event.at_ms >= now, "out-of-order event in {}", case.name);
            now = event.at_ms;
            let input = match event.pressed {
                Some(true) => Input::Down,
                Some(false) => Input::Up,
                None => Input::Cancel,
            };
            outputs.extend(recognizer.handle(now, input));
        }
        outputs.extend(recognizer.advance(now + 1_000));
        assert_eq!(recognizer.next_deadline_ms(), None, "{}", case.name);
        let actual: Vec<_> = outputs
            .into_iter()
            .map(|output| Action {
                at_ms: output.at_ms,
                action: match output.gesture {
                    Gesture::Single => &mapping.single,
                    Gesture::Double => &mapping.double,
                    Gesture::Long => &mapping.long,
                }
                .clone(),
                phase: if output.pressed {
                    "pressed"
                } else {
                    "released"
                }
                .into(),
            })
            .collect();
        assert_eq!(actual, case.expected, "{}", case.name);
    }
}
