//! T-SC1..T-SC9 (task 036 G1-6, review r1 security F1, review r2 F1): no control message carries
//! a key outside [`ALLOWED_KEYS`], and the samples that check runs over are complete, read from
//! the types and from their parsed source.
//!
//! Invariant: every object key the control messages' derived `Serialize` writes is in
//! [`ALLOWED_KEYS`] (no `password`, `cookie`, `code` or `pin` key).
//!
//! Mechanism ([`guard`] = [`problems`] + [`source_problems`]; every default branch refuses):
//! 1. The samples ([`all_requests`], [`all_replies`]) are serialized through [`Recorder`], a
//!    `Serializer` that records, keyed by the Rust type path (`type_name` of the value serialized),
//!    every named type serde reaches (`serialize_struct`, `serialize_*_variant`,
//!    `serialize_newtype_struct`, `serialize_unit_struct`, `serialize_tuple_struct`) with the
//!    serde name it was written under, each enum's variants met, and the shapes each field or
//!    element position held. A map (`serialize_map`: a map field or `#[serde(flatten)]`) is
//!    recorded as the type `<map>`.
//! 2. [`problems`] compares that record with [`TYPES`], the closed table of the Rust type paths a
//!    control message may reach. It refuses: a recorded path not in the table (so a same-named
//!    type of another module is refused), a type written under a serde name other than its own
//!    type name, a table row never reached, an enum whose variants met differ from serde's own
//!    variant list ([`serde_variants`]: the `expected` list serde's derived `Deserialize` hands to
//!    `de::Error::unknown_variant`; an unsampled variant, or a variant met that the list lacks), a
//!    struct row whose derived `Deserialize` does not call `deserialize_struct` with its own name
//!    ([`serde_struct_name`]; an adjacently tagged enum does, so the parsed item kind of step 3 is
//!    what proves a struct row is a struct) or that met a variant, and a position that never held content (only
//!    `null`, `[]` or a skipped field).
//! 3. [`source_problems`] parses ([`syn`]) the source of every row ([`sources`]: `control/mod.rs`
//!    and the test-made types) and refuses: a row with no single item of its name in a parsed
//!    source, an item of another kind than its row (an enum, a struct with named fields), an
//!    item whose `derive` does not name both `Serialize` and `Deserialize` (with the derive, a
//!    hand-written impl of either trait anywhere does not compile), an attribute outside
//!    [`ITEM_ATTRS`] / [`VARIANT_ATTRS`] / [`FIELD_ATTRS`], a serde attribute outside the closed
//!    allow-list ([`ENUM_SERDE`], [`STRUCT_SERDE`]; none on a variant or field), and an enum
//!    whose declared variants differ from serde's list. [`file_problems`] looks at the top-level
//!    items of `control/mod.rs` and of its inline modules only, and matches names by their last
//!    path segment without resolving them. It refuses a struct, enum or union whose `derive`
//!    names, in a `#[derive(…)]` attribute, `Serialize` or `Deserialize` and that is neither a
//!    [`TYPES`] row nor a [`STRING_NEWTYPES`] entry (whose only serde attributes are
//!    `try_from = "String"` and `into = "String"`), and an `impl` of a trait whose last path
//!    segment is `Serialize` or `Deserialize`. Every other item kind passes it unread, so these
//!    shapes, among others, pass (T-SC7c, a limit test): an impl of a `use … as` alias of a
//!    serde trait, an impl inside a `const _` block or a `fn` body, a serde type defined by
//!    `macro_rules!`, derives written by an alias (`#[derive(Ser, De)]`), a derive inside
//!    `cfg_attr`, and an impl inside a `static`, a trait or impl body, or another macro's input.
//! 4. The JSON of every sample has only keys in [`ALLOWED_KEYS`].
//!
//! Threat line: a new variant, field or nested type of a control message that carries a secret.
//! Not covered (Known limit 14): values. A string or number a message holds (a `ControlName`,
//! `ReasonText` or `HostText`, a `ProfileId`, an `IpAddr`, a version) is data, not a key, and is
//! not checked; a type outside `control/mod.rs` that serializes as one without a named serde call
//! (`ProfileId`, `IpAddr` today) is not parsed; every shape [`file_problems`] does not read
//! passes it unseen (step 3 names examples). A hidden impl the samples reach that writes a key does it through a
//! named serde call or `serialize_map`, which step 1 records by path, so step 2 refuses it
//! (`unlisted type`); what escapes is a value written as a string by a type in `control/mod.rs`.
//! The boundary at run time is strict parsing on both sides (serde with `deny_unknown_fields`,
//! unknown fields and messages refused, frames of at most 64 KiB). The row paths come from
//! `std::any::type_name`, whose format Rust does not promise to keep: a format that no longer
//! names the module path leaves the rows unresolved in [`sources`], so the check fails.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::any::type_name;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::de::value::MapDeserializer;
use serde::de::{self, DeserializeOwned, IntoDeserializer};
use serde::{Serialize, ser};
use syn::punctuated::Punctuated;

use super::*;

#[allow(
    dead_code,
    reason = "only their serde impls and parsed source are used"
)]
mod made;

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

// ---- serde's own variant list and struct name ----

/// The error the probes decode with: it keeps what the derived `Deserialize` asked for.
#[derive(Debug)]
enum Probe {
    /// The `expected` list serde passed to `unknown_variant`.
    Variants(&'static [&'static str]),
    /// The name serde passed to `deserialize_struct`.
    Struct(&'static str),
    Other,
}

impl fmt::Display for Probe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for Probe {}

impl de::Error for Probe {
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
    let as_str = T::deserialize(IntoDeserializer::<Probe>::into_deserializer(UNSAMPLED)).err();
    let as_map = T::deserialize(MapDeserializer::<_, Probe>::new(
        [("type", UNSAMPLED)].into_iter(),
    ))
    .err();
    for e in [as_str, as_map].into_iter().flatten() {
        if let Probe::Variants(list) = e {
            return Ok(list.iter().copied().collect());
        }
    }
    Err(format!("{} names no serde variant list", type_name::<T>()))
}

/// A `Deserializer` that answers `deserialize_struct` with [`Probe::Struct`] and every other
/// request (`deserialize_any`, `deserialize_enum`, …) with [`Probe::Other`].
struct StructOnly;

impl<'de> de::Deserializer<'de> for StructOnly {
    type Error = Probe;

    fn deserialize_any<V: de::Visitor<'de>>(self, _: V) -> Result<V::Value, Probe> {
        Err(Probe::Other)
    }

    fn deserialize_struct<V: de::Visitor<'de>>(
        self,
        name: &'static str,
        _: &'static [&'static str],
        _: V,
    ) -> Result<V::Value, Probe> {
        Err(Probe::Struct(name))
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf
        option unit unit_struct newtype_struct seq tuple tuple_struct map enum identifier
        ignored_any
    }
}

/// The struct name `T`'s derived `Deserialize` passes to `deserialize_struct`; `Err` when it asks
/// for anything else first (an enum, a newtype, a map).
fn serde_struct_name<T: DeserializeOwned>() -> Result<&'static str, String> {
    match T::deserialize(StructOnly) {
        Err(Probe::Struct(name)) => Ok(name),
        _ => Err(format!("{} is not a struct to serde", type_name::<T>())),
    }
}

// ---- the closed type table ----

/// What a [`TYPES`] row checks.
#[derive(Clone, Copy)]
enum Kind {
    /// A struct: the name from [`serde_struct_name`], no variant ever recorded.
    Struct(fn() -> Result<&'static str, String>),
    /// An enum: the variants met equal this list (from [`serde_variants`]).
    Enum(fn() -> Result<BTreeSet<&'static str>, String>),
}

/// A row: the type's full Rust path (`type_name`, so it can't drift from the type) and its kind.
#[derive(Clone, Copy)]
struct Row {
    path: &'static str,
    kind: Kind,
}

fn enum_row<T: DeserializeOwned>() -> Row {
    Row {
        path: type_name::<T>(),
        kind: Kind::Enum(serde_variants::<T>),
    }
}

fn struct_row<T: DeserializeOwned>() -> Row {
    Row {
        path: type_name::<T>(),
        kind: Kind::Struct(serde_struct_name::<T>),
    }
}

/// The last segment of a Rust type path.
fn short_name(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
}

/// The closed table of the Rust types a control message may reach.
#[allow(non_snake_case, reason = "reads as the constant table it is")]
fn TYPES() -> Vec<Row> {
    vec![
        enum_row::<ControlRequest>(),
        enum_row::<ControlReply>(),
        enum_row::<Target>(),
        enum_row::<HelperLink>(),
        enum_row::<CliRefusal>(),
        enum_row::<StopKind>(),
        enum_row::<ActivateTarget>(),
        enum_row::<ControlError>(),
        struct_row::<ListedProfile>(),
    ]
}

/// The closed list of `control/mod.rs` types that derive serde as a `String`
/// (`try_from = "String"`, `into = "String"`): they write no key and reach no named serde call.
const STRING_NEWTYPES: [&str; 3] = ["ControlName", "ReasonText", "HostText"];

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

/// What [`Recorder`] saw of one Rust type.
#[derive(Debug, Default)]
struct Met {
    /// The serde names it was written under.
    names: BTreeSet<&'static str>,
    /// The variants met.
    variants: BTreeSet<String>,
}

/// What [`Recorder`] saw over a set of samples.
#[derive(Debug, Default)]
struct Seen {
    /// Rust type path (or `<map>`) → what was met.
    types: BTreeMap<&'static str, Met>,
    /// `Path[.variant].field` or `….[]` → the shapes it held.
    positions: BTreeMap<String, BTreeSet<Shape>>,
}

impl Seen {
    fn merge(&mut self, other: Self) {
        for (path, met) in other.types {
            let e = self.types.entry(path).or_default();
            e.names.extend(met.names);
            e.variants.extend(met.variants);
        }
        for (at, shapes) in other.positions {
            self.positions.entry(at).or_default().extend(shapes);
        }
    }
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

/// The Rust path of a value of type `T`; a reference (`&T`, as `Vec`'s elements reach serde) is
/// keyed as the `T` it serializes as.
fn rust_path<T: ?Sized>() -> &'static str {
    type_name::<T>().trim_start_matches('&')
}

/// The type key of `<map>`: a map has no type name.
const MAP: &str = "<map>";

/// A `Serializer` that records types, variants and position shapes into a [`Seen`]; `at` is the
/// position of the value it serializes and `rust` that value's Rust type path.
struct Recorder<'a> {
    seen: &'a mut Seen,
    at: String,
    rust: &'static str,
}

impl Recorder<'_> {
    fn ty(&mut self, name: &'static str, variant: Option<&str>) {
        let e = self.seen.types.entry(self.rust).or_default();
        e.names.insert(name);
        if let Some(v) = variant {
            e.variants.insert(v.to_owned());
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
            rust: rust_path::<T>(),
        })
    }
}

/// A struct, seq, tuple or map in progress.
struct Compound<'a> {
    seen: &'a mut Seen,
    /// The position prefix (`Path`, `Path.variant`, a seq's position plus `[]`).
    at: String,
    /// For an internally tagged struct: the Rust path, until its `type` field names the variant.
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
            rust: "",
        }
        .child(at, value)
    }

    fn field<T: ?Sized + Serialize>(&mut self, key: &str, value: &T) -> Result<(), RecError> {
        if key == "type"
            && let Some(rust) = self.tagged
            && let Ok(serde_json::Value::String(variant)) = serde_json::to_value(value)
        {
            self.seen
                .types
                .entry(rust)
                .or_default()
                .variants
                .insert(variant.clone());
            self.at = format!("{rust}.{variant}");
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
    fn serialize_some<T: ?Sized + Serialize>(mut self, value: &T) -> Result<(), RecError> {
        self.rust = rust_path::<T>();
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
        self.child(format!("{}.0", self.rust), value)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        mut self,
        name: &'static str,
        _: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<(), RecError> {
        self.ty(name, Some(variant));
        self.child(format!("{}.{variant}.0", self.rust), value)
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
        Ok(Compound::new(self.seen, self.rust.to_owned(), None, false))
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
            format!("{}.{variant}", self.rust),
            None,
            false,
        ))
    }
    fn serialize_map(mut self, _: Option<usize>) -> Result<Compound<'a>, RecError> {
        self.rust = MAP;
        self.ty(MAP, None);
        Ok(Compound::new(self.seen, MAP.to_owned(), None, true))
    }
    fn serialize_struct(mut self, name: &'static str, _: usize) -> Result<Compound<'a>, RecError> {
        self.ty(name, None);
        Ok(Compound::new(
            self.seen,
            self.rust.to_owned(),
            Some(self.rust),
            false,
        ))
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
            format!("{}.{variant}", self.rust),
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
            rust: rust_path::<T>(),
        })
        .unwrap();
    }
    seen
}

/// What [`record`] saw that [`TYPES`]-like `table` does not allow; empty when the samples are
/// complete.
fn problems(seen: &Seen, table: &[Row]) -> Vec<String> {
    let mut out = Vec::new();
    for (path, met) in &seen.types {
        let names: Vec<&str> = met
            .names
            .iter()
            .copied()
            .filter(|n| *n != short_name(path))
            .collect();
        if !names.is_empty() {
            out.push(format!("{path} serialized as serde type {names:?}"));
        }
        // Default branch: a path the table does not list is refused.
        let Some(row) = table.iter().find(|r| r.path == *path) else {
            out.push(format!("unlisted type {path}"));
            continue;
        };
        match row.kind {
            Kind::Struct(name) => {
                match name() {
                    Err(e) => out.push(e),
                    Ok(n) if n != short_name(path) => {
                        out.push(format!("{path} deserializes as struct {n}"));
                    }
                    Ok(_) => {}
                }
                if !met.variants.is_empty() {
                    out.push(format!("struct {path} met variants {:?}", met.variants));
                }
            }
            Kind::Enum(variants) => match variants() {
                Err(e) => out.push(e),
                Ok(all) => {
                    let met: BTreeSet<&str> = met.variants.iter().map(String::as_str).collect();
                    let unsampled: Vec<&str> = all.difference(&met).copied().collect();
                    if !unsampled.is_empty() {
                        out.push(format!("{path}: unsampled variants {unsampled:?}"));
                    }
                    let unlisted: Vec<&str> = met.difference(&all).copied().collect();
                    if !unlisted.is_empty() {
                        out.push(format!("{path}: variants serde does not list {unlisted:?}"));
                    }
                }
            },
        }
    }
    for row in table {
        if !seen.types.contains_key(row.path) {
            out.push(format!("type {} never reached", row.path));
        }
    }
    for (at, shapes) in &seen.positions {
        if !shapes.contains(&Shape::Content) {
            out.push(format!("{at} never held content ({shapes:?})"));
        }
    }
    out
}

// ---- the parsed-source check ----

/// The closed list of attributes allowed on a row's item, variants and fields.
const ITEM_ATTRS: [&str; 3] = ["doc", "derive", "serde"];
const VARIANT_ATTRS: [&str; 3] = ["doc", "serde", "error"];
const FIELD_ATTRS: [&str; 2] = ["doc", "serde"];

/// The closed allow-lists of serde attributes (`key`, `= "value"`): on an enum row, on a struct
/// row, on a [`STRING_NEWTYPES`] entry. None is allowed on a variant or a field.
const ENUM_SERDE: [(&str, Option<&str>); 2] =
    [("tag", Some("type")), ("deny_unknown_fields", None)];
const STRUCT_SERDE: [(&str, Option<&str>); 1] = [("deny_unknown_fields", None)];
const NEWTYPE_SERDE: [(&str, Option<&str>); 2] =
    [("try_from", Some("String")), ("into", Some("String"))];

/// What a parsed item must be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ItemKind {
    /// An enum row.
    Enum,
    /// A struct row with named fields.
    Struct,
    /// A [`STRING_NEWTYPES`] entry: a one-field tuple struct.
    StringNewtype,
}

/// The parsed sources a row may live in: (module path, file text).
fn sources() -> Vec<(String, &'static str)> {
    let here = module_path!();
    let control = here.strip_suffix("::schema_tests").unwrap();
    vec![
        (control.to_owned(), include_str!("mod.rs")),
        (
            format!("{here}::made"),
            include_str!("schema_tests/made.rs"),
        ),
    ]
}

fn path_text(p: &syn::Path) -> String {
    p.segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect::<Vec<_>>()
        .join("::")
}

/// One serde attribute entry as (`key`, value, as shown): value `None` for a bare key, the string
/// for `key = "…"`, `"(…)"` for a list, `"<expr>"` for any other value.
fn serde_entry(m: &syn::Meta) -> (String, Option<String>, String) {
    match m {
        syn::Meta::Path(p) => {
            let key = path_text(p);
            (key.clone(), None, key)
        }
        syn::Meta::List(l) => {
            let key = path_text(&l.path);
            (key.clone(), Some("(…)".to_owned()), format!("{key}(…)"))
        }
        syn::Meta::NameValue(nv) => {
            let key = path_text(&nv.path);
            let value = match &nv.value {
                syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(s),
                    ..
                }) => s.value(),
                _ => "<expr>".to_owned(),
            };
            let shown = format!("{key} = {value:?}");
            (key, Some(value), shown)
        }
    }
}

/// Refuses every attribute of `attrs` whose name is not in `names` and every serde entry not in
/// `serde` (the default: anything not listed is a problem).
fn attr_problems(
    at: &str,
    attrs: &[syn::Attribute],
    names: &[&str],
    serde: &[(&str, Option<&str>)],
    out: &mut Vec<String>,
) {
    for a in attrs {
        let name = path_text(a.path());
        if !names.contains(&name.as_str()) {
            out.push(format!("{at}: attribute `{name}` not allowed"));
            continue;
        }
        if name != "serde" {
            continue;
        }
        let Ok(entries) =
            a.parse_args_with(Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated)
        else {
            out.push(format!("{at}: unparsed serde attribute"));
            continue;
        };
        for m in &entries {
            let (key, value, shown) = serde_entry(m);
            if !serde.contains(&(key.as_str(), value.as_deref())) {
                out.push(format!("{at}: serde attribute `{shown}` not allowed"));
            }
        }
    }
}

/// The derive names (last path segment) of `attrs`.
fn derives(attrs: &[syn::Attribute]) -> BTreeSet<String> {
    attrs
        .iter()
        .filter(|a| a.path().is_ident("derive"))
        .filter_map(|a| {
            a.parse_args_with(Punctuated::<syn::Path, syn::Token![,]>::parse_terminated)
                .ok()
        })
        .flatten()
        .filter_map(|p| p.segments.last().map(|s| s.ident.to_string()))
        .collect()
}

/// The problems of one parsed item checked as `kind`, labelled `at`.
fn item_problems(at: &str, item: &syn::Item, kind: ItemKind) -> Vec<String> {
    let mut out = Vec::new();
    let attrs = match (kind, item) {
        (ItemKind::Enum, syn::Item::Enum(e)) => {
            attr_problems(at, &e.attrs, &ITEM_ATTRS, &ENUM_SERDE, &mut out);
            for v in &e.variants {
                let vat = format!("{at} variant {}", v.ident);
                attr_problems(&vat, &v.attrs, &VARIANT_ATTRS, &[], &mut out);
                for f in &v.fields {
                    attr_problems(&vat, &f.attrs, &FIELD_ATTRS, &[], &mut out);
                }
            }
            &e.attrs
        }
        (ItemKind::Struct, syn::Item::Struct(s)) if matches!(s.fields, syn::Fields::Named(_)) => {
            attr_problems(at, &s.attrs, &ITEM_ATTRS, &STRUCT_SERDE, &mut out);
            for f in &s.fields {
                attr_problems(at, &f.attrs, &FIELD_ATTRS, &[], &mut out);
            }
            &s.attrs
        }
        (ItemKind::StringNewtype, syn::Item::Struct(s)) if matches!(&s.fields, syn::Fields::Unnamed(u) if u.unnamed.len() == 1) =>
        {
            attr_problems(at, &s.attrs, &ITEM_ATTRS, &NEWTYPE_SERDE, &mut out);
            for f in &s.fields {
                attr_problems(at, &f.attrs, &FIELD_ATTRS, &[], &mut out);
            }
            &s.attrs
        }
        // Default branch: any other item, or the wrong kind of item, is refused.
        _ => return vec![format!("{at}: not a {kind:?} item")],
    };
    let d = derives(attrs);
    if !(d.contains("Serialize") && d.contains("Deserialize")) {
        out.push(format!(
            "{at}: derive does not name Serialize and Deserialize"
        ));
    }
    out
}

/// The ident of a struct, enum, union or type alias.
fn item_ident(item: &syn::Item) -> Option<String> {
    match item {
        syn::Item::Struct(s) => Some(s.ident.to_string()),
        syn::Item::Enum(e) => Some(e.ident.to_string()),
        syn::Item::Union(u) => Some(u.ident.to_string()),
        syn::Item::Type(t) => Some(t.ident.to_string()),
        _ => None,
    }
}

/// The items named `ident` in the inline module path `mods` of `items`.
fn find_items<'f>(items: &'f [syn::Item], mods: &[&str], ident: &str) -> Vec<&'f syn::Item> {
    match mods {
        [] => items
            .iter()
            .filter(|i| item_ident(i).as_deref() == Some(ident))
            .collect(),
        [m, rest @ ..] => items
            .iter()
            .filter_map(|i| match i {
                syn::Item::Mod(md) if md.ident == m => md.content.as_ref(),
                _ => None,
            })
            .flat_map(|(_, inner)| find_items(inner, rest, ident))
            .collect(),
    }
}

/// The parsed-source problems of every row of `table`: each must be the single item of its
/// name in a parsed source, of its row's kind, with only allow-listed attributes and, for an
/// enum, the variants serde lists.
fn source_problems(table: &[Row], sources: &[(String, &'static str)]) -> Vec<String> {
    let parsed: Vec<(&str, syn::File)> = sources
        .iter()
        .map(|(m, text)| (m.as_str(), syn::parse_file(text).unwrap()))
        .collect();
    let mut out = Vec::new();
    for row in table {
        let Some((module, ident)) = row.path.rsplit_once("::") else {
            out.push(format!("{}: no module path", row.path));
            continue;
        };
        let file = parsed
            .iter()
            .filter(|(m, _)| module == *m || module.starts_with(&format!("{m}::")))
            .max_by_key(|(m, _)| m.len());
        // Default branch: a row whose source is not parsed here is refused.
        let Some((m, file)) = file else {
            out.push(format!("{}: no parsed source", row.path));
            continue;
        };
        let mods: Vec<&str> = module[m.len()..]
            .split("::")
            .filter(|s| !s.is_empty())
            .collect();
        let found = find_items(&file.items, &mods, ident);
        let [item] = found.as_slice() else {
            out.push(format!(
                "{}: {} items of that name in its source",
                row.path,
                found.len()
            ));
            continue;
        };
        let kind = match row.kind {
            Kind::Enum(_) => ItemKind::Enum,
            Kind::Struct(_) => ItemKind::Struct,
        };
        out.extend(item_problems(row.path, item, kind));
        if let (Kind::Enum(variants), syn::Item::Enum(e)) = (row.kind, item) {
            let declared: BTreeSet<String> =
                e.variants.iter().map(|v| v.ident.to_string()).collect();
            let listed: BTreeSet<String> = variants()
                .unwrap_or_default()
                .into_iter()
                .map(str::to_owned)
                .collect();
            if declared != listed {
                out.push(format!(
                    "{}: serde lists {listed:?}, the source declares {declared:?}",
                    row.path
                ));
            }
        }
    }
    out
}

/// The source check of one parsed module file and its inline modules, over their top-level
/// items only, names matched by last path segment: a struct, enum or union whose
/// `#[derive(…)]` attribute (path spelled `derive`) names `Serialize` or `Deserialize` must be
/// a row of `table` or one of `newtypes` (checked as a string newtype), and an `impl` of a trait
/// whose last segment is `Serialize` or `Deserialize` is refused. Every other item kind is skipped unread (Known limit 14; T-SC7c lists shapes that
/// pass).
fn file_problems(
    module: &str,
    items: &[syn::Item],
    table: &[Row],
    newtypes: &[&str],
) -> Vec<String> {
    let mut out = Vec::new();
    for item in items {
        if let syn::Item::Mod(md) = item
            && let Some((_, inner)) = &md.content
        {
            out.extend(file_problems(
                &format!("{module}::{}", md.ident),
                inner,
                table,
                &[],
            ));
            continue;
        }
        if let syn::Item::Impl(i) = item
            && let Some((_, p, _)) = &i.trait_
            && p.segments
                .last()
                .is_some_and(|s| s.ident == "Serialize" || s.ident == "Deserialize")
        {
            out.push(format!("{module}: hand-written {} impl", path_text(p)));
            continue;
        }
        let attrs = match item {
            syn::Item::Struct(s) => &s.attrs,
            syn::Item::Enum(e) => &e.attrs,
            syn::Item::Union(u) => &u.attrs,
            _ => continue,
        };
        let d = derives(attrs);
        if !(d.contains("Serialize") || d.contains("Deserialize")) {
            continue;
        }
        let ident = item_ident(item).unwrap_or_default();
        let path = format!("{module}::{ident}");
        if table.iter().any(|r| r.path == path) {
            continue;
        }
        if newtypes.contains(&ident.as_str()) {
            out.extend(item_problems(&path, item, ItemKind::StringNewtype));
        } else {
            out.push(format!(
                "{path}: derives serde but is neither a table row nor a string newtype"
            ));
        }
    }
    out
}

/// The whole guard: the record's problems and the rows' parsed-source problems.
fn guard(seen: &Seen, table: &[Row]) -> Vec<String> {
    let mut out = problems(seen, table);
    out.extend(source_problems(table, &sources()));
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
        ControlRequest::Activate {
            what: ActivateTarget::Menu,
        },
        ControlRequest::Activate {
            what: ActivateTarget::Settings,
        },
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
        ControlReply::Activated {},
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
    seen.merge(record(&all_replies()));
    seen
}

// ---- tests ----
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
/// lists for each enum, every field and element position holds content at least once, and every
/// row passes the parsed-source check.
#[test]
fn samples_cover_every_variant_serde_lists() {
    let seen = record_all();
    assert_eq!(guard(&seen, &TYPES()), Vec::<String>::new());
    let reached: BTreeSet<&str> = seen.types.keys().copied().collect();
    assert_eq!(
        reached,
        BTreeSet::from([
            type_name::<ActivateTarget>(),
            type_name::<CliRefusal>(),
            type_name::<ControlError>(),
            type_name::<ControlReply>(),
            type_name::<ControlRequest>(),
            type_name::<HelperLink>(),
            type_name::<ListedProfile>(),
            type_name::<StopKind>(),
            type_name::<Target>(),
        ])
    );
}

/// T-SC7 (review r2 F1): [`file_problems`] finds nothing in `control/mod.rs`: every top-level
/// struct or enum there whose `#[derive(…)]` attribute names a serde trait is a [`TYPES`] row
/// or a [`STRING_NEWTYPES`] entry with only `try_from = "String"` / `into = "String"`, and no
/// top-level `impl` names a trait `Serialize` or `Deserialize`.
#[test]
fn control_module_derives_serde_only_on_listed_types() {
    let (module, text) = sources().remove(0);
    let file = syn::parse_file(text).unwrap();
    assert_eq!(
        file_problems(&module, &file.items, &TYPES(), &STRING_NEWTYPES),
        Vec::<String>::new()
    );
}

/// T-SC7b: [`file_problems`] refuses an unlisted serde type, a bad string newtype and an impl
/// of a trait named `Serialize` / `Deserialize`, at the top level and in an inline module
/// (constructs made in the test).
#[test]
fn file_check_refuses_unlisted_serde_items() {
    let file = syn::parse_file(
        r#"
        #[derive(Serialize, Deserialize)]
        enum Unlisted { A }
        #[derive(Deserialize)]
        struct DeOnly { a: u32 }
        #[derive(Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String", deny_unknown_fields)]
        struct Name(String);
        impl serde::Serialize for Hand { }
        impl<'de> Deserialize<'de> for Hand { }
        struct Plain { a: u32 }
        mod inner {
            #[derive(Serialize)]
            struct Nested { a: u32 }
        }
        "#,
    )
    .unwrap();
    assert_eq!(
        file_problems("m", &file.items, &[], &["Name"]),
        [
            "m::Unlisted: derives serde but is neither a table row nor a string newtype",
            "m::DeOnly: derives serde but is neither a table row nor a string newtype",
            "m::Name: serde attribute `deny_unknown_fields` not allowed",
            "m: hand-written serde::Serialize impl",
            "m: hand-written Deserialize impl",
            "m::inner::Nested: derives serde but is neither a table row nor a string newtype",
        ]
    );
}

/// T-SC7c (review r3 F1, r4 F1, Known limit 14; a limit test, not a guard): some shapes
/// [`file_problems`] does not read pass it today. It does not resolve `use … as` aliases, walk
/// `const` / `fn` bodies, expand `macro_rules!` or read `cfg_attr`, so each source below
/// returns no problem. A change that makes the check see one of them turns this test red: move
/// that row to T-SC7b then.
#[test]
fn file_check_limit_shapes_pass() {
    for (shape, src) in [
        (
            "A1 impl of a `use … as` alias",
            "use serde::Serialize as Ser; struct S(String); impl Ser for S {}",
        ),
        (
            "A2 impl in a `const _` block",
            "struct S(String); const _: () = { impl serde::Serialize for S {} };",
        ),
        (
            "A3 impl in a `fn` body",
            "struct S(String); fn f() { impl serde::Serialize for S {} }",
        ),
        (
            "A5 serde type made by `macro_rules!`",
            "macro_rules! m { () => { #[derive(Serialize, Deserialize)] \
             pub enum Leak { A { cookie: String } } } } m!();",
        ),
        (
            "A6 derives by alias",
            "use serde::{Serialize as Ser, Deserialize as De}; #[derive(Ser, De)] \
             #[serde(into = \"String\")] struct Hidden(String);",
        ),
        (
            "S1 derive inside `cfg_attr`",
            "#[cfg_attr(all(), derive(serde::Serialize, serde::Deserialize))] \
             struct Leak { cookie: String }",
        ),
    ] {
        let file = syn::parse_file(src).unwrap();
        assert_eq!(
            file_problems("m", &file.items, &[], &["Name"]),
            Vec::<String>::new(),
            "{shape}"
        );
    }
}

/// T-SC4: serde's own variant lists, read through `unknown_variant`, for the internally tagged
/// requests and replies and the externally tagged `Target`; a type with no variant list is
/// refused, never read as "no variants". The struct probe names `ListedProfile` and refuses
/// every enum and string newtype.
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
    assert_eq!(serde_variants::<ControlReply>().unwrap().len(), 12);
    assert_eq!(
        serde_variants::<ActivateTarget>().unwrap(),
        BTreeSet::from(["Menu", "Settings"])
    );
    assert_eq!(serde_variants::<CliRefusal>().unwrap().len(), 7);
    assert_eq!(serde_variants::<ControlError>().unwrap().len(), 9);
    assert!(serde_variants::<ListedProfile>().is_err());
    assert!(serde_variants::<ControlName>().is_err());
    assert!(serde_variants::<String>().is_err());
    assert!(serde_variants::<made::OtherTag>().is_err());
    assert_eq!(serde_struct_name::<ListedProfile>(), Ok("ListedProfile"));
    assert_eq!(serde_struct_name::<made::Inner>(), Ok("Inner"));
    assert_eq!(
        serde_struct_name::<ControlReply>(),
        Err(format!(
            "{} is not a struct to serde",
            type_name::<ControlReply>()
        ))
    );
    assert!(serde_struct_name::<Target>().is_err());
    assert!(serde_struct_name::<ControlName>().is_err());
    assert!(serde_struct_name::<made::Kindy>().is_err());
    assert!(serde_struct_name::<made::Tagged>().is_err());
}

/// T-SC5a (review r1 security F1, reviewer rows 2 and 3): an internally tagged message with a
/// variant missing from its samples fails; sampled in full it passes, and its key check names
/// the secret key.
#[test]
fn unsampled_tagged_variant_is_refused() {
    use made::Msg;
    let table = [enum_row::<Msg>()];
    assert_eq!(
        guard(&record(&[Msg::Hello { version: 1 }]), &table),
        [format!(
            "{}: unsampled variants [\"Leak\"]",
            type_name::<Msg>()
        )]
    );
    let full = [
        Msg::Hello { version: 1 },
        Msg::Leak {
            password: "x".into(),
        },
    ];
    assert_eq!(guard(&record(&full), &table), Vec::<String>::new());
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
        guard(&record(&some), &table),
        [format!(
            "{}: unsampled variants [\"Cookie\"]",
            type_name::<Tgt>()
        )]
    );
}

/// T-SC5c: a type the table does not list fails (the default branch): a new field type, a map
/// (`#[serde(flatten)]`), a table row never reached.
#[test]
fn unlisted_type_is_refused() {
    use made::{Flat, Inner, NewLink, WithNew};
    assert_eq!(
        problems(
            &record(&[WithNew::Status { link: NewLink::Up }]),
            &[enum_row::<WithNew>()]
        ),
        [format!("unlisted type {}", type_name::<NewLink>())]
    );
    let flat = Flat {
        rest: BTreeMap::from([("cookie".to_owned(), 1)]),
    };
    assert_eq!(
        problems(&record(&[flat]), &[struct_row::<Inner>()]),
        [
            "unlisted type <map>".to_owned(),
            format!("type {} never reached", type_name::<Inner>())
        ]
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
    let h = type_name::<Holes>();
    assert_eq!(
        problems(&record(&[holes]), &table),
        [
            format!("type {} never reached", type_name::<Inner>()),
            format!("{h}.A.list never held content ({{Empty}})"),
            format!("{h}.A.opt never held content ({{Null}})"),
            format!("{h}.A.skipped never held content ({{Skipped}})"),
        ]
    );
    let filled = Holes::A {
        opt: Some(Inner { pin: 1 }),
        list: vec![Inner { pin: 2 }],
        skipped: Some(3),
    };
    assert_eq!(problems(&record(&[filled]), &table), Vec::<String>::new());
}

/// T-SC5e: a row of the wrong kind fails: a struct row for an enum (not a struct to serde, met a
/// variant, an enum in its source), an enum row for a struct (no serde variant list, a struct in
/// its source).
#[test]
fn wrong_kind_rows_are_refused() {
    use made::{Inner, Tagged};
    let t = type_name::<Tagged>();
    let i = type_name::<Inner>();
    assert_eq!(
        guard(&record(&[Tagged::X {}]), &[struct_row::<Tagged>()]),
        [
            format!("{t} is not a struct to serde"),
            format!("struct {t} met variants {{\"X\"}}"),
            format!("{t}: not a Struct item"),
        ]
    );
    assert_eq!(
        guard(&record(&[Inner { pin: 1 }]), &[enum_row::<Inner>()]),
        [
            format!("{i} names no serde variant list"),
            format!("{i}: not a Enum item"),
        ]
    );
}

/// T-SC9 (review r2 F1, the reviewer's probe, permanent): each shape that passed round 2 now
/// fails, with the lines that name it.
#[test]
fn review_r2_shapes_are_refused() {
    use made::{Ext, Kindy, Renamed, Rep, RepRenamed, SkipDe, other};

    // (a) a `skip_deserializing` variant, internally tagged: serde's list misses it, so the
    // samples look complete; the source check refuses the attribute and the list mismatch.
    let s = type_name::<SkipDe>();
    assert_eq!(
        guard(&record(&[SkipDe::Ok { v: 1 }]), &[enum_row::<SkipDe>()]),
        [
            format!("{s} variant Leak: serde attribute `skip_deserializing` not allowed"),
            format!("{s}: serde lists {{\"Ok\"}}, the source declares {{\"Leak\", \"Ok\"}}"),
        ]
    );
    // (a) sampled in full: the variant met is one serde does not list.
    let leak = SkipDe::Leak { cookie: "x".into() };
    assert_eq!(
        problems(
            &record(&[SkipDe::Ok { v: 1 }, leak]),
            &[enum_row::<SkipDe>()]
        ),
        [format!("{s}: variants serde does not list [\"Leak\"]")]
    );
    // (a) externally tagged.
    let e = type_name::<Ext>();
    assert_eq!(
        guard(&record(&[Ext::Ok]), &[enum_row::<Ext>()]),
        [
            format!("{e} variant Leak: serde attribute `skip_deserializing` not allowed"),
            format!("{e}: serde lists {{\"Ok\"}}, the source declares {{\"Leak\", \"Ok\"}}"),
        ]
    );
    // (b) a `tag = "kind"` enum given a struct row.
    let k = type_name::<Kindy>();
    assert_eq!(
        guard(&record(&[Kindy::Ok { v: 1 }]), &[struct_row::<Kindy>()]),
        [
            format!("{k} is not a struct to serde"),
            format!("{k}: not a Struct item"),
        ]
    );
    // (b) the same enum given an enum row: serde names no list, the source names `kind`.
    assert_eq!(
        guard(&record(&[Kindy::Ok { v: 1 }]), &[enum_row::<Kindy>()]),
        [
            format!("{k} names no serde variant list"),
            format!("{k}: serde attribute `tag = \"kind\"` not allowed"),
            format!("{k}: serde lists {{}}, the source declares {{\"Leak\", \"Ok\"}}"),
        ]
    );
    // (c) another module's `StopKind`, merged with the real record and table.
    let mut seen = record_all();
    seen.merge(record(&[Rep::Stopping {
        what: other::StopKind::Disconnect,
    }]));
    let mut table = TYPES();
    table.push(enum_row::<Rep>());
    assert_eq!(
        guard(&seen, &table),
        [format!("unlisted type {}", type_name::<other::StopKind>())]
    );
    // (c) a type renamed to `StopKind`: refused unlisted, and as a row by its name and attribute.
    let mut seen = record_all();
    seen.merge(record(&[RepRenamed::Stopping {
        what: Renamed::Disconnect,
    }]));
    let mut table = TYPES();
    table.push(enum_row::<RepRenamed>());
    let r = type_name::<Renamed>();
    assert_eq!(
        guard(&seen, &table),
        [
            format!("{r} serialized as serde type [\"StopKind\"]"),
            format!("unlisted type {r}"),
        ]
    );
    table.push(enum_row::<Renamed>());
    assert_eq!(
        guard(&seen, &table),
        [
            format!("{r} serialized as serde type [\"StopKind\"]"),
            format!("{r}: unsampled variants [\"Leak\"]"),
            format!("{r}: serde attribute `rename = \"StopKind\"` not allowed"),
        ]
    );
}

/// T-SC9b (review r2 table): an untagged enum given a struct row is refused by the struct probe
/// and the parsed source, an adjacently tagged one by the parsed source and the record, with only
/// the `Ok` variant sampled.
#[test]
fn untagged_and_adjacent_enums_are_refused_as_structs() {
    use made::{Adjacent, Untagged};
    let u = type_name::<Untagged>();
    assert_eq!(
        guard(
            &record(&[Untagged::Ok { v: 1 }]),
            &[struct_row::<Untagged>()]
        ),
        [
            format!("{u} is not a struct to serde"),
            format!("{u}: not a Struct item"),
        ]
    );
    // An adjacently tagged enum's `Deserialize` does call `deserialize_struct` with its own
    // name, so the probe alone passes it; the parsed item kind refuses it (and the record holds
    // serde's private helper types, unlisted).
    let a = type_name::<Adjacent>();
    assert_eq!(serde_struct_name::<Adjacent>(), Ok("Adjacent"));
    assert_eq!(
        source_problems(&[struct_row::<Adjacent>()], &sources()),
        [format!("{a}: not a Struct item")]
    );
    let all = guard(
        &record(&[Adjacent::Ok { v: 1 }]),
        &[struct_row::<Adjacent>()],
    );
    assert!(all.contains(&format!("{a}: not a Struct item")), "{all:?}");
    assert!(
        all.iter().any(|p| p.starts_with("unlisted type ")),
        "{all:?}"
    );
    assert_eq!(
        source_problems(&[enum_row::<Untagged>()], &sources()),
        [
            format!("{u}: serde attribute `untagged` not allowed"),
            format!("{u}: serde lists {{}}, the source declares {{\"Leak\", \"Ok\"}}"),
        ]
    );
}

/// The T-SC8 rows: (item source after a `Serialize, Deserialize` derive, kind, problems).
const ATTR_ROWS: [(&str, ItemKind, &[&str]); 39] = {
    use ItemKind::{Enum, StringNewtype, Struct};
    [
        // allowed
        (
            "#[serde(tag = \"type\", deny_unknown_fields)] enum X { A { v: u32 } }",
            Enum,
            &[],
        ),
        (
            "/// d\nenum X { /// d\n#[error(\"e\")] A(u32), B { /// d\nv: u32 } }",
            Enum,
            &[],
        ),
        (
            "#[serde(deny_unknown_fields)] struct X { /// d\na: u32 }",
            Struct,
            &[],
        ),
        (
            "#[serde(try_from = \"String\", into = \"String\")] struct X(String);",
            StringNewtype,
            &[],
        ),
        // container serde keys
        (
            "#[serde(untagged)] enum X { A }",
            Enum,
            &["X: serde attribute `untagged` not allowed"],
        ),
        (
            "#[serde(tag = \"kind\")] enum X { A }",
            Enum,
            &["X: serde attribute `tag = \"kind\"` not allowed"],
        ),
        (
            "#[serde(tag = \"type\", content = \"c\")] enum X { A }",
            Enum,
            &["X: serde attribute `content = \"c\"` not allowed"],
        ),
        (
            "#[serde(rename = \"Y\")] enum X { A }",
            Enum,
            &["X: serde attribute `rename = \"Y\"` not allowed"],
        ),
        (
            "#[serde(rename_all = \"lowercase\")] enum X { A }",
            Enum,
            &["X: serde attribute `rename_all = \"lowercase\"` not allowed"],
        ),
        (
            "#[serde(from = \"Y\")] enum X { A }",
            Enum,
            &["X: serde attribute `from = \"Y\"` not allowed"],
        ),
        (
            "#[serde(into = \"String\")] enum X { A }",
            Enum,
            &["X: serde attribute `into = \"String\"` not allowed"],
        ),
        (
            "#[serde(remote = \"Y\")] enum X { A }",
            Enum,
            &["X: serde attribute `remote = \"Y\"` not allowed"],
        ),
        (
            "#[serde(bound(serialize = \"\"))] enum X { A }",
            Enum,
            &["X: serde attribute `bound(…)` not allowed"],
        ),
        (
            "#[serde(transparent)] struct X { a: u32 }",
            Struct,
            &["X: serde attribute `transparent` not allowed"],
        ),
        (
            "#[serde(tag = \"type\")] struct X { a: u32 }",
            Struct,
            &["X: serde attribute `tag = \"type\"` not allowed"],
        ),
        (
            "#[serde(default)] struct X { a: u32 }",
            Struct,
            &["X: serde attribute `default` not allowed"],
        ),
        (
            "#[serde(try_from = \"Other\", into = \"String\")] struct X(String);",
            StringNewtype,
            &["X: serde attribute `try_from = \"Other\"` not allowed"],
        ),
        (
            "#[serde(zzz_made_in_test)] enum X { A }",
            Enum,
            &["X: serde attribute `zzz_made_in_test` not allowed"],
        ),
        (
            "#[serde = \"x\"] enum X { A }",
            Enum,
            &["X: unparsed serde attribute"],
        ),
        // variant serde keys
        (
            "enum X { #[serde(skip_deserializing)] A }",
            Enum,
            &["X variant A: serde attribute `skip_deserializing` not allowed"],
        ),
        (
            "enum X { #[serde(skip_serializing)] A }",
            Enum,
            &["X variant A: serde attribute `skip_serializing` not allowed"],
        ),
        (
            "enum X { #[serde(skip)] A }",
            Enum,
            &["X variant A: serde attribute `skip` not allowed"],
        ),
        (
            "enum X { #[serde(rename = \"B\")] A }",
            Enum,
            &["X variant A: serde attribute `rename = \"B\"` not allowed"],
        ),
        (
            "enum X { #[serde(alias = \"B\")] A }",
            Enum,
            &["X variant A: serde attribute `alias = \"B\"` not allowed"],
        ),
        (
            "enum X { #[serde(other)] A }",
            Enum,
            &["X variant A: serde attribute `other` not allowed"],
        ),
        (
            "enum X { #[serde(untagged)] A(u32) }",
            Enum,
            &["X variant A: serde attribute `untagged` not allowed"],
        ),
        (
            "enum X { #[serde(serialize_with = \"f\")] A(u32) }",
            Enum,
            &["X variant A: serde attribute `serialize_with = \"f\"` not allowed"],
        ),
        // field serde keys
        (
            "enum X { A { #[serde(flatten)] m: M } }",
            Enum,
            &["X variant A: serde attribute `flatten` not allowed"],
        ),
        (
            "enum X { A { #[serde(skip_serializing_if = \"f\")] o: O } }",
            Enum,
            &["X variant A: serde attribute `skip_serializing_if = \"f\"` not allowed"],
        ),
        (
            "struct X { #[serde(with = \"m\")] a: u32 }",
            Struct,
            &["X: serde attribute `with = \"m\"` not allowed"],
        ),
        (
            "struct X { #[serde(rename = \"b\")] a: u32 }",
            Struct,
            &["X: serde attribute `rename = \"b\"` not allowed"],
        ),
        (
            "struct X(#[serde(skip)] String);",
            StringNewtype,
            &["X: serde attribute `skip` not allowed"],
        ),
        // other attributes
        (
            "#[cfg_attr(test, serde(skip))] enum X { A }",
            Enum,
            &["X: attribute `cfg_attr` not allowed"],
        ),
        (
            "enum X { #[cfg(test)] A }",
            Enum,
            &["X variant A: attribute `cfg` not allowed"],
        ),
        (
            "struct X { #[zzz_made_in_test] a: u32 }",
            Struct,
            &["X: attribute `zzz_made_in_test` not allowed"],
        ),
        // item kinds
        ("enum X { A }", Struct, &["X: not a Struct item"]),
        ("struct X(u32);", Struct, &["X: not a Struct item"]),
        ("struct X { a: u32 }", Enum, &["X: not a Enum item"]),
        (
            "struct X { a: u32 }",
            StringNewtype,
            &["X: not a StringNewtype item"],
        ),
    ]
};

/// T-SC8 (review r2 F1): the serde attribute allow-list on every dimension (item, variant,
/// field; enum, struct, string newtype), with the allowed shapes passing and a made-up attribute
/// and serde key refused by the default branch.
#[test]
fn attribute_allow_list_is_closed() {
    const D: &str = "#[derive(Serialize, Deserialize)]";
    for (src, kind, want) in ATTR_ROWS {
        let file = syn::parse_file(&format!("{D}\n{src}")).unwrap();
        assert_eq!(item_problems("X", &file.items[0], kind), want, "{src}");
    }
    // the derive must name both traits
    for derive in ["#[derive(Serialize)]", "#[derive(Deserialize)]", ""] {
        let file = syn::parse_file(&format!("{derive}\nenum X {{ A }}")).unwrap();
        assert_eq!(
            item_problems("X", &file.items[0], ItemKind::Enum),
            ["X: derive does not name Serialize and Deserialize"],
            "{derive}"
        );
    }
}

/// T-SC8b: a row whose source is not parsed, or whose name has no single item there, is refused
/// (the default branches of [`source_problems`]).
#[test]
fn rows_without_a_single_parsed_item_are_refused() {
    let row = |path| Row {
        path,
        kind: Kind::Enum(serde_variants::<Target>),
    };
    assert_eq!(
        source_problems(
            &[
                row("elsewhere::X"),
                row("ocui_core::control::NoSuchType"),
                row("X")
            ],
            &sources()
        ),
        [
            "elsewhere::X: no parsed source",
            "ocui_core::control::NoSuchType: 0 items of that name in its source",
            "X: no module path",
        ]
    );
    let twice = [(
        "m".to_owned(),
        "#[derive(Serialize, Deserialize)] enum X { A } #[derive(Serialize, Deserialize)] enum X { A }",
    )];
    assert_eq!(
        source_problems(&[row("m::X")], &twice),
        ["m::X: 2 items of that name in its source"]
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

// ---- canonical form (task 037, review r1 F2 / security F1) ----

/// Every copy of `v` with one string leaf `s` (an object value or an array element, at any
/// depth) replaced by `{s: null}`, then by `{s: {}}`: serde's map forms of a unit variant.
fn map_forms(v: &serde_json::Value) -> Vec<serde_json::Value> {
    use serde_json::{Value, json};
    let mut out = Vec::new();
    match v {
        Value::String(s) => {
            out.push(json!({ s.as_str(): null }));
            out.push(json!({ s.as_str(): {} }));
        }
        Value::Object(map) => {
            for (k, child) in map {
                for f in map_forms(child) {
                    let mut copy = map.clone();
                    copy.insert(k.clone(), f);
                    out.push(Value::Object(copy));
                }
            }
        }
        Value::Array(items) => {
            for (i, child) in items.iter().enumerate() {
                for f in map_forms(child) {
                    let mut copy = items.clone();
                    copy[i] = f;
                    out.push(Value::Array(copy));
                }
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
    out
}

/// Every copy of `v` with one `null` object field left out (an `Option` serde would read as
/// `None`), at any depth.
fn dropped_nulls(v: &serde_json::Value) -> Vec<serde_json::Value> {
    use serde_json::Value;
    let mut out = Vec::new();
    match v {
        Value::Object(map) => {
            for (k, child) in map {
                if child.is_null() {
                    let mut copy = map.clone();
                    copy.remove(k);
                    out.push(Value::Object(copy));
                }
                for f in dropped_nulls(child) {
                    let mut copy = map.clone();
                    copy.insert(k.clone(), f);
                    out.push(Value::Object(copy));
                }
            }
        }
        Value::Array(items) => {
            for (i, child) in items.iter().enumerate() {
                for f in dropped_nulls(child) {
                    let mut copy = items.clone();
                    copy[i] = f;
                    out.push(Value::Array(copy));
                }
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
    out
}

/// T-CF1 (class sweep of review r1 F2): over every request and reply sample (T-SC3 makes them
/// meet every variant of every enum a control message reaches, 036's `Target` included), the
/// canonical JSON decodes to the sample, and every map form of every string leaf and every left-out
/// `null` field is `Malformed`.
#[test]
fn only_the_canonical_form_decodes() {
    let mut refused = 0;
    for r in all_requests() {
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(decode_request(v.to_string().as_bytes()), Ok(r.clone()));
        for bad in map_forms(&v).into_iter().chain(dropped_nulls(&v)) {
            let text = bad.to_string();
            assert_eq!(
                decode_request(text.as_bytes()),
                Err(ControlError::Malformed),
                "{text}"
            );
            refused += 1;
        }
    }
    for r in all_replies() {
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(decode_reply(v.to_string().as_bytes()), Ok(r.clone()));
        for bad in map_forms(&v).into_iter().chain(dropped_nulls(&v)) {
            let text = bad.to_string();
            assert_eq!(
                decode_reply(text.as_bytes()),
                Err(ControlError::Malformed),
                "{text}"
            );
            refused += 1;
        }
    }
    assert!(refused > 100, "{refused}");
}
