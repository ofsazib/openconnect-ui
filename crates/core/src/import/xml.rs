//! The `AnyConnect` profile reader.
//!
//! The input is refused as a whole when it is over [`MAX_XML_BYTES`], not UTF-8, or when
//! quick-xml reports one of these (an exhaustive `match` on its `Event`, no wildcard arm):
//! `DocType` → [`ImportError::Dtd`]; a `GeneralRef` other than `lt gt amp apos quot` or a
//! character reference to a char other than NUL → [`ImportError::Entity`]; `PI` →
//! [`ImportError::ExternalReference`]; a depth over [`MAX_XML_DEPTH`] →
//! [`ImportError::TooDeep`]; more than [`MAX_HOST_ENTRIES`] `HostEntry` elements →
//! [`ImportError::TooManyEntries`]; a root other than `AnyConnectProfile` →
//! [`ImportError::NotAnyConnectProfile`]; anything quick-xml refuses → [`ImportError::Malformed`].
//!
//! Elements are matched by local name (namespaces ignored); attributes are never read. Mapped
//! (closed list): `AnyConnectProfile/ServerList/HostEntry` and its `HostName` (→ name),
//! `HostAddress` (→ server; `HostName` when absent) and `UserGroup` (→ the server's URL path,
//! [`with_user_group`]). Every other element is listed by name and its content is not read.

use std::collections::HashSet;

use quick_xml::Reader;
use quick_xml::events::{BytesRef, Event};

use super::usergroup::{UserGroup, with_user_group};
use super::{
    ImportError, ImportReport, Item, MAX_HOST_ENTRIES, MAX_XML_BYTES, MAX_XML_DEPTH, Shown, Why,
    check_candidate,
};
use crate::profile::{ProfileInput, Protocol};

const ROOT: &[u8] = b"AnyConnectProfile";
const SERVER_LIST: &[u8] = b"ServerList";
const HOST_ENTRY: &[u8] = b"HostEntry";

/// A mapped child of `HostEntry` (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leaf {
    Name,
    Address,
    Group,
}

impl Leaf {
    fn of(local: &[u8]) -> Option<Self> {
        match local {
            b"HostName" => Some(Self::Name),
            b"HostAddress" => Some(Self::Address),
            b"UserGroup" => Some(Self::Group),
            _ => None,
        }
    }

    const fn element(self) -> &'static str {
        match self {
            Self::Name => "HostName",
            Self::Address => "HostAddress",
            Self::Group => "UserGroup",
        }
    }
}

/// What an open element is (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Frame {
    Root,
    ServerList,
    Entry,
    Leaf(Leaf),
    /// An element the import does not map; its content is not read.
    Other,
}

#[derive(Default)]
struct Entry {
    name: Option<String>,
    address: Option<String>,
    group: Option<String>,
    /// The entry's unmapped child names, in input order, each once (`unmapped_seen`).
    unmapped: Vec<Shown>,
    unmapped_seen: HashSet<Shown>,
    problems: Vec<(&'static str, Why)>,
    text: String,
}

impl Entry {
    fn slot(&mut self, leaf: Leaf) -> &mut Option<String> {
        match leaf {
            Leaf::Name => &mut self.name,
            Leaf::Address => &mut self.address,
            Leaf::Group => &mut self.group,
        }
    }
}

struct Parser {
    stack: Vec<Frame>,
    root_seen: bool,
    entries: usize,
    entry: Entry,
    /// The unmapped element names under the root and under `ServerList`, each listed once.
    unmapped_elements: HashSet<String>,
    report: ImportReport,
    started: bool,
}

/// The five predefined entities.
fn predefined(name: &[u8]) -> Option<char> {
    match name {
        b"lt" => Some('<'),
        b"gt" => Some('>'),
        b"amp" => Some('&'),
        b"apos" => Some('\''),
        b"quot" => Some('"'),
        _ => None,
    }
}

fn resolve(r: &BytesRef<'_>) -> Result<char, ImportError> {
    if r.is_char_ref() {
        return match r.resolve_char_ref() {
            Ok(Some(c)) if c != '\0' => Ok(c),
            _ => Err(ImportError::Entity),
        };
    }
    predefined(r).ok_or(ImportError::Entity)
}

fn local_str(local: &[u8]) -> String {
    String::from_utf8_lossy(local).into_owned()
}

impl Parser {
    /// Lists an unmapped element under the root or `ServerList`, once per name.
    fn unmapped_element(&mut self, local: &[u8]) {
        let name = local_str(local);
        if !self.unmapped_elements.contains(&name) {
            self.report
                .skip(Item::Element(Shown::new(&name)), Why::UnsupportedElement);
            self.unmapped_elements.insert(name);
        }
    }

    fn open(&mut self, local: &[u8]) -> Result<(), ImportError> {
        if self.stack.len() + 1 > MAX_XML_DEPTH {
            return Err(ImportError::TooDeep);
        }
        let frame = match self.stack.last().copied() {
            None => {
                if self.root_seen {
                    return Err(ImportError::Malformed);
                }
                if local != ROOT {
                    return Err(ImportError::NotAnyConnectProfile);
                }
                self.root_seen = true;
                Frame::Root
            }
            Some(Frame::Root) if local == SERVER_LIST => Frame::ServerList,
            Some(Frame::ServerList) if local == HOST_ENTRY => {
                self.entries += 1;
                if self.entries > MAX_HOST_ENTRIES {
                    return Err(ImportError::TooManyEntries);
                }
                self.entry = Entry::default();
                Frame::Entry
            }
            Some(Frame::Root | Frame::ServerList) => {
                self.unmapped_element(local);
                Frame::Other
            }
            Some(Frame::Entry) => {
                if let Some(leaf) = Leaf::of(local) {
                    if self.entry.slot(leaf).is_some() {
                        self.entry
                            .problems
                            .push((leaf.element(), Why::RepeatedElement));
                    }
                    self.entry.text.clear();
                    Frame::Leaf(leaf)
                } else {
                    let shown = Shown::new(&local_str(local));
                    if self.entry.unmapped_seen.insert(shown.clone()) {
                        self.entry.unmapped.push(shown);
                    }
                    Frame::Other
                }
            }
            Some(Frame::Leaf(leaf)) => {
                self.entry
                    .problems
                    .push((leaf.element(), Why::NestedElement));
                Frame::Other
            }
            Some(Frame::Other) => Frame::Other,
        };
        self.stack.push(frame);
        Ok(())
    }

    fn close(&mut self) -> Result<(), ImportError> {
        match self.stack.pop() {
            Some(Frame::Leaf(leaf)) => {
                let value = self.entry.text.trim().to_owned();
                let slot = self.entry.slot(leaf);
                if slot.is_none() {
                    *slot = Some(value);
                }
                Ok(())
            }
            Some(Frame::Entry) => {
                self.finish_entry();
                Ok(())
            }
            Some(Frame::Root | Frame::ServerList | Frame::Other) => Ok(()),
            None => Err(ImportError::Malformed),
        }
    }

    fn text(&mut self, s: &str) -> Result<(), ImportError> {
        match self.stack.last() {
            Some(Frame::Leaf(_)) => self.entry.text.push_str(s),
            None if !s.trim().is_empty() => return Err(ImportError::Malformed),
            _ => {}
        }
        Ok(())
    }

    fn finish_entry(&mut self) {
        let entry = std::mem::take(&mut self.entry);
        let name = entry.name.clone().unwrap_or_default();
        let address = entry.address.clone().filter(|a| !a.is_empty());
        let label = Shown::new(if name.is_empty() {
            address.as_deref().unwrap_or("host entry")
        } else {
            &name
        });
        for element in &entry.unmapped {
            self.report.skip(
                Item::EntryElement {
                    entry: label.clone(),
                    element: element.clone(),
                },
                Why::UnsupportedElement,
            );
        }
        if !entry.problems.is_empty() {
            for (element, why) in entry.problems {
                self.report.skip(
                    Item::EntryElement {
                        entry: label.clone(),
                        element: Shown::new(element),
                    },
                    why,
                );
            }
            return;
        }
        let mut server = address.unwrap_or_else(|| name.clone());
        if let Some(group) = entry.group {
            let row = |why| {
                (
                    Item::EntryElement {
                        entry: label.clone(),
                        element: Shown::new(Leaf::Group.element()),
                    },
                    why,
                )
            };
            match with_user_group(&server, &group) {
                UserGroup::Applied(s) => server = s,
                UserGroup::ServerHasPath => {
                    let (i, w) = row(Why::ServerHasPath);
                    self.report.skip(i, w);
                }
                UserGroup::Empty => {
                    let (i, w) = row(Why::MissingValue);
                    self.report.skip(i, w);
                }
                UserGroup::ServerRefused => {}
                UserGroup::Invalid(e) => {
                    self.report.skip(Item::Entry(label), Why::Invalid(e));
                    return;
                }
            }
        }
        let input = ProfileInput {
            name,
            server_url: server,
            protocol: Some(Protocol::Anyconnect.as_str().to_owned()),
            ..ProfileInput::default()
        };
        match check_candidate(&input) {
            Ok(()) => self.report.push_candidate(input, label),
            Err(e) => self.report.skip(Item::Entry(label), Why::Invalid(e)),
        }
    }

    fn event(&mut self, event: Event<'_>) -> Result<bool, ImportError> {
        let first = !self.started;
        self.started = true;
        match event {
            Event::Decl(_) => {
                if !first {
                    return Err(ImportError::Malformed);
                }
            }
            Event::Start(e) => self.open(e.local_name().as_ref())?,
            Event::Empty(e) => {
                self.open(e.local_name().as_ref())?;
                self.close()?;
            }
            Event::End(_) => self.close()?,
            Event::Text(t) => {
                let s = t.xml10_content().map_err(|_| ImportError::Malformed)?;
                self.text(&s)?;
            }
            Event::CData(c) => {
                let s = c.decode().map_err(|_| ImportError::Malformed)?;
                if self.stack.is_empty() {
                    return Err(ImportError::Malformed);
                }
                self.text(&s)?;
            }
            Event::GeneralRef(r) => {
                let c = resolve(&r)?;
                self.text(c.encode_utf8(&mut [0; 4]))?;
                if self.stack.is_empty() {
                    return Err(ImportError::Malformed);
                }
            }
            Event::Comment(_) => {}
            Event::PI(_) => return Err(ImportError::ExternalReference),
            Event::DocType(_) => return Err(ImportError::Dtd),
            Event::Eof => {
                if !self.root_seen || !self.stack.is_empty() {
                    return Err(ImportError::Malformed);
                }
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// The report of one file, before its `Not imported` rows are capped.
pub(crate) fn parse_report(bytes: &[u8]) -> Result<ImportReport, ImportError> {
    if bytes.len() > MAX_XML_BYTES {
        return Err(ImportError::TooLarge);
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = std::str::from_utf8(bytes).map_err(|_| ImportError::NotUtf8)?;
    let mut reader = Reader::from_str(text);
    let mut parser = Parser {
        stack: Vec::new(),
        root_seen: false,
        entries: 0,
        entry: Entry::default(),
        unmapped_elements: HashSet::new(),
        report: ImportReport::default(),
        started: false,
    };
    loop {
        let event = reader.read_event().map_err(|_| ImportError::Malformed)?;
        if !parser.event(event)? {
            return Ok(parser.report);
        }
    }
}

/// Reads an `AnyConnect` profile (see the module docs).
///
/// # Errors
///
/// The [`ImportError`] that refuses the whole file.
pub fn parse_anyconnect(bytes: &[u8]) -> Result<ImportReport, ImportError> {
    parse_report(bytes).map(ImportReport::finish)
}
