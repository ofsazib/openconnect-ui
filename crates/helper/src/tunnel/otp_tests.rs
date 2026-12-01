//! Task 018 T40–T49f, T93–T96: the code prompt through the Tunnel actor and the real
//! `fake-openconnect`.

use ocui_core::ipc::{OtpCode, OtpLabel};
use ocui_core::tunnel::OTP_WAIT;

use super::*;

const CODE: &str = "PLANTED-otp-018";
const PROMPT: &[u8] = b"Verification code: ";

fn otp_cmd(code: &str) -> TunnelCommand {
    TunnelCommand::ProvideOtp {
        code: OtpCode::parse(code.to_owned().into()).unwrap(),
    }
}

/// A Helper whose fake prints `prompts` (mode `prompt` plus `extra`), with this code wait.
fn start_otp(extra: &[&str], prompts: &[&[u8]], otp_wait: Duration) -> H {
    let mut modes = vec!["prompt"];
    modes.extend_from_slice(extra);
    let fake = FakeDir::new(&modes);
    fake.set_prompts(prompts);
    let mut cfg = config_for(&fake, FAST);
    cfg.otp_wait = otp_wait;
    let (tunnel, _actor) = spawn(cfg);
    H { fake, tunnel }
}

/// The next stream event (bounded by `FAKE_WAIT`).
async fn event(sub: &mut Subscription) -> StreamEvent {
    tokio::time::timeout(FAKE_WAIT, sub.events.recv())
        .await
        .expect("no event within FAKE_WAIT")
        .unwrap()
}

/// Events until (and with) the first `Exited` or `Idle` state.
async fn events_to_end(sub: &mut Subscription) -> Vec<StreamEvent> {
    let mut out = Vec::new();
    loop {
        let e = event(sub).await;
        let end = matches!(
            e,
            StreamEvent::State(TunnelState::Exited { .. } | TunnelState::Idle {})
        );
        out.push(e);
        if end {
            return out;
        }
    }
}

fn otp_requests(events: &[StreamEvent]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, StreamEvent::OtpRequested { .. }))
        .count()
}

fn exited_reason(events: &[StreamEvent]) -> Option<ExitReason> {
    events.iter().find_map(|e| match e {
        StreamEvent::State(TunnelState::Exited { reason, .. }) => Some(reason.clone()),
        _ => None,
    })
}

/// Waits for the code request of the running Profile; returns its label.
async fn requested(sub: &mut Subscription) -> String {
    loop {
        match event(sub).await {
            StreamEvent::OtpRequested { profile_id, label } => {
                assert_eq!(profile_id, id());
                assert_eq!(
                    event(sub).await,
                    StreamEvent::State(TunnelState::AwaitingOtp { profile_id: id() })
                );
                return label.as_str().to_owned();
            }
            StreamEvent::State(TunnelState::Connecting { .. }) => {}
            other @ (StreamEvent::State(_) | StreamEvent::KillSwitch(_)) => {
                panic!("before the code request: {other:?}")
            }
        }
    }
}

async fn wait_record(h: &H, pid: u32, name: &str) {
    let end = Instant::now() + FAKE_WAIT;
    while !h.fake.has(pid, name) {
        assert!(Instant::now() < end, "the fake never wrote {name}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn stdin_of(h: &H, pid: u32) -> String {
    String::from_utf8(h.fake.record(pid).stdin).unwrap()
}

/// T40, T42: one prompt → exactly one `OtpRequested` within 1 s of the print; `ProvideOtp`
/// writes exactly `code\n`, closes stdin; the run goes on to `Connected`.
#[tokio::test]
async fn one_prompt_one_event_then_code_written() {
    let h = start_otp(&["prompt-gate", "output"], &[PROMPT], OTP_WAIT);
    h.fake
        .set_output(b"", b"Configured as 10.0.0.5, with SSL connected\n");
    let mut sub = h.subscribe().await;
    let pid = h.running().await;
    let t0 = Instant::now();
    h.fake.prompt_go(0);
    assert_eq!(requested(&mut sub).await, "Verification code: ");
    assert!(t0.elapsed() < Duration::from_secs(1), "{:?}", t0.elapsed());
    assert_eq!(stdin_of(&h, pid), format!("{PW}\n"));
    assert_eq!(
        h.call(otp_cmd(CODE)).await,
        Reply::Connecting { profile_id: id() }
    );
    wait_record(&h, pid, "answered-1").await;
    wait_record(&h, pid, "stdin-eof").await;
    assert_eq!(stdin_of(&h, pid), format!("{PW}\n{CODE}\n"));
    assert_eq!(
        event(&mut sub).await,
        StreamEvent::State(TunnelState::Connecting { profile_id: id() })
    );
    match event(&mut sub).await {
        StreamEvent::State(TunnelState::Connected { .. }) => {}
        other => panic!("not connected: {other:?}"),
    }
    h.disconnect().await;
    let rest = events_to_end(&mut sub).await;
    assert_eq!(otp_requests(&rest), 0);
    h.finish().await;
}

/// T41: a run that prints no prompt (a banner line ends in `:` with its newline) asks nothing.
#[tokio::test]
async fn no_prompt_no_event() {
    let fake = FakeDir::new(&["output"]);
    fake.set_output(
        b"",
        b"Please wait:\nConfigured as 10.0.0.5, with SSL connected\n",
    );
    let (tunnel, _actor) = spawn(config_for(&fake, FAST));
    let h = H { fake, tunnel };
    let mut sub = h.subscribe().await;
    h.running().await;
    let mut seen = Vec::new();
    loop {
        let e = event(&mut sub).await;
        let done = matches!(e, StreamEvent::State(TunnelState::Connected { .. }));
        seen.push(e);
        if done {
            break;
        }
    }
    assert_eq!(otp_requests(&seen), 0, "{seen:?}");
    h.finish().await;
}

/// T43: a password run's stdin stays open until teardown; a cookie run's closes after the
/// cookie.
#[tokio::test]
async fn password_stdin_open_until_answer_or_teardown() {
    let h = start(&["ignore-int"], FAST);
    let pid = h.running().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!h.fake.has(pid, "stdin-eof"), "closed before teardown");
    let disconnecting = h.tunnel.clone();
    let d = tokio::spawn(async move { disconnecting.call(TunnelCommand::Disconnect).await });
    wait_record(&h, pid, "stdin-eof").await;
    d.await.unwrap();
    let pid2 = {
        let seen = h.fake.spawned();
        assert_eq!(
            h.call(cookie_cmd(COOKIE)).await,
            Reply::Connecting { profile_id: id() }
        );
        h.wait_new("ready", &seen).await
    };
    wait_record(&h, pid2, "stdin-eof").await;
    assert_eq!(stdin_of(&h, pid2), format!("{COOKIE}\n"));
    h.finish().await;
}

/// T44: `ProvideOtp` while no code is asked: `NotAwaitingOtp`, nothing written.
#[tokio::test]
async fn provide_otp_outside_awaiting() {
    let h = start(&[], FAST);
    let refused = Reply::Refused {
        error: TunnelError::NotAwaitingOtp,
    };
    assert_eq!(h.call(otp_cmd(CODE)).await, refused);
    let pid = h.running().await;
    assert_eq!(h.call(otp_cmd(CODE)).await, refused);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(stdin_of(&h, pid), format!("{PW}\n"));
    h.finish().await;
}

/// T45, T49d: no code within the wait → teardown and `Exited{OtpTimeout}`, one request in all;
/// a code sent after the teardown began is refused and not written.
#[tokio::test]
async fn otp_timeout_tears_down_and_late_code_refused() {
    let h = start_otp(&[], &[PROMPT], Duration::from_millis(300));
    let mut sub = h.subscribe().await;
    let pid = h.running().await;
    requested(&mut sub).await;
    assert_eq!(
        event(&mut sub).await,
        StreamEvent::State(TunnelState::Disconnecting {})
    );
    assert_eq!(
        h.call(otp_cmd(CODE)).await,
        Reply::Refused {
            error: TunnelError::NotAwaitingOtp
        }
    );
    let rest = events_to_end(&mut sub).await;
    assert_eq!(otp_requests(&rest), 0);
    assert_eq!(exited_reason(&rest), Some(ExitReason::OtpTimeout));
    assert_eq!(stdin_of(&h, pid), format!("{PW}\n"));
    h.finish().await;
}

/// T46: a second prompt, unanswered or after the answer, ends `UnexpectedPrompt`; nothing is
/// written for it.
#[tokio::test]
async fn second_prompt_unexpected() {
    // Unanswered.
    let h = start_otp(&[], &[PROMPT, b"Second code: "], OTP_WAIT);
    let mut sub = h.subscribe().await;
    let pid = h.running().await;
    requested(&mut sub).await;
    h.fake.prompt_go(1);
    let rest = events_to_end(&mut sub).await;
    assert_eq!(otp_requests(&rest), 0);
    assert_eq!(exited_reason(&rest), Some(ExitReason::UnexpectedPrompt));
    assert_eq!(stdin_of(&h, pid), format!("{PW}\n"));
    h.finish().await;
    // After the answer.
    let h = start_otp(&[], &[PROMPT, b"Second code: "], OTP_WAIT);
    let mut sub = h.subscribe().await;
    let pid = h.running().await;
    requested(&mut sub).await;
    assert_eq!(
        h.call(otp_cmd(CODE)).await,
        Reply::Connecting { profile_id: id() }
    );
    let rest = events_to_end(&mut sub).await;
    assert_eq!(otp_requests(&rest), 0);
    assert_eq!(exited_reason(&rest), Some(ExitReason::UnexpectedPrompt));
    assert_eq!(stdin_of(&h, pid), format!("{PW}\n{CODE}\n"));
    h.finish().await;
}

/// Runs a password connect whose fake prints `prompt`; returns the events to the end and the
/// fake's stdin.
async fn refused_prompt(prompt: &[u8]) -> (Vec<StreamEvent>, String) {
    let h = start_otp(&[], &[prompt], OTP_WAIT);
    let mut sub = h.subscribe().await;
    let pid = h.running().await;
    let events = events_to_end(&mut sub).await;
    let stdin = stdin_of(&h, pid);
    h.finish().await;
    (events, stdin)
}

/// T48, T94–T96 (F1): the certificate question (with or without the hint), a password
/// re-prompt after a gateway's own error text, and identity prompts are never asked.
#[tokio::test]
async fn non_code_prompts_never_asked() {
    let pin = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
    let question = "Enter 'yes' to accept, 'no' to abort; anything else to view: ";
    let with_hint = format!("{TRUST_HINT}\n    --servercert {pin}\n{question}");
    let rows: Vec<(Vec<u8>, ExitReason)> = vec![
        (
            with_hint.into_bytes(),
            ExitReason::CertUntrusted {
                pin: Fingerprint::try_from(pin).unwrap(),
            },
        ),
        (question.as_bytes().to_vec(), ExitReason::UnexpectedPrompt),
        (
            b"Invalid credentials (gateway text)\nPassword:".to_vec(),
            ExitReason::UnexpectedPrompt,
        ),
        (b"Username:".to_vec(), ExitReason::UnexpectedPrompt),
        (b"GROUP: [a|b]:".to_vec(), ExitReason::UnexpectedPrompt),
        // r1 F1: the field named past the label's 80 chars, and a line too long to read whole.
        (
            format!(
                "Enter the verification code {} or your Password:",
                "x".repeat(60)
            )
            .into_bytes(),
            ExitReason::UnexpectedPrompt,
        ),
        (
            format!("Verification code {}:", "a".repeat(10 * 1024)).into_bytes(),
            ExitReason::UnexpectedPrompt,
        ),
    ];
    for (prompt, want) in rows {
        let (events, stdin) = refused_prompt(&prompt).await;
        let shown = String::from_utf8_lossy(&prompt).into_owned();
        assert_eq!(otp_requests(&events), 0, "{shown}");
        assert_eq!(exited_reason(&events), Some(want), "{shown}");
        assert_eq!(stdin, format!("{PW}\n"), "{shown}");
    }
}

/// r2 F1 (actor level): a prompt line whose label filters to nothing (the review's hang
/// shapes) ends the run `UnexpectedPrompt` with no code request, and nothing is written after
/// the password.
#[tokio::test]
async fn empty_label_prompts_refused() {
    let cat = |parts: &[&[u8]]| parts.concat();
    let rows: Vec<Vec<u8>> = vec![
        cat(&[&[b'\t'; 1100], b"Password:"]),
        cat(&["\u{200B}".repeat(400).as_bytes(), b"Password:"]),
        cat(&[&[0xFF; 1100], b"code:"]),
        cat(&[b"\x1b[", &[b'0'; 1100], b"Password:"]),
        b"\x1b[1:".to_vec(),
    ];
    for prompt in rows {
        let (events, stdin) = refused_prompt(&prompt).await;
        let shown = format!("{:?}", &prompt[..prompt.len().min(20)]);
        assert_eq!(otp_requests(&events), 0, "{shown}");
        assert_eq!(
            exited_reason(&events),
            Some(ExitReason::UnexpectedPrompt),
            "{shown}"
        );
        assert_eq!(stdin, format!("{PW}\n"), "{shown}");
    }
}

/// T47: a prompt in a cookie run ends `UnexpectedPrompt`; the cookie run keeps `--non-inter`.
#[tokio::test]
async fn cookie_run_prompt_unexpected() {
    let h = start_otp(&[], &[PROMPT], OTP_WAIT);
    let mut sub = h.subscribe().await;
    let pid = h.running_cookie().await;
    let events = events_to_end(&mut sub).await;
    assert_eq!(otp_requests(&events), 0);
    assert_eq!(exited_reason(&events), Some(ExitReason::UnexpectedPrompt));
    assert!(
        h.fake
            .record(pid)
            .argv
            .contains(&OsString::from("--non-inter"))
    );
    h.finish().await;
}

/// T49 (§8b): a prompt printed and read before the password was written is refused.
#[tokio::test]
async fn prompt_before_password_refused() {
    let fake = FakeDir::new(&["prompt", "prompt-early"]);
    fake.set_prompts(&[PROMPT]);
    let records = fake.root().join("records");
    let mut cfg = config_for(&fake, FAST);
    cfg.before_stdin = Some(Arc::new(move |pid: u32| {
        let marker = records.join(pid.to_string()).join("prompted-1");
        let end = Instant::now() + FAKE_WAIT;
        while !marker.exists() {
            assert!(Instant::now() < end, "never prompted");
            std::thread::sleep(Duration::from_millis(10));
        }
        // Past the stall: the drain has read the line before the write.
        std::thread::sleep(Duration::from_millis(700));
    }));
    let (tunnel, _actor) = spawn(cfg);
    let h = H { fake, tunnel };
    let mut sub = h.subscribe().await;
    assert_eq!(h.connect().await, Reply::Connecting { profile_id: id() });
    let events = events_to_end(&mut sub).await;
    assert_eq!(otp_requests(&events), 0);
    assert_eq!(exited_reason(&events), Some(ExitReason::UnexpectedPrompt));
    h.finish().await;
}

/// T49b (§8b): hostile labels reach the event filtered and cut (a line over 1024 bytes is
/// refused instead: `non_code_prompts_never_asked`).
#[tokio::test]
async fn hostile_labels_filtered() {
    let mut long = b"Verification code ".to_vec();
    long.extend(std::iter::repeat_n(b'a', 1000));
    long.push(b':');
    let want_long = format!("Verification code {}", "a".repeat(62));
    let rows: Vec<(Vec<u8>, String)> = vec![
        (long, want_long),
        (
            b"\x1b[1mVerification code\x1b[0m: ".to_vec(),
            "Verification code: ".into(),
        ),
        (b"Co\0de:".to_vec(), "Code:".into()),
        ("\u{202E}Code:".as_bytes().to_vec(), "Code:".into()),
    ];
    for (prompt, want) in rows {
        let h = start_otp(&[], &[&prompt], OTP_WAIT);
        let mut sub = h.subscribe().await;
        h.running().await;
        let got = requested(&mut sub).await;
        assert_eq!(got, want);
        assert!(OtpLabel::from_line(got.as_bytes()).is_some());
        h.finish().await;
    }
}

/// T49c (§8 race, concurrency): two `ProvideOtp` released together from two tasks: exactly one
/// is written.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_overlapping_provide_otp() {
    let h = start_otp(&[], &[PROMPT], OTP_WAIT);
    let mut sub = h.subscribe().await;
    let pid = h.running().await;
    requested(&mut sub).await;
    let barrier = Arc::new(tokio::sync::Barrier::new(2));
    let mut tasks = Vec::new();
    for code in ["111111", "222222"] {
        let (t, b) = (h.tunnel.clone(), Arc::clone(&barrier));
        tasks.push(tokio::spawn(async move {
            b.wait().await;
            t.call(otp_cmd(code)).await.unwrap()
        }));
    }
    let mut replies = Vec::new();
    for t in tasks {
        replies.push(t.await.unwrap());
    }
    let ok = replies
        .iter()
        .filter(|r| **r == Reply::Connecting { profile_id: id() })
        .count();
    let refused = replies
        .iter()
        .filter(|r| {
            **r == Reply::Refused {
                error: TunnelError::NotAwaitingOtp,
            }
        })
        .count();
    assert_eq!((ok, refused), (1, 1), "{replies:?}");
    wait_record(&h, pid, "stdin-eof").await;
    let stdin = stdin_of(&h, pid);
    assert!(
        stdin == format!("{PW}\n111111\n") || stdin == format!("{PW}\n222222\n"),
        "{stdin}"
    );
    h.finish().await;
}

/// T49e (P14, P16): `Disconnect` while awaiting ends `Idle` with no later timeout; the child
/// ending on its own while awaiting ends `Exited` with its code.
#[tokio::test]
async fn awaiting_otp_exits() {
    let h = start_otp(&[], &[PROMPT], Duration::from_millis(300));
    let mut sub = h.subscribe().await;
    h.running().await;
    requested(&mut sub).await;
    h.disconnect().await;
    let rest = events_to_end(&mut sub).await;
    assert_eq!(rest.last(), Some(&StreamEvent::State(TunnelState::Idle {})));
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(matches!(sub.events.try_recv(), Err(TryRecvError::Empty)));
    h.finish().await;

    let h = start_otp(&["exit=3"], &[PROMPT], OTP_WAIT);
    let mut sub = h.subscribe().await;
    h.running().await;
    requested(&mut sub).await;
    h.fake.prompt_go(1);
    let rest = events_to_end(&mut sub).await;
    assert_eq!(
        exited_reason(&rest),
        Some(ExitReason::Exited {
            code_or_signal: ExitKind::Code(3)
        })
    );
    h.finish().await;
}

/// T49f (AC9, §8b Guard 3): the planted code and label are in no log line, no other frame and
/// no `Debug`.
#[tokio::test]
async fn planted_code_and_label_not_logged() {
    let logs = capture_logs();
    let h = start_otp(&[], &[b"PLANTED-label-018 code: "], OTP_WAIT);
    let mut sub = h.subscribe().await;
    let pid = h.running().await;
    let mut events = vec![StreamEvent::State(TunnelState::Idle {})];
    let label = requested(&mut sub).await;
    assert!(label.contains("PLANTED-label-018"));
    let cmd = otp_cmd(CODE);
    let debug = format!("{cmd:?} {cmd:#?}");
    assert!(!debug.contains(CODE), "{debug}");
    let mut replies = vec![h.call(cmd).await];
    replies.push(h.call(otp_cmd(CODE)).await);
    wait_record(&h, pid, "stdin-eof").await;
    h.disconnect().await;
    events.extend(events_to_end(&mut sub).await);
    let text = logs.text();
    assert!(text.contains("otp_requested"), "{text}");
    assert!(text.contains("otp_provided"), "{text}");
    assert!(!text.contains(CODE), "{text}");
    assert!(!text.contains("PLANTED-label"), "{text}");
    for reply in &replies {
        let frame = ocui_core::ipc::encode(reply).unwrap();
        assert!(!String::from_utf8_lossy(&frame).contains(CODE));
    }
    for e in &events {
        assert!(!format!("{e:?}").contains(CODE));
    }
    let others = String::from_utf8_lossy(&h.fake.all_recorded_except_stdin()).into_owned();
    assert!(!others.contains(CODE), "{others}");
    h.finish().await;
}

/// The coverage runtime's own variables, by exact name (closed list; the review's note on T93).
const COVERAGE_VARS: [&str; 2] = ["__LLVM_PROFILE_RT_INIT_ONCE", "LLVM_PROFILE_FILE"];

/// T93 (G1b): openconnect's environment is exactly `PATH`, `STDBUF1=L`, `LC_ALL=C` and (task
/// 031.02) the copy's `GNUTLS_SYSTEM_PRIORITY_FILE` with the Profile's `OCUI_*`; an
/// unexpected variable still fails (no prefix match).
#[tokio::test]
async fn openconnect_env_pins_c_locale() {
    let h = start(&[], FAST);
    let pid = h.running().await;
    let env: Vec<String> = h
        .fake
        .record(pid)
        .env
        .iter()
        .map(|e| e.to_string_lossy().into_owned())
        .filter(|e| {
            let name = e.split('=').next().unwrap_or("");
            !COVERAGE_VARS.contains(&name)
        })
        .collect();
    assert_eq!(
        env,
        [
            "GNUTLS_SYSTEM_PRIORITY_FILE=/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui/openconnect/etc/gnutls-config".to_owned(),
            "LC_ALL=C".to_owned(),
            "OCUI_DNS_MODE=server".to_owned(),
            "OCUI_ROUTING_MODE=server".to_owned(),
            format!("PATH={TUNNEL_PATH}"),
            "STDBUF1=L".to_owned(),
        ]
    );
    h.finish().await;
}

/// D16 (task 014 merged): `Suspend` while a code is asked closes stdin, ends the run with SIGHUP
/// as `Suspended`, and no code timeout follows.
#[tokio::test]
async fn suspend_while_awaiting_otp() {
    let h = start_otp(&["hup"], &[PROMPT], Duration::from_millis(300));
    let mut sub = h.subscribe().await;
    let pid = h.running().await;
    requested(&mut sub).await;
    assert_eq!(
        h.call(TunnelCommand::Suspend).await,
        Reply::Suspended {
            how: ocui_core::ipc::SuspendHow::Hangup
        }
    );
    wait_record(&h, pid, "stdin-eof").await;
    assert_eq!(stdin_of(&h, pid), format!("{PW}\n"));
    assert!(matches!(h.status().await, TunnelState::Suspended { .. }));
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(matches!(h.status().await, TunnelState::Suspended { .. }));
    let mut rest = Vec::new();
    while let Ok(e) = sub.events.try_recv() {
        rest.push(e);
    }
    assert_eq!(exited_reason(&rest), None, "{rest:?}");
    h.finish().await;
}
