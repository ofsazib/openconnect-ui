# 020 — development plan

Task: [Desktop] Single sign-on through the default browser (AnyConnect) · branch
`task/020-single-sign-on-through-the-default-browser-anyconnect` · run: quick ·
security_sensitive · plan review: yes.

## Decisions for plan review

The task doc leaves these open, or the current code forces a choice. _Built_ is what the build
does unless plan review rules otherwise.

| # | Question | Built | Alternative | Where it bites | Tests |
| --- | --- | --- | --- | --- | --- |
| D1 | Where does the "one implementation" of 005's pin check live (§9b)? `architecture.md` says `crates/core ← no OS crates`, and the ACL read needs `exacl`. | The whole check logic moves to core as `ocui_core::openconnect::pin::check_pinned_path(path, file, root_uid, lstat)` (`cfg(unix)`): it `lstat`s the file and its parent through the `lstat` callback and applies the existing `check_pinned`. Core also gets `FileMeta::from_std(&std::fs::Metadata, acl: bool)` (std only). Each binary's `platform/` keeps only the OS read: `symlink_metadata` + `exacl::getfacl(SYMLINK_ACL)` (about 8 lines; the Helper's `lstat` / `has_acl` / `to_meta` shrink to that). The Agent gains the `exacl` dependency (macOS target). | A new workspace crate `ocui-pinned` (exacl + the adapter) that both binaries depend on; that needs an `architecture.md` change and an ADR. | Helper `platform/openconnect.rs`, Agent `platform/sso.rs` | T22, existing Helper `openconnect_tests.rs` (unchanged rows) |
| D2 | Does the Agent also run `--version`? | No: the Agent runs 005's **file** checks on the openconnect copy only (not the vpnc-script, which `--authenticate` doesn't use), as §2 step 1 says ("root-owned, not writable"). | Run `--version` too (5 s more per sign-in, and the version runner would also have to move). | `platform/sso.rs` | Known limit 4 |
| D3 | "A v1 `profiles.toml` loads and is saved back as v2": does load write the file? | No. Load never writes (a read-only open stays write-free, Guard 3); a v1 file loads with `auth = password` on every Profile, and the **next save** writes `schema_version = 2` with `auth = "password"` on every Profile. | Write the v2 file at load. That adds a write on a path that has none today and a new failure mode at start. | `profile/codec.rs`, `profile/store.rs` | T1, T3 |
| D4 | Is `auth` required in a v2 file? | Optional; absent = `password` (§2 "default `password`"). `encode` always writes it. | Required in v2. | codec | T4 |
| D5 | Does `auth` go on the IPC wire (`ProfileWire`)? | No. The Helper doesn't use it, and `RawProfileWire` has `deny_unknown_fields`, so adding it would change the Helper's command set. A Profile decoded by the Helper has `auth = password`; the Helper never reads it. | Add an optional `auth` key to the wire. | `ipc/wire.rs` | T7 |
| D6 | "`COOKIE=` lines with shell metacharacters" are refused (§8b Guard 2), but 008's value rule lets `$`, `;`, `` ` `` etc. through. | The Agent's `--authenticate` line rule is 008's rule **plus** a closed set of refused bytes inside the quotes: space, `` ` ``, `$`, `;`, `\|`, `&`, `<`, `>`, `(`, `)`, `\`. openconnect's own quoting of a `'` (`'\''`) is refused by 008's rule (`'` is forbidden). 008's rule for the Helper's `--printcookie` path is unchanged. The cookie never reaches a shell (it goes to openconnect on stdin); this narrows what the Agent accepts from the gateway. | Exactly 008's rule (metacharacters inside the quotes pass, since a single-quoted shell word holds them literally). | `ocui_core::openconnect::sso` | T12 |
| D7 | Which cookie wins when stdout has more than one `COOKIE=` line? | The first line that passes the rule. A line that fails it is dropped and counted; reading goes on. (§8: "a `COOKIE=` line breaking 008's value rule → ignored; the process eventually exits → sign-in failed".) | Only the first `COOKIE=` line is considered. | `sso::SignInReader` | T11, T12, Known limit 5 |
| D8 | What happens to the child once the cookie is read? | It is killed at once (SIGKILL to its process group). openconnect's other lines are not needed. | Wait for it to exit by itself, with a deadline. | `runtime/sso.rs` | T13 |
| D9 | Does a user click on an SSO Profile try the stored cookie first? | No: a menu click on an SSO Profile always runs the browser flow (a user Connect never reads the cookie today, 008/009). Only the Reconnect policy uses the stored cookie. | Try the stored cookie first, then the browser. | controller | T35 |
| D10 | `Cancel sign-in` outcome. | A new `ConnectOutcome::SignInCancelled`: it ends the click like `Failed`, shows no notice and posts no `Couldn't connect` notification (`Failed` would post `Helper not running`). | Reuse `Failed`. | `ui_model`, `notify::refused_connect` | T30, T34 |
| D11 | Changing the protocol away from AnyConnect while `Single sign-on` is chosen in Settings. | `SetProtocol(p ≠ anyconnect)` also sets the choice back to `Password` (the SSO choice is then disabled with its note). | Keep `sso` and show a field error on Save. | `settings_model` | T38 |
| D12 | Is `username` still required for an SSO Profile? | Yes (001's rule is unchanged; `--authenticate` doesn't get it). | Optional for SSO; that needs a schema rule per `auth`. | Known limit 6 | — |
| D13 | Where is `Cancel sign-in` in the menu? | Its own item (`MenuId::CancelSignIn`, id `cancel_sign_in`), right after the status line while a sign-in runs; the Profile items stay disabled (the click is pending). | Relabel the Profile item, as `Cancel reconnect <name>` does. | `ui_model` | T30 |
| D14 | TOTP rows (019) in Settings. | 019 isn't merged; there are no TOTP rows to hide. The password, `Remember password` and `Forget password` rows are hidden for SSO Profiles. 019 must hide its own rows for SSO (Doc fixes). | — | settings | N/A row |

## Architecture & Design

### Core (OS-neutral, `ocui-core`)

- `profile::Auth` (new, `profile/auth.rs`): `Password` (default) | `Sso`; `as_str` = `password` /
  `sso`; `TryFrom<&str>` accepts exactly those two strings (else `Reason::NotInList`).
  `Field::Auth` (key `auth`). `ProfileInput.auth: Option<String>`. `ProfileFields` gains
  `auth: Auth`; `parse` reads it after `protocol` and refuses `Sso` with a protocol other than
  `Anyconnect` as `FieldError(Field::Auth, Reason::NotSupported)` (new `Reason`, text
  `not supported for this protocol`). `to_input` writes it back.
- `profile::SsoProfile` (new, in `model.rs`): `SsoProfile(PinnedProfile)`, private field; its one
  constructor `TryFrom<PinnedProfile>` passes only `auth == Sso && protocol == Anyconnect`, else
  hands the `PinnedProfile` back. `Debug` prints the id only.
- `profile::SCHEMA_VERSION = 2`. `codec`: `PROFILE_KEYS_V1` (the 8 keys of today) and
  `PROFILE_KEYS` (9 keys: `auth` after `protocol`). `migrate` arms (closed): `Some(1)` → v1 key
  lists (an `auth` key is `UnknownKey`), every Profile `auth = Password`; `Some(2)` → v2 key lists,
  absent `auth` = `Password`; every other version → `UnsupportedSchemaVersion`. `encode` writes
  `schema_version = 2` and `auth` on every Profile. The store is unchanged: a load error (any
  failing v1 migration included) → `ReadOnly`, no write.
- `openconnect::pin::check_pinned_path` (D1) and `FileMeta::from_std` (both `cfg(unix)`).
- `openconnect::sso` (new, pure):
  - `SSO_DEADLINE: Duration = 300 s`; `USER_AGENT = concat!("OpenConnect UI/", CARGO_PKG_VERSION)`;
    `EXTERNAL_BROWSER = "/usr/bin/open"`; `SSO_PATH = "/usr/bin:/bin:/usr/sbin:/sbin"`.
  - `AuthArgs` (private `[String; 8]`; `Debug` prints `AuthArgs(8 tokens)`) built only by
    `authenticate_args(&SsoProfile)`:
    `["--protocol=anyconnect", "--authenticate", "--external-browser=/usr/bin/open", "--non-inter",
    "--servercert=<pin>", "--useragent=OpenConnect UI/<version>", "--", "<server URL>"]` —
    the doc's §2 list. Inputs: the validated `Fingerprint` and `ServerUrl` only.
  - `SignInReader`: a `LineReader` (4096-byte lines) + the line rule (D6): a line that ended in
    `\n` (`LineEnd::Newline`), is `COOKIE='` + v + `'`, and v passes `check_cookie` and holds none
    of the D6 bytes → `SessionCookie::from_bytes(v)`. `feed(&[u8]) -> Option<SessionCookie>`
    returns the first cookie; `finish()` (EOF) drops a pending partial line; every other line is
    dropped and counted in `dropped_lines()`. Nothing here logs.
  - `SignInEnd` (closed): `Cookie(SessionCookie)`, `Exited` (stdout EOF, no cookie), `TimedOut`,
    `Cancelled`. `Debug` redacts the cookie.
- `reconnect`: `AttemptOutcome::SignInNeeded` and `GiveUpReason::SignInNeeded` (kind
  `SignInNeeded`, text `sign-in needed`); table row: `Attempting{id}` + `Outcome{id,
  SignInNeeded}` → `GaveUp(SignInNeeded, n)`. No other policy change (no SSO knowledge in the
  policy: the attempt task returns `SignInNeeded` for an SSO Profile, see Agent).
- `notify`: `Event::SignInNeeded{p}`, `NoticeKind::SignInNeeded` (`sign_in_needed`); table R2:
  `GaveUp{SignInNeeded}` gives `SignInNeeded{p}` in place of `Failed{p, text}`; table T:
  `Sign in again to <name>`, empty body. `refused_connect`: `SignInCancelled` → `None`.
- `ui_model`: `Notice::SignInFailed` (`Error: sign-in failed`, reason `sign-in failed`, kind
  `sign_in_failed`) and `Notice::SignInTimedOut` (`Error: sign-in timed out`, `sign-in timed out`,
  `sign_in_timed_out`), both `is_error`; `ConnectOutcome::SignInCancelled`;
  `ProfileEntry.auth: Auth`; `MenuId::CancelSignIn` (`cancel_sign_in`); `Effect::CancelSignIn(ClickId)`;
  `UiModel::on_sign_in_started(click)` sets `signing_in = Some(p)` only while the pending click is
  `Connect(p)` with that click id; cleared by that click's outcome (any). Status row (second, after
  `Starting`): `Signing in to <name> in your browser…`, icon `Connecting`. Item `Cancel sign-in`
  (enabled unless a Quit waits) after the status line. `AskPassword` sources 2 and 3 skip an entry
  whose `auth` is `Sso` (logged `password_prompt_skipped`, reason `sso`).
- `settings_model`: `Fields.auth: Auth`; `SettingsMsg::SetAuth(Auth)`; `SettingsView.auth:
  AuthView { choice, sso_enabled, note: Option<&'static str> }` with the note
  `Single sign-on is supported for AnyConnect only` when the protocol isn't AnyConnect;
  `remember`, `password` and `forget` are `false` for `auth == Sso`; `validate` returns no password
  for SSO and writes `auth`; `KeychainPlan::Forget { old }` (delete the password of `old`, the
  Session cookie stays) for a Save of an existing Profile whose baseline `auth` is `Password` and new
  `auth` is `Sso`; `SetProtocol(≠ anyconnect)` resets `auth` to `Password` (D11); `SetAuth(Sso)` with
  a non-AnyConnect protocol is ignored.

### Agent (`crates/agent`)

- `runtime/sso.rs` (new): the port and the task.
  - `trait Launcher: Send + Sync + 'static { fn launch(&self, args: &AuthArgs) -> Result<SignInChild, LaunchError>; }`
    (blocking: called in `spawn_blocking`). `LaunchError` (closed): `Unavailable(PinReason)`,
    `Spawn(io::ErrorKind)`.
  - `SignInChild { stdout: Box<dyn AsyncRead + Send + Unpin>, control: Box<dyn ChildControl> }`;
    `trait ChildControl: Send { fn kill(&mut self); }` (idempotent); `Drop for SignInChild` calls
    `kill`, so a dropped task (Quit, runtime shutdown) kills the child.
  - `sso_task(socket, profile: SsoProfile, launcher: Arc<dyn Launcher>, keeper, cancel:
    oneshot::Receiver<()>, deadline: Duration, result: ClickResult)`; steps and outcomes (closed
    table):

    | step result | outcome | Helper frame | keeper |
    | --- | --- | --- | --- |
    | `launch` → `Unavailable(_)` | `Notice(OpenconnectUnavailable)` | none | none |
    | `launch` → `Spawn(_)` or the blocking task failed | `Notice(SpawnFailed)` | none | none |
    | (after a launch) | `UiMsg::SignInStarted(click)` sent | — | — |
    | `Cancelled` (checked first: `biased` select) | `SignInCancelled`, child killed | none | none |
    | `TimedOut` (`deadline` from the launch) | `Notice(SignInTimedOut)`, child killed | none | none |
    | `Exited` (EOF, no valid cookie) | `Notice(SignInFailed)`, child killed | none | none |
    | `Cookie(c)` → child killed; frame encoded (`connect_frame(pinned, Secret::Cookie(c'))`) | encode error → `Failed` | none | none |
    | then `cancel.try_recv()` is `Ok` | `SignInCancelled` | none | none |
    | then | per `connect::outcome_of(reply)` (`Sent`, `AlreadyConnected`, `Notice(...)`, `Failed`) | one `Connect { Secret::Cookie }` | `UserConnect`, then `Issued{cookie}`, before the write |

    Log lines (closed): `sso_started` (id), `sso_ended` (id, end kind `cookie` / `exited` /
    `timed_out` / `cancelled` / `unavailable` / `spawn_failed`, `dropped_lines` count),
    `sso_openconnect_refused` (id, `PinReason` label). No line, outcome or error holds a cookie,
    a URL or an output line.
- `platform/sso.rs` (new, macOS): `PinnedLauncher { path, owner }`: `production()` =
  `paths::OPENCONNECT`, owner 0; `#[cfg(test)] in_dir(dir, owner)`. `launch`: `check_pinned_path`
  (D1) → `LaunchError::Unavailable(reason)` before anything runs; then `tokio::process::Command`:
  `env_clear()`, `PATH=/usr/bin:/bin:/usr/sbin:/sbin`, `current_dir("/")`, stdin and stderr null,
  stdout piped, `process_group(0)`, `kill_on_drop(true)`, the 8 `AuthArgs` tokens, no shell. Its
  `ChildControl::kill` = `killpg(SIGKILL)` + `Child::start_kill` (ESRCH ignored). A
  non-macOS stub returns `Unavailable(Stat)`.
- `runtime/reconnect.rs` `attempt_task`: an exhaustive `match profile.fields().auth()` first.
  `Sso` (closed table): `Auth::CookieFirst` → `get_cookie` in `spawn_blocking`: `Ok` →
  `Secret::Cookie`; `NotFound` / `InvalidCookie` → `SignInNeeded` (no socket); `Locked` →
  `KeychainLocked`; `AccessDenied` → `KeychainDenied`; `InvalidInput` / `Other` / blocking failure →
  `Failed(KeychainError)`; `Auth::Password` → `SignInNeeded` with no Keychain call and no socket.
  `Password` → today's code. `DriverDeps` has no `Launcher`: the policy can't start a browser by
  construction.
- `ui/controller.rs`: `ControllerDeps.launcher: Arc<dyn Launcher>`; `connect()` →
  `Route::Connect(pinned)` → `SsoProfile::try_from(pinned)`: `Ok` → `sso_task` (no
  `PasswordSource` read; the source is dropped), `Err(pinned)` → `connect_task` as today;
  `Route::Probe` unchanged (the probe and trust dialog first, §8). One sign-in slot
  `Option<(ClickId, oneshot::Sender<()>)>`; a second SSO spawn while it is `Some` → `false`
  (logged `sso_busy`). `Effect::CancelSignIn(click)` sends on the slot's sender when its click
  matches. `UiMsg::SignInStarted(click)` → `model.on_sign_in_started`. The click outcome clears the
  slot. `ask_password` refuses an SSO Profile (`password_prompt_skipped`, reason `sso`).
  `main.rs` builds `PinnedLauncher::production()`.
- `runtime/settings_worker.rs`: `KeychainPlan::Forget { old }` → `delete(id, old)` only
  (`NotFound` is done); no `delete_cookie`.
- `ui/settings_view.rs`: a labelled `Authentication` group with two radio buttons, `Password` and
  `Single sign-on (browser)`; the second disabled with the note when `!sso_enabled`; the password
  rows drawn only when the view enables them.
- `ui/tray.rs`: no change beyond rendering the new item from the `View` (items are generic).

### Helper

- `platform/openconnect.rs`: `check_file` calls `check_pinned_path` (D1); behaviour unchanged.

### Threads

| piece | thread |
| --- | --- |
| `UiModel`, `SettingsState`, controller | main thread |
| `launch` (lstat, ACL, spawn) | tokio blocking pool (`spawn_blocking`) |
| stdout read, deadline timer, cancel, frame write | tokio worker (`sso_task`) |
| `set_cookie` | the `cookie-keeper` thread (008) |
| `attempt_task` `get_cookie` | blocking pool |
| Settings `Forget` delete | `settings-worker` thread |

IPC: no new message. The Agent sends 008's `Connect { profile, secret: Cookie }`.

## Guards

| guard | mechanism | invariant | threat line | allow-list (closed) | default branch / unknown-construct test |
| --- | --- | --- | --- | --- | --- |
| G1 Agent-side process | by construction: `PinnedLauncher.launch` is the one spawn site and runs `check_pinned_path` first in the same function; `AuthArgs` has a private array and one builder taking `&SsoProfile` (validated `Fingerprint`, `ServerUrl`) | the Agent runs only the pinned, root-owned, non-writable copy with exactly the 8 tokens, no shell, env = `PATH` only | protects against a swapped / user-writable binary, a shell, flags from Profile text; not against a compromised root or the directories above the parent (005's limit) | file: regular, owner `root_uid`, no group/world write, no ACL; parent: directory, owner `root_uid`, no group/world write, no ACL; argv: the 8 tokens | `check_pinned` refuses every shape not on the list (005's tests); T22 adds a FIFO at the path (a kind the test makes) → `Unavailable(NotRegular)`; T8 compares the whole array (`assert_eq!` of 8 tokens), so any added token fails |
| G2 output | parsed check: `SignInReader` byte rule (prefix, quote positions, `check_cookie`, D6 set), `LineEnd::Newline` only | the only value taken from stdout is one cookie that passes the rule; no stdout byte is logged | protects against the gateway (through openconnect's stdout) injecting a malformed cookie, a cut line or text the Agent would log; not against a gateway that hands out a well-formed cookie of its own (Known limit 5) | `COOKIE='<v>'\n`, v per 008 minus the D6 bytes | every other line → dropped (counted); T12 includes a line made up in the test (`XCOOKIE='v'`, `COOKIE='v'#`) |
| G3 schema migration | parsed: `toml::de::DeTable` walk, closed key lists per version | v1 → v2 adds one field; a failing load writes nothing | protects against data loss at the version change | versions 1 and 2; v1 keys = 8, v2 keys = 9 | any other version → `UnsupportedSchemaVersion` → `ReadOnly`; T2 uses 0, 3, `i64::MAX`, a string |
| G4 SSO never asks or reads a password | by construction + exhaustive `match` on `Auth` | no password prompt, Keychain password read or password frame for an SSO Profile | protects against the prompt or a reconnect sending a password for a Profile the user set to SSO | `Auth::Password` paths only | `attempt_task` `Sso` arm has no password call (T26 counts 0 `get`); model skips `AskPassword` (T33); controller `ask_password` refuses (T37) |
| G5 policy never starts a browser | by construction: `DriverDeps` has no `Launcher` | a background reconnect can't open a browser | protects against an unattended browser window | — | T27 asserts no `Launcher` call (the controller's fake launcher count stays 0 across the driver run) |

## Test Table

| source | test | red → green assertion | status |
| --- | --- | --- | --- |
| AC1 v1 → v2 | T1 `codec_tests::v1_loads_with_password_auth_and_encodes_v2`, `tests/profile_store.rs::v1_file_is_saved_back_as_v2` | red: `SCHEMA_VERSION` 1 / no `auth`; green: decode of a 2-Profile v1 text gives `auth() == Password` for both; after `update` the file text starts `schema_version = 2` and holds `auth = "password"` twice | planned |
| AC1 v3 refused | T2 `codec_tests::versions_outside_1_2_are_refused`, `profile_store::v3_file_is_read_only_and_untouched` | 0, 3, `i64::MAX`, `"2"` → `UnsupportedSchemaVersion` / `WrongType`; store `add` → `ReadOnly`, bytes equal before/after | planned |
| §13 failing migration, Guard 3 | T3 `profile_store::failing_v1_migration_leaves_file_unchanged` | v1 with `auth = "sso"` (UnknownKey) and v1 with a bad `server_url` → `ReadOnly`; `add`, `update`, `delete` refused; file bytes and mtime unchanged | planned |
| D4, v2 keys | T4 `codec_tests::v2_auth_key_rules` | absent → Password; `"sso"` + anyconnect → Sso; `"SSO"`, `""`, `"oidc"` → `Invalid{auth, NotInList}`; `1` → `WrongType{auth}` | planned |
| app checklist proptest | T5 existing `codec_tests` proptest round trip extended with `auth` | encode→decode equality with both `Auth` values | planned |
| AC2 validation | T6 `model::tests::sso_needs_anyconnect` | each of `gp pulse nc f5 fortinet array` + `sso` → `FieldError(Auth, NotSupported)`; anyconnect + sso → Ok | planned |
| D5 wire | T7 `ipc::wire` test `auth_is_not_on_the_wire` | SSO Profile encodes with no `auth` key; a frame with `"auth":"sso"` → decode refused | planned |
| AC3 argv, §13, Guard 1 | T8 `openconnect::sso::tests::argv_is_exactly_the_closed_list` | `assert_eq!` of all 8 tokens for a Profile with username, auth group and timeout set; no token holds the username, auth group or a planted password/cookie; `--` at index 6, server last | planned |
| Guard 1 by construction | T9 `SsoProfile` try_from table + `compile_fail` doctests (tuple field private; `AuthArgs` field private) | Password Profile → `Err` (handed back); Sso anyconnect → Ok | planned |
| §8b `-x` server | T10 `sso::tests::dash_server_is_refused_and_url_is_after_double_dash` | `ServerUrl::try_from("-x")` Err; built argv token 6 == `--` | planned |
| AC4 cookie line, Guard 2 | T11 `sso::tests::first_valid_cookie_wins` | `HOST=`, `CONNECT_URL=`, `FINGERPRINT=`, `RESOLVE=` lines around `COOKIE='abc'` → one cookie `abc`; two valid lines → the first; fed in 1-byte chunks too | planned |
| §8b Guard 2 shapes, §8 bad cookie | T12 `sso::tests::refused_cookie_lines` (parametrized) | each of: unquoted, `'\''`, trailing text, double quotes, leading space, `export `, `XCOOKIE=`, empty, edge space, 0x01, 0xFF, each D6 byte, no `\n` at EOF, `\r` before `\n`, 4088-byte value (cut), a 1 MiB line → `None`, `dropped_lines` +1; 4087-byte value → cookie; a valid line after the 1 MiB line → cookie | planned |
| §8b 1 MiB line | T12 (row above) | reader buffer stays 4096 bytes | planned |
| AC4 deadline value | T15a `sso::tests::deadline_is_five_minutes` | `SSO_DEADLINE == Duration::from_secs(300)` | planned |
| AC3 + AC4 happy (fake launcher) | T13 `runtime::sso::tests::cookie_line_connects_with_the_cookie` | messages in order `SignInStarted(c)`, then `ConnectOutcome(c, Sent)`; the fake Helper socket got exactly one frame, `Connect` with `Secret::Cookie == abc` and the Profile id; keeper got `UserConnect` then `Issued{abc}`; fake child `kill` count ≥ 1 | planned |
| Outbound order, frame bound | T13b `runtime::sso::tests::largest_cookie_frame_fits` | the largest valid Profile + a 4096-byte cookie encodes to ≤ `MAX_FRAME_LEN` | planned |
| AC4 no cookie and exit | T14 `…::eof_without_cookie_is_sign_in_failed` | `Notice(SignInFailed)`; zero frames; keeper empty; killed | planned |
| AC4 deadline, §13 never exits | T15 `…::deadline_is_sign_in_timed_out` (deadline 50 ms injected, stdout never written) | `Notice(SignInTimedOut)`; zero frames; killed | planned |
| AC5 Cancel | T16 `…::cancel_kills_and_sends_nothing`, `…::cancel_and_cookie_ready_together_cancel_wins`, `…::cancel_after_cookie_before_write_sends_nothing` | `SignInCancelled`; zero frames; keeper empty; killed (each of the three orders, gated by the fake's stdout writer and the cancel sender) | planned |
| AC3 check failure | T17 `…::unavailable_binary_is_openconnect_unavailable`, `…::spawn_error_is_spawn_failed` | `Notice(OpenconnectUnavailable)` / `Notice(SpawnFailed)`; no `SignInStarted`; zero frames | planned |
| §8 bad cookie then exit | T18 `…::bad_cookie_then_eof_is_sign_in_failed` | `COOKIE='a b'` then EOF → `SignInFailed`; zero frames | planned |
| AC6 secrets, §13 planted | T19 `…::planted_cookie_and_lines_never_logged` (`capture_logs`) | over T13–T18 runs with `PLANTED-cookie-020`, `HOST=planted-host.example`, `FINGERPRINT=pin-sha256:PLANTED` → none in the captured logs, `Debug` of `SignInEnd`, `UiMsg`, `KeeperMsg`, `LaunchError`, `AuthArgs`; `sso_ended` line present with `end` and `dropped_lines` | planned |
| AC3 real process, §13 user/env | T21 `platform::sso::tests::fake_records_exact_argv_env_and_user` (macOS, fake-openconnect in `FakeDir`, `in_dir(pins, euid)`) | recorded argv == the 8 tokens; `env_without_coverage()` == `["PATH=/usr/bin:/bin:/usr/sbin:/sbin"]`; owner uid of the fake's `argv` record == `geteuid()`; `exe` == pinned path | planned |
| §8b Guard 1 shapes, §13 | T22 `platform::sso::tests::refused_binary_shapes_start_nothing` (parametrized) | symlink, owner ≠ required (required 0, file the user's), group-writable 0775, world-writable 0757, parent group-writable, missing, FIFO, ACL entry (`chmod +a`) → `Unavailable(<reason>)`; the fake's `records/` dir has no entry | planned |
| §4c Quit kills child | T23 `platform::sso::tests::dropping_the_child_kills_it`; T24 `runtime::sso::tests::runtime_shutdown_kills_the_child` (real launcher) | after drop / `shutdown_timeout`, the recorded pid is gone or a zombie (`ps -o stat=` empty or `Z…`) within `FAKE_WAIT` | planned |
| AC7 policy | T25 `reconnect::tests::sign_in_needed_gives_up` | `Attempting{p, n, CookieFirst}` and `{…, Password}` + `Outcome SignInNeeded` → `GaveUp(SignInNeeded, n)`; `kind()`/`text()` values | planned |
| AC7, AC8, Guard 4 | T26 `runtime::reconnect_tests::sso_attempt_closed_table` | per row: `Ok(cookie)` → one `Connect{Cookie}` frame; `NotFound`, `InvalidCookie` → `SignInNeeded`, no socket; `Locked`/`AccessDenied` → `KeychainLocked`/`KeychainDenied`; `Other` → `Failed(KeychainError)`; `Auth::Password` → `SignInNeeded`; fake store `get` (password) count 0 in every row | planned |
| AC7 `CookieRejected` end to end, §13 | T27 `runtime::reconnect_tests::sso_cookie_rejected_gives_up_and_notifies` | driver with an SSO Profile: `Exited{p, CookieRejected, was_connected: true}` → view `GaveUp(SignInNeeded, 1)`; one `UiMsg::Notice` titled `Sign in again to Work`; zero `Connect` frames with a password; no launcher (by construction) | planned |
| AC7 no cookie | T27b same driver, `Exited{p, Exited}` with no stored cookie | after the 2 s timer → `GaveUp(SignInNeeded, 1)`, notice | planned |
| 015 notice | T28 `notify::tests::sign_in_needed_notice` | R2 with `GaveUp{SignInNeeded}` → `Event::SignInNeeded{p}`; render title `Sign in again to Work`, body empty; `planted_values_never_in_text` covers it | planned |
| status text | T29 `ui_model::reconnect_tests::gave_up_sign_in_needed_text` | `Error: sign-in needed — gave up after 1 attempt` | planned |
| §4c menu states | T30 `ui_model::tests::sign_in_status_and_cancel_item` | after click + `on_sign_in_started(c)`: status `Signing in to Work in your browser…`, icon `Connecting`, `cancel_sign_in` enabled, Profile items disabled; click → `[Effect::CancelSignIn(c)]`; outcome `SignInCancelled` → `Disconnected`, no item; `Notice(SignInFailed)` → `Error: sign-in failed`, icon `Error`; `Notice(SignInTimedOut)` → `Error: sign-in timed out` | planned |
| §8 two quick clicks (concurrency) | T31 `ui_model::tests::second_click_while_signing_in_does_nothing`; T31b `controller` test with a gated fake launcher: two `Menu(profile)` messages while `launch` is blocked on a barrier | one `Connect` effect / one `launch` call; second click → no effect | planned |
| stale SignInStarted | T32 `ui_model::tests::sign_in_started_of_another_click_is_ignored` | wrong click id → status unchanged | planned |
| AC8 no prompt | T33 `ui_model::prompt_tests::no_password_prompt_for_sso` | `Exited{p, AuthFailed}` after a menu Connect of an SSO entry, and `GaveUp{AuthFailed}` → no `AskPassword` | planned |
| menu id | T33b `action` tests | `cancel_sign_in` parses and displays both ways; `cancel_sign_in ` / `Cancel_sign_in` → `None` | planned |
| table C | T34 `notify::tests::refused_connect_sign_in_rows` | `SignInCancelled` → `None`; `Notice(SignInFailed)` → `("sign_in_failed", "sign-in failed")`; `Notice::ALL` has 10 | planned |
| §8 no pin first | T35 `controller` test `sso_without_pin_probes_first_then_signs_in` | Profile without pin → probe frame sent, launcher count 0; after `Pinned` → launcher count 1; Profile with pin → launcher count 1, fake store password `get` count 0 | planned |
| AC5 via the menu | T36 `controller` test `cancel_sign_in_item_kills_the_child` | `Menu("cancel_sign_in")` → fake child killed; outcome `SignInCancelled`; zero frames | planned |
| AC8 prompt guard | T37 `controller` test `password_prompt_never_opens_for_sso` | `AskPassword` for an SSO Profile → prompt view `None` | planned |
| UI thread, §13 | T37b `controller` test `launch_runs_off_the_main_thread` | the fake launcher records its thread name ≠ the test thread; `handle(Menu(..))` returns while `launch` is held on a barrier | planned |
| AC2 Settings disabled, §13 | T38 `settings_model::tests::auth_choice_by_protocol` | AnyConnect → `sso_enabled`, note `None`; each other protocol → `sso_enabled == false`, note == `Single sign-on is supported for AnyConnect only`; `SetAuth(Sso)` then ignored; `SetProtocol(Gp)` while Sso → choice `Password` | planned |
| AC8 rows hidden | T39 `settings_model::tests::sso_hides_password_rows` | `remember`, `password`, `forget` false; `FormEdit.password` is `Show`; `validate` → `password: None`, `input.auth == Some("sso")` | planned |
| §8 password → SSO | T40 `settings_model::tests::switch_to_sso_forgets_password`, `settings_worker` test `forget_deletes_password_keeps_cookie` | plan kind `Forget{old}`; worker: one `delete(id, old)`, zero `delete_cookie`, cookie still `get_cookie` Ok | planned |
| Accessibility | T41 `ui::settings_view` kittest `authentication_choice_is_labelled` | the group label `Authentication` and both radio labels are in the accesskit tree; the SSO radio disabled for `gp` | planned |
| import sibling | T43 `settings_model::import_tests` row | imported Profiles have `auth() == Password` | planned |
| Debug redaction | T42 `sso::tests::debug_prints_no_value` | `SsoProfile`, `AuthArgs`, `SignInEnd::Cookie` `Debug` hold no server, pin or cookie | planned |
| §9b 005 shared check | existing Helper `openconnect_tests.rs` | unchanged rows pass after `check_file` calls `check_pinned_path` | planned |
| general: Roles / Deny by default | N/A — single-user desktop app; no new entry point with roles (the Helper's peer check is unchanged) | — | N/A — no roles |
| general: Helper command set | N/A — no new or changed Helper command (008's `Connect{Cookie}` reused) | — | N/A — no command change |
| general: Validate at boundary | T4, T12, T33b | new inputs: `auth` key, `--authenticate` stdout, menu id | planned |
| general: OS events sleep/wake | N/A — §4c: no Tunnel during sign-in, 014 doesn't apply | — | N/A — no Tunnel during sign-in |
| general: second instance | N/A — unchanged | — | N/A — not touched |
| §9b 019 rows | N/A — 019 not merged; no TOTP rows exist (D14) | — | N/A — 019 not merged |
| §8 MFA in the browser | N/A — happens in the user's browser; the Agent only reads stdout (T11, T13) | — | N/A — browser-side |
| QA (§11) real gateway | human QA | — | N/A — needs a real SSO gateway (human-run) |
| Claims | claims list in the round log | each line cleared | planned |

## Threat & Probe Matrix

| probe | expected | test |
| --- | --- | --- |
| Cancel and cookie line ready in the same poll | cancel wins (`biased`), nothing sent | T16 |
| Cancel after the cookie is read, before the frame write | `try_recv` sees it: nothing sent | T16 |
| Cancel during the frame write | the frame goes; the Tunnel starts; the user can Disconnect (Known limit 7) | — |
| Two clicks before the first `SignInStarted` | the pending click disables the items; the controller slot refuses a second spawn | T31, T31b |
| Quit / runtime shutdown mid sign-in | child killed by `Drop` + `kill_on_drop` | T23, T24 |
| Helper down during sign-in | the sign-in goes on; the Connect then fails → `Failed` → link state shows `Helper not running` | T13 variant (socket absent) |
| The Profile edited or deleted during sign-in | the task connects with the copy it started with (as `connect_task` does today) | Siblings row |
| A cookie line of 4096+ bytes | cut → refused → `SignInFailed` at EOF | T12 |
| A child that never closes stdout | the deadline ends it | T15 |
| A grandchild (`/usr/bin/open`) holding stdout | the deadline / cancel kills the group (`killpg`) | T23 (group kill) |
| Binary swapped between check and spawn | not possible for the user: parent is root-owned, not writable (G1) | T22 parent rows |
| Planted secrets in logs | none | T19 |
| Reconnect after `CookieRejected` for SSO | `GaveUp(SignInNeeded)`, no browser, no password read | T26, T27 |
| State matrix: `signing_in` × link `Starting`/`Down`/`Up(Idle)`/`Up(Exited)` × Quit waiting | sign-in row wins over `Down`; `Cancel sign-in` disabled while a Quit waits | T30 (parametrized over link states) |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `ProfileStore::add/update/duplicate/add_many/delete` | write `profiles.toml` | yes: `encode` writes v2 for all | T1, T3 |
| `Job::Pin` (013) `update` | writes `profiles.toml` | yes (goes through `update` → `encode`) | T1 |
| Import (033) `add_many` | new Profiles | yes: `auth = None` → Password | T43 |
| `ProfileWire` (IPC) | carries a Profile | yes (D5: no `auth`) | T7 |
| `connect_task` | sends `Connect` | yes: not reached for SSO (controller routes) | T35 |
| password prompt `Connect` (012) | sends `Connect{Password}` | yes: prompt never opens for SSO | T33, T37 |
| `attempt_task` | sends `Connect` | yes: SSO arm | T26 |
| `probe_task` (013) | Helper probe | unchanged; runs before SSO when no pin | T35 |
| cookie keeper `Issued` from Helper `CookieIssued` | stores the cookie | unchanged; SSO adds the Agent-side `Issued` | T13 |
| keeper `Rejected` / `UserDisconnect` | deletes the cookie | unchanged: an SSO cookie is deleted on Disconnect and on `CookieRejected` | existing 008 tests |
| Settings `Forget password` / Profile delete | deletes Keychain items | unchanged; `Forget` plan added for the switch | T40 |
| `AskPassword` sources 1–3 | password prompt | 1 can't happen for SSO; 2, 3 skipped | T33 |
| Profile edited / deleted during sign-in | — | the task's copy is used | Known limit 8 |
| 018 OTP dialog (`OtpRequested`) | asks the user for a code | yes: every SSO Connect is a cookie Connect, and 018 tears down any prompt in a cookie Connect (`UnexpectedPrompt`) | existing 018 tests |

## Outbound order

- External writes of an SSO connect: the child process (spawn), the Keychain `set_cookie`, the
  Helper `Connect`. Order: `SsoProfile` and `AuthArgs` are built from the stored Profile **before**
  `launch`; after the cookie, the whole frame is encoded **before** the keeper's `UserConnect` /
  `Issued` and the socket write. An encode error → `Failed`, zero Keychain writes, zero frames.
  The error can't be reached with valid input (a validated Profile + a 4096-byte cookie fit in
  64 KiB); T13b `runtime::sso::tests::largest_cookie_frame_fits` asserts the largest Profile plus
  a 4096-byte cookie encodes under `MAX_FRAME_LEN`, and the encode-error branch has the same
  shape as `connect_task`'s (no keeper message before it).
- Helper replies: per `connect::outcome_of` (closed table, 009/013).
- One deadline (5 min from the launch) covers the whole read; the frame write uses 009's client
  timeouts.

## Known limits

1. SSO only for AnyConnect (gap 9).
2. The browser runs as the user (task doc §8 Known limit 2).
3. A background reconnect can't sign in; an expired SSO session needs a click (§8 Known limit 3).
4. The Agent doesn't run `--version` (D2); the pinned copy is the one `make helper-install` made,
   which the Helper version-checks on every Connect.
5. The first cookie that passes the rule is used (D7); a well-formed cookie a gateway prints in a
   message line on stdout before the real one would be taken; the Helper's Connect then gets
   `CookieRejected` from that gateway.
6. `username` stays required for SSO Profiles (D12).
7. A `Cancel sign-in` during the `Connect` frame write doesn't stop that Connect.
8. A Profile edited or deleted while its sign-in runs: the sign-in uses the Profile as it was at
   the click.
9. A cookie value longer than 4087 bytes in the `--authenticate` line is refused (the line reader's
   4096-byte cap).
10. `/usr/bin/open` runs with an environment holding only `PATH`; that it opens the default browser
    with no `HOME` is unverified here (QA §11).
11. openconnect's stderr is not read (null); its messages during sign-in are not logged.
12. A gateway cookie whose value holds a space or one of `` ` $ ; | & < > ( ) \ `` is refused; that sign-in ends as `sign-in failed`.
13. The `HOST=` and `CONNECT_URL=` lines are ignored: the Connect goes to the Profile's server URL, so a gateway that load-balances the sign-in to another host may reject the cookie (`CookieRejected`).
14. The cookie is stored before the Helper answers the Connect; when that Connect fails, the cookie stays in the Keychain until the next sign-in, Disconnect or `CookieRejected` replaces or deletes it.

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| `docs/03-backlog/tasks/p02-auth-automation/020-single-sign-on-through-the-default-browser-anyconnect.md` §2 step 2 | `argv (closed list): --protocol=anyconnect … -- <server URL>;` | unchanged text, plus after it: `(8 tokens)` |
| same, §2 step 4 (line 44) | `parse its stdout for \`COOKIE='<v>'\` (008's value rule)` | `parse its stdout for \`COOKIE='<v>'\` (008's value rule, and the value also refuses space and \`` ` $ ; \| & < > ( ) \ ``; the first line that passes wins; the child is then killed)` |
| same, §8b Guard 2 (line 124) | `Allow-list: exactly 008's \`COOKIE='<v>'\` rule;` | `Allow-list: 008's \`COOKIE='<v>'\` rule minus the bytes space \`` ` $ ; \| & < > ( ) \ ``;` |
| same, §6 AC1 (line 83) | `A v1 \`profiles.toml\` loads and is saved back as v2` | `A v1 \`profiles.toml\` loads (no write at load) and is saved back as v2 on the next save` |
| same, §6 AC5 (line 93) | `` `Cancel sign-in` kills the child; nothing is sent (FR-AUTH-002). `` | `` `Cancel sign-in` kills the child; nothing is sent; no notice and no `Couldn't connect` notification (FR-AUTH-002). `` |
| same, §2 Settings (lines 33–34) | `SSO disabled for non-AnyConnect Profiles with the note \`Single sign-on is supported for AnyConnect only\`;` | same, then ` changing the protocol away from AnyConnect while Single sign-on is chosen sets the choice back to Password;` |
| same, §2 Reconnect (line 49) | `clicking the Profile in the menu starts the browser flow` | same, then ` (a menu click always runs the browser flow; only the Reconnect policy uses the stored cookie)` |
| same, §9b | `018/019's rows are hidden for SSO Profiles.` | `the password, Remember password and Forget password rows are hidden for SSO Profiles; 019 (not merged) hides its TOTP rows for SSO.` |
| same, §8 Known limits | (3 items) | add items 4–14 of _Known limits_ above (and plan review finding 1's SIGKILL limit), with the `(Dn)` references removed |
| `docs/01-technical-specs/01-architecture/architecture.md:26` (`crates/agent → core (user process, main-thread event loop)`) | `crates/agent    → core          (user process, main-thread event loop)` | `crates/agent    → core          (user process, main-thread event loop; runs the pinned openconnect --authenticate as the user for SSO, task 020)` |
| `architecture.md` `profiles.toml` bullet | `versioned serde with a migration per old version` | `versioned serde (schema_version 2; the v1 → v2 migration adds auth, task 020) with a migration per old version` |
| `docs/01-technical-specs/05-security/threat-model.md:22-23` | `Helper → openconnect (child, stdin/stdout);` | `Helper → openconnect (child, stdin/stdout); Agent → openconnect --authenticate (child, as the user, stdout only; task 020);` |
| `docs/01-technical-specs/07-coding-standards/app.md` _Security_ | `Any external program the app or helper runs is found at a pinned absolute path, checked (owner, permissions, signature where it has one) before use` | same, plus: `The Agent runs one: the pinned openconnect copy with --authenticate for SSO (task 020), after the same file check as the Helper (ocui_core::openconnect::pin::check_pinned_path), env PATH only, stdin and stderr null, its own process group, killed when its task ends.` |
| `crates/core/src/profile/mod.rs` module docs | `` (`schema_version = 1`, `[[profile]]` tables) `` | `` (`schema_version = 2`, `[[profile]]` tables; v1 files are migrated on load) `` |
| `crates/core/src/profile/codec.rs` module docs | `the eight keys of [`PROFILE_KEYS`]` | `the nine keys of [`PROFILE_KEYS`] (v2) or the eight of [`PROFILE_KEYS_V1`] (v1)` |
| `codec.rs` `migrate` docstring | `version 1 is read as is; every other version is refused` | `version 2 is read as is, version 1 is migrated (every Profile gets auth = password); every other version is refused` |
| `codec.rs` `encode` docstring | `` `schema_version = 1` `` | `` `schema_version = 2` `` |
| `crates/core/src/ipc/wire.rs` module docs | `the keys of profiles.toml: required … optional auth_group, reconnect_timeout_secs, server_fingerprint` | add: `; never auth (the Helper doesn't use it; task 020)` |
| `crates/core/src/ui_model/mod.rs` status table | (rows) | add the row `` signing in (task 020) | `Connecting` | `Signing in to <name> in your browser…` `` after `Starting` |
| `crates/core/src/ui_model/action.rs` docs | `` `status`, `note`, … `quit` `` | add `` `cancel_sign_in` `` |
| `crates/core/src/reconnect/mod.rs` table | `NoPassword / KeychainLocked / KeychainDenied / NoFingerprint (task 013) → GaveUp(that, n)` | add `/ SignInNeeded (task 020)` |
| `crates/core/src/notify/mod.rs` tables R2, T | (rows) | R2: `GaveUp{SignInNeeded}` → `SignInNeeded{p}`; T: `` `SignInNeeded{p}` | `Sign in again to <name>` | empty `` |
| `crates/agent/src/runtime/reconnect.rs` attempt table | (rows) | add the `Sso` rows of _Architecture_ |
| `crates/agent/src/runtime/cookies.rs` docs | `Task 009 wires the callers: …` | add: `Task 020: an SSO sign-in sends UserConnect, then Issued with the cookie it read.` |
| `crates/agent/src/ui/controller.rs` docs | (trust paragraph) | add: `An SSO Profile's Connect (SsoProfile) runs sso_task instead of connect_task and never reads a password; one sign-in runs at a time (the slot refuses a second, logged sso_busy); Cancel sign-in sends on the slot's cancel for its click (task 020).` |
| `crates/helper/src/platform/openconnect.rs` docs | `through the pure rule [`ocui_core::openconnect::check_pinned`]` | `through [`ocui_core::openconnect::pin::check_pinned_path`] (shared with the Agent, task 020)` |
| `crates/core/Cargo.toml` description | `… the openconnect argument builder and output parser …` | add `, the SSO --authenticate argv and output rule` |

## Step-by-Step Instructions

1. Core profile: `profile/auth.rs` (`Auth`), `Field::Auth`, `Reason::NotSupported`, `ProfileInput.auth`,
   `ProfileFields.auth` + parse rule, `SsoProfile`; tests T6, T9. Fix `FormField::of`,
   `field_text` exhaustive matches.
2. Codec: `SCHEMA_VERSION = 2`, `PROFILE_KEYS_V1`, `migrate` arms, `decode_profile` per key list,
   `Record.auth`, encode; tests T1–T5; update existing fixtures (`schema_version = 1` texts in
   `codec_tests.rs`, `tests/profile_store.rs` stay as v1 inputs; expected encoded texts become v2).
3. Wire: drop `auth` (D5); T7.
4. Pin: `check_pinned_path`, `FileMeta::from_std`; Helper `check_file` uses it; Helper tests stay
   green.
5. `openconnect/sso.rs`: constants, `AuthArgs`, `authenticate_args`, `SignInReader`, `SignInEnd`;
   T8, T10–T12, T15a, T42.
6. Reconnect core: `SignInNeeded` outcome/reason + row; T25. Notify: event, kind, R2, T, table C;
   T28, T34.
7. UI model: notices, `SignInCancelled`, `ProfileEntry.auth`, `MenuId::CancelSignIn`,
   `Effect::CancelSignIn`, `on_sign_in_started`, status row, item, `AskPassword` skip; T29–T33b.
8. Settings model: `Fields.auth`, `SetAuth`, `AuthView`, hidden rows, `validate`, `Forget` plan,
   `SetProtocol` reset; T38–T40, T43.
9. Agent `runtime/sso.rs`: `Launcher`, `SignInChild`, `ChildControl`, `LaunchError`, `sso_task`;
   `UiMsg::SignInStarted`; T13–T19, T24 (in-test fake launcher with `tokio::io::duplex`).
10. Agent `platform/sso.rs`: `PinnedLauncher`; `exacl` dependency (macOS); T21–T23.
11. `attempt_task` SSO arm; T26, T27, T27b.
12. Controller: deps, routing, slot, cancel, `SignInStarted`, prompt guard; `main.rs`; T31b,
    T35–T37b. Settings worker `Forget`; T40.
13. `settings_view.rs`: Authentication group; T41.
14. Docs per _Doc fixes_ (code docstrings and the spec files listed; the task doc rows go to the
    orchestrator).
15. Run the touched tests, lint and types (`make x CMD="…"`), then the final writing run
    (`make test`), round log.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G5 each have a threat line, closed allow-list, refusing default and the exact refusal (`Unavailable(PinReason)` → `Error: openconnect unavailable`; dropped line → `Error: sign-in failed` at EOF; `UnsupportedSchemaVersion` → read-only; `SignInNeeded`); each §8b shape is a T12 / T22 row |
| 2 Kinds | pass | closed lists: `Auth` (2), migrate versions (1, 2; else refused), `SignInEnd` (4), `LaunchError` (2), sso_task outcome table, attempt `Sso` table (6 rows, exhaustive `match` on `CredentialError` and `Auth`), D6 byte set (11). Searched `grep -rn "match .*auth\|CredentialError::" crates/agent/src/runtime` for every place that branches on a credential kind: `connect.rs` (password only, not reached for SSO), `reconnect.rs` (gains the arm) |
| 3 Locks | N/A — no lock added; the sign-in slot is main-thread state, the keeper is 008's single thread | — |
| 4 Tests | pass | every AC (8), §8 item (5 + limits), §8b shape (Guard 1: 3 + kinds; Guard 2: 3; Guard 3), §9b item (5), §13 line (9) has a row above |
| 5 Known limits | pass | 11 items, each also a task-doc §8 Doc fixes row; unverified constant (`/usr/bin/open` env) is item 10 |
| 6 Siblings | pass | `grep -rn "fn add\|fn update\|add_many\|fn duplicate" crates/core/src/profile/store.rs` (5 writers), `grep -rn "Request::Connect\|connect_frame" crates/agent` (`connect.rs`, `reconnect.rs`, `prompt` via `connect`), `grep -rn "set_cookie\|delete_cookie" crates/agent` (`cookies.rs`, `settings_worker.rs`), `grep -rn "AskPassword" crates/core/src/ui_model` (3 sources), `grep -rn "ProfileWire" crates/core/src` (wire) — each a row |
| 7 Doc fixes | pass | searches: `grep -rn "schema_version = 1\|SCHEMA_VERSION\|eight keys" crates docs/01-technical-specs` (codec, mod.rs; marker.rs is `reconnect.toml`, not touched); `grep -rn -i "runs openconnect\|external program" docs/01-technical-specs` (app.md _Security_, architecture.md, threat-model.md); `grep -rn "018/019" docs/03-backlog/tasks/p02-auth-automation/020-*.md` (§9b); `grep -rn "check_pinned" crates` (helper docs) — each a row |
| 8 Outbound order | pass | build + render before launch; encode before keeper and socket; deadline from launch; frame-size row |
| 9 Stale text | pass | no "open decision" left outside the D table, which plan review rules on; round 1; Rust idioms only; no contract commit (the project has none) |
