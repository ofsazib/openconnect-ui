//! T-SC1..T-SC6 (task 036 G1-6, review r1 security F1): no control message carries a key outside
//! [`ALLOWED_KEYS`], and the samples that check runs over are complete, read from the types.
//!
//! Invariant: every object key the control messages' derived `Serialize` writes is in
//! [`ALLOWED_KEYS`] (no `password`, `cookie`, `code` or `pin` key).
//!
//! Mechanism (closed list, read from serde itself, not from a hand-kept list):
//! 1. The samples ([`all_requests`], [`all_replies`]) are serialized through [`Recorder`], a
//!    `Serializer` that records every named type serde reaches (`serialize_struct`,
//!    `serialize_*_variant`, `serialize_newtype_struct`, `serialize_unit_struct`,
//!    `serialize_tuple_struct`), each enum's variants met, and the shapes each field or element
//!    position held. A map (`serialize_map`: a map field or `#[serde(flatten)]`) is recorded as the
//!    type `<map>`.
//! 2. [`problems`] compares that record with [`TYPES`], the closed table of the named types a
//!    control message may reach. Its default refuses: a recorded type not in the table, a table
//!    row never reached, an enum whose variants met differ from serde's own variant list
//!    ([`serde_variants`]: the `expected` list serde's derived `Deserialize` hands to
//!    `de::Error::unknown_variant`), a struct row with a variant, and a position that never held
//!    content (only `null`, `[]` or a skipped field).
//! 3. The JSON of every sample has only keys in [`ALLOWED_KEYS`].
//!
//! Threat line: a new variant or field of a control message that carries a secret. Not covered
//! (Known limit 14): a hand-written `Serialize` impl or an `#[serde(untagged)]` enum, which writes
//! a value's content without serde's variant calls, so the recorder sees its fields but not its
//! variants; every type in [`TYPES`] derives both traits.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::de::value::MapDeserializer;
use serde::de::{DeserializeOwned, IntoDeserializer};
use serde::{Serialize, ser};

use super::*;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";

/// A variant name no type has: decoding it makes serde name its variant list.
const UNSAMPLED: &str = "\u{0}unsampled";

/// The closed set of object keys a control message may hold.
const ALLOWED_KEYS: [&str; 17] = [
    "type",
    "version",
    "profiles",
    "id",
    "name",
    "host",
    "default",
    "helper",
    "profile",
    "Name",
    "profile_id",
    "ip",
    "already",
    "what",
    "reason",
    "refusal",
    "error",
];

// ---- serde's own variant list ----

/// The error [`serde_variants`] decodes with: it keeps the `expected` list serde passes to
/// `unknown_variant`.
#[derive(Debug)]
enum VariantProbe {
    Variants(&'static [&'static str]),
    Other,
}

impl fmt::Display for VariantProbe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for VariantProbe {}

impl serde::de::Error for VariantProbe {
    fn custom<T: fmt::Display>(_: T) -> Self {
        Self::Other
    }

    fn unknown_variant(_: &str, expected: &'static [&'static str]) -> Self {
        Self::Variants(expected)
    }
}

/// The variant names of `T` as its derived `Deserialize` lists them: decoding the variant name
/// [`UNSAMPLED`] as a string (externally tagged) and as `{"type": UNSAMPLED}` (internally tagged
/// by `type`). `Err` for a type whose decode names no variant list (a struct, a `String` newtype,
/// another tag key).
fn serde_variants<T: DeserializeOwned>() -> Result<BTreeSet<&'static str>, String> {
    let as_str = T::deserialize(IntoDeserializer::<VariantProbe>::into_deserializer(
        UNSAMPLED,
    ))
    .err();
    let as_map = T::deserialize(MapDeserializer::<_, VariantProbe>::new(
        [("type", UNSAMPLED)].into_iter(),
    ))
    .err();
    for e in [as_str, as_map].into_iter().flatten() {
        if let VariantProbe::Variants(list) = e {
            return Ok(list.iter().copied().collect());
        }
    }
    Err(format!(
        "{} names no serde variant list",
        std::any::type_name::<T>()
    ))
}

// ---- the closed type table ----

/// What a [`TYPES`] row checks.
#[derive(Clone, Copy)]
enum Kind {
    /// A struct: no variant is ever recorded for it.
    Struct,
    /// An enum: the variants met equal this list (from [`serde_variants`]).
    Enum(fn() -> Result<BTreeSet<&'static str>, String>),
}

/// A row: the type's own name (its last path segment, from `type_name`, so it can't drift from
/// the type) and its kind.
fn enum_row<T: DeserializeOwned>() -> (&'static str, Kind) {
    (short_name::<T>(), Kind::Enum(serde_variants::<T>))
}

fn struct_row<T>() -> (&'static str, Kind) {
    (short_name::<T>(), Kind::Struct)
}

fn short_name<T>() -> &'static str {
    let full = std::any::type_name::<T>();
    full.rsplit("::").next().unwrap_or(full)
}

/// The closed table of the named types a control message may reach.
#[allow(non_snake_case, reason = "reads as the constant table it is")]
fn TYPES() -> Vec<(&'static str, Kind)> {
    vec![
        enum_row::<ControlRequest>(),
        enum_row::<ControlReply>(),
        enum_row::<Target>(),
        enum_row::<HelperLink>(),
        enum_row::<CliRefusal>(),
        enum_row::<StopKind>(),
        enum_row::<ControlError>(),
        struct_row::<ListedProfile>(),
    ]
}

// ---- the recorder ----

/// What a field or element position held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Shape {
    /// `null` (`None` or a unit).
    Null,
    /// `[]`.
    Empty,
    /// The field was skipped (`skip_serializing_if`).
    Skipped,
    /// Anything else: content.
    Content,
}

/// What [`Recorder`] saw over a set of samples.
#[derive(Debug, Default)]
struct Seen {
    /// serde type name → the variants met.
    types: BTreeMap<String, BTreeSet<String>>,
    /// `Type[.variant].field` or `….[]` → the shapes it held.
    positions: BTreeMap<String, BTreeSet<Shape>>,
}

#[derive(Debug)]
struct RecError(String);

impl fmt::Display for RecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RecError {}

impl ser::Error for RecError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self(msg.to_string())
    }
}

/// A `Serializer` that records types, variants and position shapes into a [`Seen`]; `at` is the
/// position of the value it serializes.
struct Recorder<'a> {
    seen: &'a mut Seen,
    at: String,
}

impl Recorder<'_> {
    fn ty(&mut self, name: &str, variant: Option<&str>) {
        let e = self.seen.types.entry(name.to_owned()).or_default();
        if let Some(v) = variant {
            e.insert(v.to_owned());
        }
    }

    /// Records the shape of `value` at `at`, then walks it.
    fn child<T: ?Sized + Serialize>(&mut self, at: String, value: &T) -> Result<(), RecError> {
        let shape = match serde_json::to_value(value).map_err(|e| RecError(e.to_string()))? {
            serde_json::Value::Null => Shape::Null,
            serde_json::Value::Array(a) if a.is_empty() => Shape::Empty,
            _ => Shape::Content,
        };
        self.seen
            .positions
            .entry(at.clone())
            .or_default()
            .insert(shape);
        value.serialize(Recorder {
            seen: &mut *self.seen,
            at,
        })
    }
}

/// A struct, seq, tuple or map in progress.
struct Compound<'a> {
    seen: &'a mut Seen,
    /// The position prefix (`Type`, `Type.variant`, a seq's position plus `[]`).
    at: String,
    /// For an internally tagged struct: the type name, until its `type` field names the variant.
    tagged: Option<&'static str>,
    /// `true` for a seq or map: every element shares the position `at`.
    shared: bool,
    index: usize,
}

impl<'a> Compound<'a> {
    fn new(seen: &'a mut Seen, at: String, tagged: Option<&'static str>, shared: bool) -> Self {
        Self {
            seen,
            at,
            tagged,
            shared,
            index: 0,
        }
    }

    fn child<T: ?Sized + Serialize>(&mut self, at: String, value: &T) -> Result<(), RecError> {
        Recorder {
            seen: &mut *self.seen,
            at: String::new(),
        }
        .child(at, value)
    }

    fn field<T: ?Sized + Serialize>(&mut self, key: &str, value: &T) -> Result<(), RecError> {
        if key == "type"
            && let Some(name) = self.tagged
            && let Ok(serde_json::Value::String(variant)) = serde_json::to_value(value)
        {
            self.seen
                .types
                .entry(name.to_owned())
                .or_default()
                .insert(variant.clone());
            self.at = format!("{name}.{variant}");
            self.tagged = None;
        }
        let at = format!("{}.{key}", self.at);
        self.child(at, value)
    }

    fn skip(&mut self, key: &str) {
        let at = format!("{}.{key}", self.at);
        self.seen
            .positions
            .entry(at)
            .or_default()
            .insert(Shape::Skipped);
    }

    fn element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), RecError> {
        let at = if self.shared {
            self.at.clone()
        } else {
            format!("{}.{}", self.at, self.index)
        };
        self.index += 1;
        self.child(at, value)
    }
}

impl<'a> ser::Serializer for Recorder<'a> {
    type Ok = ();
    type Error = RecError;
    type SerializeSeq = Compound<'a>;
    type SerializeTuple = Compound<'a>;
    type SerializeTupleStruct = Compound<'a>;
    type SerializeTupleVariant = Compound<'a>;
    type SerializeMap = Compound<'a>;
    type SerializeStruct = Compound<'a>;
    type SerializeStructVariant = Compound<'a>;

    fn serialize_bool(self, _: bool) -> Result<(), RecError> {
        Ok(())
    }
    fn serialize_i8(self, _: i8) -> Result<(), RecError> {
        Ok(())
    }
    fn serialize_i16(self, _: i16) -> Result<(), RecError> {
        Ok(())
    }
    fn serialize_i32(self, _: i32) -> Result<(), RecError> {
        Ok(())
    }
    fn serialize_i64(self, _: i64) -> Result<(), RecError> {
        Ok(())
    }
    fn serialize_u8(self, _: u8) -> Result<(), RecError> {
        Ok(())
    }
    fn serialize_u16(self, _: u16) -> Result<(), RecError> {
        Ok(())
    }
    fn serialize_u32(self, _: u32) -> Result<(), RecError> {
        Ok(())
    }
    fn serialize_u64(self, _: u64) -> Result<(), RecError> {
        Ok(())
    }
    fn serialize_f32(self, _: f32) -> Result<(), RecError> {
        Ok(())
    }
    fn serialize_f64(self, _: f64) -> Result<(), RecError> {
        Ok(())
    }
    fn serialize_char(self, _: char) -> Result<(), RecError> {
        Ok(())
    }
    fn serialize_str(self, _: &str) -> Result<(), RecError> {
        Ok(())
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<(), RecError> {
        Ok(())
    }
    fn serialize_none(self) -> Result<(), RecError> {
        Ok(())
    }
    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), RecError> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), RecError> {
        Ok(())
    }
    fn serialize_unit_struct(mut self, name: &'static str) -> Result<(), RecError> {
        self.ty(name, None);
        Ok(())
    }
    fn serialize_unit_variant(
        mut self,
        name: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<(), RecError> {
        self.ty(name, Some(variant));
        Ok(())
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        mut self,
        name: &'static str,
        value: &T,
    ) -> Result<(), RecError> {
        self.ty(name, None);
        self.child(format!("{name}.0"), value)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        mut self,
        name: &'static str,
        _: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<(), RecError> {
        self.ty(name, Some(variant));
        self.child(format!("{name}.{variant}.0"), value)
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Compound<'a>, RecError> {
        Ok(Compound::new(
            self.seen,
            format!("{}[]", self.at),
            None,
            true,
        ))
    }
    fn serialize_tuple(self, _: usize) -> Result<Compound<'a>, RecError> {
        Ok(Compound::new(
            self.seen,
            format!("{}()", self.at),
            None,
            false,
        ))
    }
    fn serialize_tuple_struct(
        mut self,
        name: &'static str,
        _: usize,
    ) -> Result<Compound<'a>, RecError> {
        self.ty(name, None);
        Ok(Compound::new(self.seen, name.to_owned(), None, false))
    }
    fn serialize_tuple_variant(
        mut self,
        name: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Compound<'a>, RecError> {
        self.ty(name, Some(variant));
        Ok(Compound::new(
            self.seen,
            format!("{name}.{variant}"),
            None,
            false,
        ))
    }
    fn serialize_map(mut self, _: Option<usize>) -> Result<Compound<'a>, RecError> {
        self.ty("<map>", None);
        Ok(Compound::new(self.seen, "<map>".to_owned(), None, true))
    }
    fn serialize_struct(mut self, name: &'static str, _: usize) -> Result<Compound<'a>, RecError> {
        self.ty(name, None);
        Ok(Compound::new(self.seen, name.to_owned(), Some(name), false))
    }
    fn serialize_struct_variant(
        mut self,
        name: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Compound<'a>, RecError> {
        self.ty(name, Some(variant));
        Ok(Compound::new(
            self.seen,
            format!("{name}.{variant}"),
            None,
            false,
        ))
    }
}

impl ser::SerializeSeq for Compound<'_> {
    type Ok = ();
    type Error = RecError;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), RecError> {
        self.element(value)
    }
    fn end(self) -> Result<(), RecError> {
        Ok(())
    }
}

impl ser::SerializeTuple for Compound<'_> {
    type Ok = ();
    type Error = RecError;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), RecError> {
        self.element(value)
    }
    fn end(self) -> Result<(), RecError> {
        Ok(())
    }
}

impl ser::SerializeTupleStruct for Compound<'_> {
    type Ok = ();
    type Error = RecError;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), RecError> {
        self.element(value)
    }
    fn end(self) -> Result<(), RecError> {
        Ok(())
    }
}

impl ser::SerializeTupleVariant for Compound<'_> {
    type Ok = ();
    type Error = RecError;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), RecError> {
        self.element(value)
    }
    fn end(self) -> Result<(), RecError> {
        Ok(())
    }
}

impl ser::SerializeMap for Compound<'_> {
    type Ok = ();
    type Error = RecError;
    fn serialize_key<T: ?Sized + Serialize>(&mut self, _: &T) -> Result<(), RecError> {
        Ok(())
    }
    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), RecError> {
        self.element(value)
    }
    fn end(self) -> Result<(), RecError> {
        Ok(())
    }
}

impl ser::SerializeStruct for Compound<'_> {
    type Ok = ();
    type Error = RecError;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), RecError> {
        self.field(key, value)
    }
    fn skip_field(&mut self, key: &'static str) -> Result<(), RecError> {
        self.skip(key);
        Ok(())
    }
    fn end(self) -> Result<(), RecError> {
        Ok(())
    }
}

impl ser::SerializeStructVariant for Compound<'_> {
    type Ok = ();
    type Error = RecError;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), RecError> {
        self.field(key, value)
    }
    fn skip_field(&mut self, key: &'static str) -> Result<(), RecError> {
        self.skip(key);
        Ok(())
    }
    fn end(self) -> Result<(), RecError> {
        Ok(())
    }
}

/// Serializes every sample through [`Recorder`].
fn record<T: Serialize>(samples: &[T]) -> Seen {
    let mut seen = Seen::default();
    for s in samples {
        s.serialize(Recorder {
            seen: &mut seen,
            at: String::new(),
        })
        .unwrap();
    }
    seen
}

/// What [`record`] saw that [`TYPES`]-like `table` does not allow; empty when the samples are
/// complete. Default branch: a type not in `table` is a problem.
fn problems(seen: &Seen, table: &[(&'static str, Kind)]) -> Vec<String> {
    let mut out = Vec::new();
    for (name, met) in &seen.types {
        match table.iter().find(|(n, _)| n == name) {
            None => out.push(format!("unlisted type {name}")),
            Some((_, Kind::Struct)) if !met.is_empty() => {
                out.push(format!("struct {name} met variants {met:?}"));
            }
            Some((_, Kind::Struct)) => {}
            Some((_, Kind::Enum(variants))) => match variants() {
                Err(e) => out.push(e),
                Ok(all) => {
                    let met: BTreeSet<&str> = met.iter().map(String::as_str).collect();
                    if met != all {
                        let unsampled: Vec<&str> = all.difference(&met).copied().collect();
                        out.push(format!("{name}: unsampled variants {unsampled:?}"));
                    }
                }
            },
        }
    }
    for (name, _) in table {
        if !seen.types.contains_key(*name) {
            out.push(format!("type {name} never reached"));
        }
    }
    for (at, shapes) in &seen.positions {
        if !shapes.contains(&Shape::Content) {
            out.push(format!("{at} never held content ({shapes:?})"));
        }
    }
    out
}

// ---- the key check ----

fn keys_of(v: &serde_json::Value, out: &mut BTreeSet<String>) {
    match v {
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                out.insert(k.clone());
                keys_of(v, out);
            }
        }
        serde_json::Value::Array(items) => items.iter().for_each(|i| keys_of(i, out)),
        _ => {}
    }
}

/// The keys of `msg` outside [`ALLOWED_KEYS`].
fn unlisted_keys<T: Serialize>(msg: &T) -> Vec<String> {
    let mut keys = BTreeSet::new();
    keys_of(&serde_json::to_value(msg).unwrap(), &mut keys);
    keys.into_iter()
        .filter(|k| !ALLOWED_KEYS.contains(&k.as_str()))
        .collect()
}

// ---- the samples ----

fn pid(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn name(s: &str) -> ControlName {
    ControlName::try_from(s).unwrap()
}

/// The request samples; [`problems`] fails when they miss a variant serde lists.
fn all_requests() -> Vec<ControlRequest> {
    vec![
        ControlRequest::Hello { version: 1 },
        ControlRequest::List {},
        ControlRequest::Connect {
            profile: Target::Name(name("Work")),
        },
        ControlRequest::Connect {
            profile: Target::Default,
        },
        ControlRequest::Disconnect {},
    ]
}

/// The reply samples; [`problems`] fails when they miss a variant serde lists, at any depth.
fn all_replies() -> Vec<ControlReply> {
    let listed = ListedProfile {
        id: pid(P1),
        name: name("Work"),
        host: HostText::try_from("vpn.example.com".to_owned()).unwrap(),
        default: true,
    };
    let mut v = vec![
        ControlReply::Hello { version: 1 },
        ControlReply::Profiles {
            profiles: Vec::new(),
            helper: HelperLink::Starting,
        },
        ControlReply::Started {
            profile_id: pid(P1),
            name: name("Work"),
        },
        ControlReply::Connected {
            profile_id: pid(P1),
            name: name("Work"),
            ip: "10.0.0.2".parse().unwrap(),
            already: false,
        },
        ControlReply::Failed {
            reason: ReasonText::lossy("Error: authentication failed"),
        },
        ControlReply::Refused {
            refusal: CliRefusal::NoSuchProfile,
            name: None,
        },
        ControlReply::HelperDown {},
        ControlReply::NotConnected {},
    ];
    for helper in [HelperLink::Down, HelperLink::Up] {
        v.push(ControlReply::Profiles {
            profiles: vec![listed.clone()],
            helper,
        });
    }
    for refusal in [
        CliRefusal::NoDefaultProfile,
        CliRefusal::AlreadyConnecting,
        CliRefusal::ConnectedToOther,
        CliRefusal::Busy,
        CliRefusal::AgentStarting,
        CliRefusal::Quitting,
    ] {
        v.push(ControlReply::Refused {
            refusal,
            name: Some(name("Home")),
        });
    }
    for what in [
        StopKind::Disconnect,
        StopKind::ReconnectCancelled,
        StopKind::ConnectCancelled,
    ] {
        v.push(ControlReply::Stopping { what });
        v.push(ControlReply::Disconnected { what });
    }
    for error in [
        ControlError::Malformed,
        ControlError::FrameTooLarge,
        ControlError::UnsupportedVersion,
        ControlError::UnknownMessage,
        ControlError::HelloRequired,
        ControlError::UnexpectedMessage,
        ControlError::PeerRejected,
        ControlError::TooManyClients,
        ControlError::ReadTimeout,
    ] {
        v.push(ControlReply::Error { error });
    }
    v
}

/// The real samples' record: requests and replies.
fn record_all() -> Seen {
    let mut seen = record(&all_requests());
    let replies = record(&all_replies());
    for (n, v) in replies.types {
        seen.types.entry(n).or_default().extend(v);
    }
    for (n, v) in replies.positions {
        seen.positions.entry(n).or_default().extend(v);
    }
    seen
}

// ---- tests ----

/// T-SC1: no sample's JSON carries a key outside [`ALLOWED_KEYS`] (no password, cookie, code or
/// pin key).
#[test]
fn every_control_message_uses_only_the_listed_keys() {
    for r in all_requests() {
        assert_eq!(unlisted_keys(&r), Vec::<String>::new(), "{r:?}");
    }
    for r in all_replies() {
        assert_eq!(unlisted_keys(&r), Vec::<String>::new(), "{r:?}");
    }
}

/// T-SC3: the samples reach every type of [`TYPES`] and nothing else, meet every variant serde
/// lists for each enum, and every field and element position holds content at least once.
#[test]
fn samples_cover_every_variant_serde_lists() {
    let seen = record_all();
    assert_eq!(problems(&seen, &TYPES()), Vec::<String>::new());
    let reached: BTreeSet<&str> = seen.types.keys().map(String::as_str).collect();
    assert_eq!(
        reached,
        BTreeSet::from([
            "CliRefusal",
            "ControlError",
            "ControlReply",
            "ControlRequest",
            "HelperLink",
            "ListedProfile",
            "StopKind",
            "Target",
        ])
    );
}

/// The types the T-SC4/T-SC5 rows make: each has one shape the samples can miss.
#[allow(dead_code, reason = "only their serde impls are used")]
mod made {
    use std::collections::BTreeMap;

    use serde::{Deserialize, Serialize};

    /// An internally tagged message with a `Leak` variant (reviewer rows 2 and 3).
    #[derive(Serialize, Deserialize)]
    #[serde(tag = "type", deny_unknown_fields)]
    pub enum Msg {
        Hello { version: u32 },
        Leak { password: String },
    }

    /// An externally tagged target (as `Target`) with a `Cookie` variant (reviewer row 4).
    #[derive(Serialize, Deserialize)]
    pub enum Tgt {
        Name(String),
        Default,
        Cookie { cookie: String },
    }

    /// A request that holds a [`Tgt`].
    #[derive(Serialize, Deserialize)]
    #[serde(tag = "type")]
    pub enum Req {
        Connect { profile: Tgt },
    }

    /// A message whose field has a type no table lists.
    #[derive(Serialize, Deserialize)]
    #[serde(tag = "type")]
    pub enum WithNew {
        Status { link: NewLink },
    }

    /// The unlisted field type.
    #[derive(Serialize, Deserialize)]
    pub enum NewLink {
        Up,
    }

    /// Positions that can hold no content: `None`, `[]`, a skipped field (reviewer row 6).
    #[derive(Serialize, Deserialize)]
    #[serde(tag = "type")]
    pub enum Holes {
        A {
            opt: Option<Inner>,
            list: Vec<Inner>,
            #[serde(skip_serializing_if = "Option::is_none")]
            skipped: Option<u32>,
        },
    }

    /// A struct with a secret-looking field.
    #[derive(Serialize, Deserialize)]
    pub struct Inner {
        pub pin: u32,
    }

    /// A flattened map: its keys come from data, not from the type.
    #[derive(Serialize)]
    pub struct Flat {
        #[serde(flatten)]
        pub rest: BTreeMap<String, u32>,
    }

    /// An internally tagged enum (for a struct row).
    #[derive(Serialize, Deserialize)]
    #[serde(tag = "type")]
    pub enum Tagged {
        X {},
    }

    /// Tagged by another key than `type`.
    #[derive(Deserialize)]
    #[serde(tag = "kind")]
    pub enum OtherTag {
        A {},
    }
}

/// T-SC4: serde's own variant lists, read through `unknown_variant`, for the internally tagged
/// requests and replies and the externally tagged `Target`; a type with no variant list is
/// refused, never read as "no variants".
#[test]
fn serde_variants_reads_the_derived_lists() {
    assert_eq!(
        serde_variants::<ControlRequest>().unwrap(),
        BTreeSet::from(KNOWN_CONTROL_REQUESTS)
    );
    assert_eq!(
        serde_variants::<Target>().unwrap(),
        BTreeSet::from(["Name", "Default"])
    );
    assert_eq!(serde_variants::<ControlReply>().unwrap().len(), 11);
    assert_eq!(serde_variants::<CliRefusal>().unwrap().len(), 7);
    assert_eq!(serde_variants::<ControlError>().unwrap().len(), 9);
    assert!(serde_variants::<ListedProfile>().is_err());
    assert!(serde_variants::<ControlName>().is_err());
    assert!(serde_variants::<String>().is_err());
    assert!(serde_variants::<made::OtherTag>().is_err());
}

/// T-SC5a (review r1 security F1, reviewer rows 2 and 3): an internally tagged message with a
/// variant missing from its samples fails; sampled in full it passes, and its key check names
/// the secret key.
#[test]
fn unsampled_tagged_variant_is_refused() {
    use made::Msg;
    let table = [enum_row::<Msg>()];
    assert_eq!(
        problems(&record(&[Msg::Hello { version: 1 }]), &table),
        ["Msg: unsampled variants [\"Leak\"]"]
    );
    let full = [
        Msg::Hello { version: 1 },
        Msg::Leak {
            password: "x".into(),
        },
    ];
    assert_eq!(problems(&record(&full), &table), Vec::<String>::new());
    assert_eq!(unlisted_keys(&full[1]), ["password"]);
}

/// T-SC5b (reviewer row 4): a nested externally tagged enum with a variant missing fails.
#[test]
fn unsampled_nested_variant_is_refused() {
    use made::{Req, Tgt};
    let table = [enum_row::<Req>(), enum_row::<Tgt>()];
    let some = [
        Req::Connect {
            profile: Tgt::Name("Work".into()),
        },
        Req::Connect {
            profile: Tgt::Default,
        },
    ];
    assert_eq!(
        problems(&record(&some), &table),
        ["Tgt: unsampled variants [\"Cookie\"]"]
    );
}

/// T-SC5c: a type the table does not list fails (the default branch): a new field type, a map
/// (`#[serde(flatten)]`), a table row never reached.
#[test]
fn unlisted_type_is_refused() {
    use made::{Flat, NewLink, WithNew};
    assert_eq!(
        problems(
            &record(&[WithNew::Status { link: NewLink::Up }]),
            &[enum_row::<WithNew>()]
        ),
        ["unlisted type NewLink"]
    );
    let flat = Flat {
        rest: BTreeMap::from([("cookie".to_owned(), 1)]),
    };
    assert_eq!(
        problems(&record(&[flat]), &[struct_row::<made::Inner>()]),
        ["unlisted type <map>", "type Inner never reached"]
    );
}

/// T-SC5d (reviewer row 6 and its siblings): a position that only ever held `null`, `[]` or a
/// skipped field fails (its type is never serialized, so never checked); filled, it passes.
#[test]
fn empty_positions_are_refused() {
    use made::{Holes, Inner};
    let table = [enum_row::<Holes>(), struct_row::<Inner>()];
    let holes = Holes::A {
        opt: None,
        list: Vec::new(),
        skipped: None,
    };
    assert_eq!(
        problems(&record(&[holes]), &table),
        [
            "type Inner never reached",
            "Holes.A.list never held content ({Empty})",
            "Holes.A.opt never held content ({Null})",
            "Holes.A.skipped never held content ({Skipped})",
        ]
    );
    let filled = Holes::A {
        opt: Some(Inner { pin: 1 }),
        list: vec![Inner { pin: 2 }],
        skipped: Some(3),
    };
    assert_eq!(problems(&record(&[filled]), &table), Vec::<String>::new());
}

/// T-SC5e: a row of the wrong kind fails: a struct row that met a variant, an enum row for a
/// type with no serde variant list.
#[test]
fn wrong_kind_rows_are_refused() {
    use made::{Inner, Tagged};
    assert_eq!(
        problems(&record(&[Tagged::X {}]), &[struct_row::<Tagged>()]),
        ["struct Tagged met variants {\"X\"}"]
    );
    assert_eq!(
        problems(&record(&[Inner { pin: 1 }]), &[enum_row::<Inner>()]),
        [format!(
            "{} names no serde variant list",
            std::any::type_name::<Inner>()
        )]
    );
}

/// T-SC2: the key check refuses a message type made here with a secret-looking field, at the
/// top level and nested.
#[test]
fn key_check_refuses_a_test_made_secret_field() {
    #[derive(Serialize)]
    struct Leaky {
        r#type: &'static str,
        password: &'static str,
        nested: Inner,
    }
    #[derive(Serialize)]
    struct Inner {
        pin: u32,
    }
    let leaky = Leaky {
        r#type: "Connect",
        password: "x",
        nested: Inner { pin: 1 },
    };
    assert_eq!(unlisted_keys(&leaky), ["nested", "password", "pin"]);
}

/// T-SC6 (the reviewer's sibling rows 1, 5 and 6 on the real types): a `None` field still writes
/// its key, and the nested `ListedProfile`'s fields are in the samples' keys.
#[test]
fn null_fields_and_nested_fields_are_keyed() {
    let v = serde_json::to_value(ControlReply::Refused {
        refusal: CliRefusal::NoSuchProfile,
        name: None,
    })
    .unwrap();
    assert_eq!(v["name"], serde_json::Value::Null);
    assert!(v.as_object().unwrap().contains_key("name"));
    let mut keys = BTreeSet::new();
    for r in all_replies() {
        keys_of(&serde_json::to_value(&r).unwrap(), &mut keys);
    }
    for k in ["id", "name", "host", "default"] {
        assert!(keys.contains(k), "{k}");
    }
}
