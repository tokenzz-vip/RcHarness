//! Exercise the authorization boundary without a GATT device, audio or keys.
use super::*;

fn authorized() -> (Delivery, Arc<()>) {
    let active = Arc::new(());
    (
        Delivery {
            session_id: 17,
            permit: Some(Arc::downgrade(&active)),
            ..Delivery::default()
        },
        active,
    )
}

fn capture() -> Capture {
    let mut c = Capture::g10();
    c.negotiate(&[11, 1, 0, 2, 3, 0, 128]).unwrap();
    c
}

#[test]
fn failed_or_cancelled_write_never_authorizes_dictation() {
    for success in [false, true] {
        let (tx, rx) = mpsc::channel();
        let (mut delivery, active) = authorized();
        let mut pending = Some(active);
        let result = delivery.apply(
            capture().open(0, false).unwrap(),
            Instant::now(),
            &tx,
            |command| {
                assert_eq!(command, &[12, 0]);
                assert!(rx.try_recv().is_err());
                if success {
                    pending.take(); // UI cancelled while the write was blocked.
                    Ok(())
                } else {
                    Err("write rejected".into())
                }
            },
        );
        assert_eq!(result.is_ok(), success);
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn successful_open_grants_the_matching_session_once_after_write() {
    let (tx, rx) = mpsc::channel();
    let (mut delivery, _active) = authorized();
    let at = Instant::now();
    let mut c = capture();
    delivery
        .apply(c.open(0, false).unwrap(), at, &tx, |command| {
            assert_eq!(command, &[12, 0]);
            assert!(rx.try_recv().is_err());
            Ok(())
        })
        .unwrap();
    assert!(matches!(rx.try_recv(), Ok(Event::Opened(17))));
    delivery
        .apply(c.control(42, &[4, 3, 2, 8]).unwrap(), at, &tx, |_| panic!())
        .unwrap();
    assert!(rx.try_recv().is_err());
}

#[test]
fn early_end_uses_notification_time_and_follows_native_authorization() {
    let (tx, rx) = mpsc::channel();
    let (mut delivery, _active) = authorized();
    let mut c = capture();
    let arrival = Instant::now();
    let stop = arrival + Duration::from_millis(25);
    let late = arrival + Duration::from_millis(300);
    let start = c.control(0, &[4, 3, 2, 6]).unwrap();
    delivery.apply(start, arrival, &tx, |_| panic!()).unwrap();
    for edge in [true, false] {
        assert!(
            matches!(rx.try_recv(), Ok(Event::Button(down, at)) if down == edge && at == arrival)
        );
    }
    assert!(c.pcm(16, &[0x17; 128], 0).is_empty());
    let signals = c.control(25, &[0, 2]).unwrap();
    assert!(c.g10_ended_early());
    delivery.early_end = Some(stop);
    delivery.apply(signals, stop, &tx, |_| panic!()).unwrap();
    assert!(rx.try_recv().is_err());
    delivery
        .apply(c.open(300, false).unwrap(), late, &tx, |_| panic!())
        .unwrap();
    assert!(matches!(rx.try_recv(), Ok(Event::Opened(17))));
    assert!(matches!(rx.try_recv(), Ok(Event::Ended(17, at)) if at == stop));
    assert_eq!(c.take_early().len(), 256);
}
