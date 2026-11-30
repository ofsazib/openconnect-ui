//! The kill switch's sequencing over the [`PfOps`] port (the Helper's platform adapter).
//!
//! Operations (closed list): [`Controller::restore`] (Helper start), [`Controller::arm`]
//! (`Connect` of a kill-switch Profile), [`Controller::clear`] (`Disconnect`, `KillSwitchOff`,
//! `Connect` of a Profile without the kill switch), [`Controller::reload`] (`Kick`) and
//! [`Controller::status`]. Each operation has one [`KILLSWITCH_DEADLINE`] budget, checked
//! before each step; every address is checked and the whole rule text built before the first
//! pfctl run.
//!
//! Arm order (fresh): `-E` (token) → state file → `-f -` → done; a failed step rolls back only
//! what this arm took (flush, release the new token, delete the file it wrote). A token is
//! released only when this process took it, or when the state file's `boot_id` equals the
//! current boot's.

use std::io;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use super::addr::{AddrRefusal, ArmHost, GatewaySet, lan_set};
use super::pf::{PfCommand, PfError, PfOutput, Token};
use super::rules::{RuleInput, Rules, build};
use super::state::{BootId, StateRecord};
use super::{KILLSWITCH_DEADLINE, KillSwitchStatus};
use crate::profile::ProfileId;

/// What reading the state file found (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateRead {
    /// No file.
    Absent,
    /// A well-formed record.
    Valid(StateRecord),
    /// A file outside the allow-list (Guard 2).
    Tampered,
    /// The state directory itself failed its check: nothing is read or written there.
    DirRefused,
}

/// The resolver failed or ran out of time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolveFailed;

/// The platform the controller runs on.
pub trait PfOps {
    /// Resolves a DNS name (`getaddrinfo`), within `deadline`.
    ///
    /// # Errors
    /// [`ResolveFailed`] on a resolver error or timeout.
    fn resolve(
        &mut self,
        host: &str,
        port: u16,
        deadline: Instant,
    ) -> Result<Vec<IpAddr>, ResolveFailed>;
    /// The (address, netmask) pairs of the up, non-loopback, non-tunnel interfaces.
    fn lan_ifaces(&mut self, deadline: Instant) -> Vec<(IpAddr, IpAddr)>;
    /// Runs pfctl with `cmd` (and `stdin` for [`PfCommand::Load`]), within `deadline`.
    ///
    /// # Errors
    /// [`PfError`] as its variants say.
    fn pf(
        &mut self,
        cmd: PfCommand,
        stdin: Option<&Rules>,
        deadline: Instant,
    ) -> Result<PfOutput, PfError>;
    /// Reads and checks the state file.
    fn read_state(&mut self) -> StateRead;
    /// Writes the state file (temp file + rename).
    ///
    /// # Errors
    /// The write's I/O error.
    fn write_state(&mut self, record: &StateRecord) -> io::Result<()>;
    /// Deletes the state file (absent is fine).
    ///
    /// # Errors
    /// The unlink's I/O error.
    fn delete_state(&mut self) -> io::Result<()>;
    /// The current boot's id, `None` when it can't be read within `deadline`.
    fn boot_id(&mut self, deadline: Instant) -> Option<BootId>;
    /// The current time.
    fn now(&self) -> Instant;
}

/// A `Connect`'s kill-switch request: typed Profile values only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArmRequest {
    /// The Profile.
    pub profile_id: ProfileId,
    /// Its server host.
    pub host: ArmHost,
    /// Its server port.
    pub port: u16,
    /// Whether local subnets pass.
    pub allow_lan: bool,
}

/// A successful arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArmOutcome {
    /// The address openconnect's `--resolve` gets: the first gateway for a DNS-name host,
    /// `None` for an IP host.
    pub resolve: Option<IpAddr>,
}

/// Why a kill-switch operation failed (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KillSwitchError {
    /// The server host did not resolve in time.
    #[error("the server host did not resolve")]
    Resolve,
    /// Every resolved address was refused.
    #[error("no usable gateway address")]
    NoGateway,
    /// A pfctl run failed.
    #[error("pfctl failed: {0}")]
    Pf(PfError),
    /// The state file could not be written or deleted.
    #[error("the state file could not be written")]
    State,
    /// The operation's deadline passed before a step.
    #[error("the kill switch timed out")]
    TimedOut,
    /// No kill switch on this Helper (not root, no test directory).
    #[error("the kill switch is unavailable")]
    Unavailable,
}

/// What the active rules are for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    Safe,
    Armed {
        profile_id: ProfileId,
        host: ArmHost,
        gateways: GatewaySet,
        port: u16,
        allow_lan: bool,
    },
}

impl Target {
    fn record(&self, token: Token, boot_id: Option<BootId>) -> StateRecord {
        match self {
            Self::Safe => StateRecord::safe(token, boot_id),
            Self::Armed {
                profile_id,
                host,
                gateways,
                port,
                allow_lan,
            } => StateRecord {
                profile_id: Some(*profile_id),
                host: Some(host.clone()),
                gateways: Some(gateways.clone()),
                port: *port,
                allow_lan: *allow_lan,
                token,
                boot_id,
            },
        }
    }

    fn from_record(r: StateRecord) -> Self {
        match (r.profile_id, r.host, r.gateways) {
            (Some(profile_id), Some(host), Some(gateways)) => Self::Armed {
                profile_id,
                host,
                gateways,
                port: r.port,
                allow_lan: r.allow_lan,
            },
            _ => Self::Safe,
        }
    }

    const fn allow_lan(&self) -> bool {
        matches!(
            self,
            Self::Armed {
                allow_lan: true,
                ..
            }
        )
    }
}

/// The kill switch while it is on.
#[derive(Debug)]
struct Active {
    target: Target,
    /// A token this process took (always releasable).
    own_token: Option<Token>,
    /// A state file's token not yet dealt with (released only when its boot is this one).
    file_token: Option<(Token, Option<BootId>)>,
    /// The anchor holds this target's rules (or an earlier target's, after a failed reload).
    loaded: bool,
    /// The state file holds `own_token` and `target`.
    written: bool,
    /// The state directory passed its check.
    can_write: bool,
}

impl Active {
    fn degraded(&self) -> bool {
        !self.loaded || self.own_token.is_none() || (self.can_write && !self.written)
    }
}

/// The kill switch's state and operations; one owner (the Helper's worker thread).
#[derive(Debug)]
pub struct Controller<O> {
    ops: O,
    active: Option<Active>,
    boot: Option<BootId>,
    budget: Duration,
}

impl<O: PfOps> Controller<O> {
    /// A controller with nothing active (call [`Controller::restore`] first).
    pub const fn new(ops: O) -> Self {
        Self {
            ops,
            active: None,
            boot: None,
            budget: KILLSWITCH_DEADLINE,
        }
    }

    /// This controller with an operation budget of `budget` in place of
    /// [`KILLSWITCH_DEADLINE`] (the Helper's debug-only test directory lengthens it).
    #[must_use]
    pub const fn with_budget(mut self, budget: Duration) -> Self {
        self.budget = budget;
        self
    }

    /// The platform, for tests.
    pub const fn ops(&self) -> &O {
        &self.ops
    }

    /// The platform, for tests.
    pub const fn ops_mut(&mut self) -> &mut O {
        &mut self.ops
    }

    /// `Inactive` with nothing on; `Active` when the rules are loaded under this process's
    /// token; `Degraded` when the switch is on but the token or the load is missing.
    #[must_use]
    pub fn status(&self) -> KillSwitchStatus {
        match &self.active {
            None => KillSwitchStatus::Inactive,
            Some(a) if a.loaded && a.own_token.is_some() => KillSwitchStatus::Active,
            Some(_) => KillSwitchStatus::Degraded,
        }
    }

    fn deadline(&self) -> Instant {
        self.ops.now() + self.budget
    }

    fn check(&self, deadline: Instant) -> Result<(), KillSwitchError> {
        if self.ops.now() >= deadline {
            Err(KillSwitchError::TimedOut)
        } else {
            Ok(())
        }
    }

    fn current_boot(&mut self, deadline: Instant) -> Option<BootId> {
        if self.boot.is_none() {
            self.boot = self.ops.boot_id(deadline);
        }
        self.boot.clone()
    }

    fn enable(&mut self, deadline: Instant) -> Result<Token, KillSwitchError> {
        self.check(deadline)?;
        let out = self
            .ops
            .pf(PfCommand::Enable, None, deadline)
            .map_err(KillSwitchError::Pf)?;
        Token::from_enable_output(&out).map_err(|_| KillSwitchError::Pf(PfError::BadToken))
    }

    fn run(
        &mut self,
        cmd: PfCommand,
        stdin: Option<&Rules>,
        deadline: Instant,
    ) -> Result<(), KillSwitchError> {
        self.check(deadline)?;
        self.ops
            .pf(cmd, stdin, deadline)
            .map(drop)
            .map_err(KillSwitchError::Pf)
    }

    fn release(&mut self, token: Token, deadline: Instant) {
        if let Err(e) = self.run(PfCommand::Release(token), None, deadline) {
            tracing::warn!(event = "kill_switch_release_failed", error = %e);
        }
    }

    fn rules_for(&mut self, target: &Target, deadline: Instant) -> Rules {
        match target {
            Target::Safe => build(&RuleInput::Safe),
            Target::Armed {
                gateways,
                port,
                allow_lan,
                ..
            } => {
                let lan = allow_lan.then(|| lan_set(self.ops.lan_ifaces(deadline)));
                build(&RuleInput::Armed {
                    gateways: gateways.clone(),
                    port: *port,
                    lan,
                })
            }
        }
    }

    /// Helper start: reloads the rules the state file names (fail closed), or flushes a
    /// leftover anchor when there is no file. A tampered file or a refused directory loads the
    /// safe rules under a fresh token; the file's token is never released then. A failed step
    /// is kept for [`Controller::reload`] / [`Controller::arm`] to retry, and the status says
    /// `Degraded` while the token or the load is missing.
    pub fn restore(&mut self) {
        let deadline = self.deadline();
        let active = match self.ops.read_state() {
            StateRead::Absent => {
                if let Err(e) = self.run(PfCommand::Flush, None, deadline) {
                    tracing::warn!(event = "kill_switch_flush_failed", error = %e);
                }
                self.active = None;
                return;
            }
            StateRead::Valid(record) => Active {
                file_token: Some((record.token, record.boot_id.clone())),
                target: Target::from_record(record),
                own_token: None,
                loaded: false,
                written: false,
                can_write: true,
            },
            read @ (StateRead::Tampered | StateRead::DirRefused) => {
                let dir_refused = read == StateRead::DirRefused;
                tracing::warn!(event = "kill_switch_state_refused", dir = dir_refused);
                Active {
                    target: Target::Safe,
                    own_token: None,
                    file_token: None,
                    loaded: false,
                    written: false,
                    can_write: !dir_refused,
                }
            }
        };
        let target = active.target.clone();
        self.active = Some(active);
        let rules = self.rules_for(&target, deadline);
        let result = self.bring_up(&rules, deadline);
        tracing::info!(
            event = "kill_switch_restored",
            status = ?self.status(),
            failed = result.err().map(|e| e.to_string()),
        );
    }

    /// Takes a token when none is held, writes the record when it is stale, loads `rules`,
    /// then deals with a state file's old token. Each step runs even when an earlier one
    /// failed (except the write, which needs a token); the first error is returned.
    fn bring_up(&mut self, rules: &Rules, deadline: Instant) -> Result<(), KillSwitchError> {
        let mut first: Option<KillSwitchError> = None;
        if self.active.as_ref().is_some_and(|a| a.own_token.is_none()) {
            match self.enable(deadline) {
                Ok(t) => {
                    if let Some(a) = self.active.as_mut() {
                        a.own_token = Some(t);
                        a.written = false;
                    }
                }
                Err(e) => {
                    first.get_or_insert(e);
                }
            }
        }
        let write = self
            .active
            .as_ref()
            .and_then(|a| (a.can_write && !a.written).then_some(a.own_token).flatten());
        if let Some(token) = write {
            let boot = self.current_boot(deadline);
            let record = self.active.as_ref().map(|a| a.target.record(token, boot));
            let ok = self.check(deadline).is_ok()
                && record.is_some_and(|r| self.ops.write_state(&r).is_ok());
            if ok {
                if let Some(a) = self.active.as_mut() {
                    a.written = true;
                }
            } else {
                first.get_or_insert(KillSwitchError::State);
            }
        }
        match self.run(PfCommand::Load, Some(rules), deadline) {
            Ok(()) => {
                if let Some(a) = self.active.as_mut() {
                    a.loaded = true;
                }
            }
            Err(e) => {
                first.get_or_insert(e);
            }
        }
        self.settle_file_token(deadline);
        first.map_or(Ok(()), Err)
    }

    /// Once this process holds its own token, an old state file's token is released when it
    /// was taken in this boot, and dropped with one `stale_token` line otherwise.
    fn settle_file_token(&mut self, deadline: Instant) {
        let Some(a) = self.active.as_mut() else {
            return;
        };
        if a.own_token.is_none() {
            return;
        }
        let Some((token, boot)) = a.file_token.take() else {
            return;
        };
        let current = self.current_boot(deadline);
        if boot.is_some() && boot == current {
            self.release(token, deadline);
        } else {
            tracing::warn!(event = "stale_token");
        }
    }

    /// Arms the kill switch for `req` before its openconnect is spawned.
    ///
    /// While the same Profile, host and port are active, the stored gateways are reused (DNS is
    /// blocked); otherwise the host is resolved with any old rules still up. Inactive: `-E`,
    /// write the state file, load; a failed step rolls back what this arm took. Active: load
    /// the new rules (a failure keeps the old ones), then rewrite the file.
    ///
    /// # Errors
    /// A [`KillSwitchError`]; nothing this call took is left behind on a fresh arm.
    pub fn arm(&mut self, req: &ArmRequest) -> Result<ArmOutcome, KillSwitchError> {
        let deadline = self.deadline();
        let reuse = match self.active.as_ref().map(|a| &a.target) {
            Some(Target::Armed {
                profile_id,
                host,
                gateways,
                port,
                ..
            }) if *profile_id == req.profile_id && *host == req.host && *port == req.port => {
                Some(gateways.clone())
            }
            _ => None,
        };
        let gateways = match (reuse, &req.host) {
            (Some(g), _) => g,
            (None, ArmHost::Ip(ip)) => GatewaySet::from_resolved([*ip]).map_err(refusal)?,
            (None, ArmHost::Name(name)) => {
                self.check(deadline)?;
                let addrs = self
                    .ops
                    .resolve(name, req.port, deadline)
                    .map_err(|_| KillSwitchError::Resolve)?;
                GatewaySet::from_resolved(addrs).map_err(refusal)?
            }
        };
        let resolve = match req.host {
            ArmHost::Name(_) => Some(gateways.first().addr()),
            ArmHost::Ip(_) => None,
        };
        let target = Target::Armed {
            profile_id: req.profile_id,
            host: req.host.clone(),
            gateways,
            port: req.port,
            allow_lan: req.allow_lan,
        };
        let rules = self.rules_for(&target, deadline);
        let result = if self.active.is_some() {
            self.rearm(target, &rules, deadline)
        } else {
            self.fresh_arm(target, &rules, deadline)
        };
        match &result {
            Ok(()) => tracing::info!(event = "kill_switch_armed", status = ?self.status()),
            Err(e) => tracing::warn!(event = "kill_switch_arm_failed", error = %e),
        }
        result.map(|()| ArmOutcome { resolve })
    }

    fn fresh_arm(
        &mut self,
        target: Target,
        rules: &Rules,
        deadline: Instant,
    ) -> Result<(), KillSwitchError> {
        let token = self.enable(deadline)?;
        let boot = self.current_boot(deadline);
        if let Err(e) = self.check(deadline) {
            self.release(token, deadline_after(self));
            return Err(e);
        }
        if self.ops.write_state(&target.record(token, boot)).is_err() {
            self.release(token, deadline_after(self));
            return Err(KillSwitchError::State);
        }
        if let Err(e) = self.run(PfCommand::Load, Some(rules), deadline) {
            let d = deadline_after(self);
            if let Err(f) = self.run(PfCommand::Flush, None, d) {
                tracing::warn!(event = "kill_switch_flush_failed", error = %f);
            }
            self.release(token, d);
            if self.ops.delete_state().is_err() {
                tracing::warn!(event = "kill_switch_state_delete_failed");
            }
            return Err(e);
        }
        self.active = Some(Active {
            target,
            own_token: Some(token),
            file_token: None,
            loaded: true,
            written: true,
            can_write: true,
        });
        Ok(())
    }

    fn rearm(
        &mut self,
        target: Target,
        rules: &Rules,
        deadline: Instant,
    ) -> Result<(), KillSwitchError> {
        if self.active.as_ref().is_some_and(|a| a.own_token.is_none()) {
            let token = self.enable(deadline)?;
            if let Some(a) = self.active.as_mut() {
                a.own_token = Some(token);
                a.written = false;
            }
            self.settle_file_token(deadline);
        }
        self.run(PfCommand::Load, Some(rules), deadline)?;
        let Some(token) = self.active.as_ref().and_then(|a| a.own_token) else {
            return Err(KillSwitchError::Pf(PfError::BadToken));
        };
        let can_write = self.active.as_ref().is_some_and(|a| a.can_write);
        let boot = self.current_boot(deadline);
        let written = can_write && self.ops.write_state(&target.record(token, boot)).is_ok();
        if let Some(a) = self.active.as_mut() {
            a.target = target;
            a.loaded = true;
            a.written = written;
        }
        if can_write && !written {
            return Err(KillSwitchError::State);
        }
        Ok(())
    }

    /// Turns the kill switch off: flush the anchor, release this process's token (and a
    /// same-boot file token), delete the state file. With nothing active, flushes a leftover
    /// anchor only.
    ///
    /// # Errors
    /// A failed flush keeps everything on; a failed delete leaves the switch off with the file.
    pub fn clear(&mut self) -> Result<(), KillSwitchError> {
        let deadline = self.deadline();
        self.run(PfCommand::Flush, None, deadline)?;
        let Some(a) = self.active.take() else {
            tracing::info!(event = "kill_switch_cleared", was_active = false);
            return Ok(());
        };
        if let Some(t) = a.own_token {
            self.release(t, deadline);
        }
        if let Some((t, boot)) = a.file_token {
            if boot.is_some() && boot == self.current_boot(deadline) {
                self.release(t, deadline);
            } else {
                tracing::warn!(event = "stale_token");
            }
        }
        tracing::info!(event = "kill_switch_cleared", was_active = true);
        if a.can_write && self.ops.delete_state().is_err() {
            return Err(KillSwitchError::State);
        }
        Ok(())
    }

    /// `Kick` (network change): with `allow_lan`, recomputes the local subnets and reloads; a
    /// degraded switch retries its missing steps. A failed reload keeps the old rules.
    ///
    /// # Errors
    /// The first failed step.
    pub fn reload(&mut self) -> Result<(), KillSwitchError> {
        let Some(a) = self.active.as_ref() else {
            return Ok(());
        };
        let (degraded, lan, target) = (a.degraded(), a.target.allow_lan(), a.target.clone());
        if !degraded && !lan {
            return Ok(());
        }
        let deadline = self.deadline();
        let rules = self.rules_for(&target, deadline);
        let result = if degraded {
            self.bring_up(&rules, deadline)
        } else {
            self.run(PfCommand::Load, Some(&rules), deadline)
        };
        tracing::info!(event = "kill_switch_reloaded", status = ?self.status(), ok = result.is_ok());
        result
    }
}

/// A fresh budget for a rollback after the operation's own deadline passed.
fn deadline_after<O: PfOps>(c: &Controller<O>) -> Instant {
    c.ops.now() + c.budget
}

const fn refusal(_: AddrRefusal) -> KillSwitchError {
    KillSwitchError::NoGateway
}

#[cfg(test)]
#[path = "controller_tests.rs"]
mod tests;
