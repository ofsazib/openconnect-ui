run: quick

# 010 implementer, round 3 (fix, full, approach: change)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `git merge origin/dev` conflict resolution, `git commit --no-edit` (merge commit), `git push` | 0 | 8e23b60 |
| `make x CMD="cargo fmt --all --check"` | 0 | 87f6503 |
| `make x CMD="cargo clippy --workspace --all-targets --all-features --locked -- -D warnings"` | 0 | 87f6503 |
| `make x CMD="cargo check --workspace --all-targets --no-default-features --locked"` | 0 | 87f6503 |
| `make x CMD="cargo nextest run -p agent -p ocui-core --all-features --locked -E 'test(marker) \| binary(reconnect_flow) \| binary(settings_flow) \| binary(settings_worker) \| binary(menu_flow) \| binary(off_main_thread) \| test(reconnect::) \| test(settings_model) \| test(credentials::)'"` | 0 (143 passed) | 87f6503 |
| `make security` | 0 | 87f6503 |
| `node scripts/claims-scan.mjs` | 0 (114 lines, all under `docs/03-backlog/`) | 87f6503 |
| red checks (temporary, reverted): `marker_file::load` without its open flags → T37, T38 fail; `sync_dir` without its flags → T38b blocks; controller without `DriverMsg::Profiles` → T20m fails | 1 each | 87f6503 + uncommitted |

| file edited | commit |
| --- | --- |
| `crates/agent/src/lib.rs`, `crates/core/src/lib.rs`, `crates/agent/src/runtime/mod.rs`, `crates/agent/src/ui/controller.rs` (conflicts); `crates/agent/src/runtime/reconnect_tests.rs`, `crates/agent/tests/reconnect_flow.rs`, `crates/agent/tests/settings_flow.rs` (build fixes) | 8e23b60 (merge) |
| `crates/agent/src/runtime/reconnect.rs`, `crates/agent/src/ui/controller.rs`, `crates/agent/tests/reconnect_flow.rs` (T20m) | 3da2a6f |
| `crates/agent/src/platform/files.rs` (new), `crates/agent/src/platform/mod.rs`, `crates/agent/src/runtime/marker_file.rs` (new), `crates/agent/src/runtime/marker_file_tests.rs` (new), `crates/agent/src/runtime/mod.rs`, `crates/agent/src/runtime/reconnect.rs`, `crates/agent/tests/reconnect_flow.rs` (T35 `fifo`), `crates/core/src/reconnect/marker.rs`, `crates/core/src/reconnect/marker_tests.rs`, `crates/agent/Cargo.toml`, `Cargo.lock`, `010-log-plan.md` (`## Fix Round 3`, G5 row) | 87f6503 |

## Merge resolution (origin/dev, task 011)

| file | conflict | resolution |
| --- | --- | --- |
| `crates/agent/src/lib.rs` | crate doc | one sentence naming both: Settings window (egui, task 011) and the Reconnect policy driver |
| `crates/core/src/lib.rs` | crate doc | lists `reconnect` and `settings_model` |
| `crates/agent/src/runtime/mod.rs` | `pub mod`, `UiMsg` variants | both: `reconnect` + `settings_worker`; `Reconnect(..)` + `Settings(..)` + `SettingsDone(..)` |
| `crates/agent/src/ui/controller.rs` | imports, `Controller` fields, `new` init, `Effect` arms | both sides; `Effect::CancelReconnect` and `Effect::OpenSettings` arms kept; `Effect::Exit` sends `DriverMsg::Quit` then discards the Settings state (011's code unchanged) |
| `reconnect_tests.rs`, `tests/reconnect_flow.rs` (TestStore) | 011 added `CredentialStore::has_password` | delegate to the inner `MemoryStore` (counters unchanged) |
| `tests/reconnect_flow.rs` harness | 011 added `ControllerDeps.profile_repo` | `UnavailableRepo` (as `menu_flow`) |
| `tests/settings_flow.rs` harness | 010 added `clock`, `random`, `marker_dir` | `SystemClock`, `StdRandom::new()`, `None` (as `menu_flow`) |
| integration (3da2a6f, not a conflict) | the driver kept its start-time Profile list while 011 edits Profiles at run time | `DriverMsg::Profiles(list)` sent from `on_settings_done`; driver `select!` `biased` (T20m) |

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| r2 F1 | check-then-use on a path (TOCTOU) reading disk input | `git diff origin/dev...HEAD -U0 -- crates` for `symlink_metadata\|metadata(\|File::open\|OpenOptions\|fs::read` → marker `load` and `save` (temp create, rename, dir fsync) only | `load`: one open + handle checks (T31, T37 7 shapes, T38 both races, T35 `fifo`); `save` dir fsync: `O_DIRECTORY \| O_NONBLOCK` (T38b); temp `O_EXCL` and rename (T38b symlinks) |
| r2 F1 (outside this task) | same | `grep -rn symlink_metadata crates/agent/src crates/core/src` → Profile store reader (r2 N1, deferred), `agent/src/profiles.rs` `ensure_private_dir` (check then `set_permissions` by path, task 009), `core/src/logging/{dir,rolling}.rs` (task 002) | not changed (other tasks' code); for the orchestrator |
| merge gap | driver state copied at start, changed by another component at run time | `grep -n 'deps.profiles' crates/agent/src/runtime/reconnect.rs` → `known` check and attempt lookup, both read the replaced list | T20m |

## Notes

| line | cleared by |
| --- | --- |
| `marker_file.rs` docs: "a symlink at the file's path is never followed (`ELOOP`)" | `O_NOFOLLOW` in `platform::files::open_read_nofollow`; T37 symlink rows, T38 |
| `marker_file.rs` docs: "a FIFO at the path doesn't block the open … refused by `fstat`" | `O_NONBLOCK`; T37 `Fifo`, `SymlinkToFifo` under a 3 s watchdog; T38 FIFO swap |
| `marker_file.rs` docs: "nothing swapped in after the open is read" | checks and read on the one handle (`read_handle(file)`); T38 |
| `marker_file.rs` docs: 7-row open-outcome table (closed) | rows 1–6: T31/T37; row 7 (`Io(kind)`): T31 mode 000 (`PermissionDenied`) |
| `marker_file.rs` docs: save "`O_CREAT \| O_EXCL` never follows a symlink", "rename replaces a symlink, never its target", "dir open fails without blocking" | T38b |
| `core marker.rs` docs: "This module is the codec only" | `load`/`save` removed from core; `grep -n 'fn load\|fn save' crates/core/src/reconnect/marker.rs` → none |
| `reconnect.rs` docs: `DriverMsg::Profiles` "replaces the list without a policy step; a deleted Profile's attempt ends `Failed(TaskEnded)` with no socket" | `continue` before `policy.step`; T20m (0 frames) |
| Known limit 11 (task doc §8, as written) | now true: every non-regular shape → `NotRegularFile`, never a hang |

| for the orchestrator | detail |
| --- | --- |
| architecture | marker file I/O moved from `ocui_core` to the Agent (`runtime/marker_file.rs`, flags in `platform/files.rs`) because core takes no OS crate; `nix` added to the Agent's macOS dependencies (already a workspace dependency, used by the Helper) |
| `010-log-orch.md` | left unstaged with the orchestrator's working-tree edits (only the staged version went into the merge commit), so the tree is not clean for that one file |
| an attempt already running when a Settings job deletes or edits its Profile | keeps the Profile it started with (the list change affects later attempts only) |
| `menu_flow` `no_secret_or_personal_data_in_logs_or_other_frames` | fails under plain `cargo test` (threads share the log capture), passes under nextest (the project's runner); not changed |
| r2 N1 and `ensure_private_dir` | same class in other tasks' code; deferred per the spawn prompt |
