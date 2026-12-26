//! Gesture timing for one logical button. The caller keeps its action bindings
//! unchanged for the duration of a gesture and supplies monotonic milliseconds.

pub const DOUBLE_TAP_WINDOW_MS: u64 = 300;
pub const LONG_PRESS_DELAY_MS: u64 = 550;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Input {
    Down,
    Up,
    Cancel,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Gesture {
    Single,
    Double,
    Long,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Output {
    pub at_ms: u64,
    pub gesture: Gesture,
    pub pressed: bool,
}

fn tap(at_ms: u64, gesture: Gesture) -> [Output; 2] {
    [true, false].map(|pressed| Output {
        at_ms,
        gesture,
        pressed,
    })
}

#[derive(Clone, Copy, Debug)]
enum State {
    Idle,
    SingleHeld,
    Down { second: bool, since_ms: u64 },
    AwaitingSecond { deadline_ms: u64 },
    LongFired,
}

#[derive(Clone, Debug)]
pub struct GestureRecognizer {
    double_enabled: bool,
    long_enabled: bool,
    state: State,
}

impl GestureRecognizer {
    pub fn new(double_enabled: bool, long_enabled: bool) -> Self {
        Self {
            double_enabled,
            long_enabled,
            state: State::Idle,
        }
    }

    /// At most one timer is active per button. A second press replaces the
    /// delayed single timer with a new long press timer.
    pub fn next_deadline_ms(&self) -> Option<u64> {
        match self.state {
            State::Down { since_ms, .. } if self.long_enabled => {
                Some(since_ms.saturating_add(LONG_PRESS_DELAY_MS))
            }
            State::AwaitingSecond { deadline_ms } => Some(deadline_ms),
            _ => None,
        }
    }

    /// Resolve a due timer even if no physical input arrives.
    pub fn advance(&mut self, at_ms: u64) -> Vec<Output> {
        let Some(deadline) = self.next_deadline_ms().filter(|&t| t <= at_ms) else {
            return Vec::new();
        };
        if matches!(self.state, State::AwaitingSecond { .. }) {
            self.state = State::Idle;
            tap(deadline, Gesture::Single).into()
        } else {
            self.state = State::LongFired;
            tap(deadline, Gesture::Long).into()
        }
    }

    pub fn handle(&mut self, at_ms: u64, input: Input) -> Vec<Output> {
        // At the exact threshold the timer wins, including on release.
        let mut outputs = self.advance(at_ms);
        self.state = match (self.state, input) {
            (State::Idle, Input::Down) if !self.double_enabled && !self.long_enabled => {
                outputs.push(Output {
                    at_ms,
                    gesture: Gesture::Single,
                    pressed: true,
                });
                State::SingleHeld
            }
            (State::SingleHeld, Input::Up | Input::Cancel) => {
                outputs.push(Output {
                    at_ms,
                    gesture: Gesture::Single,
                    pressed: false,
                });
                State::Idle
            }
            (_, Input::Cancel) | (State::LongFired, Input::Up) => State::Idle,
            (State::Idle | State::AwaitingSecond { .. }, Input::Down) => State::Down {
                second: matches!(self.state, State::AwaitingSecond { .. }),
                since_ms: at_ms,
            },
            (State::Down { second: false, .. }, Input::Up) if self.double_enabled => {
                State::AwaitingSecond {
                    deadline_ms: at_ms.saturating_add(DOUBLE_TAP_WINDOW_MS),
                }
            }
            (State::Down { second, .. }, Input::Up) => {
                outputs.extend(tap(
                    at_ms,
                    if second {
                        Gesture::Double
                    } else {
                        Gesture::Single
                    },
                ));
                State::Idle
            }
            // Ignore repeated reports and releases after a cancellation.
            (state, _) => state,
        };
        outputs
    }
}
