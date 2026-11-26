# 019 — development plan

Task: [Desktop] Store a TOTP secret and answer the code prompt automatically · branch
`task/019-store-a-totp-secret-and-answer-the-code-prompt-automatically` · run: quick ·
security_sensitive · plan review: yes.

## Decisions for plan review

The task doc leaves these open, or the current code forces them. _Built_ is what the build does
unless plan review rules otherwise.

| #   | Question | Built | Where it bites | Tests |
| --- | --- | --- | --- | --- |
| D1  | Keychain account `<profile-id>:totp` (task doc §2, AC3, §4c) | `<profile-id>:-totp` (`TOTP_ACCOUNT = "-totp"`). Reason: `totp` is a valid 001 `Username`, so `AccountName::new(id, "totp")` would be the same account as the TOTP item: a user named `totp` would overwrite the secret with the password. 001 refuses a leading `-` in usernames, so `-totp` is outside every password account, the same rule as 008's `-session-cookie`. | the account string; Doc fixes 1–3 (task doc, for the orchestrator) | T9, T23 |
| D2  | `TOTP secret` field "with `Save`": its own button or the editor's Save? | The editor's one `Save` (like the password field): a typed secret makes the editor dirty; Save parses it before any job (a refusal is an inline error, no job); the worker stores it after the Profile write and the password plan. A new Profile can get its TOTP in its first Save. | Settings model, worker | T16–T18, T27 |
| D3  | Which exits count as "the automatic code was rejected"? | Closed list: `Exited{p, AuthFailed}` and `Exited{p, UnexpectedPrompt}` (a wrong code that makes openconnect ask again is torn down by 018's Helper as `UnexpectedPrompt`). Every other reason (`OtpTimeout`, `Exited{code}`, `CertUntrusted`, `CertMismatch`, `CookieRejected`) and `Suspended` / `Disconnecting` / `Idle` do not switch to manual. | `ocui_core::otp_auto` | T13, T14, T36 |
| D4  | `Remove TOTP`: immediate or confirmed? | Confirmed, like `Forget password`: prompt `Remove the saved TOTP secret for "<name>"?` with `Remove` (default) / `Cancel`. The secret cannot be read back, so a mis-click would force a new enrolment. | Settings model | T19 |
| D5  | Unknown `otpauth` query keys | Refused (`UnknownParameter`). Closed key list: `secret`, `algorithm`, `digits`, `period` (parsed) and `issuer` (ignored). Links that carry `image`, `counter` or vendor keys are refused; the user can paste the base32 key instead (Known limit 5). | parser | T5 |
| D6  | Percent-encoding | Never decoded. The label and `issuer` are ignored (not decoded, not stored); a `%` in `secret`, `algorithm`, `digits` or `period` fails that value's allow-list. | parser | T4, T5 |
| D7  | Paste-friendliness beyond "spaces and `-` ignored" | Leading and trailing ASCII whitespace (U+0020, `\t`, `\r`, `\n`) is trimmed from the whole input first (a copied line often ends in a newline); inside a base32 key only U+0020 and `-` are removed and trailing `=` padding is dropped. | parser; Doc fix 4 | T4 |
| D8  | Input size cap before parsing | 1024 bytes (`MAX_TOTP_INPUT`), checked before any other step: 1024 accepted when otherwise valid, 1025 → `TooLong`; a 10 KiB paste → `TooLong`. | parser | T5 |
| D9  | Settings needs "stored or not" without reading the secret | The trait gains `has_totp(id)` (attribute-only search in the Keychain adapter, like 011's `has_password`). The Settings worker calls only `has_totp`, `set_totp`, `delete_totp`, `delete_all_for_profile`; never `get_totp`. | trait, worker | T26, T31 |
| D10 | Automatic send fails | `SendFailed` (no reply, or any reply other than `Connecting` / `Refused{NotAwaitingOtp}`) → 018's dialog opens; `Refused{NotAwaitingOtp}` → nothing (the prompt is gone); a send stopped by the live-token check (`Stale`) → nothing. | `otp_auto` | T39 |
| D11 | The dialog's countdown after a fallback | Counts from the moment `OtpRequested` reached the Agent (the arrival `Instant` is kept with the pending attempt), not from the fallback: the Helper's 60 s wait started then. | controller | T38 |
| D12 | Where the "one manual round" flag lives | In the Agent's memory (`AutoOtp`'s per-Profile set). An Agent restart makes every Profile automatic again (Known limit 6). | `otp_auto` | T14 |
| D13 | The 3-second rule's resolution | Wall time in milliseconds: `left = 30 000 − (unix_ms mod 30 000)`; `left < 3000` → sleep `left` ms, then send the code of counter + 1 (computed without reading the clock again); `left == 3000` → send now. | `totp::plan_answer` | T3, T34 |
| D14 | The stored record | serde JSON `{"v":1,"secret":"<base32, no padding>","algorithm":"SHA1"\|"SHA256"\|"SHA512","digits":6\|8}`, `deny_unknown_fields`, at most 512 bytes; written through a never-growing zeroizing buffer; read back through the same base32 / algorithm / digits rules (any refusal → `CredentialError::InvalidTotp`). `v` other than 1 → `InvalidTotp`. | `totp::record` | T7, T23 |

## Architecture & Design

### Core (OS-neutral, `ocui-core`)

New dependencies (MIT / Apache-2.0, RustCrypto and `data-encoding`), `default-features = false`
where the default set adds more: `hmac`, `sha1`, `sha2`, `data-encoding`. No other new crate
(D6: no percent-decoder).

**`ocui_core::totp`** (`crates/core/src/totp/mod.rs`, `input.rs`, `record.rs`, `tests.rs`):

- `Algorithm` (closed: `Sha1`, `Sha256`, `Sha512`), `Digits` (closed: `Six`, `Eight`),
  `PERIOD_SECS = 30`, `MIN_KEY_CHARS = 16`, `MAX_KEY_CHARS = 128`, `MAX_TOTP_INPUT = 1024`.
- `TotpSecret { key: SecretBox<Vec<u8>>, algorithm, digits }`: private fields; its only
  constructors are `parse_input` and `record::decode`. No `Clone`, `Display`, `Serialize` or
  `Deserialize`. `Debug` prints `TotpSecret([REDACTED])`. Getters `algorithm()`, `digits()`.
- `parse_input(&str) -> Result<TotpSecret, TotpInputError>` (Guard G1, closed rules below).
- `TotpInputError` (closed, `Copy`, no payload, `thiserror` fixed texts): `Empty`, `TooLong`,
  `NotSupportedLink`, `Hotp`, `NotTotp`, `BadLink`, `BadQuery`, `UnknownParameter`,
  `Duplicate`, `MissingSecret`, `BadBase32`, `KeyTooShort`, `KeyTooLong`, `BadAlgorithm`,
  `BadDigits`, `BadPeriod`.
- `code_at(&TotpSecret, counter: u64) -> OtpCode`: RFC 4226 HOTP over the counter's 8-byte
  big-endian form with HMAC-SHA1/256/512, dynamic truncation (offset = last byte & 0x0f,
  31-bit value), `value mod 10^digits`, zero-padded; the digits are written into a `String` of
  exact capacity, moved into a `SecretString`, then `OtpCode::parse` (018's type; digits pass
  its rule). The HMAC output array is zeroized after truncation.
- `counter_at(unix_secs) = unix_secs / 30`.
- `plan_answer(unix_ms: u64) -> AnswerPlan { wait: Duration, counter: u64 }` (D13, pure).
- `record::encode(&TotpSecret) -> Zeroizing<Vec<u8>>` (capacity 512, a never-growing writer —
  `ipc::frame::NoGrow` made `pub(crate)`; a record that would exceed 512 bytes cannot be built
  because the key is ≤ 80 bytes → ≤ 128 base32 chars) and
  `record::decode(&[u8]) -> Result<TotpSecret, CredentialError>` (G3).

**Parser rules (G1)**, applied in this order; the first failure is the result:

1. `input.len() > 1024` → `TooLong`.
2. Trim leading / trailing U+0020, `\t`, `\r`, `\n`; empty → `Empty`.
3. If the text contains `:` it is a link: it must start with `otpauth://` (scheme compared ASCII
   case-insensitively) else `NotSupportedLink`. Otherwise it is a base32 key (rule 5) with
   defaults `Sha1` / `Six`.
4. Link: after `otpauth://`, the type runs to the next `/`; no `/` → `BadLink`; type (ASCII
   case-insensitive) `totp` → go on, `hotp` → `Hotp`, anything else → `NotTotp`. The label (to the
   first `?`, or the end) is ignored, never decoded. No `?` → `MissingSecret`. The query splits on
   `&`; an empty pair or a pair without `=` → `BadQuery`; the key (case-sensitive) must be one of
   `secret`, `algorithm`, `digits`, `period`, `issuer`, else `UnknownParameter`; a key seen twice
   → `Duplicate`. `secret` missing → `MissingSecret`; its value through rule 5. `algorithm`:
   `SHA1` / `SHA256` / `SHA512`, ASCII case-insensitive, else `BadAlgorithm`. `digits`: exactly
   `6` or `8`, else `BadDigits`. `period`: exactly `30`, else `BadPeriod`. `issuer`: any value,
   ignored. Parameters in any order.
5. Base32 key: remove every U+0020 and `-`; drop the trailing run of `=`; ASCII-uppercase; every
   char must be `A`–`Z` or `2`–`7` else `BadBase32` (an interior `=`, `%`, `0`, `1`, `8`, `9`
   included); length < 16 → `KeyTooShort`, > 128 → `KeyTooLong`; decode with `BASE32_NOPAD`
   (trailing bits not checked); a length the encoding cannot end with (mod 8 ∈ {1, 3, 6}) →
   `BadBase32`. Every intermediate buffer that holds key chars is a `Zeroizing<String>` /
   `Zeroizing<Vec<u8>>`; the decoded bytes move into the `SecretBox`.

**`ocui_core::credentials`**:

- `account.rs`: `TOTP_ACCOUNT = "-totp"`, `AccountName::totp(id)` → `"<id>:-totp"`.
- `mod.rs`: `totp_label(id)` → `OpenConnect UI TOTP — <id>`; trait gains (no default bodies)
  `get_totp(id) -> Result<TotpSecret, CredentialError>`, `set_totp(id, &TotpSecret)`,
  `delete_totp(id)` (`NotFound` when none), `has_totp(id) -> Result<bool, CredentialError>`
  (attribute-only in the adapter; fakes may use `has_totp_by_get`). `CredentialError` gains
  `InvalidTotp` (`"invalid TOTP secret"`, no payload).
- `memory.rs`: the four methods over the same map (the record bytes as the stored value, decoded
  on `get_totp`).

**`ocui_core::otp_auto`** (new, `mod.rs` + `tests.rs`): the auto-answer state (G6), one value
on the main thread.

- `AttemptId(u64)` (non-zero, from a counter); `LiveToken { cell: Arc<AtomicU64>, attempt }`
  with `is_live()` (`cell == attempt`, `SeqCst`). `AutoOtp` holds the one cell; its private
  `set_pending(Option<Pending>)` is the only writer of `pending` and stores the attempt (or 0)
  in the cell, so every disarm reaches the token by construction.
- `Pending { profile_id, attempt, label: OtpLabel, requested_at: Instant }`;
  `answered: Option<ProfileId>`; `manual: BTreeSet<ProfileId>`.
- `TotpOutcome` (closed, `Copy`): `Sent`, `NotAwaiting`, `Stale`, `SendFailed`,
  `Unavailable(CredentialError)` (`NotFound`, `Locked`, `AccessDenied`, `InvalidTotp`, `Other`…).
- `AutoEffect` (closed): `ReadTotp { profile_id, token }`, `Dialog { profile_id, label,
  requested_at }`.
- Transitions (closed; the `match` on `TunnelState` is exhaustive, so a new state kind fails to
  compile until placed; every pair not listed changes nothing):

| input | condition | next | effect |
| --- | --- | --- | --- |
| `on_requested(p, label, now)` | `p ∈ manual` | pending none, answered none | `Dialog{p, label, now}` |
| `on_requested(p, label, now)` | `p ∉ manual` | pending = new attempt (old one disarmed), answered = `p` | `ReadTotp{p, token}` |
| `on_done(a, _)` | `a` ≠ pending attempt | unchanged | — |
| `on_done(a, Sent)` | pending | pending none (answered stays) | — |
| `on_done(a, NotAwaiting \| Stale)` | pending | pending none, answered none | — |
| `on_done(a, SendFailed \| Unavailable(_))` | pending | pending none, answered none | `Dialog{p, label, requested_at}` |
| `on_state(AwaitingOtp{q})`, `on_state(Connecting{q})` | `q` = pending's Profile, or no pending | unchanged | — |
| `on_state(AwaitingOtp{q})`, `on_state(Connecting{q})` | `q` ≠ pending's Profile | pending none | — |
| `on_state(Connected{q})` | — | `manual.remove(q)`, answered none, pending none | — |
| `on_state(Exited{q, AuthFailed \| UnexpectedPrompt})` | answered = `q` | `manual.insert(q)`, answered none, pending none | — |
| `on_state(Exited{..})` (every other row), `Idle`, `Disconnecting`, `Suspended` | — | answered none, pending none | — |
| `on_helper_down()`, `on_quit()` | — | answered none, pending none | — |

- `Debug` prints the pending Profile id, the attempt number and the size of `manual`; no label.

**`ocui_core::settings_model`**:

- `form.rs`: `FormBuffers.totp: PasswordBuffer`; `FormField::Totp`; `FormEdit.totp: Secret<'_>`
  (`Edit` only while `fields`); `validate` parses a non-empty TOTP buffer with
  `totp::parse_input` (error → `(FormField::Totp, text::totp_text(e))`) and returns
  `ValidForm.totp: Option<TotpSecret>`.
- `mod.rs`: `TotpStatus` (closed: `Stored`, `NotStored`, `Unknown`); `SettingsState.totp_status`;
  `Job::Save.totp: Option<TotpSecret>`; `Job::RemoveTotp(ProfileId)`; `Outcome::Status.totp`,
  `Outcome::Saved.totp: TotpSave { status: TotpStatus, failed: Option<CredentialError> }`,
  `Outcome::Forgot.totp: TotpStatus`, new `Outcome::TotpRemoved { id, result, totp }`;
  `SettingsMsg::RemoveTotpClicked`; `Prompt::ConfirmRemoveTotp(id)`; `SettingsView.totp`,
  `remove_totp`, `totp_hint` (`text::TOTP_STORED_HINT = "••••••"` when `Stored`). `is_dirty`
  counts a non-empty TOTP buffer. The TOTP buffer is cleared on every Save result, Revert, select,
  Add, deselect and `on_agent_quit` (each replaces or clears `FormBuffers`). Allow-lists:
  `RemoveTotpClicked` passes none of busy / read-only / prompt / sheet (like `ForgetClicked`).
  Forget prompt text: `Forget the saved password for "<name>"? Its saved session and TOTP secret
  are removed too.` Delete prompt: `Delete "<name>"? Its saved password and TOTP secret are
  removed too.`
- `text.rs`: `TOTP_STORED_HINT`, `totp_text(TotpInputError)` (closed table, no field value),
  `keychain_error_text` gains the `InvalidTotp` arm (`"Keychain error"`).

### Agent (`crates/agent`)

- `platform/keychain.rs`: `get_totp` (`get_inner(AccountName::totp)` → bytes in `Zeroizing` →
  `record::decode`), `set_totp` (`record::encode` → `set_inner` with `totp_label`), `delete_totp`
  (`delete_inner`), `has_totp` (`exists_inner`); log ops `get_totp` / `set_totp` / `delete_totp` /
  `has_totp`; `outcome()` gains `InvalidTotp => "invalid_totp"`.
- `runtime/lazy_store.rs`: the four delegations.
- `runtime/totp.rs` (new): `TotpClock` trait (dyn-compatible: `unix_millis() -> u64`,
  `sleep(Duration) -> Pin<Box<dyn Future<Output = ()> + Send>>`), `SystemTotpClock`;
  `totp_task(TotpJob { profile_id, attempt, token, store, socket, clock, sink })`:
  1. `spawn_blocking_traced(store.get_totp(profile_id))`; error → `Unavailable(e)`;
  2. `plan_answer(clock.unix_millis())`; `wait > 0` → `clock.sleep(wait)`;
  3. `code_at(&secret, plan.counter)`; drop the secret;
  4. `token.is_live()` false → `Stale` (nothing encoded or sent);
  5. `encode_zeroizing(&Request::ProvideOtp { code })` → `helper_client::command_frame`; reply
     table: `Connecting` → `Sent`, `Refused{NotAwaitingOtp}` → `NotAwaiting`, any other reply,
     client error or encode error → `SendFailed` (018's `otp::outcome_of` reused);
  6. one log line `totp_answer` (profile id, outcome kind, `waited: bool`); sends
     `UiMsg::TotpDone { attempt, outcome }` exactly once (a drop guard sends `SendFailed`, like
     018's `OtpResult`).
- `runtime/mod.rs`: `UiMsg::TotpDone { attempt: AttemptId, outcome: TotpOutcome }`.
- `runtime/settings_worker.rs`: `Status` → `has_password` + `has_totp`; `Save` → after the
  password plan, `set_totp` when `totp` is `Some` (only after a successful Profile write), then
  `has_totp`; `Forget` → `delete_all_for_profile` (already removes `<id>:-totp`), then `has_totp`;
  `RemoveTotp` → retry list, `delete_totp` (`NotFound` = done), `has_totp`; `kind()` gains
  `invalid_totp`. Never `get_totp` (G5).
- `ui/controller.rs`: holds `auto: AutoOtp` and `totp_clock: Arc<dyn TotpClock>` (new
  `ControllerDeps.totp_clock`; `SystemTotpClock` in `tray.rs`). `UiMsg::OtpRequested` →
  `auto.on_requested`; `ReadTotp` → `spawn_traced(totp_task)`; `Dialog` → the existing
  `on_otp_requested(p, label, requested_at)` (notice when not in front, then 018's dialog).
  `UiMsg::TotpDone` → `auto.on_done`. `on_tunnel_state` calls `auto.on_state` **first** (before
  the driver gets the state), so a disarm is ordered before any Connect the driver or a click
  sends next; `on_helper_down` and Quit call `auto.on_helper_down` / `on_quit`. The other
  `CredentialError` closed tables (`connect.rs:57`, `reconnect.rs:626`, `cookies.rs:159`,
  `ui_model/text.rs:138`) gain the `InvalidTotp` arm in their generic bucket.
- `ui/settings_view.rs`: under `Forget password`: `TOTP secret` label + masked field
  (`Id::unique("settings_totp")`, undo history cleared each frame like the password field,
  placeholder `view.totp_hint`), inline error `FormField::Totp`, Return submits Save, then
  `Remove TOTP` (`add_enabled(view.remove_totp)`). Prompt drawing is unchanged (generic).

### Threads

| work | thread |
| --- | --- |
| `parse_input` (≤ 1024 bytes, pure) | main thread, inside `SettingsState::update(Save)` |
| `set_totp`, `delete_totp`, `has_totp`, `delete_all_for_profile` | `settings-worker` |
| `get_totp` | the runtime's blocking pool (`spawn_blocking_traced`) |
| `plan_answer`, `code_at`, the 0–3 s wait, the `ProvideOtp` send | a tokio worker of the controller's runtime |
| `AutoOtp` transitions, dialog | main thread |

IPC: no new message; `ProvideOtp { code }` as in 018. New in-process message: `UiMsg::TotpDone`.

## Guards

| guard | mechanism | invariant | threat line | closed allow-list (what passes) | default branch |
| --- | --- | --- | --- | --- | --- |
| G1 input parser | by construction: `TotpSecret` has no other constructor; the parser is ordered rules over parsed parts | a stored secret is exactly the key the user's accepted form names, with its parameters | protects: hostile / malformed paste (huge, other scheme, extra or repeated params, bad alphabet) storing a wrong secret or echoing text; does not protect: a valid secret the user should not have pasted | base32 key 16–128 chars (after trim, space/`-` removal, `=` drop); `otpauth://totp/<label>?…` with keys `secret` (required), `algorithm` ∈ {SHA1, SHA256, SHA512}, `digits` ∈ {6, 8}, `period` = 30, `issuer` (ignored), each at most once | every other input → one `TotpInputError`; unknown key → `UnknownParameter`; unknown scheme → `NotSupportedLink`; unknown type → `NotTotp`; test-defined constructs `TESTONLY=1` and `test-only-scheme://x` (T5) |
| G2 secrecy | by construction: `TotpSecret` (no `Clone`/`Display`/serde; redacted `Debug`), `OtpCode` (018), `PasswordBuffer` for the field, `Zeroizing` buffers, closed error enums without payload text | the secret and codes reach only the Keychain item data and the `ProvideOtp` frame | protects: leaks through logs, errors, `Debug`, Settings state/view, frames; does not protect: memory scraping by a same-user process, the HMAC crate's internal key state (KL 7) | sinks: Keychain `set_totp` data; `ProvideOtp` frame | any other sink cannot receive the types (no `Display`/`Serialize`); tested with planted values (T22, T25, T43) |
| G3 stored record | parsed check: serde with `deny_unknown_fields` + the G1 base32/algorithm/digits rules + `v == 1` + ≤ 512 bytes | a code is generated only from a record that passes the same rules as an input | protects: a corrupted or foreign item under our account; does not protect: a valid record written by another same-user process (KL 2) | the D14 record shape | every other byte string → `InvalidTotp` → dialog (T7, T38) |
| G4 send gate | by construction: `LiveToken` read right before encoding; `AutoOtp::set_pending` is the only writer of the cell; `auto.on_state` runs before the driver sees a state | a code read for Profile `p` is sent only while `p`'s request is the pending one | protects: a waiting task sending `p1`'s code to `p2`'s prompt, a send after Quit / Helper down / user disconnect; does not protect: the window between the check and the Helper reading the frame (KL 8) | token live (attempt = cell) | not live → `Stale`, nothing encoded (T40, T44, T45) |
| G5 no read-back | by construction in the worker (no `get_totp` call site in `settings_worker.rs`); tested over every `Job` kind with the recording store | the Settings window never holds the stored secret | protects: secret reaching the window state; does not protect: — | worker calls `has_totp`, `set_totp`, `delete_totp`, `delete_all_for_profile` | a `get_totp` call fails T31 |
| G6 auto/manual selection | closed transition table in `AutoOtp`, exhaustive `match` on `TunnelState` and `ExitReason` | after a rejected automatic code, the Profile's next prompt shows the dialog until a `Connected` | protects: an endless loop of wrong automatic codes; does not protect: across Agent restarts (KL 6) | the table above | any unlisted state / reason → answered none, pending none (never "auto again" without a prompt); `ExitReason` arms listed one by one (T13) |

## Test Table

`status` is `planned` for every row (plan stop). Test files: core unit tests next to the module
(`totp/tests.rs`, `otp_auto/tests.rs`, `settings_model/tests.rs`, `credentials/*.rs`); agent:
`tests/totp_flow.rs` (new, controller + fake Helper + recording store), `tests/settings_worker.rs`,
`tests/keychain_store.rs`, `tests/keychain_locked.rs`, `src/ui/settings_view.rs` (kittest),
`src/runtime/totp.rs` (unit).

| id | source | test | red → green assertion | status |
| --- | --- | --- | --- | --- |
| T1 | AC1, §13 l1 | `totp::tests::rfc6238_vectors_8_digits` | for T ∈ {59, 1111111109, 1111111111, 1234567890, 2000000000, 20000000000}: SHA1 key `12345678901234567890` → 94287082, 07081804, 14050471, 89005924, 69279037, 65353130; SHA256 (32-byte key) → 46119246, 68084774, 67062674, 91819424, 90698825, 77737706; SHA512 (64-byte key) → 90693936, 25091201, 99943326, 93441116, 38618901, 47863826. Red: `code_at` missing / wrong truncation | planned |
| T2 | AC1, §13 l1 | `totp::tests::six_digit_truncation` | SHA1 6 digits at the same T → 287082, 081804, 050471, 005924, 279037, 353130; `005924` keeps its zeros (len 6); every code passes `check_code` and `Debug` is `OtpCode([REDACTED])` | planned |
| T3 | AC4, §13 l4, D13 | `totp::tests::plan_answer_boundaries` | ms into period → (wait, counter offset): 0 → (0, c); 26 999 → (0, c); 27 000 → (0, c); 27 001 → (2999 ms, c+1); 28 000 → (2000 ms, c+1); 29 999 → (1 ms, c+1); `counter_at(59) = 1`, `counter_at(1111111109) = 37037036` | planned |
| T4 | AC2, §8 l1–2, §8b G1, D6, D7 | `totp::tests::accepted_forms` (table) | each row → exact key bytes, algorithm, digits: plain `GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ`; lower-case; with spaces; with `-`; with `====` padding; `"  KEY\r\n"`; 16 chars exactly; 128 chars exactly; `otpauth://totp/ACME%3Aalice%40x?secret=…&issuer=ACME` (URL-encoded label + issuer); same params in 3 orders; `algorithm=sha1` → Sha1; `SHA256`; `SHA512`; `digits=8`; `period=30`; `otpauth://TOTP/…`; `OTPAUTH://totp/…`; a 1024-byte input (key + spaces) | planned |
| T5 | AC2, §8b G1, §13 l2, D5, D8 | `totp::tests::refused_forms` (table) | each row → its error: `otpauth://hotp/x?secret=K` → Hotp; `http://x` → NotSupportedLink; `otpauth://totp/x?secret=A` → KeyTooShort; 15 chars → KeyTooShort; 129 chars → KeyTooLong; 10 KiB → TooLong; 1025 bytes → TooLong; `secret` twice → Duplicate; `digits=8&digits=6` → Duplicate; `algorithm=SHA3` and `MD5` → BadAlgorithm; `digits=7`, `digits=06` → BadDigits; `period=60` → BadPeriod; link without `secret` → MissingSecret; `…` with `0`/`1`/`8`/`!`/`%3D`/interior `=` → BadBase32; 17 chars → BadBase32; `""`, `"  \n"` → Empty; `otpauth://totp` → BadLink; `otpauth://foo/x` → NotTotp; `&&`, `secret` without `=` → BadQuery; `image=x` → UnknownParameter; test-defined `TESTONLY=1` → UnknownParameter; `test-only-scheme://x` → NotSupportedLink. For every row: `err.to_string()`, `format!("{err:?}")` and `text::totp_text(err)` contain no 6-char window of the input and not the planted `PLANTEDKEY` | planned |
| T6 | AC7, G2 | `totp::tests::secret_debug_redacted` | `format!("{s:?}")` and `{:#?}` = `TotpSecret([REDACTED])` for a secret parsed from planted input | planned |
| T7 | G3, D14, §13 l3 | `totp::tests::record_roundtrip_and_refusals` | encode → exact JSON shape; decode(encode(s)) gives the same `code_at` for 3 counters; decode refusals (`v:2`, unknown field, missing field, `digits:7`, `algorithm:"MD5"`, 15-char secret, 513 bytes, invalid UTF-8, `not json`) → `Err(InvalidTotp)` | planned |
| T8 | G2 | `ipc::frame` existing + `totp::tests::encode_never_grows` | `record::encode` output capacity unchanged after write (512) | planned |
| T9 | AC3, D1, §9b | `credentials::account::tests::totp_account_unreachable_from_usernames` + proptest | `AccountName::totp(P1)` = `<P1>:-totp`; `belongs_to` true for P1 only; `Username::try_from("-totp")` → LeadingDash; usernames `totp`, `x`, `:-totp` ≠ it; proptest over `[ -~]{1,40}` | planned |
| T10 | AC3, §13 l3 | `credentials::memory::tests::totp_set_get_replace_delete` | two `set_totp` → `len() == 1`, key `<A>:-totp`; `get_totp` → same codes; `has_totp` true / false; `delete_totp` then `NotFound` twice | planned |
| T11 | AC3, §9b | `credentials::memory::tests::delete_all_removes_totp` | P1 with password + cookie + TOTP, P2 same → `delete_all_for_profile(P1) == Ok(3)`; P2's three items intact | planned |
| T12 | AC7 | `credentials::tests::error_display_and_debug_are_fixed` (extended) | `InvalidTotp` → `"invalid TOTP secret"`; `keychain_error_text(InvalidTotp)` = `"Keychain error"`; each `kind`/`outcome` table maps it to `invalid_totp` | planned |
| T13 | AC5, G6, D3 | `otp_auto::tests::transition_table` | one assertion per table row (effects and `token.is_live()` after); every `ExitReason` variant listed by name (AuthFailed, UnexpectedPrompt → manual; OtpTimeout, CertUntrusted, CertMismatch, CookieRejected, Exited{Code(1)} → not); a stale `on_done(a_old, SendFailed)` → no `Dialog` | planned |
| T14 | AC5, §13 l5, D12 | `otp_auto::tests::manual_round_then_auto` | auto → AuthFailed → next request `Dialog`; manual AuthFailed → still `Dialog`; Connected → next `ReadTotp`; P1 manual while P2 auto; AuthFailed for P1 while answered = P2 → P1 not manual | planned |
| T15 | AC7 | `otp_auto::tests::debug_has_no_label` | `Debug` of `AutoOtp` with a pending planted label holds no `PLANTED` | planned |
| T16 | §2 Settings, §4c a11y, D2 | `settings_model::tests::totp_view_flags` | `totp` field = `fields`; `totp_hint` `Some("••••••")` only for `Stored`; `remove_totp` true for existing + editable + `Stored`/`Unknown`; false for `NotStored`, new draft, busy, read-only, prompt open, sheet open | planned |
| T17 | AC2, AC3, §13 l2 | `settings_model::tests::save_with_totp` | valid TOTP → one `Run(Save{totp: Some})`, a TOTP-only edit is dirty and Save enabled; each `TotpInputError` → inline `(Totp, totp_text(e))`, no effect, other fields' errors listed too; texts contain no input | planned |
| T18 | AC7 | `settings_model::tests::totp_buffer_cleared` | buffer empty after `Saved`, `SaveRefused`, `Revert`, `Select` other, `Add`, `on_agent_quit`; kept after a validation error | planned |
| T19 | AC3, D4 | `settings_model::tests::remove_totp_prompt` | `RemoveTotpClicked` → `ConfirmRemoveTotp(id)` with text `Remove the saved TOTP secret for "Work"?`, buttons `Remove` / `Cancel`, default `Confirm`; Confirm → `Run(RemoveTotp(id))`, busy; Cancel → nothing; `TotpRemoved{Err(Locked)}` → banner `TOTP secret not removed: the Keychain is locked`; `Ok` → status from the outcome | planned |
| T20 | AC3, §9b (011 rows change) | `settings_model::tests` lines 366 / 589 updated; `settings_view.rs` 1009–1010 updated | new Delete / Forget prompt texts exactly; `Forgot{totp: NotStored}` sets `totp_status` | planned |
| T21 | G1 (UI side) | `settings_model::tests::filters_table` (extended) | `RemoveTotpClicked` ignored while busy / read-only / prompt / sheet | planned |
| T22 | AC7, §13 l7 | `settings_model::tests::totp_never_in_state_text` | after typing planted `PLANTEDKEY…` and after a `Saved` result: `format!("{state:?}")`, `format!("{view:?}")`, every `view` string (banner, errors, prompt, hints) hold no `PLANTED` | planned |
| T23 | AC3, §13 l3, D1, G3 | `keychain_store.rs::totp_item_one_account_and_delete_all` | throwaway keychain: two `set_totp` → one item, `acct` `<a>:-totp`, label `OpenConnect UI TOTP — <a>`, service = bundle id; `get_totp` codes equal; `has_totp` true; `delete_all_for_profile(a)` counts it and it is gone; `delete_totp` → `NotFound`; an item added raw under `<a>:-totp` with `not json` → `get_totp` = `InvalidTotp` | planned |
| T24 | AC6, §13 l6 | `keychain_locked.rs` (extended) | locked keychain without prompt: `get_totp` → `AccessDenied`; `has_totp` per the existing attribute rule; `delete_totp` removes it | planned |
| T25 | AC7 | `keychain_store.rs::totp_logs_carry_no_secret` | `capture_logs()` over set/get/has/delete holds `op=set_totp` etc., the Profile id, and no planted key / base32 / code | planned |
| T26 | §2 Settings | `settings_worker.rs::status_reports_totp` | `Status` → `has_password`, `has_totp` in that order (recording); `Outcome::Status{totp: Stored}`; `has_totp` error → `Unknown` | planned |
| T27 | AC3, §13 l3 | `settings_worker.rs::save_stores_totp` | add + TOTP → recording `add, set, set_totp, has_password, has_totp`; memory store holds `<new id>:-totp`; refused Profile write → no Keychain call; `set_totp` fails `Locked` → `Saved{totp.failed: Some(Locked)}`, banner `TOTP secret not saved: the Keychain is locked` (with and without a password failure: `<pw banner>; TOTP secret not saved: …`) | planned |
| T28 | AC3 | `settings_worker.rs::forget_removes_totp` | `Forget` → `<id>:-totp` gone, `Forgot{totp: NotStored}` | planned |
| T29 | AC3 | `settings_worker.rs::delete_removes_totp` | `Delete` → every item of the id incl. TOTP gone, other Profile's TOTP kept; failure → `AllOf(id)` on the retry list (existing rule) | planned |
| T30 | AC3 | `settings_worker.rs::remove_totp_job` | `RemoveTotp` → `delete_totp`; `NotFound` → `Ok`; `AccessDenied` → `Err`, status `Unknown`/`Stored` per `has_totp` | planned |
| T31 | G5, §2 "never read back" | `settings_worker.rs::no_job_reads_totp` | every `Job` kind (Load, Status, Save ±totp, Pin, Duplicate, Delete, Forget, RemoveTotp, ReadImport, Import) run against the recording store: no `get_totp` entry | planned |
| T32 | Siblings (username change) | `settings_worker.rs::username_change_keeps_totp` | `Move` and `DropOld` plans → TOTP item present afterwards | planned |
| T33 | AC4, §13 l4 | `totp_flow.rs::stored_totp_answers_without_dialog` | clock 1234567890 000 ms, SHA1 key: fake Helper gets exactly one `ProvideOtp` with `005924`; `otp_view()` is `None`, `take_otp_wish()` `None`; no notice posted with `app_in_front = false` | planned |
| T34 | AC4, §13 l4, D13 | `totp_flow.rs::waits_for_next_period` (table) | 1111111109 000 → sleep `[1000 ms]`, code `050471`; 1234567887 000 → no sleep, code of counter 41152262; 1234567887 001 → sleep `[2999 ms]`, code of counter 41152263 | planned |
| T35 | AC4 | `totp_flow.rs::eight_digit_sha256` | `otpauth` SHA256/8 secret at 1234567890 → `91819424` | planned |
| T36 | AC5, §13 l5, D3 | `totp_flow.rs::rejected_then_manual_then_auto` | auto → `Exited{AuthFailed}` → next `OtpRequested` opens the dialog (view `Some`, no frame); dialog code + `Connected` → next request auto; same with `UnexpectedPrompt`; with `OtpTimeout` → next request auto | planned |
| T37 | AC5 (ordering) | `totp_flow.rs::auth_failed_before_done_message` | `Exited{AuthFailed}` delivered before the task's `TotpDone(Sent)` → next request still opens the dialog | planned |
| T38 | AC6, §13 l6, D11 | `totp_flow.rs::keychain_errors_open_dialog` (table) | store `get_totp` → `NotFound`, `Locked`, `AccessDenied`, `InvalidTotp`, `Other(-1)` → dialog opens with the label; countdown at `requested_at + 10 s` = `50 s left`; no `ProvideOtp` frame | planned |
| T39 | D10 | `totp_flow.rs::send_outcomes` | Helper replies `Refused{NotConnected}` → dialog; no Helper (socket gone) → dialog; `Refused{NotAwaitingOtp}` → no dialog | planned |
| T40 | §8 l3, G4 (concurrency) | `totp_flow.rs::stale_wait_never_crosses_profiles` | P1 request at 29 s into the period → task enters the gated sleep (signalled); then `State(Exited{P1, OtpTimeout})`, `State(AwaitingOtp{P2})`, `OtpRequested{P2}` (clock now 10 s into a period); release P1's sleep: fake Helper gets exactly one `ProvideOtp`, P2's code; P1's `TotpDone` = `Stale` | planned |
| T41 | §8 l3 | `totp_flow.rs::two_profiles_own_secrets` | P1 and P2 with different keys, prompts one after the other → codes `code_at(k1, c)` then `code_at(k2, c)` | planned |
| T42 | §13 l8, §4c threads | `totp_flow.rs::keychain_read_off_main` | recording store: `get_totp` thread ≠ the test (controller) thread | planned |
| T43 | AC7, §13 l7, G2 | `totp_flow.rs::planted_secret_and_code_absent` | planted key `PLANTEDKEYQQ…`, its code: absent from `capture_logs()`, `format!("{msg:?}")` of every `UiMsg` the sink saw, every non-`ProvideOtp` frame the fake Helper got (and the key absent from all frames); the `ProvideOtp` frame holds the code exactly once | planned |
| T44 | G4 | `totp_flow.rs::quit_while_waiting_sends_nothing` | gated sleep, Quit, release → no `ProvideOtp` | planned |
| T45 | G4 | `totp_flow.rs::helper_down_while_waiting_sends_nothing` | gated sleep, `HelperDown`, release → no `ProvideOtp` | planned |
| T46 | §4c a11y | `settings_view.rs::every_control_labelled`, `tab_order` (extended) | `TOTP secret` (role `PasswordInput`) and `Remove TOTP` present, in tab order after `Forget password` | planned |
| T47 | AC7, §4c | `settings_view.rs::totp_masked_undo_cleared` | typed text masked in the AccessKit tree, `TextEditState` for `settings_totp` has no undo entry; hint `••••••` for `Stored` | planned |
| T48 | §8 l4 (DST) | — | N/A — by construction: the only time inputs are `TotpClock::unix_millis` (u64 Unix ms) and `counter_at(u64)`; no local-time type exists on the path | N/A |
| T49 | §8 KL1 (clock off) | T36 covers the mechanism (a rejected code → one manual dialog) | — | planned |
| T50 | invariant: no secrets in code | `make security` | gitleaks clean; the RFC keys in tests are public test vectors (`12345678901234567890…`), planted markers are not key-shaped | planned |
| T51 | §13 l8 (core) | T1–T7, T9–T15 run in `ocui-core` without platform crates | `cargo nextest -p ocui-core` filter `totp`/`otp_auto` | planned |

## Threat & Probe Matrix

Tested first (build order: these rows before the happy paths).

| probe | expected | row |
| --- | --- | --- |
| P1's code reaching P2's prompt while P1's task waits | `Stale`, one P2 frame | T40 |
| Quit / Helper down / user Disconnect during the wait | no frame | T44, T45, T13 (Disconnecting row) |
| `Exited{AuthFailed}` before `TotpDone(Sent)` | still manual next | T37 |
| A late `TotpDone(SendFailed)` of an old attempt | no dialog | T13 |
| Username `totp` overwriting the TOTP item | impossible: account `-totp` | T9 |
| Corrupt / foreign record under `<id>:-totp` | `InvalidTotp` → dialog, no code | T7, T23, T38 |
| Keychain locked / denied on read | dialog | T24, T38 |
| Hostile paste shapes (§8b list + test-defined) | refused, no echo | T5 |
| Planted secret / code in logs, Debug, state, frames | absent | T6, T22, T25, T43 |
| Settings reading the secret back | no `get_totp` in any job | T31 |
| Endless auto loop after a rejected code | manual until `Connected` | T14, T36 |
| State matrix (security_sensitive): request × {manual, auto} × store result {Ok, NotFound, Locked, AccessDenied, InvalidTotp, Other} × send reply {Connecting, NotAwaiting, other, none} × token {live, stale} | each cell → its table outcome | T13, T38, T39, T40 |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| Settings Save (`set_totp`) | writes `<id>:-totp` | yes | T27 |
| `Remove TOTP` (`delete_totp`) | removes it | yes | T30 |
| `Forget password` (`delete_all_for_profile`) | removes it (prefix) | yes | T28 |
| Profile delete (`delete_all_for_profile`) | removes it | yes | T29 |
| Retry list `AllOf(id)` after a failed delete | removes it later | yes (existing rule, prefix) | T29 |
| Retry list `Password` / `Cookie` entries | never touch it | yes | T11 |
| Username change (`Move` / `DropOld`) | keeps it (per Profile, not per username) | yes | T32 |
| Duplicate | does not copy it (no credential call) | intended | KL 9 |
| Import (033) | no Keychain call | intended | — |
| Password prompt store (012) | `set` only | yes | T11 |
| Cookie keeper (008) | cookie calls only | yes | T11 |
| Reconnect driver | does not read the Keychain for codes; `AuthFailed` → `GaveUp` unchanged; with a TOTP stored a background reconnect's prompt is answered by the controller | yes | T33 (prompt from any connect path reaches the controller the same way) |
| 018 dialog `Send` / `Cancel` | unchanged; shown only on the `Dialog` effect | yes | T36, T38 |
| `CredentialError` closed tables (`keychain.rs` outcome, `settings_worker` kind, `cookies.rs`, `connect.rs`, `reconnect.rs`, `ui_model/text.rs`, `settings_model/text.rs`) | must place `InvalidTotp` | yes (compiler, exhaustive) | T12 |
| Every `CredentialStore` impl (`memory`, `KeychainStore`, `LazyStore`, test fakes in `menu_flow.rs`, `reconnect_flow.rs`, `support/recording.rs`, `reconnect_tests.rs`, `cookies.rs` ×2, `credentials/mod.rs` ×2) | must implement the four methods | yes (compiler, no default bodies) | — |
| `ControllerDeps` construction sites (`tray.rs`, 6 test files) | need `totp_clock` | yes (compiler) | — |

## Outbound order

- Keychain write (`set_totp`): the input is parsed into a `TotpSecret` in `SettingsState::save`
  before the `Job` exists; a refusal → no job → zero Keychain writes (T17). The worker writes only
  after the Profile write succeeded (T27). Errors: every `CredentialError` → `TotpSave.failed` →
  banner (T27).
- `ProvideOtp`: the stored record is re-parsed by `record::decode` (G3) before any code is
  computed; the code is computed and the token checked before the frame is encoded; the frame is
  encoded before the socket opens (018's `command_frame`). Reply outcomes: closed table (D10, T39).
- No job deadline other than the Helper's 60 s `OTP_WAIT`; the wait is at most 2999 ms and the
  token is checked after it.

## Known limits

1. Codes depend on the Mac's clock; a clock off by more than a period fails once, then the
   manual dialog takes over (task doc KL 1).
2. Anyone who can read the Keychain item (after the macOS prompt) can generate codes; a same-user
   process can also write a valid record (task doc KL 2).
3. Deviation from `--token-mode=totp` (task doc KL 3).
4. Every code prompt costs one Keychain read on a worker before the dialog opens, also for a
   Profile without a TOTP (`NotFound`); a pending macOS Keychain prompt delays the dialog (within
   the Helper's 60 s wait).
5. `otpauth` links with other query keys (`image`, `counter`, vendor keys) or percent-encoded
   values in `secret` / `algorithm` / `digits` / `period` are refused; the base32 key can be
   pasted instead.
6. The "one manual round" flag is kept in memory only: an Agent restart makes the Profile
   automatic again.
7. The HMAC crate's internal key-derived state (inner / outer pads) is not zeroized by this code;
   it lives for one `code_at` call.
8. The send gate is checked right before the frame is written; between that check and the Helper
   reading the frame a Tunnel change is not seen. Every Connect is sent by the Agent after its main
   thread has processed the previous Tunnel's end (the gate disarms first), so the window needs a
   Tunnel change the Agent did not start.
9. Duplicate does not copy the TOTP secret (the copy starts without one).

Each new limit (4–9) goes into the task doc §8 (Doc fix 5, for the orchestrator).

## Doc fixes

Task-doc rows are for the orchestrator (the implementer never edits the task doc); the rest are
made in the build commits.

| # | file:line | old | new |
| --- | --- | --- | --- |
| 1 | `docs/03-backlog/tasks/p02-auth-automation/019-store-a-totp-secret-and-answer-the-code-prompt-automatically.md` §2 (line 36) | `- Keychain (004): account \`<profile-id>:totp\`, data = a small serde record` | `- Keychain (004): account \`<profile-id>:-totp\` (a leading \`-\`, which no username can have), data = a small serde record` |
| 2 | same, AC3 (line 80) | `Saving stores exactly one Keychain item \`<profile-id>:totp\`;` | `Saving stores exactly one Keychain item \`<profile-id>:-totp\`;` |
| 3 | same, §4c (line 62) | `- Stored data: Keychain item \`<profile-id>:totp\` only;` | `- Stored data: Keychain item \`<profile-id>:-totp\` only;` |
| 4 | same, §2 (line 31) | `- a base32 key (spaces and \`-\` ignored, case-insensitive, 16–128 base32 chars after cleanup),` | `- a base32 key (leading/trailing whitespace trimmed, spaces and \`-\` ignored, trailing \`=\` dropped, case-insensitive, 16–128 base32 chars after cleanup; inputs over 1024 bytes refused),` |
| 5 | same, §8 Known limits (after item 3) | — | add items 4–9 of _Known limits_ above, verbatim |
| 6 | same, §2 (line 33) | `` `otpauth://totp/<label>?secret=…[&algorithm=…][&digits=…][&period=…]` link (only `` | `` `otpauth://totp/<label>?secret=…[&algorithm=…][&digits=…][&period=…][&issuer=…]` link (each key at most once, no other key; only `` |
| 7 | same, §9b (line 121) | `- 004's credential trait gains \`get/set/delete_totp\`;` | `- 004's credential trait gains \`get_totp\`, \`set_totp\`, \`delete_totp\` and \`has_totp\` (attribute-only lookup);` |
| 8 | same, §2 Agent (line 42) | `If that connect ends \`AuthFailed\`, the next attempt` | `If that connect ends \`AuthFailed\` or \`UnexpectedPrompt\`, the next attempt` |
| 8b | same, AC5 (line 85) | `- After an automatic code ends \`AuthFailed\`, the next attempt shows 018's dialog;` | `- After an automatic code ends \`AuthFailed\` or \`UnexpectedPrompt\`, the next attempt shows 018's dialog;` |
| 9 | `crates/core/src/credentials/mod.rs:1` | `where a Profile's VPN password and Session cookie are stored.` | `where a Profile's VPN password, Session cookie and TOTP secret are stored.` |
| 10 | `crates/core/src/credentials/mod.rs:4` | `Two kinds of item, both with service` | `Three kinds of item, each with service` (+ a third bullet: `the TOTP secret (task 019): one per Profile, account [\`AccountName::totp\`] (\`<profile id>:-totp\`), label [\`totp_label\`], data = the [\`crate::totp::record\`] JSON`) |
| 11 | `crates/core/src/credentials/mod.rs:45` | `/// Where Profile passwords and Session cookies are stored.` | `/// Where Profile passwords, Session cookies and TOTP secrets are stored.` |
| 12 | `crates/core/src/credentials/account.rs:1–2` | `` `<profile id>:-session-cookie` for the Session cookie (task 008). `` | `` `<profile id>:-session-cookie` for the Session cookie (task 008), and `<profile id>:-totp` for the TOTP secret (task 019). `` |
| 13 | `crates/core/src/settings_model/mod.rs:160` | `(its passwords and Session cookie).` | `(its passwords, Session cookie and TOTP secret).` |
| 14 | `crates/core/src/settings_model/mod.rs:1337` | `"Delete \"{}\"? Its saved password is removed too."` | `"Delete \"{}\"? Its saved password and TOTP secret are removed too."` |
| 15 | `crates/core/src/settings_model/mod.rs:1348` | `"Forget the saved password for \"{}\"? Its saved session is removed too."` | `"Forget the saved password for \"{}\"? Its saved session and TOTP secret are removed too."` |
| 16 | `crates/agent/src/runtime/lazy_store.rs:10` | `Each of its eight methods` | `Each of its twelve methods` |
| 17 | `crates/agent/src/platform/keychain.rs:2–4` | `Passwords and Session cookies (task 008) go through the same get / set / delete code; only the account, label and data rule differ.` | `Passwords, Session cookies (task 008) and TOTP records (task 019) go through the same get / set / delete code; only the account, label and data rule differ.` |
| 18 | `crates/agent/src/runtime/settings_worker.rs:24–25` | `` `Forget`: the retry list; `delete_all_for_profile(id)`; `has_password`. `` / `` `Status`: `has_password`. `` | `` `Forget`: the retry list; `delete_all_for_profile(id)`; `has_password`; `has_totp`. `` / `` `Status`: `has_password`, `has_totp`. `` + a `Save` sentence (`set_totp` after the plan, only when the form held a TOTP) + `RemoveTotp` line + "no job reads a TOTP secret (`get_totp`)" |
| 19 | `crates/agent/src/ui/settings_view.rs:15` | `The password field edits a [\`PasswordBuffer\`]` | `The password and TOTP secret fields each edit a [\`PasswordBuffer\`]` |
| 20 | `crates/agent/src/ui/controller.rs` module docs (after line 64) | — | a paragraph: TOTP auto-answer (`AutoOtp`, `totp_task`, the token, the dialog fallback table) |
| 21 | `docs/01-technical-specs/07-coding-standards/app.md:27` (layout, `crates/core/`) | `state machines (incl. the menu, Settings, password prompt and OTP dialog view models), config, IPC messages, parsers` | `state machines (incl. the menu, Settings, password prompt and OTP dialog view models, and the TOTP auto-answer state), config, IPC messages, parsers, the TOTP code generator` |
| 22 | `crates/core/Cargo.toml:3` (description) | `the credential-store port,` | `the credential-store port, the TOTP code generator and secret parser,` |
| 23 | `docs/00-requirements/03-requirements/requirements.md:148` (for the orchestrator) | `optionally store a TOTP secret in the Keychain and use \`--token-mode=totp\`` | unchanged text (it quotes the spec); the deviation stays recorded in the task doc §14; status per the orchestrator |

## Step-by-Step Instructions

1. Deps: add `hmac`, `sha1`, `sha2`, `data-encoding` to `[workspace.dependencies]` (reason
   comment: task 019 TOTP) and to `crates/core/Cargo.toml`; `make security` must stay clean.
2. Core `totp` (`mod.rs`, `input.rs`, `record.rs`, `tests.rs`): write T1–T8 red, then the code.
   Make `ipc::frame::NoGrow` `pub(crate)`.
3. Core `credentials`: `TOTP_ACCOUNT`, `AccountName::totp`, `totp_label`, trait methods,
   `InvalidTotp`, memory store; T9–T12 red → green; update the two in-module fakes.
4. Core `otp_auto` (`mod.rs`, `tests.rs`): T13–T15 red → green.
5. Core `settings_model` (`form.rs`, `mod.rs`, `text.rs`): T16–T22 red → green; update the
   existing prompt-text tests (T20).
6. Agent `platform/keychain.rs`, `runtime/lazy_store.rs`; every test fake (compiler list);
   T23–T25 red → green.
7. Agent `runtime/settings_worker.rs`: T26–T32 red → green.
8. Agent `runtime/totp.rs`, `runtime/mod.rs` (`UiMsg::TotpDone`), `ui/controller.rs`
   (`AutoOtp`, `ControllerDeps.totp_clock`), `ui/tray.rs` (`SystemTotpClock`): new
   `tests/totp_flow.rs` with a fake `TotpClock` (scripted `unix_millis` sequence; `sleep` records
   the duration, signals "entered" and awaits a test-released gate) — T40, T44, T45, T37 first,
   then T33–T39, T41–T43.
9. Agent `ui/settings_view.rs`: T46, T47.
10. Docs: _Doc fixes_ 9–22.
11. Quick runs: lint + format + types on touched files and the changed tests through
    `make x CMD="…"`, `make security`, `node scripts/claims-scan.mjs`.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G6 each have threat line, allow-list, default branch and the exact refusal (`TotpInputError` variant, `InvalidTotp`, `Stale`, manual `Dialog`); §8b shapes are T5 rows one by one (hotp, http, short secret, 10 KiB, secret twice, sha1 vs SHA3, digits 8&6) plus test-defined constructs |
| 2 Kinds | pass | closed lists written: parser rules (16 error kinds), query keys (5), algorithms (3), digits (2), period (1), `TotpOutcome` (5), rejected exit reasons (2, every other `ExitReason` named in T13), `TotpStatus` (3), `AutoEffect` (2). Searched `grep -n "pub enum ExitReason" -A40 crates/core/src/ipc/tunnel.rs`: AuthFailed, CertUntrusted, CertMismatch, CookieRejected, UnexpectedPrompt, OtpTimeout, Exited — all placed |
| 3 Locks | pass | no new lock. Existing: `KEYCHAIN_CALLS` (process-wide, keychain.rs) taken by the new adapter methods like the others; `MemoryCredentialStore` mutex. `AtomicU64` token is not a lock |
| 4 Tests | pass | AC1→T1/T2; AC2→T4/T5/T17; AC3→T9–T11/T23/T27–T30; AC4→T3/T33–T35; AC5→T13/T14/T36/T37; AC6→T24/T38; AC7→T6/T12/T15/T22/T25/T43/T47; §8 l1–2→T4; l3→T40/T41; l4→T48 N/A with reason; KL1→T36; §8b G1→T5, G2→T43; §9b→T11/T20/T36; §13 lines 1–8 each mapped (l8: T42, T51) |
| 5 Known limits | pass | the uncovered shapes (other otpauth keys, percent-encoded values), the unverified window of the send gate, memory-only manual flag, HMAC state, NotFound read cost, Duplicate → KL 4–9, and Doc fix 5 carries them into §8 |
| 6 Siblings | pass | `grep -rn "impl.*CredentialStore for" crates` → 11 impls (listed); `grep -rn "delete_all_for_profile\|AllOf" crates/agent/src` → Forget, Delete, retry list (rows); `grep -rn "InvalidCookie(_)" crates` → 7 closed tables (row); `grep -rln "ControllerDeps {" crates` → 7 sites (row); `grep -rn "OtpRequested" crates/agent/src` → controller + subscribe loop only |
| 7 Doc fixes | pass | searches: `grep -rn -i -E "passwords and session cookie\|Two kinds of item\|saved session is removed too\|saved password is removed too\|eight methods"` (rows 9–16), `grep -n ":totp"` in the task doc (rows 1–3), `grep -rn "Forget\`: the retry list"` (row 18), `grep -n "crates/core/" app.md` (row 21), `grep -n "FR-AUTH-001" requirements.md` (row 23) |
| 8 Outbound order | pass | input parsed before the job (zero writes on refusal, T17); stored record re-parsed before the code (G3); token checked before encode; reply table closed (T39) |
| 9 Stale text | pass | no open decision left without a _Built_ answer; round 1; Rust test idioms only; no contract in this project |
