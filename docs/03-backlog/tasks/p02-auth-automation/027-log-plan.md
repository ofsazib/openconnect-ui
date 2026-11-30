# 027 — development plan

run: quick · task: 027 · branch: task/027-live-traffic-counters-and-connection-history · round: 1 (build)

refresh: rechecked against HEAD ce8df86 (origin/dev df68315 merged: tasks 020, 025, 026 are new
since the first plan, 4aef267; 013–019 were already in its base 7c21004) and the domain ruling on
D1 (`027-log-orch.md`, 2026-11-30 10:56).

## Decisions for plan review

Each is a choice the task doc leaves open or gets wrong; the plan builds on it. A ruling against
one changes only the rows named.

| id | decision | why | rows it drives |
| --- | --- | --- | --- |
| D1 | `end` of a session that ends by a drop (`Exited{was_connected: true}`) is decided by what the Reconnect policy does next: it reconnects the same Profile → `Reconnected`; it gives up → `GaveUp(<reason kind>)`; it does not start a run, or its run ends without a `Connected` (Cancel, user Connect/Disconnect, Profile gone) → `Dropped`. `Disconnected` = ended by a teardown ending `Idle`; `Suspended` = ended `Suspended`; `AgentQuit` = open at Agent quit. openconnect's own reconnect (no `Exited`) is not a session end (§8); `Reconnected` is only for the Agent's Reconnect policy after an `Exited`. A user step that ends the policy's run (Connect, Disconnect, `Cancel reconnect`: every policy state a pending drop can be in goes `Idle` on each, `reconnect/mod.rs` tables) reaches the tracker from the controller in the same call that sends it to the driver (`Controller::user_step`), so a user Connect of the same Profile ends the dropped session `Dropped` whatever order the driver's `Reconnect(None)` and the Helper's `Connected` arrive in. **Domain ruling (2026-11-30): D1 is right.** | The closed list has `Dropped`, `Reconnected` and `GaveUp(reason kind)` side by side; only this reading gives each a distinct, reachable meaning ("how each ended"). §11 already carries the domain's wording (DF1, applied). | T20–T34, T39, T60, T60b |
| D2 | Interface counters come from `getifaddrs` through `libc` in a new `platform/ifstats.rs` that allows `unsafe` (ADR 0009, mirroring ADR 0006/0007; 0008 is the vpnc wrapper's, task 025). macOS `getifaddrs` `AF_LINK` entries carry `struct if_data` with **32-bit** `ifi_ibytes`/`ifi_obytes` (libc 0.2.191 `apple/b64` `if_data`), not `if_data64`; the tracker uses delta arithmetic modulo 2³² (§8's second option). | `nix::ifaddrs` (safe) drops `ifa_data`; `sysctl NET_RT_IFLIST2` (64-bit) needs more `unsafe` (variable-length `if_msghdr2` walking); a new crate (`sysinfo`) brings a dependency tree for one read. `libc` is already in `Cargo.lock` (0.2.191). §10's "`if_data64` via `getifaddrs`" is wrong: Doc fix DF2. | T01–T08, T70 |
| D3 | Units are decimal (1 KB = 1000 B, as Finder shows sizes); `B` is a whole number (`999 B`), `KB`/`MB`/`GB` have one decimal, rounded half up; a value that rounds to 1000.0 of a unit moves to the next unit (`999 950` → `1.0 MB`); `GB` is the last unit. | §2 says "B/KB/MB/GB, one decimal" without a base; a byte has no fraction. Doc fix DF3. | T09–T11 |
| D4 | `history.jsonl` starts with one header line `{"version":1}` (app.md _Config and data_: versioned serde files); the six-field record schema is unchanged. A missing or unparsable header counts as one skipped line and the records are read as version 1; a parsed header of another version refuses the file (`UnknownVersion`: not read, not written; `Clear History` replaces it). | The app.md rule needs a version; putting it in a record would add a seventh field to §2's closed list. | T40–T47 |
| D5 | The Settings window gets a tab bar `Profiles` / `History` (a `Panel::top("settings_tabs")` drawn before `settings_general` in `settings_view::draw`). `Profiles` holds everything the window shows today, unchanged: the General section (task 021), the banner, the Profile list, the editor (with its password, TOTP secret (019), Routing (025) and DNS (026) sections), the prompts and the import sheet (033). `History` holds the table, `Clear History` and its confirm. The History tab reads the file each time it is selected and after a clear. | 011's window has no tabs today; §2 asks for "a `History` tab". | T50–T58 |
| D6 | The counter line's label is exactly `—` while connected with no reading yet or when the last reading found no interface; otherwise `↓ <in>  ↑ <out>` (two spaces). | AC2 "the line shows `—`". | T12–T15 |
| D7 | History table texts (closed): Profile = the Profile's name, or `deleted Profile` when no saved Profile has the id; Start = local `YYYY-MM-DD HH:MM` (the Mac's time-zone offset at that instant, read on the worker through `NSTimeZone`, safe `objc2-foundation` calls); Duration = `ended_at − started_at`: `<s>s` below 60 s, `<m>m` below 1 h, else `<h>h <m>m`; ↓/↑ = D3's text; End = `Disconnected`, `Dropped`, `Reconnected`, `Gave up: <GiveUpReason::text()>`, `Suspended`, `Agent quit`. | §2 lists the columns, not their texts. | T52–T54 |
| D8 | The 5 s refresh is a deadline of the main loop (`Controller::next_deadline`, only while the tracker holds an open session); at it the controller queues a counter read on the `history-worker` thread; the reading comes back through the `UiSink` (the event-loop proxy). History writes run on the same thread. | §4c: reads and writes on a worker, menu refresh through the proxy; the tracker is a pure state machine like `UiModel`, so it lives with it on the main thread and never blocks. | T16–T19, T63 |

## Architecture & Design

### `ocui-core` (OS-neutral; tests run on any Unix)

- **`ocui_core::traffic`** (new, `crates/core/src/traffic/mod.rs`, tests in `traffic/tests.rs`):
  - `IfEntry { name: String, addrs: Vec<IpAddr>, counters: Option<RawCounters> }` — one interface as the platform reports it; `RawCounters { rx: u32, tx: u32 }`.
  - `IfName` — newtype; `IfName::parse(&str) -> Option<IfName>` passes exactly `utun` followed by 1..=5 ASCII digits (closed allow-list; everything else `None`).
  - `IfSample { name: IfName, counters: RawCounters }`; `Debug` prints name and counters only.
  - `trait InterfaceTable: Send + Sync { fn entries(&self) -> Result<Vec<IfEntry>, IfError>; }` — the port; `IfError` (closed: `Os(i32)`), `Debug`/`Display` carry the errno only.
  - `find_sample(entries: &[IfEntry], ip: IpAddr) -> Option<IfSample>` — the first entry whose name passes `IfName::parse`, whose `addrs` contain `ip` and whose `counters` is `Some` (macOS reports addresses and link data as separate `getifaddrs` entries of one name; the adapter merges them by name). No such entry → `None`.
  - `Totals { bytes_in: u64, bytes_out: u64 }` and `Counter` — delta accumulation: `observe(Option<IfSample>, from_zero_first: bool)`; same name as the last sample → `total += new.wrapping_sub(last) as u64` per direction; first sample of a session (no last) → adds the raw value when `from_zero_first` (reattach) else adds 0 (the baseline); `None` → totals kept, last cleared (the next found sample is a new baseline); a different name → a new baseline (Known limit 8).
  - `format_bytes(u64) -> String` (D3, integer arithmetic on `u128`, no floats) and `traffic_text(Option<Totals>) -> String` (D6).
  - `POLL_STEP: Duration = 5 s`.
- **`ocui_core::history`** (new, `crates/core/src/history/`):
  - `mod.rs`: `SessionRecord { profile_id: ProfileId, started_at: u64, ended_at: u64, bytes_in: u64, bytes_out: u64, end: EndKind }` with `#[serde(deny_unknown_fields)]` — the six §2 fields; no field can hold an IP, server, username or SSID (types: `ProfileId`, `u64`, `EndKind`). `EndKind` (`#[serde(tag = "kind", deny_unknown_fields)]`, closed): `Disconnected`, `Dropped`, `Reconnected`, `GaveUp { reason: GiveUpKind }`, `Suspended`, `AgentQuit`. `GiveUpKind` — the file's own closed copy of `reconnect::GiveUpReason` (11 variants since task 020 added `SignInNeeded`), `From<GiveUpReason>` by an exhaustive `match` (a new policy reason fails to compile until placed); keeps the file format independent of the policy enum's names.
  - `codec.rs`: `HISTORY_FILE_NAME = "history.jsonl"`, `HISTORY_TEMP_FILE_NAME = ".history.jsonl.tmp"`, `MAX_LINE_BYTES = 4096`, `MAX_RECORDS = 200`, `MAX_AGE_SECS = 90 · 86 400`, `MAX_FILE_BYTES = 1 MiB` (201 lines of ≤ 4096 bytes + newlines < 1 MiB). `decode(bytes) -> Result<Decoded { records, skipped }, HistoryError>`: split on `\n`; empty lines ignored (not counted); line 1 is the header (D4); each other line: over 4096 bytes, not UTF-8, not a `SessionRecord`, or `ended_at < started_at` → `skipped += 1`. `encode(&[SessionRecord]) -> String` (header + one compact JSON line each, `\n`-terminated). `prune(records, wall) -> (kept, removed)`: drops `wall.saturating_sub(ended_at) > MAX_AGE_SECS` (a record exactly 90 days old stays), then keeps the last `MAX_RECORDS` in file order. `HistoryError` (closed): `TooLarge`, `NotRegularFile`, `UnknownVersion(u32)`, `Io(ErrorKind)`; carries no path.
  - `newest_first(&[SessionRecord]) -> Vec<usize>`: by `ended_at` descending, ties by file position descending.
  - `tracker.rs`: `Tracker` — the session state machine (table below); pure, no clock: every input takes `now: Instant` and `wall: u64`. Inputs (closed): a Tunnel state (with `first`), a Reconnect view, a `DropDecision`, a `User(UserStep)` (`UserStep`, closed: `Connect`, `Disconnect`, `Cancel` — the three user steps the controller sends the driver that end a pending policy run), a sample, a tick, `Quit`. Effects (closed): `Write(SessionRecord)`, `Read(ReadRequest { token: ReadToken, ip: IpAddr })` (`Debug` hides `ip`). `next_poll(now) -> Option<Instant>`: `Some` only in `Open` with no read in flight. `traffic() -> Option<Option<Totals>>` for the menu (`None` = no open session; `Some(None)` = `—`).
  - `text.rs`: `start_text(unix, offset_secs)`, `duration_text(secs)`, `end_text(EndKind)` (D7), using `logging::date::Date::from_unix_days` for the calendar.
  - `trait LocalZone: Send + Sync { fn offset_secs(&self, unix: u64) -> i32; }` — the port for D7's offset.
- **`ocui_core::settings_model::history`** (new, `crates/core/src/settings_model/history.rs`): the History tab's state `HistoryTab` (`tab: SettingsTab { Profiles, History }`, load state `NotLoaded | Loading | Loaded { rows, skipped } | Failed(HistoryError) | Unavailable`, `confirm: bool`, `in_flight: Option<HistoryJobKind>`, its own `WindowEpoch`), `HistoryMsg` (closed: `ClearClicked`, `ConfirmClear`, `CancelClear`, `Done(HistoryResult)`), `HistoryRequest { epoch, job: Load | Clear }`, `HistoryResult { epoch, job, outcome: Loaded { records: Vec<(SessionRecord, i32)>, skipped: u32 } | Cleared | Failed(HistoryError) | Unavailable }`, `HistoryView { tab, rows: Vec<HistoryRow>, note: Option<&'static str>, skipped_note: Option<String>, clear_enabled: bool, confirm: Option<usize> }`. `SettingsMsg` gains `Tab(SettingsTab)` and `History(HistoryMsg)`; `SettingsEffect` gains `History(HistoryRequest)`; `SettingsView` gains `history: HistoryView`. Filters (module table, exhaustive `match`): busy and read-only pass `Tab(_)` and `History(_)`; a Profile prompt open or the import sheet open pass `History(Done(_))` only; the history confirm open passes `History(ConfirmClear | CancelClear | Done(_))`, `Worker`, `Active`, `LoginItemDone(_)` only.
- **`ocui_core::ui_model`**: `MenuId::Traffic` (`"traffic"`; `parse`/`Display` closed list grows by one); `UiModel::set_traffic(Option<Option<Totals>>)`; `view()` puts a disabled `Traffic` item right under `Status` (before `Note` and task 020's `Cancel sign-in`) only while the link is `Up(Connected)` and the tracker holds a session; `View::same_structure` treats a `Traffic` label change like a `Status` one (in-place text update, no menu rebuild).

### Agent (`crates/agent`)

- **`platform/ifstats.rs`** (new; `unsafe` allowed, ADR 0009; macOS only): `MacInterfaceTable` implements `InterfaceTable`: one `getifaddrs` call, a walk of the list reading `ifa_name` (C string), `AF_INET`/`AF_INET6` `ifa_addr` → `IpAddr`, `AF_LINK` `ifa_data` → `*const libc::if_data` → `ifi_ibytes`/`ifi_obytes`, merged by name; `freeifaddrs` in a drop guard on every path. Each `unsafe` block is one call or one pointer read with a `// SAFETY:` comment. Returns every interface (the allow-list is core's `find_sample`). `libc` becomes a direct macOS dependency of the agent (already in the lock).
- **`platform/macos.rs`**: `MacLocalZone` implements `LocalZone` with `NSTimeZone::systemTimeZone().secondsFromGMTForDate(&NSDate::dateWithTimeIntervalSince1970(t))` (safe `pub fn`s in objc2-foundation 0.3.2; features `NSTimeZone`, `NSDate`; stays `forbid(unsafe_code)`).
- **`runtime/history_file.rs`** (new; mirrors `marker_file.rs`): `load(dir) -> Result<Option<Decoded>, HistoryError>` (open `O_NOFOLLOW | O_NONBLOCK | O_NOCTTY`, `fstat` regular file ≤ `MAX_FILE_BYTES`, read through the handle capped at cap + 1, `decode`; `NotFound` → `Ok(None)`); `save(dir, &[SessionRecord])` (temp `O_CREAT | O_EXCL`, 0600, fsync, rename, dir fsync; a stale temp is removed first). Tests in `history_file_tests.rs`.
- **`runtime/history_worker.rs`** (new): `HistoryWorker` — one std thread `history-worker`, one `mpsc` channel, jobs in send order (one writer of `history.jsonl` by construction). Jobs (closed `HistoryJob`): `Prune { wall }` (start: load → prune → write when anything was removed, a line was skipped or the file is missing — creating it), `Append { record, wall }` (load → push → prune → write; a load error writes nothing and logs `history_save_failed` with the error kind), `Read { token, ip }` (`InterfaceTable::entries` → `find_sample` → `UiMsg::Counters { token, sample }`), `Tab(HistoryRequest)` (`Load` → `UiMsg::HistoryDone` with each record's `LocalZone` offset; `Clear` → `save(dir, &[])`). `finish()` drops the sender and joins (queued jobs run first). `dir: None` → `Prune`/`Append` do nothing, `Tab` answers `Unavailable`. `Debug` of `HistoryJob` hides `ip`.
- **`runtime/mod.rs`**: `UiMsg` gains `Counters { token, sample: Result<Option<IfSample>, IfError> }`, `DropDecision { profile_id, at, view: Option<ReconnectView> }`, `HistoryDone(Box<HistoryResult>)`.
- **`runtime/reconnect.rs`** (driver): after a turn whose message was `State(Exited { was_connected: true, profile_id, at, .. })`, after the view (if changed) it sends `UiMsg::DropDecision { profile_id, at, view: policy.view() }` — the policy's answer to that drop, in the sink's FIFO order after every earlier view.
- **`ui/controller.rs`**: owns `Tracker` and `HistoryWorker`. `ControllerDeps` gains `history: HistoryDeps { table: Arc<dyn InterfaceTable>, zone: Arc<dyn LocalZone>, dir: Option<PathBuf> }` (`HistoryDeps::none()` for tests that don't use it: an empty table, UTC zone, no dir). Order in `on_tunnel_state` (today: auto-answer (019) → driver → prompt → code dialog → menu model → trust flow): the tracker gets the state (with `first`) right after the auto-answer state and **before** the driver is sent it, so a view the driver derives from that state reaches the tracker after it (the by-construction order D1 needs). A new `fn user_step(&mut self, step: UserStep)` sends the driver `UserConnect` / `UserDisconnect` / `Cancel` and gives the tracker `User(step)` in the same call; the four call sites that send those today (`prompt_connect`, `run`'s `Effect::Connect` — the menu's, the trust flow's `TrustEffect::Connect` and an SSO Profile's Connect all arrive there —, `Effect::Disconnect`, `Effect::CancelReconnect`) call it instead, and `DriverMsg::UserConnect | UserDisconnect | Cancel` are built nowhere else in the controller. So a user step reaches the tracker before any Tunnel state the step causes (the Helper's states come later through the sink), whatever the driver's view order. `UiMsg::Reconnect(view)` and `UiMsg::DropDecision` go to the tracker; `UiMsg::Counters` → `tracker.on_sample`; `Tick` → `tracker.on_tick(now)`; `Effect::Exit` → `tracker.on_quit(now, wall)` after `close_sign_in` (020) and before `Control::Exit`. Each `Write`/`Read` effect becomes a worker job; after every tracker input the controller calls `model.set_traffic(tracker.traffic())`. `next_deadline` adds `tracker.next_poll(now)`. Start: `Prune { wall }` queued once. `shutdown` finishes the history worker (after the Settings and login-item workers, before `runtime.shutdown_timeout`). `SettingsEffect::History(req)` → `HistoryJob::Tab(req)`; `UiMsg::HistoryDone` → `SettingsMsg::History(Done)`.
- **`ui/tray.rs`**: keeps the `Traffic` `MenuItem` handle like the status item and `set_text`s it when only labels changed; builds `HistoryDeps { MacInterfaceTable, MacLocalZone, marker_dir }`.
- **`ui/settings_view.rs`**: a top tab bar (two `selectable_label`s, AccessKit labels `Profiles`, `History`); `History` draws `Clear History`, the notes, and an `egui::Grid` with a header row `Profile | Start | Duration | ↓ | ↑ | End` (↓/↑ get AccessKit labels `Received` / `Sent`), rows newest first, in a vertical `ScrollArea`; the confirm is an `egui::Modal` (`Clear all <n> sessions? This can't be undone.`, buttons `Clear History` and `Cancel`; Return and Escape answer `Cancel`).

### Threads and messages

| piece | thread |
| --- | --- |
| `Tracker`, `UiModel`, `HistoryTab` | main (pure, no I/O) |
| `getifaddrs`, `history.jsonl` reads/writes, `NSTimeZone` offsets | `history-worker` std thread |
| `DropDecision` | Reconnect policy driver (tokio) → `UiSink` → main |
| `Counters`, `HistoryDone` | `history-worker` → `UiSink` (event-loop proxy) → main |

No new Agent ⇄ Helper message, no new process, no outbound call.

### Tracker table (closed; every pair not listed changes nothing)

States: `None`, `Open(s)`, `Closing(s, ended)`, `AwaitDecision(s, ended, drop = (p, at), user_ended: bool)` (entered with `user_ended = false`), `RunPending(s, ended)`. A session `s` holds `profile_id`, `started_at = since` of its first `Connected`, `anchor = ui_model::anchor(now, wall, since)`, `ip`, the `Counter`, `from_zero = first`, the read in flight. `ended` is the monotonic instant it left `Connected`; a record's `ended_at = started_at + (ended − anchor)` in whole seconds (duration on the monotonic clock, timestamps wall clock).

| state | input | next | effects |
| --- | --- | --- | --- |
| `None` | `Connected{p, ip, since}` | `Open` (new, `from_zero = first`) | `Read` (at once) |
| `Open{p}` | `Connected{p, ip', since'}` | `Open` (ip, since updated; counters continue) | — |
| `Open{p}` | `Connected{q ≠ p}` | `Open` (new, baseline) | `Write(p, Dropped)`, `Read` |
| `Open` | `Disconnecting` | `Closing` | — |
| `Open`, `Closing` | `Idle` | `None` | `Write(Disconnected)` |
| `Open`, `Closing` | `Suspended` | `None` | `Write(Suspended)` |
| `Open`, `Closing` | `Exited{was_connected: true, p, at}` | `AwaitDecision(drop = (p, at))` | — |
| `Open`, `Closing` | `Exited{was_connected: false}` | `None` | `Write(Dropped)` |
| `Open` | `Connecting`, `AwaitingOtp` | `None` | `Write(Dropped)` |
| `Closing` | `Connecting`, `AwaitingOtp` | `None` | `Write(Disconnected)` |
| `Closing` | `Connected{any}` | `Open` (new) | `Write(Disconnected)`, `Read` |
| `AwaitDecision(drop)` | `DropDecision{drop, None}` | `None` | `Write(Dropped)` |
| `AwaitDecision(drop)` | `DropDecision{drop, GaveUp{r}}` | `None` | `Write(GaveUp(r))` |
| `AwaitDecision(drop, user_ended = false)` | `DropDecision{drop, Waiting / Attempting / Suspended / Offline}` | `RunPending` | — |
| `AwaitDecision(drop, user_ended = true)` | `DropDecision{drop, Waiting / Attempting / Suspended / Offline}` | `None` (the user step that followed the drop ended that run) | `Write(Dropped)` |
| `AwaitDecision` | `User(Connect / Disconnect / Cancel)` | same, `user_ended = true` | — |
| `RunPending` | `User(Connect / Disconnect / Cancel)` | `None` | `Write(Dropped)` |
| `AwaitDecision{p, user_ended = false}`, `RunPending{p}` | `Connected{p}` | `Open` (new) | `Write(Reconnected)`, `Read` |
| `AwaitDecision{p, user_ended = true}` | `Connected{p}` | `Open` (new) | `Write(Dropped)`, `Read` |
| `AwaitDecision{p}`, `RunPending{p}` | `Connected{q ≠ p}` | `Open` (new) | `Write(Dropped)`, `Read` |
| `RunPending` | `View(GaveUp{r})` | `None` | `Write(GaveUp(r))` |
| `RunPending` | `View(None)` | `None` | `Write(Dropped)` |
| `Open`, `Closing` | `Quit` | `None` | `Write(AgentQuit)` |
| `AwaitDecision`, `RunPending` | `Quit` | `None` | `Write(Dropped)` |
| `Open` | `Tick`, `now ≥ next_poll`, no read in flight | same | `Read` |
| any with a session | `Sample{token}` = its read in flight | same (counter observes it; flight cleared; next poll = read start + 5 s) | — |
| any | `Sample{token}` ≠ the read in flight, or no session | unchanged (refused) | — |

`DropDecision` with another `(p, at)`, every `View` outside `RunPending`, `User(_)` outside `AwaitDecision` / `RunPending`, and `HelperDown` change nothing.

Why `User(_)` ends the pending run (policy tables in `crates/core/src/reconnect/mod.rs`): the decision states a pending drop can be in are `Waiting`, `Attempting`, `Suspended`, `Resuming` (its view is `Attempting`) and `Offline`; each goes `Idle` on `UserConnect`, `UserDisconnect` and `Cancel`. A decision `GaveUp` stays `GaveUp(r)` even with `user_ended` (the policy gave up before the step: the driver takes the drop's `Exited` before the step, one channel). Message order for the domain's case (drop → user Connect of the same Profile while the policy is `Waiting`): the tracker gets `User(Connect)` inside `handle(Menu(..))`, on the main thread, before `connect_task` is even spawned; the Helper's `Connecting{p}`/`Connected{p}` of that Connect can only reach `handle` later. So the tracker is in `None` (from `RunPending`) or `AwaitDecision{user_ended}` when that `Connected{p}` arrives, and the driver's `Reconnect(None)` / `DropDecision` may come before or after it: every order ends `Dropped` + a new session (T39 runs each order). Each transition logs one debug `history_session` line with the state kinds, the Profile id and the end kind only.

## Guards

| guard | mechanism | invariant | threat line | closed allow-list (passes) | default branch / unknown-construct test |
| --- | --- | --- | --- | --- | --- |
| G1 record schema | by construction: `SessionRecord`'s field types (`ProfileId`, `u64`, `EndKind`) hold no text; `#[serde(deny_unknown_fields)]` on `SessionRecord` and `EndKind` on read | `history.jsonl` holds ids, timestamps, numbers and end kinds only | protects against personal data (IP, server, username, SSID) reaching the file; does not protect against a local process with the user's uid editing the file (it is the user's own data) | the six fields; `EndKind`'s six kinds; `GiveUpKind`'s eleven | a line with any seventh field (T44: `ip`, `server`, `username`, `ssid`, and `zz_test_field` defined in the test) is skipped and counted |
| G2 interface selection | `IfName::parse` (typed) + `find_sample`'s exact `IpAddr` equality | the counters shown are a `utun<digits>` interface holding the assigned IP | protects against counting another interface (Wi-Fi, loopback, another VPN's non-utun interface); does not tell apart two utun interfaces holding the same IP (the first in `getifaddrs` order wins; Known limit 13) | `utun` + 1..=5 ASCII digits | T03: `en0`, `lo0`, `utun`, `utunX`, `utun123456`, `ipsec0`, `UTUN1`, ` utun1`, and `zz_test_if0` → `None` |
| G3 history file open | `O_NOFOLLOW`, `fstat` regular file, size cap (as `marker_file`) | only a regular file ≤ 1 MiB at the path is read | protects against a symlink or FIFO planted at the path and an oversize file; does not protect the directory itself (the Profile store's, as today) | a regular file ≤ `MAX_FILE_BYTES` | T45: symlink → `NotRegularFile`, FIFO → `NotRegularFile` (no hang), directory → `NotRegularFile`, cap + 1 bytes → `TooLarge`; nothing written by a following `Append` |
| G4 stale reading | `ReadToken` equality with the read in flight | a reading changes only the session that asked for it | protects against a reading of an ended session counting into the next | the token of the read in flight | T19: an old token, a token of an ended session and a token when no session is open → refused, totals unchanged |
| G5 Settings filters | exhaustive `match` on `SettingsMsg` (compile-time) | the new messages pass only the rows of the module table | protects against a Clear while a confirm is not shown, and tab switches inside a Profile prompt | the table in the module docs | T57: each filter row × each new message |

No other guard is added or changed.

## Test Table

Every test is written red first. `status` at plan time is `planned`.

| id | source | test (file · name) | red → green assertion | status |
| --- | --- | --- | --- | --- |
| T01 | AC2, §13 l.1 | core `traffic/tests.rs` · `find_sample_matches_the_assigned_ip` | entries `[en0 {10.0.0.2}, utun3 {10.8.0.5, counters (7, 9)}]`, ip 10.8.0.5 → `Some(utun3, 7, 9)` | planned |
| T02 | AC2, §13 l.1 | `find_sample_without_a_match_is_none` | no entry with the IP; the IP on a utun without counters; empty list → `None` | planned |
| T03 | G2 | `only_utun_names_pass` (table) | the G2 refused names → `None`; `utun0`, `utun99999` → `Some` | planned |
| T04 | §8 wrap | `counter_wraps_by_delta` | last rx `u32::MAX − 9`, new rx `5` → +15 bytes; tx likewise | planned |
| T05 | §2 reset at Connected | `first_sample_is_the_baseline` | fresh session first sample (1000, 2000) → totals (0, 0); next (1500, 2100) → (500, 100) | planned |
| T06 | §2 reattach | `reattach_counts_from_the_interface` | `from_zero` first sample (1000, 2000) → (1000, 2000) | planned |
| T07 | §4c drop, Known limit 8 | `lost_interface_keeps_totals_and_rebaselines` | sample, `None` (totals kept), same name back with lower counters → no wrap jump (baseline) | planned |
| T08 | Known limit 8 | `new_interface_name_is_a_new_baseline` | utun3 then utun4 → totals += 0 at the switch | planned |
| T09 | AC1, §13 l.1 | `format_bytes_unit_boundaries` (table) | 0 → `0 B`; 999 → `999 B`; 1000 → `1.0 KB`; 1049 → `1.0 KB`; 1050 → `1.1 KB`; 999 949 → `999.9 KB`; 999 950 → `1.0 MB`; 1 000 000 → `1.0 MB`; 12 400 000 → `12.4 MB`; 999 950 000 → `1.0 GB`; 1 000 000 000 000 → `1000.0 GB`; `u64::MAX` → `18446744073.7 GB` | planned |
| T10 | D3 | `proptest_format_bytes_round_trip_bounds` | for any `u64`: unit is the largest with value ≥ 1 after rounding (except GB), text parses back within ±0.05 unit | planned |
| T11 | AC1 | `traffic_text_shape` | `Some(Totals{12 400 000, 1 100 000})` → `↓ 12.4 MB  ↑ 1.1 MB`; `None` → `—` | planned |
| T12 | AC1, §9b 009 | core `ui_model/traffic_tests.rs` · `traffic_line_only_while_connected` | per `TunnelState` kind (7) × link (`Starting`, `Down`, `Up`): the `Traffic` item exists only for `Up(Connected)` with a session; it is right under `Status`, disabled, unchecked | planned |
| T13 | AC2 | `traffic_line_shows_dash_without_reading` | `set_traffic(Some(None))` → label `—` | planned |
| T14 | §9b 009 | `traffic_label_change_keeps_structure` | two views differing only in the `Traffic` label → `same_structure` true; Traffic item added/removed → false | planned |
| T15 | MenuId closed list | `menu_id_traffic_round_trips` | `parse("traffic") == Some(Traffic)`, `Display` → `traffic`; `"Traffic"`, `"traffic "` → `None` | planned |
| T16 | AC1, §13 l.2 | core `history/tracker_tests.rs` · `poll_only_while_open` (injected `Instant`s) | `next_poll` is `None` in `None`, `Closing`, `AwaitDecision`, `RunPending` and for every non-`Connected` state; in `Open`: read at `Connected`, then `t+4.999 s` no `Read`, `t+5 s` one `Read` | planned |
| T17 | §13 l.2 | `no_second_read_while_one_is_in_flight` | Ticks at +5, +10, +15 s with no sample → exactly one `Read`; the sample → next at +5 s from that read's start | planned |
| T18 | §8 two Connected | `second_connected_continues_the_session` | `Connected{p, since s}` then `Connected{p, ip2, since s2}` → no `Write`; totals continue; the next `Read` asks for ip2 | planned |
| T19 | G4 | `stale_or_foreign_readings_are_refused` | three refused cases, totals and flight unchanged | planned |
| T20 | AC3, §13 l.3 | `each_transition_writes_one_record` (table over the tracker table's rows) | per row: the exact `Write` list (0 or 1 record), its `end`, `profile_id`, `started_at`, `ended_at`, bytes | planned |
| T21 | AC3 009 | `user_disconnect_is_disconnected` | `Connected → Disconnecting → Idle` → one `Disconnected` | planned |
| T22 | AC3 010 | `drop_with_no_run_is_dropped` | `Exited{true}` + `DropDecision{None}` → `Dropped`; ended_at = the Exited's arrival | planned |
| T23 | AC3 010 | `drop_then_reconnect_is_reconnected` | `Exited{true}`, decision `Waiting`, `Connecting{p}`, `Connected{p}` → one `Reconnected` record, then a new `Open` session | planned |
| T24 | AC3 010 | `drop_then_give_up_is_gave_up` (table over all 11 `GiveUpReason`s, `SignInNeeded` (020) included) | decision `GaveUp{r}` and, separately, `RunPending` + `View(GaveUp{r})` → `GaveUp(r)` | planned |
| T25 | AC3 010 | `run_ended_without_connect_is_dropped` | `RunPending` + `View(None)` → `Dropped` | planned |
| T26 | AC3 014 | `suspend_is_suspended_and_resume_is_new` | `Connected → Disconnecting → Suspended` → `Suspended`; later `Connected{p}` → new session (baseline, not from zero) | planned |
| T27 | AC3, §4c | `quit_with_open_session_is_agent_quit` | `Open` + `Quit` → `AgentQuit` with the totals so far; `Closing` + `Quit` → `AgentQuit`; pending drop + `Quit` → `Dropped`; `None` + `Quit` → nothing | planned |
| T28 | §4c drop | `drop_keeps_last_counters` | samples then `Exited` with the interface gone (`Sample(None)`) → the record has the last totals | planned |
| T29 | §8 clock | `durations_use_monotonic_time` | start wall 1000 / now t0; end at t0 + 600 s with wall 5000 → `started_at` 1000, `ended_at` 1600; wall set back to 10 → same | planned |
| T30 | §2 reattach, Known limit 1 | `first_state_connected_is_reattach` | `first = true` `Connected{since = wall − 3600}` → `started_at = since`; first sample counted from zero; `first` `Exited{true}` with no session → no record | planned |
| T31 | D1 order | `decision_for_another_drop_is_ignored` | `DropDecision` with another `at` or Profile → no change | planned |
| T32 | D1 order | `views_before_the_decision_are_ignored` | `AwaitDecision` + `View(None)` / `View(GaveUp)` → unchanged; only the matching decision resolves | planned |
| T33 | AC3 | `connected_other_profile_ends_as_dropped` | `Open{p}` + `Connected{q}` → `Dropped(p)` + new `Open{q}`; same from `RunPending{p}` | planned |
| T34 | AC3 missed ends | `missed_end_rows` | `Open` + `Connecting`/`AwaitingOtp` → `Dropped`; `Closing` + `Connecting`/`Connected` → `Disconnected`; `Open`/`Closing` + `Exited{false}` → `Dropped` | planned |
| T35 | No personal data in logs | `tracker_logs_carry_no_ip` (`capture_logs`) | a full session with ip 10.8.0.5 → log text has the Profile id and end kind, never `10.8.0.5`; `format!("{:?}", ReadRequest)` has no IP | planned |
| T36 | §8b 4 KiB cap | core `history/tests.rs` · `line_cap_boundary` | a 4096-byte valid line is read; a 4097-byte line is skipped and counted | planned |
| T37 | GiveUpKind closed | `give_up_kind_from_every_reason` | each of the 11 `GiveUpReason`s maps to the same-named `GiveUpKind`; serde round trip | planned |
| T38 | serde round trip | `proptest_record_round_trip` | any record → `encode` → `decode` = same records, `skipped = 0` | planned |
| T39 | D1 domain ruling, AC3 010 | core `history/tracker_tests.rs` · `user_connect_after_drop_is_dropped` (table over every arrival order and every `UserStep`) | `Connected{p}` (session A), `Exited{p, was_connected: true}`; then, per order: (a) `DropDecision{Waiting}`, `User(Connect)`, `Reconnect(None)`, `Connecting{p}`, `Connected{p}`; (b) as (a) with `Connected{p}` before `Reconnect(None)`; (c) `User(Connect)` before `DropDecision{Waiting}`, then `Connected{p}`, then the decision; (d) as (c) with the decision before `Connected{p}` → in each, exactly one `Write` for A with `end = Dropped` (never `Reconnected`) and a new `Open{p}` session with a baseline counter; `User(Disconnect)` / `User(Cancel)` in place of `Connect` → A `Dropped`, no new session; `User(Connect)` + decision `GaveUp{AuthFailed}` → A `GaveUp(AuthFailed)`; `User(_)` in `None` / `Open` / `Closing` → no effect | planned |
| T40 | AC4, §13 l.4 | `prune_keeps_last_200` | 201 records → the first (oldest in file order) removed; 200 → none removed | planned |
| T41 | AC4, §13 l.4 | `prune_drops_older_than_90_days` | ended 91 days ago → removed; exactly 90 days → kept; 90 days + 1 s → removed; ended in the future → kept | planned |
| T42 | AC4, §13 l.4 | `corrupt_lines_are_skipped_and_counted` (table) | not JSON, not UTF-8, missing field, wrong type, `ended_at < started_at`, unknown `kind`, unknown `reason` → each skipped, `skipped` counts them, the valid lines around them read | planned |
| T43 | D4 | `header_rules` | missing header → records read, `skipped = 1`; `{"version":2}` → `UnknownVersion(2)`; header with an extra field → skipped as a line; empty file → 0 records | planned |
| T44 | AC6, §13 l.6, G1 | `record_refuses_extra_fields` (table) | a valid line plus `"ip":"10.8.0.5"` / `"server":"vpn.example.com"` / `"username":"alice"` / `"ssid":"Home"` / `"zz_test_field":1` → `serde_json::from_str::<SessionRecord>` errs; `decode` skips it | planned |
| T45 | G3, AC4 missing file | agent `runtime/history_file_tests.rs` · `load_outcomes` (table) | missing → `Ok(None)`; regular → decoded; symlink, FIFO, directory → `NotRegularFile`; cap + 1 → `TooLarge` | planned |
| T46 | AC4, §13 l.4 | `save_is_atomic_0600` | after `save`: mode `0o600`, no temp left; a stale temp is replaced; a symlink at the path is replaced, its target untouched | planned |
| T47 | AC4 missing file | agent `tests/history_worker.rs` · `prune_creates_missing_file` | no file → `Prune` → file exists, mode 0600, content = header only | planned |
| T48 | AC4 | `append_prunes_and_rewrites` | 200 records + `Append` → 200 records, the new one last, the oldest gone; a 91-day-old record gone | planned |
| T49 | concurrency, §4c single writer | `jobs_run_in_send_order` | worker held by a gated fake `InterfaceTable` `Read`; queue `Append(a)`, `Tab(Clear)`, `Append(b)` while held; release → file holds only `b` | planned |
| T50 | AC5, §13 l.5 | core `settings_model/history_tests.rs` · `selecting_history_loads` | `Tab(History)` → one `History(Load)` request; `Tab(Profiles)` → none; re-select reloads | planned |
| T51 | AC5 | `rows_newest_first` | 3 records with ended_at 10, 30, 20 → rows 30, 20, 10; ties by file position | planned |
| T52 | AC5 | `deleted_profile_label` | a record whose id is not in the Profile list → `deleted Profile`; known id → its name; after a Profile rename (new `Worker` list) the row shows the new name | planned |
| T53 | D7 | core `history/text.rs` tests · `texts` (table) | `start_text(0, 0)` → `1970-01-01 00:00`; offset +3600 / −18000; `duration_text` 0, 59, 60, 3599, 3600, 5000 → `0s`, `59s`, `1m`, `59m`, `1h 0m`, `1h 23m`; `end_text` for every `EndKind` | planned |
| T54 | AC5 | `clear_history_needs_confirm` | `ClearClicked` → confirm shown, no request; `CancelClear` → none; `ClearClicked` + `ConfirmClear` → one `Clear` request; `Done(Cleared)` → rows empty, note `No sessions yet` | planned |
| T55 | AC5 | `clear_enabled_states` | disabled while `Loading`, `NotLoaded`, a job in flight, `Unavailable`, `Loaded` with 0 rows; enabled for `Loaded` with rows and for `Failed(_)` | planned |
| T56 | epoch | `results_of_another_window_or_job_are_ignored` | `Done` with another epoch, or a `Load` result while a `Clear` is in flight → state unchanged | planned |
| T57 | G5 | `filters_for_new_messages` (table) | each filter row (busy, read-only, Profile prompt, import sheet, history confirm) × each new message → passes or ignored as the module table says | planned |
| T58 | AC5, §4c a11y | agent `ui/settings_view.rs` tests · `history_tab_draws_table` (kittest) | tab labels `Profiles`/`History` exist; on History: header labels `Profile`, `Start`, `Duration`, `Received`, `Sent`, `End`; row texts in order; `Clear History` button sends `History(ClearClicked)`; confirm modal buttons send `ConfirmClear`/`CancelClear`; Escape → `CancelClear` | planned |
| T59 | glyphs | `history_texts_have_glyphs` | egui's bundled fonts have glyphs for `↓`, `↑`, `—` and every fixed text of the tab (else the header falls back per Doc fix DF8b) | planned |
| T60 | AC3 through the app | agent `tests/history_flow.rs` · `each_end_kind_through_the_controller` (table: Disconnected, Dropped, Reconnected, GaveUp, Suspended, AgentQuit) | controller + fake Helper + real driver + real worker in a temp dir: after the scenario and `shutdown`, `history.jsonl` holds exactly one record with that `end` and the Profile id; for AgentQuit the `Exit` path writes it before `shutdown` returns | planned |
| T60b | D1 domain ruling through the app | agent `tests/history_flow.rs` · `user_connect_during_waiting_ends_dropped` | controller + fake Helper + real driver + real worker: `Connected{p}`, fake Helper kills the Tunnel (`Exited{p, was_connected: true}`), the driver's `Reconnect(Waiting)` and `DropDecision` handled; menu click `Connect p`; the test feeds the fake Helper's `Connected{p}` **before** pumping the driver's `Reconnect(None)` (the sink is pumped by the test) → after `shutdown`, `history.jsonl` holds the dropped session with `end: Dropped` and no `Reconnected` record; the menu's `Traffic` line belongs to the new session | planned |
| T61 | AC1 through the app | `counter_line_through_the_controller` | fake `InterfaceTable` with utun counters; `Connected` → after the `Counters` message the view's `Traffic` label is `↓ … ↑ …`; counters grow → after the next 5 s deadline the label changes; no match → `—` | planned |
| T62 | AC1, §13 l.2 through the app | `no_reads_when_not_connected` | fake table counting calls; 60 s of `Tick`s (injected `now`) in `Idle`, `Connecting`, `Exited`, `Suspended` → 0 calls; `next_deadline` has no 5 s step; connected 60 s → 13 calls | planned |
| T63 | UI thread, §13 l.7 | `stalled_reader_keeps_the_ui_responsive` | fake table blocked on a gate; `handle(Tick)` and `handle(State)` return (bounded by a 1 s test deadline), view renders; release → one reading applied | planned |
| T64 | driver | agent `tests/reconnect_flow.rs` · `driver_sends_drop_decision` | `Exited{was_connected: true}` of a known Profile → `DropDecision{p, at, Some(Waiting)}` after the `Reconnect` view; `was_connected: false` → no `DropDecision`; a Profile not in the list → `DropDecision{.., None}` | planned |
| T65 | §9b 011 | `history_tab_through_the_controller` | open Settings, `Tab(History)` → worker `Load` → view rows; `Clear History` + confirm → file has the header only | planned |
| T66 | §9b 017 | existing `tests/perf_check.rs` idle rules | the disconnected Agent sets no 5 s deadline (T62 covers the controller; perf is human-run `make perf`) | planned |
| T67 | §13 l.7 core without OS | build | `ocui-core` gains no dependency; `traffic`, `history` compile without `cfg(target_os)` | planned |
| T68 | No personal data in logs | agent `tests/history_worker.rs` · `worker_logs_carry_no_ip_or_path` | `capture_logs` over Read/Append/failed save → no IP, no home path | planned |
| T69 | Secure storage | T46 | the file is 0600; it holds no secret (G1) | planned |
| T70 | platform adapter | agent `platform/ifstats.rs` macOS test · `real_table_lists_loopback` | `MacInterfaceTable.entries()` → `Ok`, an entry `lo0` with `127.0.0.1` and `Some` counters; `find_sample(.., 127.0.0.1)` → `None` (G2) | planned |
| T71 | platform adapter | agent `platform/macos.rs` macOS test · `local_zone_matches_offset` | `MacLocalZone.offset_secs(t)` is a multiple of 900 within ±14 h | planned |
| T72 | Validate at the boundary | T36, T42, T43, T44, T45 | the file is the only new external input | planned |
| N1 | Roles | — | N/A — single-user desktop app, no roles | N/A — single-user app |
| N2 | Helper command set / Local IPC | — | N/A — no new or changed Helper command or IPC message (§4c "none new") | N/A — no IPC change |
| N3 | VPN credentials only in the Keychain | — | N/A — no secret is read, held or written | N/A — no secret |
| N4 | §8b hostile shapes | T36, T42–T45 | the doc marks §8b N/A (not security_sensitive) but lists the line cap and `deny_unknown_fields`; both have rows | covered |
| N5 | OS events: second instance, network change | — | N/A — not touched; sleep/wake covered by T26/T60 | N/A — not touched |
| N6 | External failure | T45, T47 (load error → `Append` writes nothing, logs `history_save_failed`), T61 (`IfError` → `—`) | no partial file left (temp removed on failure, T46) | planned |

## Threat & Probe Matrix

| probe | expected | test |
| --- | --- | --- |
| A reading from the previous session arrives after a new `Connected` | refused by token | T19 |
| `Connected` of the reconnect arrives before `DropDecision` (immediate attempt after `CookieRejected`) | `AwaitDecision{p}` + `Connected{p}` → `Reconnected` | T20 row |
| A `Reconnect` view sent before the drop reaches the controller after the `Exited` | ignored in `AwaitDecision` | T32 |
| Policy reconnects: driver's `View(None)` for the `Connected` | arrives after the tracker saw `Connected` (controller feeds the tracker before the driver) → already `Reconnected` | T23, T60 |
| Drop, then the user clicks Connect of the same Profile while the policy is `Waiting`; the Helper's `Connected{p}` reaches the main thread before the driver's `Reconnect(None)` (or before the `DropDecision`) | `User(Connect)` reached the tracker at the click (before any state of that Connect) → `Dropped` + a new session in every order | T39, T60b |
| Same with `Disconnect` / `Cancel reconnect` while `Waiting`, or the user's Connect refused (`sso_busy`, `Failed`) | `Dropped` (the policy went `Idle` on the step regardless of the click's outcome) | T39 |
| `Clear History` while a session-end `Append` is queued | one thread, send order | T49 |
| Worker stalled (disk or `getifaddrs`) | main thread doesn't wait; no second read queued | T17, T63 |
| Agent quits during `Disconnect and Quit` wait (`Closing`) | `AgentQuit` written before `shutdown` returns | T27, T60 |
| 4 GiB wrap between two readings | delta modulo 2³² | T04 |
| Interface vanishes and a same-named one returns with lower counters | baseline, no 4 GiB jump | T07 |
| Planted symlink / FIFO / oversize / other-version file | not followed, not blocked, refused; `Append` writes nothing; `Clear` replaces | T43, T45, T46 |
| Extra field naming an IP/SSID in a line | skipped and counted | T44 |
| Wall clock moved during a session | duration from the monotonic clock | T29 |
| Settings window closed while a `Load` is in flight; a new window opens | the old result's epoch is ignored | T56 |
| History confirm open + window close button | ignored (filter row) | T57 |
| Log lines of the new code | no IP, no path | T35, T68 |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| Settings worker (Profile store: Save, Delete, Import, Forget) | writes `profiles.toml` in the same directory; Delete makes a record's Profile unknown | yes: no shared file; a deleted id shows `deleted Profile` | T52 |
| `marker_file::save` (Reconnect policy) | writes `reconnect.toml` in the same directory | yes: different file and temp name (`.history.jsonl.tmp` vs `.reconnect.toml.tmp`) | T46 |
| `UiModel` uptime anchor | reads the same `Connected{since}` | yes: the tracker uses the same `anchor` function | T29 |
| Reconnect policy driver | reads the same states; its views feed the tracker | yes: `DropDecision` added, order by construction | T64, T23 |
| Notification `Watch` (task 015) | reacts to the same drops | not affected (reads only) | — |
| Auto-answer state (task 019) | gets every Tunnel state first in `on_tunnel_state` | yes: the tracker goes right after it and before the driver; it reads the state only | T23, T60 |
| SSO sign-in (task 020: `sso_task`, `Cancel sign-in`, `SignInCancelled`, `sso_busy`) | a user Connect of an SSO Profile; no Tunnel state until the Helper's `Connecting` | yes: its click goes through `run`'s `Effect::Connect` → `user_step(Connect)`; a sign-in that never starts a Tunnel changes no session; the policy's `SignInNeeded` give-up maps to `GiveUpKind::SignInNeeded` | T24, T37, T39 |
| Split tunnel / DNS (tasks 025, 026: vpnc wrapper env, `profiles.toml` v4) | change the Connect frame and the Tunnel's routes/DNS only | not affected: no new `TunnelState` or `ExitReason` (`crates/core/src/ipc/tunnel.rs` unchanged since 4aef267); the counters are the whole utun interface (Known limit 2) | — |
| Helper `Subscribe` `Lagged` (a lost update hides states) | the tracker can miss a terminal state | yes: missed-end rows map the next state | T34 |
| `HelperDown` / resubscribe | stream gap during a session | the session stays open; the next state continues or ends it | T20 row, Known limit 7 |
| Agent crash / kill | no `Quit` | not covered | Known limit 7 |
| Other writers of `history.jsonl` | — | none: `grep -rn "history.jsonl\|HISTORY_FILE_NAME"` finds only the new worker | — |

## Outbound order

N/A — no outbound call or job: `getifaddrs` is a local read, the file is local.

## Known limits

Numbering continues the task doc's §8 (1–3 there).

4. A record's bytes are those of the last reading, at most 5 s before the session ended.
5. The counters are 32 bit (macOS `getifaddrs`): more than 4 GiB in one direction between two readings (5 s) is undercounted by a multiple of 4 GiB, and a reattached session's first reading counts the interface's total modulo 4 GiB.
6. `Quit and Keep VPN Running` writes an `AgentQuit` record; the session reattached at the next start is a new record that counts again from the interface's start, so the two overlap.
7. An Agent crash or kill writes no record for the open session; the next start records it from the reattach (Known limit 1).
8. When the interface is replaced within a session (a new `utun`) or vanishes and comes back, the bytes between the last reading of the old one and the first of the new one are not counted.
9. The open History tab does not refresh when a session ends; selecting the tab again reloads it.
10. Durations use the monotonic clock, which doesn't advance while the Mac sleeps: a session that stays `Connected` across a sleep (its `Suspend` failed) shows a duration without the sleep time.
11. A drop's record is written when the Reconnect policy decides (up to its 10-minute budget); the Agent quitting before that writes it as `Dropped`.
12. A `history.jsonl` of another version, over 1 MiB, or not a regular file is neither read nor written (one `history_save_failed` / tab `History could not be read`); `Clear History` replaces it.
13. Two `utun` interfaces holding the assigned IP: the first in `getifaddrs` order is counted.
14. When the user clicks Connect of the same Profile just as the policy's own immediate attempt (after `CookieRejected`) has already sent its `Connect` (the attempt's cancel flag is checked before the socket opens, not after), the Tunnel that comes up is the policy's but the dropped session is recorded `Dropped` (the user's step ended the run).

## Doc fixes

The task doc, status, register and roadmap are the orchestrator's: rows DF2–DF4 (and DF8b if T59 needs it) are for it; DF1 is applied.

| id | file:line | old | new |
| --- | --- | --- | --- |
| DF1 | `docs/03-backlog/tasks/p02-auth-automation/027-live-traffic-counters-and-connection-history.md:118-122` (§11) | — | **applied by the orchestrator (ce8df86)** with the domain's wording: kill openconnect → once the Reconnect policy reconnects, the dropped session is "Reconnected" and the reconnected Tunnel a new session; cancel → "Dropped"; give up → "Gave up: <reason>". Nothing left to do. |
| DF2 | same file `:114` (§10) | `` `if_data64` via `getifaddrs` + `AF_LINK` entries gives 64-bit counters on macOS. `` | `` `getifaddrs` `AF_LINK` entries carry `if_data` with 32-bit byte counters on macOS; the Agent adds deltas modulo 2³² (§8). `` |
| DF3 | same file `:32-33` (§2) | `units B/KB/MB/GB, one` / `decimal.` (wrapped over the two lines) | `units B/KB/MB/GB (1000-based), one decimal (B as a whole number).` |
| DF4 | same file §8 _Known limits_ (`:88-92`, after item 3) | — | add Known limits 4–14 of this plan |
| DF5 | `docs/01-technical-specs/01-architecture/architecture.md:48-50` (_Data_, after the `reconnect.toml` item) | (no history line) | add: `` - `history.jsonl` in the same directory — owned by the Agent; past sessions (Profile id, start, end, bytes in/out, end kind), one JSON object per line after a `{"version":1}` header; at most 200 sessions and 90 days; rewritten atomically; 0600; no secrets, no IP, server, username or SSID. `` |
| DF6 | `docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md:28` (§4) | `` `profiles.toml` and the Reconnect policy's `reconnect.toml` (Application Support), `` | `` `profiles.toml`, the Reconnect policy's `reconnect.toml` and the session history `history.jsonl` (Application Support), `` |
| DF7 | `docs/01-technical-specs/07-coding-standards/app.md:189` (`unsafe` paragraph) | `` the Agent library allows it only in `platform/login_item.rs` for the SMAppService calls (ADR 0006) and `platform/power.rs` for the NSWorkspace sleep/wake observer (ADR 0007): `main.rs`, each `tests/*.rs` root and the modules declared in `lib.rs` and `platform/mod.rs` (other than `platform`, `login_item` and `power`) forbid it `` | `` the Agent library allows it only in `platform/login_item.rs` for the SMAppService calls (ADR 0006), `platform/power.rs` for the NSWorkspace sleep/wake observer (ADR 0007) and `platform/ifstats.rs` for `getifaddrs` (ADR 0009): `main.rs`, each `tests/*.rs` root and the modules declared in `lib.rs` and `platform/mod.rs` (other than `platform`, `login_item`, `power` and `ifstats`) forbid it `` |
| DF8 | `docs/01-technical-specs/07-coding-standards/app.md:28` (_Layout_, `crates/core/` line) | `…, parsers, the TOTP code generator` | `…, parsers, the TOTP code generator, the traffic counters and the session history` |
| DF8b | task doc §2 `:41-42` (Settings table columns) — only if T59 finds no `↓`/`↑` glyph in egui's bundled fonts | `↓, ↑` | `In, Out` (headers; the menu line keeps the arrows: AppKit draws it) |
| DF9 | `crates/agent/Cargo.toml:46-47` (`objc2-service-management` comment) and `:79-84` (`[lints.rust]` comment) | `` # (ADR 0006); the other module that allows unsafe is platform/power.rs (ADR 0007). `` and `` # NSWorkspace observer calls (ADR 0007, task 014); main.rs, the tests/*.rs roots and `` / `` # every module declared in lib.rs and platform/mod.rs other than platform, login_item and power forbid it `` / `` # (items written in those two files' bodies get deny: … `` | `` # (ADR 0006); the other modules that allow unsafe are platform/power.rs (ADR 0007) and platform/ifstats.rs (ADR 0009). ``; `` # NSWorkspace observer calls (ADR 0007, task 014) and platform/ifstats.rs on the getifaddrs calls (ADR 0009, task 027); … other than platform, login_item, power and ifstats forbid it ``; plus a `libc` line comment `# platform::ifstats: getifaddrs / if_data (task 027, ADR 0009).` |
| DF10 | `crates/agent/src/lib.rs:12-14` docs (and `:7-10`, the adapter list) | `` forbids it except `platform`, which forbids it in every submodule except `login_item` and `power`. `` | `` … except `login_item`, `power` and `ifstats` (ADR 0009). ``; the adapter list gains `and its interface counter reader ([`MacInterfaceTable`], which allows unsafe — ADR 0009; task 027)` |
| DF11 | `crates/agent/src/platform/mod.rs:1-2` docs + `:48-50` `compile_error!` list | `` Every submodule forbids `unsafe` except `login_item` (ADR 0006) and `power` (ADR 0007). `` and `` …, MacNotifier, PinnedLauncher); add one for this OS `` | `` … `login_item` (ADR 0006), `power` (ADR 0007) and `ifstats` (ADR 0009). `` and `` …, MacNotifier, PinnedLauncher, MacInterfaceTable, MacLocalZone); add one for this OS `` |
| DF12 | `docs/01-technical-specs/01-architecture/decisions/0009-unsafe-for-getifaddrs.md` (0008 is `0008-own-vpnc-wrapper-not-a-user-script.md`, task 025) | — | new ADR (D2), 1–3 sentences per section, like 0007 (`decisions/README.md` has no ADR index: nothing to add there) |
| DF13 | `crates/core/Cargo.toml:3` `description`, `crates/core/src/lib.rs:3-15` docs | `…, the notification rule, and the Profile import parsers` / `… and the Server fingerprint trust flow ([`trust_model`]).` | add the traffic counters ([`traffic`]) and the session history ([`history`]) |
| DF14 | `crates/core/src/ui_model/mod.rs` module docs, `action.rs:9-11` `MenuId` docs | item list / `` `status`, `note`, `cancel_sign_in`, `no_profiles`, … `` | add the `Traffic` line rule (D6) and `traffic` after `status` in the closed id list |
| DF15 | `crates/core/src/settings_model/mod.rs:6-16` filter table, `crates/agent/src/ui/settings_view.rs:11-13` module docs | the four filter rows (busy, read-only, prompt, import sheet); `` The General section is drawn first, above the banner and the Profile list: … `` | the new pass entries and the history-confirm row (G5); `` The window has two tabs, `Profiles` and `History` (task 027). On `Profiles` the General section is drawn first, … `` plus a History paragraph |
| DF16 | `crates/agent/src/ui/controller.rs:5-8` (Task 010 paragraph) and `:1-3`, `crates/agent/src/runtime/reconnect.rs:1-3` module docs | `` every `StateChanged` goes to the Reconnect policy driver … `` | the tracker paragraph (order: auto-answer → tracker → driver; `user_step` feeds the tracker the user steps it sends the driver) and the driver's `DropDecision` line |

## Step-by-Step Instructions

1. **Core `traffic`** — `crates/core/src/traffic/mod.rs` + `tests.rs`: types, `IfName::parse`, `find_sample`, `Counter`, `format_bytes`, `traffic_text`, `POLL_STEP`. Tests T01–T11 first (red), then code. Register `pub mod traffic;` in `lib.rs`.
2. **Core `history`** — `crates/core/src/history/{mod.rs, codec.rs, text.rs, tracker.rs, tests.rs, tracker_tests.rs}`: record + `EndKind` + `GiveUpKind`; codec (decode, encode, prune, `newest_first`); texts; `LocalZone`; `Tracker` (table above). Tests T16–T39, T40–T44, T53 first.
3. **Core `ui_model`** — `MenuId::Traffic`, `UiModel::set_traffic`, `view()` item, `same_structure`. New `ui_model/traffic_tests.rs` with T12–T15.
4. **Core `settings_model::history`** — `history.rs`, `history_tests.rs`; wire `Tab`/`History` into `SettingsMsg`, `SettingsEffect`, `SettingsView`, `update` and the filter functions (`busy_passes`, `read_only_passes`, `prompt_passes`, `sheet_passes`, new `confirm_passes`). Tests T50–T57.
5. **ADR 0009** + `platform/ifstats.rs` (`MacInterfaceTable`; `libc = "0.2.191"` added to the root `[workspace.dependencies]` and `libc.workspace = true` to the agent's `[target.'cfg(target_os = "macos")'.dependencies]` (already in `Cargo.lock`, no new crate); lint comments DF9), `platform/mod.rs` (module without `forbid`, export), `lib.rs` docs; `platform/macos.rs` `MacLocalZone` (+ objc2-foundation features `NSTimeZone`, `NSDate`). Tests T70, T71.
6. **Agent `runtime/history_file.rs`** + `history_file_tests.rs` (T45, T46).
7. **Agent `runtime/history_worker.rs`**, `UiMsg` variants; `tests/history_worker.rs` (T47–T49, T68).
8. **Driver** — `runtime/reconnect.rs`: `DropDecision` after the turn; `tests/reconnect_flow.rs` T64.
9. **Controller** — `ControllerDeps.history`, `HistoryDeps::none()`, tracker wiring (order: auto-answer → tracker → driver), `user_step` replacing the four `drive(DriverMsg::UserConnect | UserDisconnect | Cancel)` calls (`controller.rs:739`, `:983`, `:994`, `:1034` at ce8df86), `next_deadline`, Tick, Exit, `run_settings` `History`, `HistoryDone`, shutdown. Update the 7 test constructors (`menu_flow`, `otp_flow`, `password_prompt_flow`, `reconnect_flow`, `settings_flow`, `totp_flow`, `trust_flow`) with `history: HistoryDeps::none()`. The list is unchanged by 020/025/026 (`grep -rln "ControllerDeps {" crates/agent` at ce8df86: these 7 plus `ui/tray.rs`). New `tests/history_flow.rs` (T60, T60b, T61–T63, T65).
10. **Tray** — `Traffic` item handle and `set_text`; real `HistoryDeps`.
11. **Settings view** — tab bar, History tab, confirm modal; kittest T58, T59.
12. **Docs** — DF5–DF16 (DF2–DF4, and DF8b if T59 needs it, go to the orchestrator in the round log's _Notes_; DF1 is applied).
13. Final runs (quick): `make tools-up`; `make x CMD="cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core -E '<the new and changed test filters>' && cargo nextest run -p agent -E '<…>'"`; `make security`; `node scripts/claims-scan.mjs`.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G5 each have a threat line, a closed allow-list, a default branch and an unknown-construct test with a test-defined construct (`zz_test_field`, `zz_test_if0`); refusals are "skipped and counted" (G1), `None` (G2), `NotRegularFile`/`TooLarge`/`UnknownVersion` (G3), unchanged state (G4, G5). §8b's two shapes (line cap, `deny_unknown_fields`) are T36/T44. |
| 2 Kinds | pass | Closed lists: `EndKind` (6, from §2), `GiveUpKind` (11, exhaustive `From<GiveUpReason>`), `HistoryError` (4), `HistoryJob` (4), `HistoryMsg` (4), `SettingsTab` (2), tracker states (5, `AwaitDecision` with a `user_ended` flag), `UserStep` (3) and its table (unlisted pairs change nothing), `IfName` (one pattern; else `None`), units (4), end texts (6). Searched `grep -n "pub enum GiveUpReason" -A30 crates/core/src/reconnect/mod.rs` (11 variants at ce8df86, `SignInNeeded` new from task 020, all mapped) and `grep -n "pub enum TunnelState" -A50 crates/core/src/ipc/tunnel.rs` (7 kinds, each has a tracker row or "changes nothing"). |
| 3 Locks | N/A — no lock: the tracker is main-thread only; file I/O is one thread with one channel (T49). |
| 4 Tests | pass | Every AC (6), the domain ruling's test row (T39, T60b), §8 edge (wrap, two Connected, clock), §8b (line cap, deny_unknown_fields), §9b (009, 010/014, 011, 017) and §13 line (7) maps to a row above; human-run QA (§11, VoiceOver reading) is outside the automated table (T58 asserts the AccessKit labels). |
| 5 Known limits | pass | 4–14 listed and DF4 asks the orchestrator to add them to the task doc's §8. Constants named and unverified on hardware: `MAX_FILE_BYTES` (derived), 32-bit counter width (checked in libc source, `apple/b64/mod.rs` `if_data`). |
| 6 Siblings | pass | `grep -rn "app_support_dir\|data_dir()" crates/agent/src` → profile store, marker (rows above); `grep -rn "UiMsg::State\|DriverMsg::State" crates/agent/src` → controller and driver only (rows above); `grep -rln "history.jsonl\|HISTORY_FILE_NAME" crates` → nothing (the only `history` hits are egui undo history in `settings_view.rs`, `prompt_view.rs`, `otp_view.rs`); `grep -rn "DriverMsg::UserConnect\|DriverMsg::UserDisconnect\|DriverMsg::Cancel" crates/agent/src` → controller.rs:739, :983, :994, :1034 (the four `user_step` sites) and the driver's own match; merged 020/025/026 diff (`git diff 4aef267 HEAD -- crates`) → new give-up reason `SignInNeeded` only, no new `TunnelState`/`ExitReason` (tunnel.rs unchanged), new `UiMsg::SignInStarted` (no session effect), sibling rows added. |
| 7 Doc fixes | pass | Searches at ce8df86: `grep -rn "reconnect\.toml"` (architecture.md:48, tech spec:28, marker.rs, profiles.rs:3 — the last two name their own file only); `grep -rln "ADR 0007\|0007-unsafe"` (Cargo.toml, agent Cargo.toml, lib.rs, platform/mod.rs, login_item.rs, power.rs, app.md:189: rows DF7, DF9–DF11; ADRs 0006/0007 name their own files only; root Cargo.toml's line names the block2 dependency only, unchanged; login_item.rs/power.rs name their own ADR only); `grep -n "if_data64\|one decimal"` in the task doc (DF2 :114, DF3 :32-33; §11 already reworded: DF1 applied); `ls decisions/` → 0008 taken by the vpnc wrapper, so the new ADR is 0009 (D2, DF7, DF9–DF12, step 5); `grep -n "General section is drawn first"` settings_view.rs (DF15). |
| 8 Outbound order | N/A — no outbound call or job. |
| 9 Stale text | pass | No "open decision" (D1–D8 are decisions with their rows; a ruling against one changes the named rows); round 1; Rust test idioms only; no contract (none in this project). |
