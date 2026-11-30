verdict: FAIL
mode: plan
pass_sha: bc37297

# 032 — plan review re-check, round 1 (plan2)

Scope: F1–F9 of `032-log-rev-r1-plan.md`. I checked the plan's `## Plan fix` section (ba7157b),
the orchestrator's wording edits (c1db2d9), the new decisions D23–D26, the revised D4, D6, D11
and D21, and the lines these changes touch (rules templates, G2, T1/T9/T10c/T10e/T18/T26/T30/T31/T32,
Outbound order, Known limits, Siblings, Doc fixes, Self-review). `git pull`: already up to date
(HEAD bc37297, which includes the dev merge 0dcfc0d from task 022). No code, tests or probes were
run (plan mode, run: quick).

## Earlier findings

| finding                   | status                                                                                                                                                                                            |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 uninstall order        | fixed: D21 runs the bootout first (and waits until launchd no longer lists the job), then flush, release and delete; T30 asserts bootout before `-F`; P16; Known limit 21                         |
| F2 traffic kinds          | fixed: D23 (TCP on the Profile's port, UDP on any port, NDP at link scope, DHCPv6); T1 and T31 rows; Known limits 19 and 20                                                                       |
| F3 reuse key              | fixed: D4 reuses on `(profile_id, host, port)` match; `allow_lan` comes from the request; `host` is in the state file (G2, T9 shapes `a;b` / `pass all`); T10c rows                               |
| F4 restore errors         | fixed: closed outcomes in D24 and _Outbound order_; T10e and T26 rows. But see R1 (what the menu then claims)                                                                                     |
| F5 shared dir             | fixed: D25 (0700, `mode & 0o077 == 0`, rmdir only when empty); Siblings row for 029; T18 and T30                                                                                                  |
| F6 stop siblings          | fixed: D6 rewritten; Siblings rows for `CancelReconnect`, `CancelSignIn`, 022, 023, 024, 036; T32                                                                                                 |
| F7 known limits (wording) | fixed in the plan (15–17). The task doc §8 still lists 3 limits; the plan's _Doc fixes_ row "add Known limits 4–17 and 19–21" assigns that edit to the orchestrator, so it is accepted as tracked |
| F8 doc fixes (wording)    | fixed: §2 :35, :51, §4c :64, §8b :120, :123 and AC8 applied in c1db2d9; the 029 row is in _Doc fixes_                                                                                             |
| F9 stale token            | fixed: D26 `boot_id`; T10e and T30 rows for another boot and for an unreadable id; P18. See R2 for the new program's guard                                                                        |

## Rulings

| #             | ruling                                                                                                                                                                                                                                              |
| ------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D4 (revised)  | Approved                                                                                                                                                                                                                                            |
| D6 (revised)  | Approved                                                                                                                                                                                                                                            |
| D11 (revised) | Approved (9 keys)                                                                                                                                                                                                                                   |
| D21 (revised) | Approved (bootout first, absolute `$PREFIX` paths, release only a same-boot token, exit 1 with nothing touched when the bootout fails)                                                                                                              |
| D23           | Approved. Passing UDP to the gateway on any port (Known limit 19) is an accepted widening: the server is the one trusted endpoint, and its DTLS port isn't known before connect. The NDP rules are limited to link scope and the four message types |
| D24           | Approved with R1: serving anyway keeps the escape hatch reachable, but the user must not be told traffic is blocked when the rules never loaded                                                                                                     |
| D25           | Approved                                                                                                                                                                                                                                            |
| D26           | Approved with R2: `/usr/sbin/sysctl` with a fixed argv is acceptable (the Helper forbids `unsafe`, so no `sysctlbyname`; the binary is SIP-protected). As a third spawned program it needs a guard row and its own runner test                      |

## Findings (most severe first)

### R1 — D24: after a failed restore the menu says `Kill switch on — internet blocked` while nothing may be blocked

- Where: D24; _Outbound order_ → Restore (`-E` failed or `-f -` failed → `Active` + `degraded`);
  D16 status row; T32.
- What: when `-E` or the load fails at Helper start, the worker reports `Status.kill_switch:
Active`, and the Agent shows the error icon and `Kill switch on — internet blocked`. With pf not
  enabled or the anchor empty, traffic actually flows outside the Tunnel. A security claim shown to
  the user is then false in a state the plan itself defines. No known limit states this, and the
  wire carries no `degraded` signal.
- Fixed looks like one of:
  - (a) `KillSwitchStatus` gains `Degraded` (wire `"Degraded"`, a closed enum). The menu shows
    `Kill switch not applied — traffic may leak` (error icon) with `Turn Off Kill Switch`. Add rows
    in T11, T12 (wire), T26 (`Status` after a failing pfctl) and T32.
  - (b) A Known limit in the plan and task doc §8: `22. If pfctl fails when the Helper restores the kill switch at start, the menu still says Kill switch on — internet blocked while the rules may not be loaded, until the next Kick or Connect loads them.`

  (a) is preferred, because the claim is shown to the user.

- Class: a status claim that is wider than the mechanism behind it.

| shape                                   | result                                  |
| --------------------------------------- | --------------------------------------- |
| restore `-E` exit 1                     | `Active` reported, pf not enabled by us |
| restore `-f -` exit 1                   | `Active` reported, anchor empty         |
| restore `-f -` stall                    | `Active` reported, anchor empty         |
| restore `WriteState` error, load ok     | `Active`, rules up (claim true)         |
| reload (Kick) `-f -` fails while active | old rules remain (claim true)           |

### R2 — D26 adds a third spawned program with no guard row and no runner test

- Where: D26; `platform/pf.rs` `boot_id`; Guards table (G4 still says "pfctl's argv is one of
  four fixed shapes"); Test Table (T17 covers `PfctlRunner` only; T9 covers `boot_id` only as a
  state-file value).
- What: the Helper now runs `/usr/sbin/sysctl` as root, and its stdout is a new external input
  that gets parsed. No row asserts the fixed argv `["-n","kern.bootsessionuuid"]`, the empty env,
  the deadline kill, or the refusal of non-UUID output. The Helper-command-set invariant and
  _Guards_ rule 3 require each one.
- Fixed looks like:
  - G4 becomes "Spawned programs other than openconnect (closed list): `/sbin/pfctl` with one of
    the four `PfCommand` shapes; `/usr/sbin/sysctl` with exactly `SYSCTL_BOOT_ID`".
  - New row T17b `platform::pf::tests::boot_id_runner`: a fake sysctl records argv equal to
    `["-n","kern.bootsessionuuid"]` and an empty env. Outputs: a canonical UUID → `Some`; empty
    output, `abc`, two UUID lines, a UUID plus trailing text, 4097 bytes, exit 1 → `None` (no
    release); a stall past the deadline → `None` and the child reaped.
  - `BootId::parse` unit rows.
  - The test seam (`--test-killswitch-dir` → `<dir>/sysctl`, or a stated reason the real sysctl
    is used in e2e).
- Class: a new privileged spawn without the fixed-argv guard the other spawns have.

| shape                      | result                                                           |
| -------------------------- | ---------------------------------------------------------------- |
| sysctl argv / env asserted | no row                                                           |
| non-UUID stdout            | no row (only the state-file `boot_id` in T9)                     |
| sysctl stall               | no row                                                           |
| sysctl exit ≠ 0            | covered as "unreadable" in T10e (controller fake), no runner row |
| e2e program seam           | unstated                                                         |

### R3 — [wording] The `lib.rs` doc-fix row still says two programs

`docs/03-backlog/tasks/p03-hardening-release/032-log-plan.md:276`, column _new_:
`` `Suspend`, `Kick`, `ProvideOtp`, `KillSwitchOff`). It spawns two programs: the pinned openconnect copy … and /sbin/pfctl with a `PfCommand` argv (task 032) ``
→ `` `Suspend`, `Kick`, `ProvideOtp`, `KillSwitchOff`). It spawns three programs: the pinned openconnect copy …, /sbin/pfctl with a `PfCommand` argv, and /usr/sbin/sysctl -n kern.bootsessionuuid (task 032) ``.
The self-review marked item 7 pass.

## Non-blocking notes

- accept: Known limit 19 (UDP on any port to the gateway); flagged as a guard widening.
- note: the safe record writes `profile_id`/`host` as empty strings. T9 should include `host = ""` with non-empty `gateways` → `Tampered` (an empty host is valid only in a safe record).

## Commands run

| command                                                           | exit |
| ----------------------------------------------------------------- | ---- |
| git pull --ff-only                                                | 0    |
| git log --oneline -6                                              | 0    |
| git diff a2a1a2c..HEAD -- (plan, task doc)                        | 0    |
| grep / sed -n on the plan, task doc, crates/helper/src/lib.rs:1-8 | 0    |
