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
//! | same | no time left | `NotResponding(last)`: the alert, exit 1 |
//!
//! The time left counts to [`Deadlines::starting`] while every hand-over ended
//! [`NoAnswer::is_starting`] (`Absent`, `Refused`: the first Agent is still starting), and to
//! [`Deadlines::answer`] after the start of the first attempt that reached the socket (any other
//! kind), capped by `starting`; an attempt before that gets at most `answer`. `last` is the latest
//! attempt's kind, except that `Timeout` never replaces a [`NoAnswer::is_reply`] kind. Each
//! hand-over and each pause gets at most the time left, so a claim ends within `starting` plus one
//! `try_lock`, and within `answer` of the first attempt that reached the socket.

use std::time::Duration;

use crate::control::ActivateTarget;

/// The lock file's name in the Agent's data directory.
pub const LOCK_FILE_NAME: &str = "agent.lock";

/// How long a first Agent whose control socket was reached has to answer (the answer deadline).
pub const HANDOVER_DEADLINE: Duration = Duration::from_secs(2);

/// How long a second launch waits for a first Agent whose control socket is absent or refuses
/// connections (still starting; task 037.01: 2.66× the 3.764 s lock-to-serving stall measured
/// under the full gate).
pub const STARTING_DEADLINE: Duration = Duration::from_secs(10);

/// The two bounds of a [`claim`] (module doc).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Deadlines {
    /// The answer deadline, counted from the start of the first attempt that reached the socket.
    pub answer: Duration,
    /// The whole claim's bound, counted from its start.
    pub starting: Duration,
}

/// The product's deadlines: [`HANDOVER_DEADLINE`] and [`STARTING_DEADLINE`].
pub const DEADLINES: Deadlines = Deadlines {
    answer: HANDOVER_DEADLINE,
    starting: STARTING_DEADLINE,
};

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
    /// The socket's peer runs as another uid, or its uid can't be read for a reason other than
    /// `ENOTCONN` (that one is `Closed`).
    Peer,
    /// The deadline passed.
    Timeout,
    /// The connection closed before `Activated` (also: the peer's uid read failed with
    /// `ENOTCONN`, the peer already closed).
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

    /// Whether the attempt never reached a socket that accepts (closed list: `Absent`,
    /// `Refused`): the first Agent is still starting, quit and removed its socket, or stopped
    /// accepting with its listen backlog full. Every other kind reached the socket, so the answer
    /// deadline applies.
    #[must_use]
    pub const fn is_starting(self) -> bool {
        match self {
            Self::Absent | Self::Refused => true,
            Self::Peer | Self::Timeout | Self::Closed | Self::BadReply | Self::Io => false,
        }
    }

    /// Whether the holder itself ended the attempt (closed list: `Closed`, `BadReply`).
    #[must_use]
    pub const fn is_reply(self) -> bool {
        match self {
            Self::Closed | Self::BadReply => true,
            Self::Absent | Self::Refused | Self::Peer | Self::Timeout | Self::Io => false,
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
    /// No `Activated` within the claim's [`Deadlines`]; this launch shows the alert and exits 1.
    NotResponding(NoAnswer),
}

/// Runs the claim (the module table).
pub fn claim<P: ClaimPorts>(
    ports: &mut P,
    what: ActivateTarget,
    deadlines: Deadlines,
) -> Claim<P::Lock> {
    let mut last = NoAnswer::Absent;
    let mut seen_held = false;
    // Set once an attempt reached the socket (a kind not `is_starting`).
    let mut reached = false;
    let mut end = deadlines.starting;
    loop {
        match ports.try_lock() {
            LockTry::Acquired(lock) => return Claim::Primary(lock),
            LockTry::Unavailable(problem) if !seen_held => return Claim::Unlocked(problem),
            LockTry::Unavailable(_) | LockTry::Held => seen_held = true,
        }
        let at = ports.elapsed();
        let left = end.saturating_sub(at);
        if left.is_zero() {
            return Claim::NotResponding(last);
        }
        let budget = if reached {
            left
        } else {
            left.min(deadlines.answer)
        };
        match ports.hand_over(what, budget) {
            Ok(()) => return Claim::HandedOver,
            Err(n) => {
                if !reached && !n.is_starting() {
                    reached = true;
                    end = end.min(at.saturating_add(deadlines.answer));
                }
                if !(n == NoAnswer::Timeout && last.is_reply()) {
                    last = n;
                }
            }
        }
        let left = end.saturating_sub(ports.elapsed());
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

    /// A hand-over's answer by the time its attempt starts.
    type Script = Box<dyn Fn(Duration) -> Result<(), NoAnswer>>;

    /// Scripted ports on a fake clock: each hand-over takes `cost` (at most its budget); pauses
    /// advance the clock. Answers come from `script` (by the time the attempt starts) when set,
    /// else from `answers`.
    struct Fake {
        locks: VecDeque<LockTry<u8>>,
        answers: VecDeque<Result<(), NoAnswer>>,
        script: Option<Script>,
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
                script: None,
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
            let at = self.now;
            self.now += self.cost.min(budget);
            match &self.script {
                Some(script) => script(at),
                None => self.answers.pop_front().unwrap_or(Err(NoAnswer::Timeout)),
            }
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
    /// 037's single deadline: both bounds 2 s.
    const SAME: Deadlines = Deadlines {
        answer: D,
        starting: D,
    };
    const SPLIT: Deadlines = DEADLINES;
    const ALL: [NoAnswer; 7] = [
        NoAnswer::Absent,
        NoAnswer::Refused,
        NoAnswer::Peer,
        NoAnswer::Timeout,
        NoAnswer::Closed,
        NoAnswer::BadReply,
        NoAnswer::Io,
    ];

    /// A fake whose hand-overs answer by `script(start of the attempt)`.
    fn scripted(
        cost: Duration,
        script: impl Fn(Duration) -> Result<(), NoAnswer> + 'static,
    ) -> Fake {
        let mut f = Fake::new(vec![], vec![], cost);
        f.script = Some(Box::new(script));
        f
    }

    #[test]
    fn deadline_is_two_seconds_and_retry_fifty_ms() {
        assert_eq!(HANDOVER_DEADLINE, Duration::from_secs(2));
        assert_eq!(STARTING_DEADLINE, Duration::from_secs(10));
        assert_eq!(
            DEADLINES,
            Deadlines {
                answer: Duration::from_secs(2),
                starting: Duration::from_secs(10)
            }
        );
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
        assert_eq!(claim(&mut f, ActivateTarget::Menu, SAME), Claim::Primary(7));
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
            assert_eq!(
                claim(&mut f, ActivateTarget::Menu, SAME),
                Claim::Unlocked(p)
            );
            assert_eq!(f.budgets, Vec::<Duration>::new());
        }
    }

    #[test]
    fn held_then_answer_hands_over_with_the_target() {
        for what in [ActivateTarget::Menu, ActivateTarget::Settings] {
            let mut f = Fake::new(vec![LockTry::Held], vec![Ok(())], MS);
            assert_eq!(claim(&mut f, what, SAME), Claim::HandedOver);
            assert_eq!(f.whats, [what]);
            assert_eq!(f.budgets, [D]);
        }
    }

    /// Plan fix F2 H5: the holder is still starting (no socket), then answers.
    #[test]
    fn holder_starting_then_bound_hands_over() {
        for deadlines in [SAME, SPLIT] {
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
            assert_eq!(
                claim(&mut f, ActivateTarget::Menu, deadlines),
                Claim::HandedOver
            );
            assert_eq!(f.pauses, [RETRY_INTERVAL; 3]);
        }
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
            claim(&mut f, ActivateTarget::Menu, SAME),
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
            claim(&mut f, ActivateTarget::Menu, SAME),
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
            claim(&mut f, ActivateTarget::Settings, SAME),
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
        for deadlines in [SAME, SPLIT] {
            let mut f = Fake::new(
                vec![LockTry::Held, LockTry::Acquired(3)],
                vec![Err(NoAnswer::Refused)],
                MS,
            );
            assert_eq!(
                claim(&mut f, ActivateTarget::Menu, deadlines),
                Claim::Primary(3)
            );
            assert_eq!(f.pauses, [RETRY_INTERVAL]);
        }
    }

    /// Task 037.01 AC5, the gate's race: the first Agent took the lock and binds its socket only
    /// 3764 ms later (measured); until then every attempt is `Absent`. The launch hands over
    /// instead of giving up at the 2 s answer deadline; a bind exactly at 2 s too.
    #[test]
    fn holder_starting_past_the_answer_deadline_hands_over() {
        for ready in [Duration::from_millis(3764), D] {
            let mut f = scripted(MS, move |at| {
                if at < ready {
                    Err(NoAnswer::Absent)
                } else {
                    Ok(())
                }
            });
            assert_eq!(
                claim(&mut f, ActivateTarget::Menu, SPLIT),
                Claim::HandedOver,
                "{ready:?}"
            );
            assert!(f.now >= ready, "{ready:?}: {:?}", f.now);
            assert!(f.budgets.iter().all(|b| *b <= D), "{ready:?}");
        }
    }

    /// §13 line 2: a socket that never appears → `NotResponding(Absent)` exactly at the starting
    /// deadline; no attempt of the starting phase gets more than the answer deadline.
    #[test]
    fn holder_never_bound_alerts_at_the_starting_deadline() {
        let mut f = scripted(Duration::from_millis(700), |_| Err(NoAnswer::Absent));
        assert_eq!(
            claim(&mut f, ActivateTarget::Menu, SPLIT),
            Claim::NotResponding(NoAnswer::Absent)
        );
        assert_eq!(f.now, STARTING_DEADLINE);
        assert!(f.budgets.iter().all(|b| *b <= D));
        assert!(f.budgets.len() > 10);
    }

    /// K1 over every kind: only `Absent` and `Refused` keep waiting past the answer deadline (the
    /// holder answers at 3 s); every reached kind alerts at exactly 2 s with its own kind.
    #[test]
    fn starting_kinds_wait_reached_kinds_do_not() {
        for n in ALL {
            let mut f = scripted(MS, move |at| {
                if at < Duration::from_secs(3) {
                    Err(n)
                } else {
                    Ok(())
                }
            });
            let got = claim(&mut f, ActivateTarget::Menu, SPLIT);
            if matches!(n, NoAnswer::Absent | NoAnswer::Refused) {
                assert_eq!(got, Claim::HandedOver, "{n:?}");
                assert!(n.is_starting(), "{n:?}");
            } else {
                assert_eq!(got, Claim::NotResponding(n), "{n:?}");
                assert_eq!(f.now, D, "{n:?}");
                assert!(!n.is_starting(), "{n:?}");
            }
        }
    }

    /// §13 line 3: a socket reached late (9.5 s) by a busy holder → the alert at the starting
    /// deadline (the cap), not 2 s after the first reached attempt.
    #[test]
    fn reached_socket_late_gets_the_answer_deadline_capped() {
        let mut f = scripted(MS, |at| {
            if at < Duration::from_millis(9500) {
                Err(NoAnswer::Absent)
            } else {
                Err(NoAnswer::BadReply)
            }
        });
        assert_eq!(
            claim(&mut f, ActivateTarget::Menu, SPLIT),
            Claim::NotResponding(NoAnswer::BadReply)
        );
        assert_eq!(f.now, STARTING_DEADLINE);
    }

    /// §8 edge 3 / D2, over every earlier kind: the first attempt ends `prior` after 1949 ms, the
    /// second gets the last 1 ms and the deadline cuts it (`Timeout`). `Closed` and `BadReply`
    /// stay the logged kind; any other earlier kind gives `Timeout`.
    #[test]
    fn timeout_never_replaces_a_reply_kind() {
        for prior in ALL {
            let mut f = scripted(Duration::from_millis(1949), move |at| {
                if at.is_zero() {
                    Err(prior)
                } else {
                    Err(NoAnswer::Timeout)
                }
            });
            let got = claim(&mut f, ActivateTarget::Menu, SAME);
            assert_eq!(f.budgets, [D, MS], "{prior:?}");
            let want = if matches!(prior, NoAnswer::Closed | NoAnswer::BadReply) {
                prior
            } else {
                NoAnswer::Timeout
            };
            assert_eq!(got, Claim::NotResponding(want), "{prior:?}");
            assert_eq!(
                prior.is_reply(),
                want == prior && prior != NoAnswer::Timeout,
                "{prior:?}"
            );
        }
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
            claim(&mut f, ActivateTarget::Menu, SAME),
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
            let got = claim(&mut f, ActivateTarget::Menu, SAME);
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
