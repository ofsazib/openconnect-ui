verdict: FAIL
mode: scoped
pass_sha: 2c57178ad3309b7a28f54d067ab5c619087862fb

# 030 — review, round 3 (scoped, run: quick)

Full gate not run, by policy; scoped to the diff. Run level quick: no test-related, no preflight,
no baseline. Read: `030-log-rev-r2.md`, `030-log-rev-r2-sec.md`, plan `## Fix Round 3`,
`030-log-imp-r3.md`, `git diff 54dafd6..HEAD` (b0cc9bc, merge 757c0a0 against both parents).

## Tests run

| run                                                                          | result                                         |
| ---------------------------------------------------------------------------- | ---------------------------------------------- |
| `cargo nextest run -p helper --lib -E 'test(/signature_tests\|cli::tests/)'` | 38/38 pass (T41–T49, T13 `flag_set_is_closed`) |
| 4.2 test-related                                                             | not run: run level quick                       |

## Earlier findings by id

| id                                                             | result                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| -------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| r2 sec F1 (sendfile holder)                                    | fixed per "state it, gate release": Known limit 10 (b) names it in the task doc §8, README:153-155, app.md:105 and the G1 threat line; T46 docstring corrected; T48 pins it (`pong`, no `peer_changed`), pass                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| r2 normal F1 (select/poll reader; README "030.01 closes this") | fixed: KL10 (c) says everything buffered, Session cookies included; README says 030.01 must land before any team-id release and "until then none of these cases is closed"; T49 pins it, pass                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| r2 normal F2 (per-call-site re-check)                          | not fixed as claimed → F1 below. Every subscriber write in `serve_subscriber` today goes through `Writer::write` (first State, first KillSwitchChanged, State, KillSwitchChanged, OtpRequested, Lagged, CookieIssued, frame reply), but the "only writer" construction does not hold                                                                                                                                                                                                                                                                                                                                                                                  |
| merge 757c0a0                                                  | correct: `clippy.toml` keeps 023's `doc-valid-idents` and 030's disallowed lists; helper `nix` features `socket`+`net`, `core-foundation`, `security-framework` kept; `lib.rs` both bind paths (`--socket` and default) take `signature.clone()` and `with_kill_switch(...)`; `cli.rs` T13 list adds the debug-only hidden `test_killswitch_dir` (032 T44 kept); `packaging.rs` keeps 023's `LOCATION_TEXT` plist keys and 030's `fixture_helper`; `connection.rs`: no dev line lost except the per-site writers that `Writer` replaces (same timeouts and logs); 032's `KillSwitchOff`/`Status` replies go through the main loop, re-checked before `session.handle` |

## Findings

### F1 — `subscriber::Writer` is not the only writer: the read half `serve_subscriber` keeps can write to the socket without the re-check (same class as r2 F2)

- Where: `crates/helper/src/server/connection.rs:144-147` (module doc "the half is a private field here, so `serve_subscriber` (which keeps only the read half) has no other way to write"), `:251` (`let (mut reader, half) = stream.into_split()`), plan G1 mechanism (`030-log-plan.md:87`, "the only writer of a subscribed connection") and Fix Round 3 row ("compile-time: no `UnixStream` or write half is in scope"), app.md:105 ("all of them go through one write function").
- What: tokio's `OwnedReadHalf` implements `AsRef<UnixStream>`, and `UnixStream` writes through `&self`. Inside `serve_subscriber`, safe code can write a frame to the subscriber without `PeerBinding::recheck`; the construction the plan uses to skip per-kind rows (the r2 F2 option 1) is not one. The code is right today (every write uses `writer.write`), but nothing stops a later write (a new event kind, as 032 just added two) from bypassing the re-check and compiling.
- Reproduced (temp test, `tokio::net::UnixStream::pair()`, `into_split()`, the read half only): each shape below wrote its bytes and the peer read them.
- Fixed looks like: `serve_subscriber` holds no handle that can write. For example, `subscriber` builds both halves (`subscriber::split(stream, peer, timeout) -> (Reader, Writer)`), with `Reader` a newtype that exposes only `read`/`read_exact` (no `AsRef`/`AsFd`/`as_ref`), so the "only writer" claim holds without `unsafe` (which the Helper forbids). Or narrow the claims (module doc, G1, app.md) and add the per-kind T47 rows r2 F2 option 2 listed (first state, KillSwitchChanged, OtpRequested, CookieIssued, Lagged).
- Class: a guard claimed "by construction" where the construction leaves a write handle reachable.
- needs permanent test: a compile-fail or parsed check is not required if the `Reader` newtype removes the handle; with the narrowed claim, the per-kind rows.

| shape (through the read half only, safe code)                                | result        |
| ---------------------------------------------------------------------------- | ------------- |
| `reader.as_ref().try_write(..)`                                              | bytes written |
| `reader.as_ref().try_write_vectored(..)`                                     | bytes written |
| `reader.as_ref().as_fd().try_clone_to_owned()` → std `UnixStream::write_all` | bytes written |
| `nix::unistd::write(reader.as_ref(), ..)`                                    | bytes written |
| `nix::sys::socket::send(reader.as_ref().as_raw_fd(), ..)`                    | bytes written |

## Probes (new)

| probe                                                                                                                      | result                                                                                                    |
| -------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| read half write shapes (5, above)                                                                                          | F1                                                                                                        |
| holder `sendmsg_x` (private syscall 481) on the shared socket, P last user before                                          | token → K (caught; not a new open shape)                                                                  |
| holder `recvmsg_x` (480)                                                                                                   | ran; inconclusive (K already last user); the read side is KL10 (c) anyway                                 |
| KL10 text vs r2 probe tables (sendfile, write, writev, sendmsg, recv, MSG_PEEK, aio, SO_DELEGATED, select, poll, FIONREAD) | every open shape named in KL10 (a)–(d); every caught shape is a write/send- or recv-family call as stated |
| T48, T49                                                                                                                   | pass                                                                                                      |

## Not reviewed (scoped)

- Anything outside the three scope items; the 023/032 merged code beyond the conflict files named; test-related (run level quick).

## Non-blocking notes

- accept: a frame a subscriber sends is decoded and run through `session.handle` before any re-check (`connection.rs:316-321`); in state `Subscribed` the session only answers `Malformed` and closes, and that reply goes through `Writer::write` (re-checked), so nothing is served. KL10 / app.md "before each frame it handles" is loose for this one path; worth a word when F1's docs are touched.

## Commands run

| command                                                                                          | exit      |
| ------------------------------------------------------------------------------------------------ | --------- |
| `git fetch origin`; `git log 54dafd6..HEAD`; `git diff 757c0a0^1/^2 757c0a0 -- <conflict files>` | 0         |
| `make x CMD="cargo test -p helper --test zz_rev3s_030 -- --nocapture"` (temp, read-half shapes)  | 0         |
| `cc x.c && ./x` (temp, /tmp: `sendmsg_x` / `recvmsg_x`)                                          | 0         |
| `make x CMD="cargo nextest run -p helper --lib -E 'test(/signature_tests\|cli::tests/)'"`        | 0 (38/38) |
| temp probes `crates/helper/tests/zz_rev3s_030.rs`, `/tmp/rev3s_030` removed                      | 0         |
