//! Cross-platform routing and readiness scenarios from macOS SetupFlowTests.
use rcharness_core::setup::{Readiness, Setup, Step};

fn ready(remote_mic: bool) -> Readiness {
    Readiness {
        listening: true,
        connected: true,
        needs_audio: remote_mic,
        voice_ready: remote_mic,
        output_ready: remote_mic,
    }
}

#[test]
fn a_requested_microphone_checks_voice_before_an_explicit_receiver_selection() {
    let mut flow = Setup::resume("access");
    flow.awaiting_receiver = true;
    let mut live = Readiness {
        voice_ready: false,
        output_ready: false,
        ..ready(true)
    };
    flow.advance(live);
    flow.observe_key("buttonA", true, live);
    assert!(!flow.can_continue(live));
    live.voice_ready = true;
    flow.advance(live);
    assert_eq!(flow.step, Step::Audio);
    assert!(!flow.can_continue(live));
    // An endpoint coming online cannot opt the user in.
    live.output_ready = true;
    assert!(!flow.can_continue(live));
    flow.awaiting_receiver = false;
    flow.advance(live);
    assert_eq!(flow.step, Step::Shortcut);
    flow.configured = true;
    flow.advance(live);
    assert!(flow.observe_key("options", true, live));
    flow.input_lost();
    assert!(!flow.observe_key("options", true, live));
}

fn completed_trial(live: Readiness) -> Setup {
    let mut flow = Setup::resume("remote");
    flow.observe_key("buttonA", true, live);
    flow.advance(live);
    flow.advance(live);
    flow.configured = true;
    flow.advance(live);
    assert_eq!(flow.step, Step::Trial);
    assert!(flow.observe_key("options", true, live));
    flow.started();
    if live.needs_audio {
        flow.samples();
        flow.draining(42);
    }
    flow.ended(live.needs_audio.then_some(42), live.needs_audio);
    assert!(flow.passed());
    flow.confirmed = true;
    assert!(!flow.advance(live));
    assert_eq!(flow.step, Step::Finish);
    flow
}

#[test]
fn only_trial_routes_voice_edges_and_ordinary_actions_stay_muted() {
    let live = ready(true);
    let mut flow = Setup::default();
    for &step in Step::steps() {
        assert_eq!(flow.step, step);
        for down in [true, false] {
            for key in ["buttonA", "power", "home", "dpadLeft"] {
                assert!(!flow.observe_key(key, down, live));
            }
            assert_eq!(flow.observe_key("options", down, live), step == Step::Trial);
        }
        if step == Step::Shortcut {
            flow.configured = true;
        }
        if step == Step::Trial {
            flow.started();
            flow.samples();
            flow.draining(1);
            flow.ended(Some(1), true);
            flow.confirmed = true;
        }
        assert_eq!(flow.advance(live), step == Step::Finish);
    }
}

#[test]
fn host_microphone_does_not_require_voice_connection_samples_or_loopback() {
    let live = ready(false);
    let mut flow = completed_trial(live);
    assert!(!flow.received_samples());
    for unavailable in [
        Readiness {
            listening: false,
            ..live
        },
        Readiness {
            connected: false,
            ..live
        },
    ] {
        assert!(!flow.advance(unavailable));
    }
    assert!(flow.advance(live));
}

#[test]
fn resume_or_input_loss_at_finish_requires_new_device_and_tool_checks() {
    let live = ready(true);
    let mut flow = completed_trial(live);
    let resumed = Setup::resume(flow.step.bookmark());
    flow.input_lost();
    for mut reset in [flow, resumed] {
        assert_eq!(reset.step, Step::Remote);
        assert!(reset.tested.is_empty());
        assert!(!reset.configured && !reset.confirmed && !reset.voice_started());
        assert!(!reset.received_samples());
        assert!(!reset.can_continue(live));
        reset.observe_key("buttonA", true, live);
        reset.advance(live);
        reset.advance(live);
        assert_eq!(reset.step, Step::Shortcut);
        assert!(!reset.can_continue(live));
    }
}

#[test]
fn changing_audio_setup_invalidates_the_trial_and_cannot_skip_forward() {
    let live = ready(true);
    let mut flow = completed_trial(live);
    flow.go_back(Step::Audio);
    flow.go_back(Step::Finish);
    assert_eq!(flow.step, Step::Audio);
    assert!(!flow.configured && !flow.confirmed && !flow.passed());
    flow.samples();
    flow.ended(Some(42), true);
    assert!(!flow.received_samples() && !flow.passed());
    flow.advance(live);
    flow.configured = true;
    flow.advance(live);
    assert_eq!(flow.step, Step::Trial);
    assert!(!flow.can_continue(live));
}
