//! The editor's form: its buffers, per-field validation through 001's and 004's types, and the
//! Keychain plan of a Save.

use std::fmt;

use secrecy::SecretString;

use crate::credentials::{CredentialError, Password};
use crate::profile::{
    Auth, AuthGroup, Cidr, DnsInput, DnsMode, DnsServer, Field, FieldError, MAX_DNS_SERVERS,
    MAX_ROUTES, MAX_SEARCH_DOMAINS, Profile, ProfileInput, ProfileName, Protocol, Reason,
    ReconnectTimeout, RoutingInput, RoutingMode, SearchDomain, ServerUrl, Username,
};

use super::PasswordStatus;
use super::password_buffer::PasswordBuffer;
use super::text::{field_text, password_text, totp_text};
use crate::totp::{TotpSecret, parse_input};

/// A field of the editor that can show an inline error (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormField {
    /// Name.
    Name,
    /// Server.
    Server,
    /// Protocol.
    Protocol,
    /// Username.
    Username,
    /// Auth group.
    AuthGroup,
    /// Reconnect timeout (seconds).
    ReconnectTimeout,
    /// Password.
    Password,
    /// TOTP secret (task 019).
    Totp,
    /// The `Only these networks` list as a whole (task 025).
    IncludeList,
    /// The `Also route these networks` list as a whole (task 025).
    ExtraList,
    /// One row of `Only these networks`, by index (task 025).
    Include(usize),
    /// One row of `Also route these networks`, by index (task 025).
    Extra(usize),
    /// The `DNS servers` list as a whole (task 026).
    DnsServerList,
    /// The `Search domains` list as a whole (task 026).
    SearchDomainList,
    /// One row of `DNS servers`, by index (task 026).
    DnsServer(usize),
    /// One row of `Search domains`, by index (task 026).
    SearchDomain(usize),
}

/// One of the two lists of the DNS section (task 026, closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DnsList {
    /// `DNS servers` (`servers`).
    Servers,
    /// `Search domains` (`search_domains`).
    SearchDomains,
}

impl DnsList {
    /// The most rows the list holds.
    #[must_use]
    pub const fn max(self) -> usize {
        match self {
            Self::Servers => MAX_DNS_SERVERS,
            Self::SearchDomains => MAX_SEARCH_DOMAINS,
        }
    }
}

/// One of the two route lists of the Routing section (task 025, closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RouteList {
    /// `Only these networks` (`include`).
    Include,
    /// `Also route these networks` (`extra`).
    Extra,
}

impl FormField {
    /// The editor field of a `profiles.toml` key; `None` for keys the editor has no field for
    /// (`schema_version`, `profile`, `id`, `server_fingerprint`, `routing`, `routing.mode`, `dns`,
    /// `dns.mode`).
    /// `auth` maps to the protocol field: its one refusal (`NotSupported`, task 020) is about the
    /// protocol. `routing.include` / `routing.extra` map to their whole list (task 025), and
    /// `dns.servers` / `dns.search_domains` to theirs (task 026).
    #[must_use]
    pub const fn of(field: Field) -> Option<Self> {
        match field {
            Field::Name => Some(Self::Name),
            Field::ServerUrl => Some(Self::Server),
            Field::Protocol | Field::Auth => Some(Self::Protocol),
            Field::Username => Some(Self::Username),
            Field::AuthGroup => Some(Self::AuthGroup),
            Field::ReconnectTimeoutSecs => Some(Self::ReconnectTimeout),
            Field::RoutingInclude => Some(Self::IncludeList),
            Field::RoutingExtra => Some(Self::ExtraList),
            Field::DnsServers => Some(Self::DnsServerList),
            Field::DnsSearchDomains => Some(Self::SearchDomainList),
            Field::SchemaVersion
            | Field::Profile
            | Field::Id
            | Field::ServerFingerprint
            | Field::Routing
            | Field::RoutingMode
            | Field::Dns
            | Field::DnsMode
            | Field::KillSwitch
            | Field::AllowLan => None,
        }
    }
}

/// The editor's text fields and choices, without the password: what Save compares against.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Fields {
    /// Name.
    pub name: String,
    /// Server.
    pub server: String,
    /// Protocol (from the drop-down of [`Protocol::ALL`]).
    pub protocol: Protocol,
    /// The Authentication choice (task 020).
    pub auth: Auth,
    /// Username.
    pub username: String,
    /// Auth group (empty is none).
    pub auth_group: String,
    /// Reconnect timeout in seconds, as typed (empty is none).
    pub reconnect_timeout: String,
    /// The Server fingerprint (read-only, shown only: a Save writes the stored pin, or `None`
    /// after `Clear`; task 013's [`super::FingerprintPlan`]).
    pub fingerprint: Option<String>,
    /// The Routing choice (task 025).
    pub routing_mode: RoutingMode,
    /// The `Only these networks` rows, as typed. Kept while the choice is `Server`; a Save in
    /// `Server` mode writes none of them.
    pub include: Vec<String>,
    /// The `Also route these networks` rows, as typed.
    pub extra: Vec<String>,
    /// The DNS choice (task 026).
    pub dns_mode: DnsMode,
    /// The `DNS servers` rows, as typed. Kept while the choice is `Server`; a Save in `Server`
    /// mode writes none of them.
    pub dns_servers: Vec<String>,
    /// The `Search domains` rows, as typed (kept and written like `dns_servers`).
    pub search_domains: Vec<String>,
    /// `Kill switch` (task 032).
    pub kill_switch: bool,
    /// `Allow local network` (task 032).
    pub allow_lan: bool,
}

impl Fields {
    /// The fields of a saved Profile.
    #[must_use]
    pub fn of(profile: &Profile) -> Self {
        let f = profile.fields();
        Self {
            name: f.name().as_str().to_owned(),
            server: f.server_url().as_str().to_owned(),
            protocol: f.protocol(),
            auth: f.auth(),
            username: f.username().as_str().to_owned(),
            auth_group: f
                .auth_group()
                .map_or_else(String::new, |g| g.as_str().to_owned()),
            reconnect_timeout: f
                .options()
                .reconnect_timeout_secs
                .map_or_else(String::new, |t| t.secs().to_string()),
            fingerprint: f.server_fingerprint().map(|p| p.as_str().to_owned()),
            routing_mode: f.routing().mode(),
            include: f
                .routing()
                .include()
                .iter()
                .map(ToString::to_string)
                .collect(),
            extra: f
                .routing()
                .extra()
                .iter()
                .map(ToString::to_string)
                .collect(),
            dns_mode: f.dns().mode(),
            dns_servers: f.dns().servers().iter().map(ToString::to_string).collect(),
            search_domains: f
                .dns()
                .search_domains()
                .iter()
                .map(|d| d.as_str().to_owned())
                .collect(),
            kill_switch: f.kill_switch(),
            allow_lan: f.allow_lan(),
        }
    }

    /// A new Profile's fields: `name`, protocol `AnyConnect`, the rest empty.
    #[must_use]
    pub fn new_profile(name: String) -> Self {
        Self {
            name,
            ..Self::default()
        }
    }
}

impl fmt::Debug for Fields {
    /// Prints the protocol and whether a fingerprint is set; every text is redacted.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Fields")
            .field("text", &"<redacted>")
            .field("protocol", &self.protocol)
            .field("auth", &self.auth)
            .field("fingerprint", &self.fingerprint.is_some())
            .field("routing_mode", &self.routing_mode)
            .field("include", &self.include.len())
            .field("extra", &self.extra.len())
            .field("dns_mode", &self.dns_mode)
            .field("dns_servers", &self.dns_servers.len())
            .field("search_domains", &self.search_domains.len())
            .field("kill_switch", &self.kill_switch)
            .field("allow_lan", &self.allow_lan)
            .finish_non_exhaustive()
    }
}

/// The editor's buffers: the fields, the `Remember password` toggle, the password typed, the
/// TOTP secret typed (task 019) and the two `Change` flags (task 042).
#[derive(Debug, Default)]
pub struct FormBuffers {
    /// The fields.
    pub fields: Fields,
    /// `Remember password`.
    pub remember: bool,
    /// The password typed (empty when none).
    pub password: PasswordBuffer,
    /// The TOTP secret typed (empty when none).
    pub totp: PasswordBuffer,
    /// `Change` was clicked on the stored password (task 042); cleared with the password typed.
    pub(super) change_password: bool,
    /// `Change` was clicked on the stored TOTP secret (task 042); cleared with the TOTP typed.
    pub(super) change_totp: bool,
}

impl FormBuffers {
    /// Clears the password typed and ends its `Change` (task 042).
    pub fn clear_password(&mut self) {
        self.password.clear();
        self.change_password = false;
    }

    /// Clears the TOTP secret typed and ends its `Change` (task 042).
    pub fn clear_totp(&mut self) {
        self.totp.clear();
        self.change_totp = false;
    }
}

/// One text field as the renderer gets it (closed list): editable in place, or shown only.
#[derive(Debug)]
pub enum Text<'a> {
    /// The field may be edited now: the renderer edits this buffer in place.
    Edit(&'a mut String),
    /// The field may not be edited now: the renderer only shows this text.
    Show(&'a str),
}

impl<'a> Text<'a> {
    fn of(buffer: &'a mut String, edit: bool) -> Self {
        if edit {
            Self::Edit(buffer)
        } else {
            Self::Show(buffer)
        }
    }
}

/// The password field as the renderer gets it (closed list).
#[derive(Debug)]
pub enum Secret<'a> {
    /// The field may be edited now: the renderer edits this buffer in place.
    Edit(&'a mut PasswordBuffer),
    /// The field may not be edited now: the renderer only shows this buffer (masked).
    Show(&'a PasswordBuffer),
}

/// The editor's buffers as the renderer gets them: the only way the window edits text in
/// place. A text field is [`Text::Edit`] only while the state's edit flag is on (`fields`:
/// writable store, no job running, no prompt open, a selection); the password is
/// [`Secret::Edit`] only while `fields` and `Remember password` are both on; the TOTP secret is
/// [`Secret::Edit`] only while `fields` is on. Every other input
/// (protocol, toggles, buttons) is a [`super::SettingsMsg`] that the state filters.
#[derive(Debug)]
pub struct FormEdit<'a> {
    /// Name.
    pub name: Text<'a>,
    /// Server.
    pub server: Text<'a>,
    /// Username.
    pub username: Text<'a>,
    /// Auth group.
    pub auth_group: Text<'a>,
    /// Reconnect timeout (seconds).
    pub reconnect_timeout: Text<'a>,
    /// The password typed.
    pub password: Secret<'a>,
    /// The TOTP secret typed (task 019; editable with the text fields).
    pub totp: Secret<'a>,
    /// The protocol shown (changed only through `SetProtocol`).
    pub protocol: Protocol,
    /// The Authentication choice shown (changed only through `SetAuth`; task 020).
    pub auth: Auth,
    /// The Server fingerprint shown (cleared only through `ClearFingerprint`).
    pub fingerprint: Option<&'a str>,
    /// `Remember password` shown (changed only through `SetRemember`).
    pub remember: bool,
    /// The import sheet's buffers, while the sheet is open (task 033).
    pub import: Option<super::import::ImportEdit<'a>>,
    /// The Routing choice shown (changed only through `SetRoutingMode`; task 025).
    pub routing_mode: RoutingMode,
    /// The `Only these networks` rows (rows are added and removed only through messages).
    pub include: Vec<Text<'a>>,
    /// The `Also route these networks` rows.
    pub extra: Vec<Text<'a>>,
    /// The DNS choice shown (changed only through `SetDnsMode`; task 026).
    pub dns_mode: DnsMode,
    /// The `DNS servers` rows (rows are added and removed only through messages).
    pub dns_servers: Vec<Text<'a>>,
    /// The `Search domains` rows.
    pub search_domains: Vec<Text<'a>>,
}

impl<'a> FormEdit<'a> {
    /// Splits `form` into its fields: text fields editable when `fields`, the password when
    /// `password`, the TOTP secret when `totp`.
    pub(super) fn new(
        form: &'a mut FormBuffers,
        fields: bool,
        password: bool,
        totp_on: bool,
    ) -> Self {
        let FormBuffers {
            fields: f,
            remember,
            password: typed,
            totp,
            change_password: _,
            change_totp: _,
        } = form;
        let Fields {
            name,
            server,
            protocol,
            auth,
            username,
            auth_group,
            reconnect_timeout,
            fingerprint,
            routing_mode,
            include,
            extra,
            dns_mode,
            dns_servers,
            search_domains,
            kill_switch: _,
            allow_lan: _,
        } = f;
        Self {
            name: Text::of(name, fields),
            server: Text::of(server, fields),
            username: Text::of(username, fields),
            auth_group: Text::of(auth_group, fields),
            reconnect_timeout: Text::of(reconnect_timeout, fields),
            password: if password {
                Secret::Edit(typed)
            } else {
                Secret::Show(typed)
            },
            totp: if totp_on {
                Secret::Edit(totp)
            } else {
                Secret::Show(totp)
            },
            protocol: *protocol,
            auth: *auth,
            fingerprint: fingerprint.as_deref(),
            remember: *remember,
            import: None,
            routing_mode: *routing_mode,
            include: include.iter_mut().map(|t| Text::of(t, fields)).collect(),
            extra: extra.iter_mut().map(|t| Text::of(t, fields)).collect(),
            dns_mode: *dns_mode,
            dns_servers: dns_servers
                .iter_mut()
                .map(|t| Text::of(t, fields))
                .collect(),
            search_domains: search_domains
                .iter_mut()
                .map(|t| Text::of(t, fields))
                .collect(),
        }
    }
}

/// What [`validate`] accepts: the Profile input, the password typed (only with Remember on) and
/// the TOTP secret typed.
pub struct ValidForm {
    /// The input for 001's store.
    pub input: ProfileInput,
    /// The password typed, when Remember is on and something was typed.
    pub password: Option<Password>,
    /// The TOTP secret typed, parsed (task 019), when something was typed.
    pub totp: Option<TotpSecret>,
}

/// Checks every field through its own 001 constructor (the password through 004's rule when
/// Remember is on, something was typed and the Authentication choice is `Password`, and a typed
/// TOTP secret through [`crate::totp::parse_input`] when the choice is `Password`), collecting
/// every refusal in field order. An SSO form never yields a password or a TOTP secret (task 020).
/// The Routing section (task 025): in `Only` mode each `include` row through [`Cidr::parse`]
/// (no row → `IncludeList`); in `Server` mode the `include` rows are skipped and written as none;
/// then each `extra` row; a row equal to an earlier checked row is `Duplicate`.
/// The DNS section (task 026): in `Custom` mode no server row → `DnsServerList`, each server row
/// through [`DnsServer::parse`] and each search-domain row through [`SearchDomain::parse`], a row
/// equal to an earlier row of its list (as stored) → `Duplicate`; in `Server` mode both lists
/// are skipped and written as none.
///
/// # Errors
///
/// Each refused field with its fixed text.
pub fn validate(form: &FormBuffers) -> Result<ValidForm, Vec<(FormField, &'static str)>> {
    let f = &form.fields;
    let mut errors = Vec::new();
    let mut check = |r: Result<(), FieldError>, field: FormField| {
        if let Err(e) = r {
            errors.push((field, field_text(field, e.reason)));
        }
    };
    check(
        ProfileName::try_from(f.name.as_str()).map(drop),
        FormField::Name,
    );
    check(
        ServerUrl::try_from(f.server.as_str()).map(drop),
        FormField::Server,
    );
    check(
        Username::try_from(f.username.as_str()).map(drop),
        FormField::Username,
    );
    let auth_group = (!f.auth_group.is_empty()).then(|| f.auth_group.clone());
    if let Some(g) = &auth_group {
        check(
            AuthGroup::try_from(g.as_str()).map(drop),
            FormField::AuthGroup,
        );
    }
    let timeout = if f.reconnect_timeout.is_empty() {
        None
    } else if let Ok(n) = f.reconnect_timeout.parse::<i64>() {
        check(
            ReconnectTimeout::try_from(n).map(drop),
            FormField::ReconnectTimeout,
        );
        Some(n)
    } else {
        check(
            Err(FieldError::new(
                Field::ReconnectTimeoutSecs,
                Reason::BadFormat,
            )),
            FormField::ReconnectTimeout,
        );
        None
    };
    let password = if f.auth == Auth::Password && form.remember && !form.password.is_empty() {
        match Password::parse(SecretString::from(form.password.as_str().to_owned())) {
            Ok(p) => Some(p),
            Err(e) => {
                let text = match e {
                    CredentialError::InvalidInput(rule) => password_text(rule),
                    _ => "Bad format",
                };
                errors.push((FormField::Password, text));
                None
            }
        }
    } else {
        None
    };
    let totp = if f.auth == Auth::Sso || form.totp.is_empty() {
        None
    } else {
        match parse_input(form.totp.as_str()) {
            Ok(t) => Some(t),
            Err(e) => {
                errors.push((FormField::Totp, totp_text(e)));
                None
            }
        }
    };
    let routing = validate_routing(f, &mut errors);
    let dns = validate_dns(f, &mut errors);
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(ValidForm {
        input: ProfileInput {
            name: f.name.clone(),
            server_url: f.server.clone(),
            protocol: Some(f.protocol.as_str().to_owned()),
            username: f.username.clone(),
            auth_group,
            reconnect_timeout_secs: timeout,
            server_fingerprint: f.fingerprint.clone(),
            auth: Some(f.auth.as_str().to_owned()),
            routing,
            dns,
            kill_switch: f.kill_switch,
            allow_lan: f.allow_lan,
        },
        password,
        totp,
    })
}

/// The Routing section's checks (task 025), each refusal pushed to `errors`, in order: in `Only`
/// mode no row → `IncludeList` (`Empty`), and each `include` row through [`Cidr::parse`]; in
/// `Server` mode the `include` rows are skipped entirely (not checked, not counted for
/// duplicates, not written). Then each `extra` row. A row equal to an earlier checked row (of
/// either list) → that row (`Duplicate`). More than [`MAX_ROUTES`] rows → the list (`TooMany`;
/// `AddNetwork` stops at the limit, so only a hand-built form gets here). Returns the input
/// for the store: `include` empty in `Server` mode.
fn validate_routing(f: &Fields, errors: &mut Vec<(FormField, &'static str)>) -> RoutingInput {
    let mut seen = std::collections::HashSet::new();
    let mut check = |rows: &[String],
                     whole: FormField,
                     row: fn(usize) -> FormField,
                     errors: &mut Vec<(FormField, &'static str)>| {
        if rows.len() > MAX_ROUTES {
            errors.push((whole, field_text(whole, Reason::TooMany)));
            return;
        }
        for (i, text) in rows.iter().enumerate() {
            let at = row(i);
            match Cidr::parse(text) {
                Ok(c) if seen.insert(c) => {}
                Ok(_) => errors.push((at, field_text(at, Reason::Duplicate))),
                Err(reason) => errors.push((at, field_text(at, reason))),
            }
        }
    };
    let include = match f.routing_mode {
        RoutingMode::Only => {
            if f.include.is_empty() {
                errors.push((
                    FormField::IncludeList,
                    field_text(FormField::IncludeList, Reason::Empty),
                ));
            }
            check(
                &f.include,
                FormField::IncludeList,
                FormField::Include,
                errors,
            );
            f.include.clone()
        }
        RoutingMode::Server => Vec::new(),
    };
    check(&f.extra, FormField::ExtraList, FormField::Extra, errors);
    RoutingInput {
        mode: Some(f.routing_mode.as_str().to_owned()),
        include,
        extra: f.extra.clone(),
    }
}

/// The DNS section's checks (task 026), each refusal pushed to `errors`, in order: in `Custom`
/// mode no server row → `DnsServerList` (`Empty`); each server row through [`DnsServer::parse`];
/// each search-domain row through [`SearchDomain::parse`]; a row equal (as stored) to an earlier
/// row of its list → that row (`Duplicate`); more rows than the cap → the list (`TooMany`; the add
/// buttons stop at the cap, so only a hand-built form gets here). In `Server` mode both lists are
/// skipped entirely (not checked, not written). Returns the input for the store.
fn validate_dns(f: &Fields, errors: &mut Vec<(FormField, &'static str)>) -> DnsInput {
    fn check<T: Eq + std::hash::Hash>(
        rows: &[String],
        whole: FormField,
        row: fn(usize) -> FormField,
        max: usize,
        parse: fn(&str) -> Result<T, Reason>,
        errors: &mut Vec<(FormField, &'static str)>,
    ) {
        if rows.len() > max {
            errors.push((whole, field_text(whole, Reason::TooMany)));
            return;
        }
        let mut seen = std::collections::HashSet::new();
        for (i, text) in rows.iter().enumerate() {
            let at = row(i);
            match parse(text) {
                Ok(v) => {
                    if !seen.insert(v) {
                        errors.push((at, field_text(at, Reason::Duplicate)));
                    }
                }
                Err(reason) => errors.push((at, field_text(at, reason))),
            }
        }
    }
    match f.dns_mode {
        DnsMode::Custom => {
            if f.dns_servers.is_empty() {
                errors.push((
                    FormField::DnsServerList,
                    field_text(FormField::DnsServerList, Reason::Empty),
                ));
            }
            check(
                &f.dns_servers,
                FormField::DnsServerList,
                FormField::DnsServer,
                MAX_DNS_SERVERS,
                DnsServer::parse,
                errors,
            );
            check(
                &f.search_domains,
                FormField::SearchDomainList,
                FormField::SearchDomain,
                MAX_SEARCH_DOMAINS,
                SearchDomain::parse,
                errors,
            );
            DnsInput {
                mode: Some(f.dns_mode.as_str().to_owned()),
                servers: f.dns_servers.clone(),
                search_domains: f.search_domains.clone(),
            }
        }
        DnsMode::Server => DnsInput {
            mode: Some(f.dns_mode.as_str().to_owned()),
            servers: Vec::new(),
            search_domains: Vec::new(),
        },
    }
}

/// The Keychain steps of a Save (closed list); the reducer builds it only through
/// [`keychain_plan`].
#[derive(Debug)]
pub enum KeychainPlan {
    /// No Keychain call.
    Keep,
    /// Store the typed password under the saved username.
    Set(Password),
    /// Delete the password of the saved username (the Session cookie stays).
    Remove,
    /// Move the password from `old` to the saved username (the typed one, or the stored one
    /// when `None`), then delete `old` and the Session cookie.
    Move {
        /// The username before the Save.
        old: Username,
        /// The typed password, if any.
        password: Option<Password>,
    },
    /// Delete the password of `old` and the Session cookie.
    DropOld {
        /// The username before the Save.
        old: Username,
    },
    /// Delete the password of `old` and the Profile's TOTP secret; the Session cookie stays
    /// (task 020: a Profile switched from `Password` to `Sso`).
    Forget {
        /// The username before the Save.
        old: Username,
    },
}

/// A [`KeychainPlan`] without its password, for comparisons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanKind {
    /// `Keep`.
    Keep,
    /// `Set`.
    Set,
    /// `Remove`.
    Remove,
    /// `Move`, with whether a password was typed.
    Move {
        /// The old username.
        old: Username,
        /// Whether the plan holds a typed password.
        typed: bool,
    },
    /// `DropOld`.
    DropOld {
        /// The old username.
        old: Username,
    },
    /// `Forget`.
    Forget {
        /// The old username.
        old: Username,
    },
}

impl KeychainPlan {
    /// The plan without its password.
    #[must_use]
    pub fn kind(&self) -> PlanKind {
        match self {
            Self::Keep => PlanKind::Keep,
            Self::Set(_) => PlanKind::Set,
            Self::Remove => PlanKind::Remove,
            Self::Move { old, password } => PlanKind::Move {
                old: old.clone(),
                typed: password.is_some(),
            },
            Self::DropOld { old } => PlanKind::DropOld { old: old.clone() },
            Self::Forget { old } => PlanKind::Forget { old: old.clone() },
        }
    }
}

/// The Keychain plan of a Save whose Authentication choice is `Sso` (task 020; closed table): an
/// existing Profile whose saved `auth` is `Password` → [`KeychainPlan::Forget`] of its saved
/// username (the password and the TOTP secret go, the Session cookie stays); every other case (a
/// new Profile, or one already `Sso`) → [`KeychainPlan::Keep`]. No password or TOTP secret is
/// ever stored for an SSO Profile.
#[must_use]
pub fn sso_keychain_plan(old: Option<&Username>, saved: Option<Auth>) -> KeychainPlan {
    match (old, saved) {
        (Some(old), Some(Auth::Password)) => KeychainPlan::Forget { old: old.clone() },
        (Some(_), Some(Auth::Sso) | None) | (None, _) => KeychainPlan::Keep,
    }
}

/// What a Save of the editor does in the Keychain (the plan's closed table, task 011 plan F1).
#[derive(Debug, Clone, Copy)]
pub struct PlanInput<'a> {
    /// The saved username before the Save (`None` for a new Profile).
    pub old: Option<&'a Username>,
    /// The username being saved.
    pub new: &'a str,
    /// `Remember password` now.
    pub remember: bool,
    /// `Remember password` at the baseline (on only for `Stored`).
    pub baseline_remember: bool,
    /// The password status at the baseline.
    pub status: PasswordStatus,
}

/// The plan of a Save, by the closed table: only `Remember on` rows hold a typed password; an
/// item is deleted without a move only when Remember was turned off from `Stored`, or the
/// status is `NotStored`; an `Unknown` status never yields `Remove` or `DropOld`.
#[must_use]
pub fn keychain_plan(i: PlanInput<'_>, typed: Option<Password>) -> KeychainPlan {
    let typed = if i.remember { typed } else { None };
    let turned_off = i.baseline_remember && !i.remember;
    let Some(old) = i.old else {
        return typed.map_or(KeychainPlan::Keep, KeychainPlan::Set);
    };
    if old.as_str() == i.new {
        return if i.remember {
            typed.map_or(KeychainPlan::Keep, KeychainPlan::Set)
        } else if turned_off {
            KeychainPlan::Remove
        } else {
            KeychainPlan::Keep
        };
    }
    let old = old.clone();
    let moved = |password| KeychainPlan::Move {
        old: old.clone(),
        password,
    };
    if i.remember {
        return match (typed, i.status) {
            (Some(p), _) => moved(Some(p)),
            (None, PasswordStatus::Stored | PasswordStatus::Unknown) => moved(None),
            (None, PasswordStatus::NotStored) => KeychainPlan::DropOld { old },
        };
    }
    match (turned_off, i.status) {
        (true, _) | (false, PasswordStatus::NotStored) => KeychainPlan::DropOld { old },
        // `Stored` without "turned off" can't happen (its baseline is on); move, never drop.
        (false, PasswordStatus::Unknown | PasswordStatus::Stored) => moved(None),
    }
}
