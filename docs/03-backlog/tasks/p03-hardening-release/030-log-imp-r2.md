# 030 — implementer round 2

run: quick · mode: fix · size: full · approach: change (closed list plus stated limits) · code SHA 603a410

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all -- --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo nextest run --no-fail-fast -p ocui-core -p helper -E 'test(/ipc::peer/) \| (package(helper) - binary(vpnc_wrapper) - binary(install_script))'"` | 100: fmt 0, clippy 0; 225/227 passed; 2 failed (rows below) | 603a410 code, uncommitted then (README wording only changed after) |
| ↳ `platform::openconnect::tests::exited_parent_with_a_child_holding_stdout_times_out`, `slow_version_times_out_and_is_killed` alone | 0 (2/2): flakes under load (load avg 12–25), file untouched by this task | 603a410 |
| `make x CMD="cargo nextest run -p helper --lib -E 'test(/signature_tests/)'"` ×3 | 0 (27/27 each; incl. T41–T47) | 603a410 |
| red: `PeerBinding::recheck` forced to `Ok` (reverted) | 100: T42, T45, T46, T47 fail | uncommitted, reverted |
| red: token read moved after the permit wait (reverted) | 100: T41 fails (0 reads) | uncommitted, reverted |
| `node scripts/claims-scan.mjs` | 0 (135 lines; Notes) | 603a410 |
| `node scripts/merge-recheck.mjs --pre-review` | `continue` | 603a410 |
| `make security` | 0 (gitleaks ×2 no leaks, semgrep no issues, cargo audit, cargo deny, osv-scanner) | 603a410 |

Files edited: `crates/core/src/ipc/peer.rs`, `crates/helper/src/server/{connection,signature,signature_tests}.rs`, `crates/helper/src/server/signature_tests/binding.rs` (new), `README.md`, `docs/01-technical-specs/07-coding-standards/app.md`, `030-log-plan.md` (G1 row, Known limits 3 and 10, probe row, T2/T23–T25/T40 names, `## Fix Round 2`).

## Not run

| what | why |
| --- | --- |
| `make test` (writing run) | run level quick (run-level guard) |
| preflight, test-related, baseline | run level quick |
| helper `vpnc_wrapper`, `install_script` binaries | untouched by the diff; known (KF-006) / load-sensitive flakes in round 1 |
| agent `release_check` / `bundle_check` | untouched since round 1 final runs (33/33 at 60e8af2) |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| normal F1 | identity snapshot taken after the peer can change its image | token read site: `git grep -n "peer_audit_token" crates/helper/src` → `connection.rs` (accept, per frame, subscriber) only | T41 (order), T43/T44 (real exec) |
| security F1 | identity not bound to the frame's sender | every place a frame is handled or a byte written after the check: main loop frame, subscriber first event, `StateChanged`, `OtpRequested`, `Lagged`, `CookieIssued`, subscriber frame | recheck before each; T45, T46 (4-row `KShape` table), T47; Otp/Lagged/Cookie share `subscriber_still_bound` (not separately driven) |
| normal note | stale Test table names | T2, T23–T25, T40 | renamed in plan |

## Notes

| line | cleared by |
| --- | --- |
| `README.md:143-156` team-id paragraph (accept check, re-read per frame/event, not covered a/b/c, 030.01) | T41–T47; Known limit 10 |
| `app.md:105` re-read sentence | T41, T42, T45–T47 |
| `signature.rs` module doc, `PeerBinding::recheck`, `check_signature` docs | T41, T42, `token_rules` (Verified binds the checked token) |
| `connection.rs` `handle` / `serve_subscriber` docs | T45–T47 |
| `peer.rs` `PeerChanged` doc | T11 row, T45–T47 log `kind="peer_changed"` |

| note for the orchestrator |
| --- |
| Task doc edits needed (Doc fixes in plan `## Fix Round 2`): §1 wording, §8 Known limit 3 (corrected: the token is looked up by pid at read time), §8 Known limit 10 (new, text in plan Known limits). |
| Known limit 10: 030.01 (nonce, refuse pre-check bytes) closes (a) only. (b) a holder's frame followed by the checked process's own socket use before the re-read, and (c) a read-only holder reading one reply/event, remain after 030.01; they need the allowed binary's own I/O to interleave with the holder's. Decide whether 030.01's scope should add anything for them. |
| `LOCAL_PEERTOKEN` names the socket's last user (observed: a fork holder blocked in `recv` already becomes the last user), which is what makes the re-read catch T46/T47. |
| T44 pins token-before-verify with a real peer; the before-permit order is pinned by T41 (T44 stays green if the read moves after the permit but before the verifier). |
