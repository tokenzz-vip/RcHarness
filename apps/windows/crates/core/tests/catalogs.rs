use serde::Deserialize;
use std::collections::HashSet;
use std::path::Path;

#[derive(Deserialize)]
struct RemoteCatalog {
    version: u32,
    remotes: Vec<Remote>,
}

#[derive(Deserialize)]
struct Remote {
    id: String,
    model: String,
    inputs: Vec<String>,
    artwork: String,
}

#[test]
fn remote_ids_and_artwork_are_usable() {
    let data = include_str!("../../../../../shared/devices/remotes.json");
    let catalog: RemoteCatalog = serde_json::from_str(data).unwrap();
    assert_eq!(catalog.version, 1);
    assert!(!catalog.remotes.is_empty());
    let images = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../assets/remotes");
    let mut ids = HashSet::new();
    for remote in catalog.remotes {
        assert!(
            !remote.id.is_empty() && ids.insert(remote.id.clone()),
            "{}",
            remote.id
        );
        assert!(
            !remote.model.is_empty() && !remote.inputs.is_empty(),
            "{}",
            remote.id
        );
        let keys: HashSet<_> = remote.inputs.iter().collect();
        assert_eq!(keys.len(), remote.inputs.len(), "{}", remote.id);
        assert!(images.join(&remote.artwork).is_file(), "{}", remote.artwork);
    }
}

#[test]
fn pairing_buttons_match_the_shared_examples_for_every_windows_remote() {
    #[derive(Deserialize)]
    struct Examples {
        version: u32,
        cases: Vec<Case>,
    }
    #[derive(Deserialize)]
    struct Case {
        id: String,
        buttons: [String; 2],
    }
    let data = include_str!("../../../../../shared/fixtures/remote-pairing.json");
    let examples: Examples = serde_json::from_str(data).unwrap();
    assert_eq!(examples.version, 1);
    for remote in rcharness_core::model::remotes() {
        let case = examples.cases.iter().find(|c| c.id == remote.id).unwrap();
        assert_eq!(remote.pairing_buttons, case.buttons, "{}", remote.id);
        for key in &remote.pairing_buttons {
            assert!(
                remote.physical_inputs().any(|k| k == key),
                "{} {key}",
                remote.id
            );
        }
    }
}

#[derive(Deserialize)]
struct Presets {
    version: u32,
    phrases: Vec<Phrase>,
}

#[derive(Deserialize)]
struct Phrase {
    id: String,
    title: String,
    text: String,
    english_title: String,
    english_text: String,
}

#[test]
fn phrase_ids_are_unique_and_both_languages_are_present() {
    let data = include_str!("../../../../../shared/presets/phrases.json");
    let presets: Presets = serde_json::from_str(data).unwrap();
    assert_eq!(presets.version, 1);
    assert!(!presets.phrases.is_empty());
    let mut ids = HashSet::new();
    for phrase in presets.phrases {
        assert!(
            !phrase.id.is_empty() && ids.insert(phrase.id.clone()),
            "{}",
            phrase.id
        );
        for value in [
            phrase.title,
            phrase.text,
            phrase.english_title,
            phrase.english_text,
        ] {
            assert!(!value.trim().is_empty(), "{}", phrase.id);
        }
    }
}
