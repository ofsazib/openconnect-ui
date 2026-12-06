use std::cell::RefCell;
use std::thread::ThreadId;

use super::*;

/// Records each `set` and the thread it ran on; answers `ok`.
struct FakeDock {
    calls: RefCell<Vec<(Policy, ThreadId)>>,
    ok: bool,
}

impl FakeDock {
    fn new() -> Self {
        Self {
            calls: RefCell::new(Vec::new()),
            ok: true,
        }
    }

    fn policies(&self) -> Vec<Policy> {
        self.calls.borrow().iter().map(|(p, _)| *p).collect()
    }
}

impl DockPresence for FakeDock {
    fn set(&self, policy: Policy) -> bool {
        self.calls
            .borrow_mut()
            .push((policy, std::thread::current().id()));
        self.ok
    }
}

const NONE: OpenWindows = OpenWindows(0);

fn set(windows: &[DockWindow]) -> OpenWindows {
    windows.iter().fold(NONE, |s, w| s.with(*w))
}

fn driver_at(open: OpenWindows, show: bool) -> DockDriver<FakeDock> {
    let mut d = DockDriver::new(FakeDock::new());
    d.sync(open, show);
    d.port().calls.borrow_mut().clear();
    d
}

use DockWindow::{CodeDialog, PasswordPrompt, Settings, Trust, Uninstall};
use Policy::{Accessory, Regular};

/// A state-table row: name, open set and Show in Dock before, then after, the pushes and the
/// reopen target after.
type Row = (
    &'static str,
    OpenWindows,
    bool,
    OpenWindows,
    bool,
    Vec<Policy>,
    ActivateTarget,
);

/// T1 (AC1, §13 state table): window count × event → the pushes.
#[test]
fn policy_table() {
    let s = set(&[Settings]);
    let sp = set(&[Settings, PasswordPrompt]);
    let rows: [Row; 9] = [
        (
            "open first",
            NONE,
            true,
            s,
            true,
            vec![Regular],
            ActivateTarget::Settings,
        ),
        (
            "open second (already Regular)",
            s,
            true,
            sp,
            true,
            vec![],
            ActivateTarget::Settings,
        ),
        (
            "close one of two",
            sp,
            true,
            s,
            true,
            vec![],
            ActivateTarget::Settings,
        ),
        (
            "close last",
            s,
            true,
            NONE,
            true,
            vec![Accessory],
            ActivateTarget::Menu,
        ),
        (
            "toggle off with one open",
            s,
            true,
            s,
            false,
            vec![Accessory],
            ActivateTarget::Menu,
        ),
        (
            "toggle on with one open",
            s,
            false,
            s,
            true,
            vec![Regular],
            ActivateTarget::Settings,
        ),
        (
            "toggle off with none open",
            NONE,
            true,
            NONE,
            false,
            vec![],
            ActivateTarget::Menu,
        ),
        (
            "toggle on with none open",
            NONE,
            false,
            NONE,
            true,
            vec![],
            ActivateTarget::Menu,
        ),
        (
            "reopen with two open",
            sp,
            true,
            sp,
            true,
            vec![],
            ActivateTarget::Settings,
        ),
    ];
    for (name, before, show_before, after, show_after, pushes, target) in rows {
        let mut d = driver_at(before, show_before);
        d.sync(after, show_after);
        assert_eq!(d.port().policies(), pushes, "{name}");
        assert_eq!(d.reopen_target(), target, "{name}");
    }
}

/// T2 (OS states: launch, killed with a window open): a new driver is at `Accessory`; with no
/// window it pushes nothing.
#[test]
fn starts_accessory() {
    let mut d = DockDriver::new(FakeDock::new());
    assert_eq!(d.applied(), Accessory);
    d.sync(NONE, true);
    assert_eq!(d.port().policies(), []);
    assert_eq!(d.reopen_target(), ActivateTarget::Menu);
}

/// T3 (AC3): with Show in Dock off, no set of open windows makes the app `Regular`.
#[test]
fn show_off_never_regular() {
    for bits in 0..32_u8 {
        let open = OpenWindows::of(std::array::from_fn(|i| bits & (1 << i) != 0));
        let mut d = DockDriver::new(FakeDock::new());
        d.sync(open, false);
        assert_eq!(d.port().policies(), [], "{bits:#b}");
        assert_eq!(d.applied(), Accessory);
    }
}

/// T4 (§13 concurrency): two windows closing before the next sync make one `Accessory`.
#[test]
fn two_close_in_one_iteration() {
    let mut d = DockDriver::new(FakeDock::new());
    d.sync(set(&[Settings, PasswordPrompt]), true);
    d.sync(NONE, true);
    assert_eq!(d.port().policies(), [Regular, Accessory]);
}

/// T5 (§8 rapid open/close): the pushes follow the open set at each sync, not the changes
/// between syncs.
#[test]
fn rapid_open_close_follows_final_count() {
    let mut d = DockDriver::new(FakeDock::new());
    d.sync(set(&[Settings]), true);
    // close → open between two syncs: the set is the same.
    d.sync(set(&[Settings]), true);
    assert_eq!(d.port().policies(), [Regular]);
    d.sync(NONE, true);
    // open → close between two syncs.
    d.sync(NONE, true);
    assert_eq!(d.port().policies(), [Regular, Accessory]);
}

/// T6 (§8 a prompt with Settings closed): each window alone makes `Regular`, then `Accessory`.
#[test]
fn each_window_counts() {
    for w in DockWindow::ALL {
        let mut d = DockDriver::new(FakeDock::new());
        d.sync(set(&[w]), true);
        d.sync(NONE, true);
        assert_eq!(d.port().policies(), [Regular, Accessory], "{w:?}");
    }
}

/// T7 (AC3): a reopen goes to Settings while `Regular`, to the popover while `Accessory`.
#[test]
fn reopen_target_follows_applied() {
    let mut d = DockDriver::new(FakeDock::new());
    assert_eq!(d.reopen_target(), ActivateTarget::Menu);
    d.sync(set(&[Trust]), true);
    assert_eq!(d.reopen_target(), ActivateTarget::Settings);
    d.sync(NONE, true);
    assert_eq!(d.reopen_target(), ActivateTarget::Menu);
}

/// T8 (§13 main thread): every push runs on the thread that owns the driver.
#[test]
fn fake_records_thread() {
    let me = std::thread::current().id();
    let mut d = DockDriver::new(FakeDock::new());
    d.sync(set(&[CodeDialog]), true);
    d.sync(NONE, true);
    d.sync(set(&[Uninstall]), true);
    let calls = d.port().calls.borrow();
    assert_eq!(calls.len(), 3);
    assert!(calls.iter().all(|(_, t)| *t == me));
}

/// T9: `OpenWindows::of` reads flag `i` as `DockWindow::ALL[i]`; the list is the five windows.
#[test]
fn open_windows_of() {
    for (i, w) in DockWindow::ALL.iter().enumerate() {
        let open = OpenWindows::of(std::array::from_fn(|j| j == i));
        for other in DockWindow::ALL {
            assert_eq!(open.contains(other), other == *w, "{w:?} {other:?}");
        }
    }
    assert!(OpenWindows::of([false; 5]).is_empty());
    for w in DockWindow::ALL {
        // A new variant fails to compile here until it is placed in `ALL`.
        let _: () = match w {
            Settings | PasswordPrompt | CodeDialog | Trust | Uninstall => (),
        };
    }
    assert_eq!(DockWindow::ALL.len(), 5);
}

/// T10 (§13 Dock menu labelled): the items and their titles.
#[test]
fn dock_menu_titles() {
    assert_eq!(DockMenuItem::ALL, [DockMenuItem::Open, DockMenuItem::Quit]);
    assert_eq!(DockMenuItem::Open.title(), "Open OpenConnect UI");
    assert_eq!(DockMenuItem::Quit.title(), "Quit OpenConnect UI");
}

/// T11 (G1): only the four system reasons skip the Quit path; no reason and any other code
/// (one defined here) take it.
#[test]
fn quit_kind_table() {
    assert_eq!(quit_kind(None), QuitKind::User);
    for code in [*b"quia", *b"shut", *b"rest", *b"rlgo"] {
        assert_eq!(
            quit_kind(Some(u32::from_be_bytes(code))),
            QuitKind::System,
            "{code:?}"
        );
    }
    for code in [*b"logo", *b"rrst", *b"rsdn", *b"zzzz", [0; 4]] {
        assert_eq!(
            quit_kind(Some(u32::from_be_bytes(code))),
            QuitKind::User,
            "{code:?}"
        );
    }
    assert_eq!(QUIT_ALL, 0x7175_6961);
    assert_eq!(REALLY_LOG_OUT, 0x726c_676f);
}

/// T41: a refused push is logged once and not retried until the desired policy changes.
#[test]
fn refused_set_logs_once_and_moves_on() {
    let logs = ocui_test_support::capture_logs();
    let mut d = DockDriver::new(FakeDock {
        calls: RefCell::new(Vec::new()),
        ok: false,
    });
    d.sync(set(&[Settings]), true);
    d.sync(set(&[Settings]), true);
    assert_eq!(d.port().policies(), [Regular]);
    let text = logs.text();
    assert_eq!(
        text.matches("event=\"dock_policy_failed\" policy=\"regular\"")
            .count(),
        1,
        "{text}"
    );
    d.sync(NONE, true);
    assert_eq!(d.port().policies(), [Regular, Accessory]);
}
