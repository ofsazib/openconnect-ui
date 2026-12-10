# OpenConnect UI — app (`.`). Every target runs its tools on the host (macOS); versions are pinned in
# tools.versions and rust-toolchain.toml, and each target checks the ones it needs.
# Written for make 3.81 syntax; `check` re-runs its steps under GNU make 4+ (gmake on macOS).

SHELL := /bin/bash
.DEFAULT_GOAL := help

include tools.versions
-include .worktree.local

export PATH := $(HOME)/.cargo/bin:$(HOME)/.local/bin:$(PATH)
export SIGN_IDENTITY NOTARY_PROFILE BUILD_NUMBER RELEASE_ARCH

HOST_CORES ?= $(shell getconf _NPROCESSORS_ONLN 2>/dev/null)
PARALLEL_WORKTREE := $(if $(wildcard .worktree.local),1,0)
BUILD_NUMBER ?= 1
TOOLS := bash scripts/check-tools.sh
LOCK := bash scripts/heavy-lock.sh run --app app

# GNU make 4+ runs check's steps in parallel: this make when it is 4+, else gmake 4+, else none.
MAKE_MAJOR := $(firstword $(subst ., ,$(MAKE_VERSION)))
PARALLEL_MAKE := $(shell \
	if [ "$(MAKE_MAJOR)" -ge $(GNU_MAKE_MIN) ] 2>/dev/null; then echo '$(MAKE)'; \
	elif command -v gmake >/dev/null 2>&1 && [ "$$(gmake --version | sed -n '1s/^GNU Make \([0-9]*\).*/\1/p')" -ge $(GNU_MAKE_MIN) ] 2>/dev/null; then echo gmake; fi)

# Runs the test command of $(1) (evidence report args) inside the heavy-run lock, unless the
# caller (check) already holds it.
define locked
if [ -n "$${HEAVY_LOCK_HELD:-}" ]; then $(1); else $(LOCK) $(2) -- $(1); fi
endef

.PHONY: help fmt fmt-check lint typecheck test test-related security security-db check preflight \
	tools-up tools-down x dev host-tools host-tools-ci build bundle bundle-openconnect helper-imports perf sign notarize dmg release release-adhoc helper-install helper-uninstall it linux-check

help: ## List targets
	@awk 'BEGIN {FS = ":.*## "} /^[a-z][a-z-]*:.*## / {printf "  %-13s %s\n", $$1, $$2}' $(MAKEFILE_LIST)

fmt: ## cargo fmt --all (check mode in check: cargo fmt --all --check)
	@$(TOOLS) rust
	cargo fmt --all

fmt-check:
	@$(TOOLS) rust
	cargo fmt --all --check

lint: ## cargo clippy --workspace --all-targets --all-features -- -D warnings, zero issues
	@$(TOOLS) rust
	cargo clippy --workspace --all-targets --all-features --locked -- -D warnings

typecheck: ## cargo check --workspace --all-targets --all-features (and --no-default-features), then the same --all-features check for x86_64-apple-darwin (scripts/check-x86.sh)
	@$(TOOLS) rust
	cargo check --workspace --all-targets --all-features --locked
	cargo check --workspace --all-targets --no-default-features --locked
	bash scripts/check-x86.sh

test: ## cargo nextest run (cargo test when nextest is absent) under cargo llvm-cov, coverage gated at 80 % lines, plus doctests (not counted in coverage)
	@$(TOOLS) rust cargo-llvm-cov cargo-deny node
	@threads=$$(bash scripts/check-workers.sh "$(TEST_WORKERS)" "$(HOST_CORES)" $(PARALLEL_WORKTREE)) || exit 1; \
	export TEST_THREADS="$$threads"; \
	$(call locked,node scripts/write-test-evidence.mjs --app app --mode full --runner nextest --raw .test-evidence-raw.xml --workers "$$threads" -- bash scripts/app-test.sh,test)

test-related: ## Tests of the workspace crates the branch changed plus the workspace crates that depend on them
	@$(TOOLS) rust cargo-nextest node
	@threads=$$(bash scripts/check-workers.sh "$(TEST_WORKERS)" "$(HOST_CORES)" $(PARALLEL_WORKTREE)) || exit 1; \
	export TEST_THREADS="$$threads"; mkdir -p target; \
	expr=$$(node scripts/app-related.mjs --files-out target/related-files.txt) || exit $$?; \
	if [ -z "$$expr" ]; then \
		node scripts/write-test-evidence.mjs --app app --mode related --selection crates --runner nextest --raw .test-evidence-raw.xml --files-from target/related-files.txt --empty; \
	else \
		$(call locked,node scripts/write-test-evidence.mjs --app app --mode related --selection crates --runner nextest --raw .test-evidence-raw.xml --workers "$$threads" --files-from target/related-files.txt -- bash scripts/app-test.sh --related "$$expr",test-related); \
	fi

security: ## gitleaks, cargo audit (RustSec), cargo deny check (licences, advisories, bans, sources), osv-scanner (Cargo.lock, crates/it/Cargo.lock; cargo audit and cargo deny also over crates/it), semgrep (p/owasp-top-ten + p/rust); offline, run from the host's pinned tools
	@$(TOOLS) rust gitleaks cargo-audit cargo-deny osv-scanner semgrep
	@bash scripts/app-security.sh run

security-db: ## Fetch the RustSec advisory database and the osv-scanner data that security reads offline (the one network step)
	@$(TOOLS) rust cargo-deny osv-scanner
	@bash scripts/app-security.sh fetch

check: ## Format check, clippy, cargo check, tests, security and helper-imports; must pass before every push
	@if [ -z "$(PARALLEL_MAKE)" ]; then echo "GNU make $(GNU_MAKE_MIN)+ is needed for check: brew install make (macOS ships make 3.81)" >&2; exit 2; fi
	@$(LOCK) check -- $(PARALLEL_MAKE) -j4 --output-sync=target fmt-check lint typecheck test security helper-imports

preflight: ## Pre-push gate scoped to the diff
	@echo "1/5 clean branch"
	@test -z "$$(git status --porcelain)" || { echo "preflight: the working tree is not clean" >&2; exit 1; }
	@if git log --format='%(trailers:key=Co-Authored-By,valueonly)' origin/dev..HEAD | grep -q .; then \
		echo "preflight: a commit on this branch has a Co-Authored-By trailer" >&2; exit 1; fi
	@echo "2/5 fmt + clippy"
	@$(MAKE) -s fmt-check lint
	@echo "3/5 security"
	@$(MAKE) -s security
	@echo "4/5 related tests"
	@$(MAKE) -s test-related
	@echo "5/5 claims list"
	@node scripts/claims-scan.mjs

tools-up: ## No-op kept for the make contract (tools run on the host)
	@echo "tools run on the host; nothing to start"

tools-down: ## No-op kept for the make contract (tools run on the host)
	@echo "tools run on the host; nothing to stop"

x: ## Run CMD on the host with the pinned toolchain (e.g. make x CMD="cargo nextest run -p ocui-core")
	@if [ -z "$(strip $(CMD))" ]; then echo 'make x needs CMD="<command>"' >&2; exit 2; fi
	@$(TOOLS) rust
	@$(CMD)

dev: ## Run the app from the workspace and rerun on change (bacon run, or cargo watch -x run)
	@$(TOOLS) rust bacon
	bacon agent

host-tools: ## Install the pinned host tools: the rust-toolchain.toml toolchain via rustup, cargo-nextest, cargo-llvm-cov, cargo-audit, cargo-deny and bacon with cargo install, then host-tools-ci (GNU make 4+, gitleaks, osv-scanner, semgrep, node, the version check, security-db), then the bacon version check
	@command -v rustup >/dev/null 2>&1 || { echo "host-tools: rustup is needed: https://rustup.rs" >&2; exit 1; }
	rustup toolchain install
	cargo install --locked cargo-nextest@$(CARGO_NEXTEST_VERSION)
	cargo install --locked cargo-llvm-cov@$(CARGO_LLVM_COV_VERSION)
	cargo install --locked cargo-audit@$(CARGO_AUDIT_VERSION)
	cargo install --locked cargo-deny@$(CARGO_DENY_VERSION)
	cargo install --locked bacon@$(BACON_VERSION)
	@$(MAKE) host-tools-ci
	@$(TOOLS) bacon

host-tools-ci: ## The pinned host tools other than the cargo tools: GNU make 4+ (brew install make, when only macOS's make 3.81 is there; this target itself runs nothing in parallel), the toolchain via rustup, gitleaks, osv-scanner, semgrep, node; then the version check of those and of cargo-nextest, cargo-llvm-cov, cargo-audit and cargo-deny (installed before: by host-tools, or in CI by taiki-e/install-action, task 049), then security-db (network; not part of check). Runs no cargo install
	@if [ -z "$(PARALLEL_MAKE)" ]; then brew install make; fi
	@command -v rustup >/dev/null 2>&1 || { echo "host-tools-ci: rustup is needed: https://rustup.rs" >&2; exit 1; }
	rustup toolchain install
	brew install gitleaks osv-scanner
	@command -v pipx >/dev/null 2>&1 || brew install pipx
	pipx install --force semgrep==$(SEMGREP_VERSION)
	@command -v node >/dev/null 2>&1 || brew install node
	@$(TOOLS) rust cargo-nextest cargo-llvm-cov cargo-audit cargo-deny gitleaks osv-scanner semgrep node
	@$(MAKE) security-db

build: ## Release build of the workspace (cargo build --release --locked)
	@$(TOOLS) rust
	cargo build --release --locked --workspace

bundle: ## Assemble the .app bundle (Info.plist with LSUIElement and LSMinimumSystemVersion = the bundled openconnect's highest minos, at least 13.0; icons, embedded Helper, the bundled openconnect of make bundle-openconnect) from release builds for the triples of packaging/lib.sh release_triples (aarch64-apple-darwin and x86_64-apple-darwin, joined with lipo into universal binaries; or, with RELEASE_ARCH=arm64|x86_64, only that architecture's triple and slice: CI builds one per job, tasks 034, 034.04) once the built Helper slices pass scripts/helper-imports.sh --no-build (G5); ad-hoc signed so it launches locally (not part of check)
	@$(TOOLS) rust
	@bash packaging/release-triples.sh >/dev/null
	cargo build --release --locked --workspace $(foreach t,$(shell RELEASE_ARCH=$(firstword $(filter arm64 x86_64,$(RELEASE_ARCH))) bash packaging/release-triples.sh),--target $(t))
	@bash scripts/helper-imports.sh --no-build
	@$(MAKE) -s bundle-openconnect
	@bash packaging/bundle.sh

bundle-openconnect: ## Copy Homebrew's openconnect, every non-system dylib it loads (rewritten to @loader_path), its vpnc-script and packaging/vpnc-wrapper.sh into target/release/openconnect-bundle and write target/release/THIRD-PARTY.md (task 031; skipped with a notice without Homebrew openconnect; packaging/bundle-openconnect.sh; not part of check)
	@bash packaging/bundle-openconnect.sh --out target/release/openconnect-bundle --notices target/release/THIRD-PARTY.md

helper-imports: ## G5 (task 030.02): release build of the Helper for aarch64-apple-darwin and x86_64-apple-darwin, then each slice against its closed import, library, segment and section lists and for kernel-entry instructions in __TEXT,__text and __TEXT,__stubs (scripts/helper-imports.sh; a check step)
	@$(TOOLS) rust
	@bash scripts/helper-imports.sh

perf: ## Idle budget of the bundled Agent (no Tunnel, no window): 30 s settle, then 60 one-second ps samples; passes when peak RSS < 30 MB and mean CPU <= 0.5 %; human-run, needs a logged-in GUI session (not part of check)
	@bash scripts/app-perf.sh --session-check
	@$(MAKE) -s bundle
	@env -u PERF_SETTLE_SECS -u PERF_WINDOW_SECS bash scripts/app-perf.sh "target/release/bundle/OpenConnect UI.app/Contents/MacOS/agent"

sign: ## codesign every Mach-O and #! script in the bundle, then the bundle, with the Developer ID identity (SIGN_IDENTITY) and hardened runtime (packaging/sign.sh); human or release job (not part of check)
	@bash packaging/sign.sh

notarize: ## Submit the signed bundle with xcrun notarytool (NOTARY_PROFILE keychain profile), wait at most 2 h, staple only when Accepted; human or release job (not part of check)
	@bash packaging/notarize.sh

dmg: ## Pack the bundle and an Applications link into target/release/bundle/OpenConnect-UI-<version>.dmg (-adhoc when the bundle is ad-hoc signed; packaging/dmg.sh; not part of check)
	@bash packaging/dmg.sh "target/release/bundle/OpenConnect UI.app"

release: ## Human only, needs SIGN_IDENTITY and NOTARY_PROFILE (checked first): bundle, sign, precheck, notarize the app, DMG, sign and notarize the DMG, check-release (packaging/release.sh; not part of check)
	@bash packaging/release.sh check-credentials
	@$(MAKE) -s bundle || { echo "release: step bundle failed" >&2; exit 1; }
	@bash packaging/release.sh release "target/release/bundle/OpenConnect UI.app"

release-adhoc: ## bundle, ad-hoc sign, precheck, DMG (-adhoc), check-release; no credentials, no notarization (packaging/release.sh; not part of check)
	@$(MAKE) -s bundle || { echo "release-adhoc: step bundle failed" >&2; exit 1; }
	@bash packaging/release.sh adhoc "target/release/bundle/OpenConnect UI.app"

helper-install: ## Build the Helper (release) and bundle openconnect (make bundle-openconnect) as you, then, with sudo, install the Helper as a root LaunchDaemon and the root-owned openconnect copy and manifest (helper --install-openconnect), and remove a 030-era socket directory (asks for your password; human-run, not part of check; packaging/helper-install.sh)
	@$(TOOLS) rust node
	cargo build --release --locked -p helper
	@$(MAKE) -s bundle-openconnect
	@id=$$(bash packaging/bundle-id.sh) && \
		sudo bash packaging/helper-install.sh install --bundle-id "$$id" --helper-bin "$(CURDIR)/target/release/helper" --openconnect-dir "$(CURDIR)/target/release/openconnect-bundle"

helper-uninstall: ## Boot out the Helper's LaunchDaemon and remove its binary, plist, the openconnect copy directory (and the pre-031 copies) and a 030-era socket directory, then (once the Helper has exited) flush its pf anchor and remove the kill-switch state file, with sudo (human-run, not part of check)
	@$(TOOLS) rust node
	@id=$$(bash packaging/bundle-id.sh) && \
		sudo bash packaging/helper-install.sh uninstall --bundle-id "$$id"

linux-check: ## Task 051: the Linux stubs in an Ubuntu 24.04 container on the Docker context kiri (any other context refused, exit 2): cargo check --workspace for x86_64-unknown-linux-gnu, then a smoke of the native binaries' exits (host libs in the container: pkg-config, libgtk-3-dev, libacl1-dev; needs network; not part of check; scripts/linux-check.sh)
	@bash scripts/linux-check.sh

it: ## ocserv integration test: Docker, the installed Helper, sudo for the kill step (human-run, not part of check; scripts/it.sh)
	@$(TOOLS) rust
	@id=$$(bash packaging/bundle-id.sh) && \
		bash scripts/it.sh --openconnect "/Library/PrivilegedHelperTools/$$id/openconnect/bin/openconnect"
