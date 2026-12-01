//! The single-instance claim (task 037): one Agent per user.
//!
//! A menu-bar launch first tries the exclusive lock on [`LOCK_FILE_NAME`] in the Agent's data
//! directory ([`ClaimPorts::try_lock`]). [`claim`] decides, by this closed table, what the launch
//! does:
//!
//! | `try_lock` | then | result |
//! | --- | --- | --- |
//! | `Acquired(l)` | — | `Primary(l)`: this launch runs |
//! | `Unavailable(p)`, no `Held` seen yet | — | `Unlocked(p)`: runs without the lock |
//! | `Held`, or `Unavailable` after a `Held` | hand-over `Ok` | `HandedOver`: exit 0 |
//! | same | hand-over `Err(n)`, time left | pause `min(`[`RETRY_INTERVAL`]`, left)`, try the lock again |
//! | same | no time left | `NotResponding(n)`: the alert, exit 1 |
//!
//! Each hand-over gets at most the time left of the deadline, and each pause at most the time
//! left, so a claim ends within the deadline plus one `try_lock`.

use std::time::Duration;

use crate::control::ActivateTarget;

/// The lock file's name in the Agent's data directory.
pub const LOCK_FILE_NAME: &str = "agent.lock";

/// How long a second launch tries to hand over before it gives up.
pub const HANDOVER_DEADLINE: Duration = Duration::from_secs(2);

/// The pause between two hand-over attempts.
pub const RETRY_INTERVAL: Duration = Duration::from_millis(50);

/// The alert a second launch shows when the running Agent does not answer.
pub const NOT_RESPONDING_TEXT: &str = "OpenConnect UI is already running but not responding";

/// Why the lock could not be tried (closed list): the launch runs without it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockProblem {
    /// No usable home directory.
    NoHome,
    /// The data directory could not be prepared (missing parent, a file, a symlink, an I/O error).
    Dir,
    /// The lock file could not be opened or given its mode (a directory, a symlink, not
    /// writable).
    Open,
    /// `flock` failed with an error other than "held by another".
    Lock,
}

impl LockProblem {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::NoHome => "no_home",
            Self::Dir => "dir",
            Self::Open => "open",
            Self::Lock => "lock",
        }
    }
}

/// Why a hand-over got no `Activated` (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoAnswer {
    /// No socket at the path (or not a socket).
    Absent,
    /// Nobody accepts on the socket.
    Refused,
    /// The socket's peer runs as another uid (or its uid can't be read).
    Peer,
    /// The deadline passed.
    Timeout,
    /// The connection closed before `Activated`.
    Closed,
    /// A reply other than `Hello { version: 1 }` then `Activated {}`.
    BadReply,
    /// Another I/O error.
    Io,
}

impl NoAnswer {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::Refused => "refused",
            Self::Peer => "peer",
            Self::Timeout => "timeout",
            Self::Closed => "closed",
            Self::BadReply => "bad_reply",
            Self::Io => "io",
        }
    }
}

/// One lock try (closed list).
#[derive(Debug, PartialEq, Eq)]
pub enum LockTry<L> {
    /// The lock is ours.
    Acquired(L),
    /// Another process holds it.
    Held,
    /// It could not be tried.
    Unavailable(LockProblem),
}

/// What [`claim`] needs from the OS.
pub trait ClaimPorts {
    /// The held lock.
    type Lock;
    /// Tries the lock once, without waiting.
    fn try_lock(&mut self) -> LockTry<Self::Lock>;
    /// Sends `Activate { what }` to the running Agent and waits at most `budget` for
    /// `Activated`.
    ///
    /// # Errors
    /// Why no `Activated` came.
    fn hand_over(&mut self, what: ActivateTarget, budget: Duration) -> Result<(), NoAnswer>;
    /// The time since the claim started.
    fn elapsed(&self) -> Duration;
    /// Waits `d`.
    fn pause(&mut self, d: Duration);
}

/// How a claim ended (closed list; the module table).
#[derive(Debug, PartialEq, Eq)]
pub enum Claim<L> {
    /// This launch holds the lock and runs.
    Primary(L),
    /// The lock could not be tried; this launch runs without it.
    Unlocked(LockProblem),
    /// The running Agent answered `Activated`; this launch exits 0.
    HandedOver,
    /// No `Activated` within the deadline; this launch shows the alert and exits 1.
    NotResponding(NoAnswer),
}

/// Runs the claim (the module table).
pub fn claim<P: ClaimPorts>(
    ports: &mut P,
    what: ActivateTarget,
    deadline: Duration,
) -> Claim<P::Lock> {
    let mut last = NoAnswer::Absent;
    let mut seen_held = false;
    loop {
        match ports.try_lock() {
            LockTry::Acquired(lock) => return Claim::Primary(lock),
            LockTry::Unavailable(problem) if !seen_held => return Claim::Unlocked(problem),
            LockTry::Unavailable(_) | LockTry::Held => seen_held = true,
        }
        let left = deadline.saturating_sub(ports.elapsed());
        if left.is_zero() {
            return Claim::NotResponding(last);
        }
        match ports.hand_over(what, left) {
            Ok(()) => return Claim::HandedOver,
            Err(n) => last = n,
        }
        let left = deadline.saturating_sub(ports.elapsed());
        if left.is_zero() {
            return Claim::NotResponding(last);
        }
        ports.pause(left.min(RETRY_INTERVAL));
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        reason = "test code: a failed unwrap is a failed test"
    )]

    use std::collections::VecDeque;

    use super::*;

    const MS: Duration = Duration::from_millis(1);

    /// Scripted ports on a fake clock: each hand-over takes `cost`; pauses advance the clock.
    struct Fake {
        locks: VecDeque<LockTry<u8>>,
        answers: VecDeque<Result<(), NoAnswer>>,
        now: Duration,
        cost: Duration,
        budgets: Vec<Duration>,
        pauses: Vec<Duration>,
        whats: Vec<ActivateTarget>,
    }

    impl Fake {
        fn new(
            locks: Vec<LockTry<u8>>,
            answers: Vec<Result<(), NoAnswer>>,
            cost: Duration,
        ) -> Self {
            Self {
                locks: locks.into(),
                answers: answers.into(),
                now: Duration::ZERO,
                cost,
                budgets: Vec::new(),
                pauses: Vec::new(),
                whats: Vec::new(),
            }
        }
    }

    impl ClaimPorts for Fake {
        type Lock = u8;
        fn try_lock(&mut self) -> LockTry<u8> {
            self.locks.pop_front().unwrap_or(LockTry::Held)
        }
        fn hand_over(&mut self, what: ActivateTarget, budget: Duration) -> Result<(), NoAnswer> {
            self.budgets.push(budget);
            self.whats.push(what);
            self.now += self.cost.min(budget);
            self.answers.pop_front().unwrap_or(Err(NoAnswer::Timeout))
        }
        fn elapsed(&self) -> Duration {
            self.now
        }
        fn pause(&mut self, d: Duration) {
            self.pauses.push(d);
            self.now += d;
        }
    }

    const D: Duration = HANDOVER_DEADLINE;

    #[test]
    fn deadline_is_two_seconds_and_retry_fifty_ms() {
        assert_eq!(HANDOVER_DEADLINE, Duration::from_secs(2));
        assert_eq!(RETRY_INTERVAL, Duration::from_millis(50));
        assert_eq!(LOCK_FILE_NAME, "agent.lock");
        assert_eq!(
            NOT_RESPONDING_TEXT,
            "OpenConnect UI is already running but not responding"
        );
    }

    #[test]
    fn acquired_is_primary_without_hand_over() {
        let mut f = Fake::new(vec![LockTry::Acquired(7)], vec![], MS);
        assert_eq!(claim(&mut f, ActivateTarget::Menu, D), Claim::Primary(7));
        assert_eq!(f.budgets, Vec::<Duration>::new());
    }

    #[test]
    fn unavailable_first_is_unlocked() {
        for p in [
            LockProblem::NoHome,
            LockProblem::Dir,
            LockProblem::Open,
            LockProblem::Lock,
        ] {
            let mut f = Fake::new(vec![LockTry::Unavailable(p)], vec![], MS);
            assert_eq!(claim(&mut f, ActivateTarget::Menu, D), Claim::Unlocked(p));
            assert_eq!(f.budgets, Vec::<Duration>::new());
        }
    }

    #[test]
    fn held_then_answer_hands_over_with_the_target() {
        for what in [ActivateTarget::Menu, ActivateTarget::Settings] {
            let mut f = Fake::new(vec![LockTry::Held], vec![Ok(())], MS);
            assert_eq!(claim(&mut f, what, D), Claim::HandedOver);
            assert_eq!(f.whats, [what]);
            assert_eq!(f.budgets, [D]);
        }
    }

    /// Plan fix F2 H5: the holder is still starting (no socket), then answers.
    #[test]
    fn holder_starting_then_bound_hands_over() {
        let mut f = Fake::new(
            vec![],
            vec![
                Err(NoAnswer::Absent),
                Err(NoAnswer::Absent),
                Err(NoAnswer::Refused),
                Ok(()),
            ],
            MS,
        );
        assert_eq!(claim(&mut f, ActivateTarget::Menu, D), Claim::HandedOver);
        assert_eq!(f.pauses, [RETRY_INTERVAL; 3]);
    }

    /// The deadline boundary: a failure with time left retries; none left → `NotResponding`.
    #[test]
    fn retries_until_the_deadline() {
        // Each hand-over takes 1950 ms: after the first, 50 ms are left → one pause of 50 ms,
        // then no time is left → NotResponding with the last reason.
        let mut f = Fake::new(
            vec![],
            vec![Err(NoAnswer::Refused)],
            Duration::from_millis(1950),
        );
        assert_eq!(
            claim(&mut f, ActivateTarget::Menu, D),
            Claim::NotResponding(NoAnswer::Refused)
        );
        assert_eq!(f.budgets, [D]);
        assert_eq!(f.pauses, [Duration::from_millis(50)]);
        assert_eq!(f.now, D);
        // 1949 ms: 51 ms left → a 50 ms pause, then a second hand-over with a 1 ms budget.
        let mut f = Fake::new(
            vec![],
            vec![Err(NoAnswer::Refused), Err(NoAnswer::Closed)],
            Duration::from_millis(1949),
        );
        assert_eq!(
            claim(&mut f, ActivateTarget::Menu, D),
            Claim::NotResponding(NoAnswer::Closed)
        );
        assert_eq!(f.budgets, [D, MS]);
        assert_eq!(f.pauses, [Duration::from_millis(50)]);
    }

    /// A hand-over always gets exactly the time left, and the claim never runs past the deadline.
    #[test]
    fn budgets_are_the_time_left() {
        let mut f = Fake::new(vec![], vec![], Duration::from_millis(300));
        assert_eq!(
            claim(&mut f, ActivateTarget::Settings, D),
            Claim::NotResponding(NoAnswer::Timeout)
        );
        let mut now = Duration::ZERO;
        for (i, b) in f.budgets.iter().enumerate() {
            assert_eq!(*b, D.saturating_sub(now), "attempt {i}");
            now += (*b).min(Duration::from_millis(300));
            if now < D {
                now += RETRY_INTERVAL.min(D.saturating_sub(now));
            }
        }
        assert_eq!(f.now, D);
    }

    /// The holder quits during the wait: the next lock try is ours.
    #[test]
    fn lock_freed_during_wait_becomes_primary() {
        let mut f = Fake::new(
            vec![LockTry::Held, LockTry::Acquired(3)],
            vec![Err(NoAnswer::Refused)],
            MS,
        );
        assert_eq!(claim(&mut f, ActivateTarget::Menu, D), Claim::Primary(3));
        assert_eq!(f.pauses, [RETRY_INTERVAL]);
    }

    /// Plan note 1 (T-N1): `Unavailable` after a `Held` counts as still held.
    #[test]
    fn unavailable_after_held_counts_as_held() {
        let locks = (0..100)
            .map(|i| {
                if i % 2 == 0 {
                    LockTry::Held
                } else {
                    LockTry::Unavailable(LockProblem::Lock)
                }
            })
            .collect();
        let mut f = Fake::new(locks, vec![], Duration::from_millis(100));
        assert_eq!(
            claim(&mut f, ActivateTarget::Menu, D),
            Claim::NotResponding(NoAnswer::Timeout)
        );
        assert!(f.budgets.len() > 2);
    }

    /// G1 default branch: whatever the hand-over outcomes (a table made here), a lock that is
    /// only ever held never yields `Primary` or `Unlocked`.
    #[test]
    fn held_lock_never_returns_primary() {
        let outcomes: [&[Result<(), NoAnswer>]; 4] = [
            &[Err(NoAnswer::Io), Err(NoAnswer::Peer), Ok(())],
            &[Err(NoAnswer::BadReply); 3],
            &[],
            &[Err(NoAnswer::Closed), Err(NoAnswer::Timeout)],
        ];
        for answers in outcomes {
            let mut f = Fake::new(vec![], answers.to_vec(), Duration::from_millis(400));
            let got = claim(&mut f, ActivateTarget::Menu, D);
            assert!(
                matches!(got, Claim::HandedOver | Claim::NotResponding(_)),
                "{got:?}"
            );
        }
    }

    #[test]
    fn kinds_for_logs() {
        let k: Vec<_> = [
            NoAnswer::Absent,
            NoAnswer::Refused,
            NoAnswer::Peer,
            NoAnswer::Timeout,
            NoAnswer::Closed,
            NoAnswer::BadReply,
            NoAnswer::Io,
        ]
        .map(NoAnswer::kind)
        .into();
        assert_eq!(
            k,
            [
                "absent",
                "refused",
                "peer",
                "timeout",
                "closed",
                "bad_reply",
                "io"
            ]
        );
        let k = [
            LockProblem::NoHome,
            LockProblem::Dir,
            LockProblem::Open,
            LockProblem::Lock,
        ]
        .map(LockProblem::kind);
        assert_eq!(k, ["no_home", "dir", "open", "lock"]);
    }
}
