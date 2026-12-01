//! The types the T-SC4/T-SC5/T-SC8 rows make: each has one shape the guard must refuse or pass.
//! `schema_tests::sources` parses this file, so a row naming one of these types gets the same
//! serde attribute check as a control type.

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

/// Review r2 F1 (a), internally tagged: a variant serde's `Deserialize` does not list.
#[derive(Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SkipDe {
    Ok {
        v: u32,
    },
    #[serde(skip_deserializing)]
    Leak {
        cookie: String,
    },
}

/// Review r2 F1 (a), externally tagged.
#[derive(Serialize, Deserialize)]
pub enum Ext {
    Ok,
    #[serde(skip_deserializing)]
    Leak {
        cookie: String,
    },
}

/// Review r2 F1 (b): tagged by `kind`, given a struct row.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Kindy {
    Ok { v: u32 },
    Leak { cookie: String },
}

/// Review r2 F1 (c): a type with a control type's name, in another module.
pub mod other {
    use serde::{Deserialize, Serialize};

    /// Same name as `control::StopKind`.
    #[derive(Serialize, Deserialize)]
    pub enum StopKind {
        Disconnect,
        Leak { cookie: String },
    }
}

/// Review r2 F1 (c): a reply that reaches [`other::StopKind`].
#[derive(Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Rep {
    Stopping { what: other::StopKind },
}

/// Review r2 F1 (c) via `rename`: serde names it `StopKind`.
#[derive(Serialize, Deserialize)]
#[serde(rename = "StopKind")]
pub enum Renamed {
    Disconnect,
    Leak { cookie: String },
}

/// A reply that reaches [`Renamed`].
#[derive(Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum RepRenamed {
    Stopping { what: Renamed },
}

/// Review r2 table, the old Known limit 14 shape: an untagged enum (for a struct row).
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub enum Untagged {
    Ok { v: u32 },
    Leak { cookie: String },
}

/// Review r2 table: an adjacently tagged enum (for a struct row).
#[derive(Serialize, Deserialize)]
#[serde(tag = "t", content = "c")]
pub enum Adjacent {
    Ok { v: u32 },
    Leak { cookie: String },
}
