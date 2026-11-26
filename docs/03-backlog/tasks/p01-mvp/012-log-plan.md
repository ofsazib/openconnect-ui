# 012 — development plan

Task: [Desktop] Password prompt when none is stored or authentication fails · branch
`task/012-password-prompt-when-none-is-stored-or-authentication-fails` · run: quick ·
security_sensitive · plan review: yes.

## Decisions for plan review

The task doc leaves these open, or they follow from the current code; _Built_ is what the build
does unless plan review rules otherwise.

| #   | Question | Built | Why | Rows |
| --- | --- | --- | --- | --- |
| D1  | Where the dialog's state lives | New OS-neutral module `ocui_core::password_prompt` (`#[cfg(unix)]`, like `settings_model`, whose `PasswordBuffer` and `password_text` it reuses): one value `PromptState` updated by messages, a pure `view()`, effects for the caller. Owned by the `Controller` next to `SettingsState` (§10). | app.md _One state model_, _Core without the OS_ | T01–T13 |
| D2  | "Remember prefilled: checked if the Profile has a stored password or had Remember on" — nothing in the Agent knows "stored" at open, and nothing persists "had Remember on" | (a) "had Remember on" = the Remember value of this Profile's last dialog `Connect` in this Agent run (in-memory `HashMap<ProfileId, bool>`); (b) "has a stored password" = a `has_password(id, username)` probe (attribute-only Keychain search, no secret loaded; 011 R4) run on the `settings-worker` thread when the dialog opens. The box starts at (a); a probe answer `Ok(true)` checks it unless the user toggled it since the open; `Ok(false)` / `Err(_)` change nothing; an answer for an older open (probe id) is ignored. Alternative if refused: no probe — trigger 1 → (a); trigger 2 after a menu connect → checked (the password came from the Keychain); trigger 3 → checked. | the only exact source for trigger 3 | T09, T44, T55 |
| D3  | Trigger 3 needs the Profile; `ReconnectView::GaveUp` has no Profile id, and §9b says 010's tests stay unchanged | The Profile is the current Tunnel state's `Exited { profile_id, reason: AuthFailed }`: both 010 paths into `GaveUp(AuthFailed)` (`start(AuthFailed)` at the drop, and `Attempting{p}` + `Exited{p, AuthFailed}`) are caused by that state, which the controller applies to `UiModel` before the driver's `UiMsg::Reconnect` arrives. Any other current state → no prompt, logged `password_prompt_skipped` (Known limit 4). 010's code and tests unchanged. | §9b | T22, T45 |
| D4  | Trigger 2: "a user-started connect ends `Exited { AuthFailed }`" — 009's pending click ends at the first fresh state, before the exit | `UiModel` keeps `attempt: Option<UserAttempt { profile, connecting_seen }>`, set by a menu `Connect` click only (plan fix F1: a dialog connect does not set it; `PromptState` alone owns the dialog's own `AuthFailed`). `Connecting{p}` sets `connecting_seen`; `Exited{p, AuthFailed}` with `connecting_seen` → `Effect::AskPassword(p, Cause::AuthFailed)` and clears it; an `Exited{p, _}` / `Idle` before `connecting_seen` is the start state re-sent and leaves it; every other end (closed table in _Architecture_) clears it without a prompt. | §2 trigger 2, Guard 3 style freshness | T21, T44 |
| D5  | Where the Keychain `set` runs, and its race with Settings' Keychain writes | On the existing `settings-worker` thread (011 R5), queued in order with Settings jobs, as a new worker message `StorePassword { id, username, password }`. Before `set` the worker checks its repo: the Profile is still listed **and** still has the username that was sent; otherwise nothing is stored (`Skipped`). A successful `set` takes `Password(id, u)` off 011's retry list (`written`). Result back as `UiMsg::PasswordSaved`. So a Settings Delete / Forget / username change queued before it is never undone by an orphan item. | §4c Threads; Siblings | T42, T49, T50, T57 |
| D6  | §8 names only `Locked`'s note; the store has other errors; "menu note" while the Tunnel is up (the status line shows the connection then) | New disabled menu item `MenuId::Note` (id `note`) right after the status line. Texts (closed table over `CredentialError`): `Locked` → `Password not saved: Keychain locked`; `AccessDenied` → `Password not saved: Keychain access denied`; `NotFound`, `InvalidInput`, `InvalidCookie`, `Other` → `Password not saved: Keychain error`. `Stored` / `Skipped` → no note. The note is cleared by the next Profile or `Disconnect` click, and by any Tunnel state other than `Connected` of its Profile. | §8 | T25, T50 |
| D7  | The window's close button while a connect is in flight (§4c disables the controls; the OS close button is not one of them) | `CloseRequested` passes in every open phase: the dialog closes, the password is dropped, nothing is stored; a connect already sent goes on (the menu shows it). In `Connecting`, `Cancel`, `Connect`, `SetRemember`, Return and Escape are refused. | Known limit 2 escape hatch | T07, T08, T34 |
| D8  | "Any other outcome → the password is dropped" — does the dialog stay open? | It closes (`Hidden`) for every outcome but `Connected` (closes after the store effect) and its own `AuthFailed` (reopens): `ConnectOutcome` `AlreadyConnected` / `Failed` / `Notice(_)`, `HelperDown`, `Exited{p, r ≠ AuthFailed}`, `Idle` (after `Connecting{p}`), `Connecting{q≠p}`, `Connected{q≠p}`, `Exited{q≠p}`, `Disconnecting`, the model refusing the start (D14). The menu shows the outcome. | §2 | T04 |
| D9  | A trigger while the dialog is open (§4c "reused, text updated") | `Editing` + `open(q, cause)` → the same dialog switches to `q` and `cause` (title, text), clears the field and the inline error, prefills Remember for `q` (D2, new probe id) and asks the tray to focus it. `Connecting(p)` + `open(p, AuthFailed)` → the reopen (§2). `Connecting(p)` + any other trigger → ignored, logged `password_prompt_busy` (unreachable in practice: the menu is frozen and the Reconnect policy is `Idle` after the dialog's `UserConnect`). | §4c OS states | T06, T46 |
| D10 | 009's `No saved password for <name>` text is replaced (§9b) | `Notice::NoSavedPassword` is removed; `connect_task` reports `NotFound` as the new `ConnectOutcome::NoPassword` (log kind stays `no_saved_password`); `UiModel::on_connect_outcome` returns `Vec<Effect>` and turns it into `Effect::AskPassword(p, Cause::NoPassword)`; the status line keeps its previous text. `Notice::text` loses its `name` parameter. | §9b | T20, T56 |
| D11 | §8 "B's connect is refused while A's dialog is open (menu items disabled)" | `UiModel::set_prompt_open(Option<ProfileId>)` (the controller syncs it after every message). While `Some`, every Profile item that would `Connect` or `Disconnect` and the `Disconnect` item are disabled (part of `frozen`); a `Cancel reconnect` item keeps its own rule; `Settings…`, `View logs`, `Quit` stay enabled. Clicks are checked against the view (009), so a disabled item does nothing. The dialog title names its Profile. | §8 | T23, T52 |
| D12 | Window shape | `prompt_window_attributes()`: title `Connect to <name>`, inner size 380×200 points, not resizable, `WindowLevel::AlwaysOnTop`. A title change on reuse goes through a new `EguiWindow::set_title`. One `Option<EguiWindow>` slot in `TrayApp` (by construction one dialog). | §2, §4c | T31 |
| D13 | Keys (plan fix F3) | At the start of each frame, before any widget runs, the view consumes Return and Escape (`InputState::consume_key`), so no focused widget sees them as its own activation. `Editing`: Return → exactly one `Connect`, whatever has focus (field, checkbox, `Connect`, `Cancel`, nothing); Escape → exactly one `Cancel`. Space keeps egui's activation of the focused widget (checkbox → toggle, `Connect` → `Connect`, `Cancel` → `Cancel`). `Connecting`: Return and Escape consumed, no message. An empty field + Return → inline `Required` (the button itself is disabled while empty). | §4c "Return = Connect" | T33 |
| D14 | How the dialog's `Connect` is sent | The state validates (`Password::parse`, 004) and emits `PromptEffect::Connect { profile_id, password }` carrying a copy (`Password::parse` of a fresh `SecretString` copy; both zeroize on drop) while `Connecting` keeps the other copy for the store. The controller asks `UiModel::begin_prompt_connect(p) -> Option<ClickId>` (allowed only in the menu's Connect conditions: link `Up` with `Idle`/`Exited`, no pending click, no Quit wait, Reconnect not `Attempting`, Profile known). `Some(click)` → driver `UserConnect`, `connect_task` with `PasswordSource::Typed(password)` (no Keychain read; frame encoded before the socket opens; keeper `UserConnect`, as 009); `None` → `PromptState::on_start_refused()` → `Hidden`. | §2 "009's path" | T02, T13, T24, T30, T41 |
| D15 | Inline error texts | 011's `settings_model::text::password_text` (closed table over `PasswordRule`): `Required`, `At most 1024 bytes`, `Must not contain a line break`, `Must not contain NUL`. | reuse 004 rule + 011 texts | T03, T36 |

## Architecture & Design

### Modules and types

**`crates/core/src/password_prompt/mod.rs`** (new, `#[cfg(unix)]`, `pub mod password_prompt` in
`lib.rs`), tests in `password_prompt/tests.rs`:

```rust
pub enum Cause { NoPassword, AuthFailed }                       // closed; Debug derived
pub struct ProbeId(u64);                                        // made only by PromptState
pub enum PromptMsg { Connect, Cancel, CloseRequested, SetRemember(bool) }   // Clone, Eq; no text
pub enum PromptEffect {                                         // Debug by hand, secrets redacted
    Show,                                    // open the window, or focus it
    Close,
    Probe { probe: ProbeId, profile_id: ProfileId, username: Username },
    Connect { profile_id: ProfileId, password: Password },
    Store { profile_id: ProfileId, username: Username, password: Password },
}
pub struct PromptState { open: Option<Open>, remembered: HashMap<ProfileId, bool>, next_probe: u64 }
struct Open { profile_id, name: ProfileName, username: Username, cause: Cause,
              buffer: PasswordBuffer, remember: bool, touched: bool, error: Option<PasswordRule>,
              probe: ProbeId, focus: u64, phase: Phase }
enum Phase { Editing, Connecting(InFlight) }
struct InFlight { password: Password, username: Username, remember: bool,
                  click: Option<ClickId>, connecting_seen: bool }
pub struct PromptView { title: String, failed: bool, body: String, error: Option<&'static str>,
                        field: bool, remember: bool, remember_enabled: bool, connect: bool,
                        cancel: bool, focus: u64 }      // Debug by hand: flags only
```

Phases `Hidden` (`open: None`) | `Editing` | `Connecting` (§10's `Failed` is `Editing` with
`cause: AuthFailed`). Transitions (closed; every pair not listed changes nothing, returns `[]`):

| phase | input | next | effects |
| --- | --- | --- | --- |
| `Hidden` | `open(profile, cause)` | `Editing(profile, cause)`, field empty, Remember = remembered(p) or false | `Show`, `Probe` |
| `Editing(p)` | `open(q, cause)` (any q, p == q too) | `Editing(q, cause)`, field + error cleared, Remember re-prefilled, `touched = false` | `Show`, `Probe` |
| `Connecting(p)` | `open(p, AuthFailed)` | `Editing(p, AuthFailed)`, field empty, Remember kept, password dropped | `Show` |
| `Connecting(p)` | `open(_, _)` otherwise | same (log `password_prompt_busy`) | — |
| `Editing` | `Connect`, `Password::parse` refuses | same, `error = Some(rule)`, buffer kept | — |
| `Editing(p)` | `Connect`, valid | `Connecting(p)`, buffer cleared, `remembered[p] = remember` | `Connect{p, copy}` |
| `Editing` | `Cancel` | `Hidden` (buffer zeroized) | `Close` |
| `Editing` / `Connecting` | `CloseRequested` | `Hidden` (buffer / password zeroized) | `Close` |
| `Editing` | `SetRemember(b)` | `remember = b`, `touched = true` | — |
| `Editing` | `on_state(Connecting{*} / Connected{*} / Disconnecting)` (plan fix F2: a Tunnel started by another route) | `Hidden` (buffer zeroized), log `password_prompt_closed{reason: tunnel_busy}` | `Close` |
| `Editing` | `on_state(Idle / Exited{*})`, `on_helper_down()` | same | — |
| `Hidden` | any `on_state`, `on_connect_outcome`, `on_helper_down` | same | — |
| `Connecting` | `Connect`, `Cancel`, `SetRemember` | same | — |
| `Editing` | `on_probe(id == probe, Ok(true))`, not `touched` | `remember = true` | — |
| any | `on_probe` otherwise | same | — |
| `Connecting{click: None}` | `on_click_started(c)` | `click = Some(c)` | — |
| `Connecting` | `on_start_refused()` | `Hidden` | `Close` |
| `Connecting{click: c}` | `on_connect_outcome(c, Sent)` | same | — |
| `Connecting{click: c}` | `on_connect_outcome(c, other)` | `Hidden` | `Close` |
| `Connecting(p)` | `on_state(Connecting{p})` | `connecting_seen = true` | — |
| `Connecting(p)` | `on_state(Connected{p})`, `remember` | `Hidden` | `Store{p, sent username, password}`, `Close` |
| `Connecting(p)` | `on_state(Connected{p})`, not `remember` | `Hidden` | `Close` |
| `Connecting(p)`, seen | `on_state(Exited{p, AuthFailed})` | `Editing(p, AuthFailed)` (as the `open` row) | `Show` |
| `Connecting(p)`, seen | `on_state(Exited{p, r ≠ AuthFailed})`, `on_state(Idle)` | `Hidden` | `Close` |
| `Connecting(p)` | `on_state(Connecting{q≠p} / Connected{q≠p} / Exited{q≠p} / Disconnecting)` | `Hidden` | `Close` |
| `Connecting(p)`, not seen | `on_state(Exited{p, _} / Idle)` | same (start state re-sent) | — |
| `Connecting` | `on_helper_down()` | `Hidden` | `Close` |
| `Editing(p)` / `Connecting(p)` | `on_profiles(list)`, p absent | `Hidden` | `Close` |
| `Editing(p)` | `on_profiles(list)`, p present | name / username updated (shown text) | — |
| `Connecting(p)` | `on_profiles(list)`, p present | name updated; the sent username kept for `Store` | — |
| any open | `on_quit()` | `Hidden` | — |

`Store` is built in exactly one arm (`Connecting` + `Connected{p}` + `remember`), and the only
`Password` the state holds lives in `InFlight`, moved out there or dropped with the phase:
storage is gated by construction (Guard G1).

`PromptState::edit() -> Option<Secret<'_>>` (011's `settings_model::Secret`): `Edit(&mut
PasswordBuffer)` only in `Editing`; `Show` in `Connecting`; `None` when hidden. No other method
returns the buffer mutably (Guard G4).

View texts (closed): title `Connect to <name>`; `failed` → line `Authentication failed — try
again`; body `Password for <username>` (`Editing`) / `Connecting…` (`Connecting`); error =
`password_text(rule)`; `connect` = `Editing` and buffer non-empty; `field`, `remember_enabled`,
`cancel` = `Editing`. `focus` increments on each open / reopen (the renderer focuses the field
once per value).

`Debug` of `PromptState`, `Open`, `InFlight`, `PromptView`, `PromptEffect`: by hand; ids, phase,
cause, flags, error rule only — no name, username, typed text or password (`Password` and
`PasswordBuffer` already redact).

**`crates/core/src/ui_model/`** (009/010 model):

- `ConnectOutcome::NoPassword` (new); `Notice::NoSavedPassword` removed; `Notice::text(self) ->
  &'static str` (D10).
- `Effect::AskPassword(ProfileId, Cause)` (new).
- `on_connect_outcome(click, outcome) -> Vec<Effect>`: the pending row as today; `NoPassword` →
  no pending, attempt cleared, `[AskPassword(p, NoPassword)]`.
- `attempt: Option<UserAttempt>` (D4). Cleared by (closed list): `Connected{*}`; `Connecting{q≠p}`;
  `Exited{p, _}` / `Idle` after `connecting_seen`; `Exited{q≠p}`; `Disconnecting`; a `Disconnect`
  click; its click's outcome `AlreadyConnected` / `Failed` / `Notice(_)` / `NoPassword`. Only
  `Exited{p, AuthFailed}` after `connecting_seen` returns `AskPassword(p, AuthFailed)`.
- `on_reconnect(view) -> Vec<Effect>`: when `view` is `Some(GaveUp{reason: AuthFailed, ..})` and
  differs from the previous view, and the current state is `Exited{p, AuthFailed}` →
  `[AskPassword(p, AuthFailed)]` (D3). Every other reason (`TooManyFailures`, `BudgetExceeded`,
  `CertUntrusted`, `CertMismatch`, `NoPassword`, `KeychainLocked`, `KeychainDenied`) → `[]`.
- `set_prompt_open(Option<ProfileId>)` (D11); `begin_prompt_connect(p, now) -> Option<ClickId>`
  (D14; records `Pending::Connect(p)` only — not the `attempt` (F1); clears notice / last error / note).
- `note: Option<(ProfileId, SaveNote)>`, `on_password_saved(p, SaveOutcome)` (D6); `MenuId::Note`
  (`note`) shown disabled after the status line while set.

**`crates/agent/src/runtime/connect.rs`**: `pub enum PasswordSource { Keychain(Arc<dyn
CredentialStore>), Typed(Password) }` (Debug redacted); `connect_task(socket, profile, source,
keeper, result)`; `Typed` skips `get`. `NotFound` → `ConnectOutcome::NoPassword`.

**`crates/agent/src/runtime/settings_worker.rs`**: the channel carries `WorkerMsg { Job(Job),
StorePassword { id, username, password }, Probe { probe, id, username } }` (private);
`SettingsWorker::send(Job)` unchanged; new `store_password(..) -> bool`, `probe(..) -> bool`.
`WorkerCore::store_password(repo, creds, id, &username, password) -> SaveOutcome` (D5): Profile
listed with that username → `set` (`Ok` → `Stored` + `written`; `Err(e)` → `Failed(e)`); else
`Skipped` (no Keychain call). `Probe` → `has_password` → `UiMsg::PromptProbe`.

**`crates/agent/src/runtime/mod.rs`** `UiMsg` (new variants): `Prompt(PromptMsg)`,
`PromptProbe { probe: ProbeId, result: Result<bool, CredentialError> }`, `PasswordSaved {
profile_id: ProfileId, outcome: SaveOutcome }` where `SaveOutcome { Stored, Skipped,
Failed(CredentialError) }` (core `password_prompt`; `Eq`, no secret).

**`crates/agent/src/ui/controller.rs`**: owns `prompt: PromptState`, `prompt_wish: WindowWish`.
`handle`: `State` → driver, then `prompt.on_state`, then `model.on_state`; `HelperDown` →
`prompt.on_helper_down`; `ConnectOutcome` → model then prompt; `Reconnect` → model effects;
`Prompt(msg)` → `prompt.update`; `PromptProbe` → `prompt.on_probe`; `PasswordSaved` →
`model.on_password_saved` + log; `SettingsDone` → also `prompt.on_profiles(list)`. Effects:
`AskPassword(p, c)` → `prompt.open(profile of p, c)` (unknown p → log `password_prompt_skipped`);
`PromptEffect::Show/Close` → `prompt_wish`; `Probe` / `Store` → worker; `Connect` → D14. After
every message `model.set_prompt_open(prompt.profile())`. `Exit` → `prompt.on_quit()` +
`prompt_wish = Close`. `shutdown` drops the prompt before the worker is joined. New accessors
`prompt_view()`, `prompt_edit()`, `take_prompt_wish()`.

**`crates/agent/src/ui/prompt_view.rs`** (new): `draw(ui, &PromptView, Option<Secret>) ->
Vec<PromptMsg>`; masked field through 011's `SecretText` (moved to `ui/secret_text.rs`, shared),
AccessKit label `Password`, `Remember password` checkbox, `Connect` (default) / `Cancel`
buttons; Return / Escape (D13); undo history cleared each frame (as 011); field focused once per
`view.focus` (egui temp data). `TITLE_PREFIX`, `SIZE = [380, 200]`.

**`crates/agent/src/ui/tray.rs`**: `prompt_window: Option<EguiWindow>` (one slot), routed by
window id like the Settings window (events, AccessKit, redraw, repaint deadline);
`CloseRequested` → `UiMsg::Prompt(CloseRequested)`; title synced from the view.
`prompt_window_attributes(title)` (D12).

**`crates/agent/src/platform/egui_window.rs`**: `set_title(&str)`; device label `egui window`.

### Threads

| work | thread |
| --- | --- |
| `PromptState`, `UiModel`, rendering, frame encoding of the dialog's `Connect` (pure CPU) | main (event loop) |
| `has_password` probe, Keychain `set` after `Connected` | `settings-worker` (011) |
| `Connect` socket I/O | tokio runtime (`connect_task`, 009) |
| Reconnect policy | tokio runtime (010, unchanged) |

### IPC messages

No Helper protocol change: the dialog sends 009's `Connect { profile, secret: Password }`.
In-process messages to the main thread: the three new `UiMsg` variants above.

## Guards

| guard | mechanism | invariant | threat line | allow-list (passes) | default branch / test |
| --- | --- | --- | --- | --- | --- |
| G1 store gate | by construction: `PromptEffect::Store` built in one match arm; the `Password` exists only in `InFlight` | the typed password reaches `set` only after `Connected` of the Profile it was sent for, with Remember checked | protects: storing an unconfirmed password; not: a gateway that accepts a wrong password | (`Connecting(p)`, `remember`, `on_state(Connected{p})`) | every other (phase, input) → no `Store`: exhaustive `match` on `TunnelState` and `ConnectOutcome` (a new variant fails to compile); T04 loops every variant × Remember; T04b (F4) drives a test-defined `Step` type through `PromptState`, `Connected` of each Profile included in every phase, and asserts each `Store` comes only from `Connecting` of that Profile with Remember on |
| G2 worker store check | parsed state: the worker's repo list | `set` only while the Profile is listed with the sent username | protects: orphan items after a Settings Delete / username change queued first; not: a change made after the `set` ran | (listed id, same username) | anything else → `Skipped`, zero Keychain calls (T57, with a test-defined `ProfileRepo`) |
| G3 password rule | by construction: 004's `Password::parse` is the only way to a `Password`, so to `Connect` | no frame for an invalid password | protects: CR/LF/NUL injection on openconnect's stdin, oversize; not: a wrong password | non-empty, ≤ 1024 bytes, no CR/LF/NUL | refused → inline error, no effect (T03, T41, T54) |
| G4 field hand-over | by construction: `edit()` returns `Secret::Edit` only in `Editing` | the field changes only while editable | protects: an AccessKit `SetValue` editing the in-flight dialog | `Editing` | `Connecting` → `Show` (immutable); test T34 sends `SetValue` |
| G5 message filter | exhaustive `match` on `(Phase, PromptMsg)`, no wildcard | a message acts only in its phase | protects: double `Connect`, Remember changed mid-flight | the _Transitions_ table rows | unlisted pair → `[]`, state unchanged (T08 loops every pair) |
| G6 menu freeze | view rule (009's click-vs-view check) | no menu `Connect` / `Disconnect` while the dialog is open | protects: B connected while A's dialog holds a password | `Settings…`, `View logs`, `Quit`, a `Cancel reconnect` item | every Profile and `Disconnect` item disabled (T23 loops every item) |
| G7 trigger list | exhaustive `match` on `GiveUpReason`, `ExitReason`, `ConnectOutcome` | the dialog opens only for §2's three triggers | protects: a prompt from another event phishing for the password; not: 007 Known limit 2 | `NoPassword` outcome of a menu click; `Exited{p, AuthFailed}` after a user connect's `Connecting{p}`; `GaveUp(AuthFailed)` with state `Exited{p, AuthFailed}` | every other reason / state / outcome → no `AskPassword` (T20–T22 loop every variant) |

## Test Table

`status`: `planned` until the build runs them. `prompt` = `crates/core/src/password_prompt/tests.rs`;
`ui_model` = `crates/core/src/ui_model/prompt_tests.rs`; `view` = kittest tests in
`crates/agent/src/ui/prompt_view.rs`; `flow` = `crates/agent/tests/password_prompt_flow.rs`
(controller + real `settings-worker` + `TempRepo` + `Recording` store + fake Helper, driven on the
test thread; reconnect via the real driver). Planted password `PLANTED-pw-012`.

| source | test | red / green assertions | status |
| --- | --- | --- | --- |
| AC1, §13 line 1 (trigger 1) | T20 `ui_model::no_password_outcome_asks` | click P1 → `on_connect_outcome(click, NoPassword)` = `[AskPassword(P1, NoPassword)]`, `pending() == None`, status `Disconnected` (not `No saved password…`) | pass @acfac73 |
| AC1, §13 line 1 (trigger 2) | T21 `ui_model::auth_failed_after_user_connect_asks` | menu click → `Sent` → `Connecting{P1}` → `Exited{P1, AuthFailed}` = `[AskPassword(P1, AuthFailed)]`; table of non-triggers, each `[]`: `Exited{P1, Exited{code:1}}`, `CertMismatch`, `CertUntrusted`, `CookieRejected`; `Exited{P1, AuthFailed}` before `Connecting{P1}` (stale); after `Connected{P1}`; after `Connecting{P2}`; after a Disconnect click | pass @acfac73 |
| AC1, AC5, §13 lines 1, 5 (trigger 3) | T22 `ui_model::auth_give_up_asks_once` | state `Exited{P1, AuthFailed}` + `on_reconnect(GaveUp{AuthFailed, 0})` = `[AskPassword(P1, AuthFailed)]`; the same view again = `[]`; `None` then `GaveUp{AuthFailed, 2}` = one more; every other `GiveUpReason` (7) = `[]`; `GaveUp{AuthFailed}` with state `Idle` / `Connected{P1}` = `[]` | pass @acfac73 |
| AC1 (texts) | T01 `prompt::open_texts_per_cause` | `open(Work/alice, NoPassword)` → title `Connect to Work`, body `Password for alice`, `failed == false`, effects `[Show, Probe]`; `AuthFailed` → `failed`, line `Authentication failed — try again`; `connect == false` (empty) | pass @acfac73 |
| AC2, §13 line 2 | T02 `prompt::valid_connect_emits_one` | type PW, `Connect` → exactly `[Connect{P1, pw == PW}]`; phase `Connecting`, body `Connecting…`, `field/remember_enabled/connect/cancel == false`; a second `Connect` → `[]` | pass @acfac73 |
| AC2, §8, §8b, §13 line 2 | T03 `prompt::invalid_password_inline_error` | rows `""`→`Required`, `a\nb`, `a\rb`→`Must not contain a line break`, `a\0b`→`Must not contain NUL`, 1025×`a`→`At most 1024 bytes`: each `[]`, phase `Editing`, buffer unchanged; 1024×`a` → `Connect` with 1024 bytes | pass @acfac73 |
| AC3, §8b, §13 line 3 (state matrix) | T04 `prompt::store_only_for_remember_and_connected` | Remember {on, off} × inputs {`Connected{P1}`, `Exited{P1, r}` for all 5 `ExitReason`s (seen), `Idle` (seen), `Disconnecting`, `Connecting/Connected/Exited{P2}`, outcomes `AlreadyConnected`/`Failed`/`Notice(each)`/`NoPassword`, `on_helper_down`, `CloseRequested`, `on_quit`, `on_profiles` without P1, `on_start_refused`}: `Store` present only for (on, `Connected{P1}` from `Connecting(P1)`), with `password == PW` and the sent username; (off, `Connected`) → `[Close]`. Added rows (F4): `Editing(P1)` reopened after `AuthFailed`, Remember on, + `Connected{P1}` → `[Close]`, no `Store` (F2 close row); `Editing(P2)` after a D9 switch from P1, + `Connected{P1}` → `[Close]`, no `Store`; `Hidden` + `Connected{P1}` → `[]` | pass @acfac73 |
| G1 default branch (F4) | T04b `prompt::store_only_from_connecting_with_remember` | proptest over a test-defined `enum Step` covering every input (`open(P1/P2, cause)`, every `PromptMsg`, typed text, `on_click_started`, `on_start_refused`, every `ConnectOutcome`, `on_helper_down`, `on_profiles`, `on_quit`, `on_probe`, and `on_state` of every `TunnelState` variant for P1 and P2 — `Connected{P1}` and `Connected{P2}` included, in every phase): each `Store` appears only on a step whose pre-state is `Connecting(P1 or P2)` with `remember == true` and whose input is `Connected` of that same Profile, and carries the password and username sent by that phase's `Connect` effect; no other step yields `Store` | pass @acfac73 |
| AC4, §13 line 4 | T05 `prompt::auth_failed_reopens_empty` | `Connecting{P1}` seen + `Exited{P1, AuthFailed}` → `Editing`, `failed`, buffer empty, Remember kept, `[Show]`, no `Store`; before seen → unchanged | pass @acfac73 |
| AC7, §4c, §13 line 5 | T06 `prompt::trigger_while_open_reuses` | `Editing(P1)` + `open(P2, AuthFailed)` → title `Connect to Home`, buffer empty, error cleared, `[Show, Probe(new id)]`; `Connecting(P1)` + `open(P2, NoPassword)` → `[]`, unchanged; `Connecting(P1)` + `open(P1, AuthFailed)` → `Editing` failed | pass @acfac73 |
| AC6, §13 line 6 | T07 `prompt::cancel_drops` | `Editing` + typed PW + `Cancel` → `[Close]`, hidden, no `Connect`/`Store`; `Connecting` + `Cancel` → `[]`; `Connecting` + `CloseRequested` → `[Close]`, no `Store` on a later `Connected{P1}` | pass @acfac73 |
| G5 | T08 `prompt::message_filter_table` | every (phase ∈ {Hidden, Editing, Connecting}) × (msg ∈ every `PromptMsg`) pair: effects and state equal the table; unlisted pairs `[]` | pass @acfac73 |
| D2 | T09 `prompt::remember_prefill` | open → `remember == false`; `on_probe(id, Ok(true))` → true; `Ok(false)`, `Err(Locked)` → false; user `SetRemember(false)` then `Ok(true)` → stays false; an old probe id → ignored; after a `Connect` with Remember on and a reopen → starts true | pass @acfac73 |
| §8 (deleted Profile) | T10 `prompt::profiles_update` | `Editing(P1)` + list without P1 → `[Close]`, hidden; renamed → title updated; `Connecting(P1)` + username changed → `Store` on `Connected` carries the sent username | pass @acfac73 |
| AC8, §8b, §13 line 7 | T11 `prompt::debug_redacted` | `{:?}`/`{:#?}` of state (Editing with PW typed; Connecting), `PromptView`, each `PromptEffect`, `UiMsg::Prompt*` contain neither PW nor `Work` nor `alice` | pass @acfac73 |
| G4 | T12 `prompt::edit_access_follows_phase` | `edit()`: `Edit` in Editing; `Show` in Connecting; `None` hidden | pass @acfac73 |
| D14 | T13 `prompt::start_refused_closes` | `Connecting` + `on_start_refused()` → `[Close]`, hidden, no `Store` later | pass @acfac73 |
| D11, §8, G6 | T23 `ui_model::prompt_open_freezes_profiles` | `set_prompt_open(Some(P1))` with state `Idle` → P1 and P2 items disabled, `Settings…`/`View logs`/`Quit` enabled; click P2 → `[]`; with an unknown-active `Disconnect` item → disabled; `None` → enabled again | pass @acfac73 |
| D14, F1 | T24 `ui_model::begin_prompt_connect_rules` | `Some(click)` for `Idle`, `Exited`; `None` for `Starting`, `Down`, `Connecting`, `Connected`, `Disconnecting`, a pending click, a Quit wait, reconnect `Attempting`, an unknown Profile; `Some` records `Pending::Connect(P1)`; then `Connecting{P1}` → `Exited{P1, AuthFailed}` returns `[]` (no `AskPassword`: the dialog connect sets no `attempt`) | pass @acfac73 |
| §8 (Keychain locked), D6 | T25 `ui_model::save_note_texts` | `Connected{P1}` + `on_password_saved(P1, Failed(Locked))` → item `note` = `Password not saved: Keychain locked` (disabled), status still `Work · …`; `AccessDenied` → `… Keychain access denied`; `Other(-1)`, `NotFound`, `InvalidInput` → `… Keychain error`; `Stored`/`Skipped` → no item; cleared by `Idle`, by a click | pass @acfac73 |
| D6 | T26 `action::note_id_round_trip` | `MenuId::parse("note") == Some(Note)`; `Note.to_string() == "note"` | pass @acfac73 |
| §9b (009 row) | T27 `ui_model::tests::notice_texts` (changed) | the `NoSavedPassword` rows removed; other notice texts unchanged | pass @acfac73 |
| D14, AC2 | T30 `connect::typed_source_skips_keychain` (unit) + flow T41 | `PasswordSource::Typed` → no `get` in the `Recording` log; `PasswordSource` `Debug` = `Typed([REDACTED])` | pass @acfac73 |
| D12 | T31 `tray::prompt_window_attributes_match_the_task` | title `Connect to Work`, size 380×200, `resizable == false`, `window_level == AlwaysOnTop` | pass @acfac73 |
| §4c a11y, §13 line 9 | T32 `view::labels_and_focus` | AccessKit nodes: `Password` (role `PasswordInput`), `Remember password` (`CheckBox`), `Connect`, `Cancel` (`Button`); the focused node after the first frame is `Password` | pass @acfac73 |
| §4c keys, F3 | T33 `view::keys_per_focus` | empty → `Connect` disabled; typed → enabled. Return with focus on {field, checkbox, `Connect`, `Cancel`, nothing} → exactly `[Connect]` each, Remember unchanged; Escape with each focus → exactly `[Cancel]`; Space on checkbox → `[SetRemember(!r)]` only; Space on `Cancel` → `[Cancel]`; Space on `Connect` → `[Connect]`; click + Return in one frame → one `Connect` | pass @acfac73 |
| §4c in flight, G4 | T34 `view::connecting_disables_controls` | `Connecting`: body `Connecting…`; field, checkbox, both buttons disabled; Return/Escape → `[]`; AccessKit `SetValue` on `Password` → buffer unchanged | pass @acfac73 |
| AC8 | T35 `view::password_masked_undo_cleared` | after typing PW: no AccessKit label/value/description holds PW; undo history empty | pass @acfac73 |
| §2 texts | T36 `view::fixed_texts_have_glyphs` | each fixed text (failure line, `Connecting…`, 4 inline errors, button labels, a note text) renders (kittest panics on a missing glyph) | pass @acfac73 |
| AC1, §9b, §13 line 1 | T40 `flow::no_saved_password_opens_dialog` | no item → click P1 → `prompt_view()` title `Connect to Work`, `take_prompt_wish() == Show`, zero `Connect` frames, status not `No saved password for Work` | pass @acfac73 |
| AC2, §13 line 2 | T41 `flow::dialog_connect_sends_one_frame` | type PW, `Connect` → exactly 1 `Connect` frame, `Secret::Password == PW`, profile P1; `a\nb` → 0 frames, inline error | pass @acfac73 |
| AC3, §13 line 3 | T42 `flow::store_after_connected_only` | (Remember on, publish `Connecting`, `Connected{P1}`) → `Recording` log has one `set(P1,alice)` and `inner.get == PW`; (off, `Connected`) → no `set`, an older stored password unchanged; (on, `Exited{P1, AuthFailed}`) → no `set`; (on, `Exited{P1, Exited{code}}`) → no `set`, dialog closed | pass @acfac73 |
| AC4, F1 | T43 `flow::auth_failed_reopens_then_second_connect` | dialog connect with Remember off while an item is stored → `Connecting{P1}` → `Exited{P1, AuthFailed}`: view `failed`, field empty, `remember == false` (as the user left it), exactly one more `password_prompt_opened` log line, one `Show` wish, no new `has_password` call in the `Recording` log; a second `Connect` sends frame 2. Closed mid-connect (`CloseRequested`) then `Exited{P1, AuthFailed}` → stays hidden | pass @acfac73 |
| AC1 (trigger 2 menu), D2 | T44 `flow::menu_connect_auth_failed_opens_with_remember` | stored wrong password → click → `Connecting` → `Exited{AuthFailed}` → dialog `failed`; after the probe answer `remember == true` | pass @acfac73 |
| AC5, §13 line 5 | T45 `flow::give_up_opens_once_per_give_up` | `Connected{P1}` → `Exited{P1, AuthFailed, was_connected: true}` → driver `GaveUp` → one open (one `password_prompt_opened` log line); Cancel; `Connected{P1}` then a second `Exited{AuthFailed}` → exactly one more | pass @acfac73 |
| AC7, §13 line 5 | T46 `flow::second_trigger_reuses_dialog` | dialog open (trigger 1 for P1) + trigger 3 for P2 → one prompt, title `Connect to Home`, wish `Show` (focus), never two windows (one slot) | pass @acfac73 |
| AC6, §13 line 6 | T47 `flow::cancel_sends_and_stores_nothing` | Cancel → 0 `Connect` frames, no `set` in the log, wish `Close` | pass @acfac73 |
| AC8, §8b, §13 line 7, F5 | T48 `flow::planted_password_only_in_connect_frame` | under `capture_logs()`: dialog connect with Remember, `Connected` → set; an AuthFailed reopen; a Cancel; a `Locked` save; a skipped trigger: logs contain none of PW, the username `alice`, the Profile name `Work`, the server `vpn.example.com`; each new event line carries exactly the fields of the F5 table; every non-`Connect` frame's raw bytes contain no PW; `{:?}` of every `UiMsg` handled contains no PW | pass @acfac73 |
| §13 line 8 (UI thread) | T49 `flow::keychain_calls_run_on_the_worker` | `Recording` (extended) records the thread name of `set` / `has_password`: `settings-worker`, never the test (controller) thread; plus the adapter's debug check (`off_main_thread`, 004) unchanged | pass @acfac73 |
| §8 Locked, concurrency | T50 `flow::locked_keychain_keeps_tunnel_and_notes` | `set` fails `Locked` → no `Disconnect` frame, state `Connected`, item `note` = `Password not saved: Keychain locked`; a stalled `set` (gate) while the controller handles `Tick`/state messages within 1 s (responsive), released afterwards | pass @acfac73 |
| §8 deleted Profile | T51 `flow::profile_deleted_closes_dialog` | dialog open for P1; Settings deletes P1 (real worker, `TempRepo`) → wish `Close`, `prompt_view() == None`, 0 `Connect` frames | pass @acfac73 |
| §8 A/B | T52 `flow::other_profile_refused_while_open` | dialog for P1 open → menu item P2 `(false, …)`; click P2 → 0 frames; title names Work | pass @acfac73 |
| §4c Quit, §8b | T53 `flow::quit_mid_connect_stores_nothing` | dialog `Connecting` → Quit (`Exit`) → shutdown; later `Connected{P1}` can't reach it; `Recording` log has no `set`; `prompt_view() == None` before exit | pass @acfac73 |
| §8 boundary | T54 `flow::password_1024_bytes_boundary` | 1024 bytes → 1 frame carrying exactly 1024 bytes; 1025 → 0 frames + `At most 1024 bytes` | pass @acfac73 |
| D2 race (concurrency) | T55 `flow::stale_probe_ignored` | `has_password` of P1 held at a gate (real worker thread waiting); trigger switches the dialog to P2; release → P1's `Ok(true)` arrives with the old id → P2's Remember stays false; P2's probe then applies | pass @acfac73 |
| §9b (009 T29) | T56 `menu_flow::no_saved_password_sends_nothing` (changed) | 0 frames; the status assertion changes from `No saved password for Work` to: status `Disconnected` and `prompt_view().is_some()` | pass @acfac73 |
| G2, D5 | T57 `settings_worker::store_password_checks_profile` | listed + same username → `set`, `Stored`, retry entry `Password(P1, alice)` removed; deleted → `Skipped`, no Keychain call; username changed → `Skipped`; test-defined repo answering an unknown list shape (empty) → `Skipped`; `set` error → `Failed(e)` | pass @acfac73 |
| §9b 010 | (none new) | 010's tests compile and pass unchanged (run with the changed files) | pass @acfac73 |
| §9b 011 | T58 settings_view tests (moved `SecretText`) | 011's kittest tests unchanged and passing | pass @acfac73 |
| general: secrets checklist | T11, T48 | as above | pass @acfac73 |
| general: OS events | N/A — the task handles no sleep/wake or network event; Quit covered by T53 | | N/A — no OS event in scope |
| general: Local IPC | N/A — no new Helper command or frame type; the dialog reuses 009's `Connect` (its malformed / oversize / version / peer tests stand) | | N/A — no new IPC message |
| general: Roles | N/A — single-user desktop app, no roles | | N/A — no roles |

## Threat & Probe Matrix

| # | probe | expected | test |
| --- | --- | --- | --- |
| P1 | Remember on + `AuthFailed` | no `set` | T04, T42 |
| P2 | Remember on + `Exited{code}` / `CertMismatch` / `Idle` / `HelperDown` / outcome `Failed` | no `set`, dialog closed | T04, T42 |
| P3 | Remember off + `Connected` | no `set`; existing item untouched | T04, T42 |
| P4 | stale `Exited{p, AuthFailed}` re-sent before `Connecting{p}` (resubscription) | no reopen, no trigger 2 | T05, T21 |
| P5 | `Connected{q}` of another Profile while A connects | A closed, no `set` | T04 |
| P6 | Return + click in one frame; two `Connect` messages | one frame | T02, T33 |
| P7 | `SetValue` on the field while `Connecting` | buffer unchanged | T34 |
| P8 | probe answer after a switch to another Profile (real overlap, gate) | ignored | T55 |
| P9 | Settings Delete / username change queued before the `set` | `Skipped`, no orphan item | T57, T51 |
| P10 | Quit or window close mid-connect | nothing stored | T53, T07 |
| P11 | B clicked while A's dialog is open | nothing sent | T52, T23 |
| P12 | `\n`, `\r`, `\0`, 1025 bytes, empty | inline error, no frame | T03, T41, T54 |
| P13 | planted password in logs / Debug / non-`Connect` frames | absent | T11, T48 |
| P14 | GaveUp for every non-auth reason; `CertMismatch` exit | no dialog | T21, T22 |
| P15 | stalled Keychain `set` | controller responsive | T50 |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| Settings Save (`KeychainPlan::Set` / `Move`) — writes the password item | yes (Keychain password) | serialized on the same worker; a later prompt `set` after a Save of the same username replaces it (the user's last confirmed password wins) | T57 |
| Settings Forget / Delete (`delete_all_for_profile`) | removes what the prompt writes | serialized; Delete → `Skipped`; Forget queued before the `set` → the prompt's later `set` stores (the user confirmed it after) | T57, Known limit 5 |
| Settings username change (Move) | the item's account | `Skipped` when the username differs | T57 |
| 011 retry list (`StaleItem::Password`) | deletes password items later | `written(id, u)` after a prompt `set` | T57 |
| `connect_task` `get` (009) | reads the item | unchanged; `Typed` path skips it | T30 |
| Reconnect driver `get` (010) | reads the item | unchanged; next attempt uses the stored one | — |
| Cookie keeper `UserConnect` (008) | Session cookie after a connect | dialog connect sends it like a menu connect | T41 (frame) |
| Settings window `PasswordStatus` (011) | shows "stored" | not refreshed after a prompt `set` while the window shows that Profile | Known limit 6 |
| Menu status notices (009) | status line | `NoSavedPassword` removed (D10) | T20, T27, T56 |
| Menu Profile click (009, `connect_task` `Request::Connect`) — sends `Connect` | starts a Tunnel | can't run while the dialog is open: G6 disables every Profile and `Disconnect` item | T23, T52 |
| Dialog `Connect` (012) — sends `Connect` | starts a Tunnel | only from `Editing`, through `begin_prompt_connect` (one click in flight) | T02, T24, T41 |
| Reconnect driver attempt (010, `reconnect.rs` `Request::Connect`) — sends `Connect` | starts a Tunnel | can it run while the dialog is open: in practice no — triggers 1/2 follow a user connect (driver `UserConnect` → `Idle`), trigger 3 leaves it in `GaveUp`; from `Idle`/`GaveUp` it starts only on `Exited{was_connected: true}`, which needs a Tunnel that came up. If it ever does, the `Editing` rows (F2) close the dialog on `Connecting{*}`/`Connected{*}`/`Disconnecting`, and `Connecting(p)` + another Profile's state closes it (D8) | T04 (F2 rows), T08 |
| Network-change / wake re-check (task 014, not merged) — will send `Connect` | starts a Tunnel | not in the code yet; when it lands, its `Connecting`/`Connected` states hit the same `Editing` close rows | T04 (F2 rows) |
| Another local client of the Helper (same uid) | starts a Tunnel | its states reach the Agent's stream → same `Editing` / `Connecting` close rows | T04 |
| Cookie keeper (008) | — | sends no `Connect` (`grep -rn "Request::Connect" crates/agent/src` → `connect.rs`, `reconnect.rs` only); stores cookies | — |

## Outbound order

- The dialog's `Connect`: `Password::parse` in core before any effect; a refusal → zero frames
  (T03, T41, T54). The frame is encoded (`encode_zeroizing`) before the socket opens (009 order,
  `connect_task`).
- The Keychain `set`: only after `Connected{p}`; the worker re-checks the Profile and username
  before the write (G2); errors (closed): `Locked`, `AccessDenied`, `NotFound`, `InvalidInput`,
  `InvalidCookie`, `Other` → `Failed(e)` → note text (D6, T25); `Skipped` → no write.
- No job waits or deadlines are added.

## Known limits

1. (task §8, existing) An auth failure that openconnect reports with a message outside 007's
   table ends as `Exited { code }` and shows no prompt (007 Known limit 2).
2. A lost update (`Lagged`) that hides `Connecting{p}` leaves a dialog connect in `Connecting`
   (the window's close button still closes it, D7) and gives no trigger 2 for a menu connect.
3. The Reconnect driver sends its view only when it changes; two give-ups with no other view
   between them (reachable only when a `Lagged` stream hides the `Connecting`/`Connected`
   states between two drops) open the dialog once.
4. Trigger 3 takes the Profile from the current `Exited{p, AuthFailed}` state (D3); a newer
   state that arrives between that exit and the driver's `GaveUp` message shows no prompt (the
   status line still shows the give-up).
5. A Settings `Forget` queued before the prompt's `set` does not stop it: the password the user
   just confirmed with Remember checked is stored afterwards.
6. The Settings window, open on the same Profile, keeps the password status it probed until the
   Profile is selected again.
7. The typed text passes through egui's transient input events (as 011 Known limit 3); the undo
   history is cleared each frame.

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| `crates/core/src/ui_model/mod.rs:27` | `Profile items: all disabled while \`Starting\`, \`Down\`, a click is pending, or a Quit waits;` | `Profile items: all disabled while \`Starting\`, \`Down\`, a click is pending, a Quit waits, or the password prompt is open (task 012);` |
| `crates/core/src/ui_model/mod.rs` (module docs, after the Reconnect paragraph) | — | new paragraph: the three triggers of `Effect::AskPassword` (closed list, D3/D4/D10), the `UserAttempt` clearing table, and the `note` item rule (D6) |
| `crates/core/src/ui_model/mod.rs:58` (pending table) | `\| \`Connect(p)\` \| its own outcome \`AlreadyConnected\`, \`Notice\`, \`Failed\` \| none \|` | `\| \`Connect(p)\` \| its own outcome \`AlreadyConnected\`, \`Notice\`, \`NoPassword\`, \`Failed\` \| none \|` |
| `crates/core/src/ui_model/text.rs:29–30` | `/// The Keychain holds no password for this Profile.` / `NoSavedPassword(ProfileId),` | removed (D10); `Notice::text` doc: `The status-line text.` |
| `crates/agent/src/runtime/connect.rs:9` | `` \| `get` → `NotFound` \| `Notice(NoSavedPassword)`, no frame \| `` | `` \| `get` → `NotFound` \| `NoPassword` (the controller opens the password prompt, task 012), no frame \| `` + a row `` \| source `Typed` (the prompt) \| no `get`; the typed `Password` is sent \| `` |
| `crates/agent/src/runtime/settings_worker.rs:1–3` | `runs every store and Keychain call of the window on its own thread` | `runs every store and Keychain call of the window, and the password prompt's probe and \`set\` (task 012), on its own thread` + a `StorePassword` bullet (G2 rule) |
| `crates/agent/src/ui/controller.rs:14` | `It also owns the Settings window's state (task 011): …` | + a paragraph: it owns the password prompt's state (task 012): opens it on `AskPassword`, sends its `Connect` through the model's click, sends `Probe` / `Store` to the worker, freezes the menu while it is open, drops it on Quit |
| `crates/agent/src/ui/tray.rs:7` | `The Settings window (task 011) is an egui window on this same loop: …` | + `The password prompt (task 012) is a second egui window on the same loop, in one slot, made and dropped the same way.` |
| `crates/agent/src/lib.rs:3` | `and opens the Settings window: egui on the same loop, task 011)` | `and opens the Settings window and the password prompt: egui on the same loop, tasks 011 and 012)` |
| `crates/core/src/lib.rs:9` | `the Settings window's view model ([\`settings_model\`], Unix: it carries the store's errors).` | `the Settings window's view model ([\`settings_model\`], Unix: it carries the store's errors) and the password prompt's ([\`password_prompt\`], Unix).` |
| `crates/agent/src/platform/egui_window.rs:90` | `label: Some("settings window"),` | `label: Some("egui window"),` |
| `docs/01-technical-specs/07-coding-standards/app.md:27` | `state machines (incl. the menu and Settings view models)` | `state machines (incl. the menu, Settings and password prompt view models)` |
| task doc §8 Known limits (orchestrator applies; the implementer doesn't edit the task doc) | `1. The prompt appears only for the closed list of triggers; …` | add Known limits 2–7 above, verbatim |
| task doc §8 first bullet (orchestrator) | `` a menu note `Password not saved: Keychain locked`. `` | `` a menu note `Password not saved: Keychain locked` (`AccessDenied` → `Password not saved: Keychain access denied`; every other error → `Password not saved: Keychain error`). `` |

## Step-by-Step Instructions

1. Core `password_prompt` module: types, transitions, view, `Debug`; tests T01–T13, T04b (red,
   then green).
2. Core `ui_model`: `ConnectOutcome::NoPassword`, remove `Notice::NoSavedPassword`,
   `Effect::AskPassword`, `UserAttempt`, `on_reconnect` effects, `set_prompt_open`,
   `begin_prompt_connect`, note + `MenuId::Note`; tests T20–T27 in `prompt_tests.rs`; fix 009/010
   test call sites for the new return types.
3. Agent runtime: `PasswordSource` in `connect.rs` (T30); `WorkerMsg`, `store_password`, `probe`
   in `settings_worker.rs` (T57); new `UiMsg` variants.
4. Controller wiring (as _Architecture_); `menu_flow` T56 changed; new `password_prompt_flow.rs`
   T40–T55 (extend `support/recording.rs` with thread-name recording).
5. `ui/secret_text.rs` (move `SecretText`), `ui/prompt_view.rs` + T32–T36; `tray.rs` second
   window slot + T31; `EguiWindow::set_title`.
6. Doc fixes above; lint + format + types on touched files, the changed tests, `make security`
   (run: quick).

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G7 each with invariant, threat line, allow-list, default branch and test; §8b shapes → T03, T04, T07, T11, T53 |
| 2 Kinds | pass | closed lists: `Cause` (2), `PromptMsg` (4), `PromptEffect` (5), `SaveOutcome` (3), note texts over all 6 `CredentialError`s, triggers over all 8 `GiveUpReason`s and 5 `ExitReason`s; unlisted → no effect. Searched `grep -n "enum GiveUpReason\|enum ExitReason\|enum CredentialError\|enum ConnectOutcome"` in core |
| 3 Locks | N/A — no lock; ordering by the single `settings-worker` queue (D5), existing writers named in _Siblings_ | `grep -rn "creds.set\|delete_all_for_profile" crates/agent/src` → settings_worker.rs only |
| 4 Tests | pass | every AC (8), §8 (5 items incl. KL), §8b (6 shapes), §9b (4), §13 (9 lines) mapped above; non-applicable checklist lines `N/A` with reason |
| 5 Known limits | pass | 7 listed; each also a task-doc §8 _Doc fixes_ row for the orchestrator |
| 6 Siblings | pass | `grep -rn 'store\.set(\|delete_all_for_profile(\|has_password(\|\.delete(id' crates/agent/src crates/core/src` → settings_worker (Save/Move/Forget/Delete/Status/retry), lazy_store (forwarding), cookies (keeper); each is a _Siblings_ row |
| 7 Doc fixes | pass | `grep -rn "No saved password\|NoSavedPassword" crates docs/01-technical-specs docs/00-requirements` → ui_model text/tests, connect.rs, menu_flow; `grep -n "Profile items: all disabled\|state machines (incl\|opens the Settings window\|The Settings window (task 011)\|settings window"` → rows above; task docs outside 012 under `docs/03-backlog/tasks/p01-mvp/`: only 014 mentions "password prompt" (no conflict) |
| 8 Outbound order | pass | _Outbound order_: validation before effect, frame encoded before socket, `set` after `Connected` with re-check |
| 9 Stale text | pass | round 1, no open decision left (D1–D15 each with a built default), Rust idioms only |

## Plan fix

Plan review r1 (`012-log-rev-r1-plan.md`), findings F1–F5 (F6 applied by the orchestrator in
3710cd9). The rows changed above in place are marked with the finding id.

| finding | what changed |
| --- | --- |
| F1 | One owner of the dialog's own `AuthFailed`: `PromptState` (its `Connecting(p)` + `Exited{p, AuthFailed}` row). `begin_prompt_connect` records the pending click only, never `UiModel`'s `attempt` (D4, _Architecture_ `ui_model` bullet), so the model returns no `AskPassword` for a dialog connect and the reopen keeps Remember as the user left it, with no second `Show` / `Probe` / log line. Order of `prompt.on_state` vs `model.on_state` no longer matters (no shared effect). A dialog closed mid-connect (`CloseRequested`, D7) is not reopened by that connect's `AuthFailed`. Menu trigger 2 followed by a 010 give-up for the same Profile can't both fire: 010 starts only on `Exited{was_connected: true}`, a never-connected user connect exits with `was_connected: false`; a user connect that reached `Connected` cleared `attempt` there, so its later auth exit is trigger 3 only. Tests: T24 (no `AskPassword` after a dialog connect), T43 (one opening, Remember unchanged, no new probe, closed-then-AuthFailed stays hidden). |
| F2 | _Siblings_ gains a row per route that sends `Connect` (menu 009, dialog 012, Reconnect driver 010, 014's future re-check, another local Helper client) and the keeper (sends none), each with whether it can run while the dialog is open. Transitions gain explicit `Editing` rows: `Connecting{*}` / `Connected{*}` / `Disconnecting` → `Hidden` + `Close` (log `password_prompt_closed{reason: tunnel_busy}`); `Idle` / `Exited{*}` / `HelperDown` → unchanged; `Hidden` + any state → unchanged. Tests: T04 rows, T08 extended to every phase × every `TunnelState` variant. New behaviour → task-doc row below. No new Known limit. |
| F3 | D13 rewritten as a closed rule per focused control: Return and Escape are consumed before any widget runs (so no widget's own Enter activation fires); Return → one `Connect`, Escape → one `Cancel` whatever has focus; Space keeps the focused widget's activation. T33 rows per focus target. Task-doc row below. |
| F4 | T04b now generates `Connected{P1}` / `Connected{P2}` in every phase and asserts each `Store` comes only from a `Connecting` pre-state of that Profile with Remember on, carrying the sent password and username. T04 gains `Editing(P1)` reopened + `Connected{P1}`, `Editing(P2)` after a switch + `Connected{P1}`, and `Hidden` + `Connected{P1}` rows. G1 row's test reference updated. |
| F5 | New log lines, closed field lists below; T48 also asserts `alice`, `Work` and the server are absent from `capture_logs()` and that each event carries exactly its listed fields. |

### New log lines (F5)

| event | level | fields (closed) |
| --- | --- | --- |
| `password_prompt_opened` | info | `profile_id`, `cause` (`no_password` \| `auth_failed`), `reused` (bool) |
| `password_prompt_closed` | info | `profile_id`, `reason` (`cancel` \| `close_button` \| `connected` \| `outcome` \| `tunnel_busy` \| `helper_down` \| `profile_gone` \| `start_refused` \| `quit`) |
| `password_prompt_skipped` | warn | `profile_id` (when known), `reason` (`unknown_profile` \| `state_not_auth_exit`) |
| `password_prompt_busy` | info | `profile_id` (the dialog's), `cause` |
| `password_prompt_connect` | info | `profile_id` (then 009's `connect_requested` / `connect_sent` / `connect_outcome`, unchanged) |
| `password_saved` | info / warn on `failed` | `profile_id`, `outcome` (`stored` \| `skipped` \| `failed`), `error` (only for `failed`: 011's `kind()` tags `locked` \| `access_denied` \| `not_found` \| `invalid_input` \| `invalid_cookie` \| `other`) |

No line carries a name, username, server, typed text or password.

### Test table changes (plan fix)

| source | test | red / green | status |
| --- | --- | --- | --- |
| F1 | T24, T43 (changed in place) | see the rows above | pass @acfac73 |
| F2 | T08 `prompt::message_filter_table` (extended) | every phase × every `PromptMsg` and every `TunnelState` variant (for the dialog's Profile and another): result equals the Transitions table, `Editing` + `Connecting{*}`/`Connected{*}`/`Disconnecting` → `[Close]`, hidden | pass @acfac73 |
| F2 | T59 `flow::tunnel_up_by_another_route_closes_dialog` | dialog `Editing` for P1; the fake Helper publishes `Connecting{P1}` then `Connected{P1}` (no dialog `Connect`) → wish `Close`, `prompt_view() == None`, 0 `Connect` frames from the Agent, no `set` | pass @acfac73 |
| F3 | T33 (changed in place) | per-focus rows | pass @acfac73 |
| F4 | T04, T04b (changed in place) | see the rows above | pass @acfac73 |
| F5 | T48 (changed in place) | personal data + field lists | pass @acfac73 |

### Doc fixes (plan fix; task doc rows for the orchestrator)

Path `docs/03-backlog/tasks/p01-mvp/012-password-prompt-when-none-is-stored-or-authentication-fails.md`.

| line | old | new |
| --- | --- | --- |
| 54–55 (F3) | `` Return =\n  Connect, Escape = Cancel; `` | `` Return =\n  Connect and Escape = Cancel whatever control has focus (Space activates the focused control); `` |
| 60 (F2) | `while the dialog's own connect is in flight, a trigger other than its own AuthFailed is ignored (logged).` | `while the dialog's own connect is in flight, a trigger other than its own AuthFailed is ignored (logged); a Tunnel that starts by another route while the dialog waits for input (Connecting, Connected or Disconnecting) closes it, nothing sent or stored; closing the dialog during its connect means that connect's AuthFailed does not reopen it.` |

Code doc fix added: the `ui_model/mod.rs` module paragraph (Doc fixes row 2) states that
`attempt` is set by a menu `Connect` click only.

## Self-review (after plan fix)

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1's default-branch test T04b now includes the guarded input (`Connected` of each Profile in every phase) and asserts the pre-state; G2–G7 unchanged; §8b shapes → T03, T04, T07, T11, T53 |
| 2 Kinds | pass | Transitions now list every phase × `TunnelState` (Editing rows added, Hidden row added); D13 lists every focus target (field, checkbox, `Connect`, `Cancel`, nothing) × key (Return, Escape, Space); log `reason` / `outcome` fields closed lists |
| 3 Locks | N/A — no lock; single `settings-worker` queue | unchanged |
| 4 Tests | pass | F1 → T24/T43, F2 → T08/T59, F3 → T33, F4 → T04/T04b, F5 → T48; every AC / §8 / §8b / §9b / §13 row still mapped |
| 5 Known limits | pass | no new limit (F2 is handled by close rows, F1 by one owner); KL 1–7 already in the task doc (3710cd9) |
| 6 Siblings | pass | `grep -rn "Request::Connect" crates/agent/src` → `runtime/connect.rs:160`, `runtime/reconnect.rs:491`: both are rows, plus the dialog, 014's future re-check and another Helper client; Keychain writers (`grep -rn 'store\.set(\|delete_all_for_profile(\|has_password(' crates/agent/src`) unchanged rows |
| 7 Doc fixes | pass | new behaviours (Editing close on another route's Tunnel; Return/Escape per focus; no reopen after close) → the two task-doc rows above; `grep -n "Return =\|OS states" <task doc>` → lines 54–55, 60 |
| 8 Outbound order | pass | unchanged |
| 9 Stale text | pass | D4/D13/`begin_prompt_connect` text updated in place; no reference to the dialog setting `attempt` remains (`grep -n "and by a dialog connect" 012-log-plan.md` → none) |
