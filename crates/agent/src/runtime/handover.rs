//! A second launch's hand-over to the running Agent (task 037): one control-socket exchange,
//! `Hello` then `Activate { what }`, within a budget.
//!
//! [`exchange`] classifies the outcome by this closed table (first match), each failure a
//! [`NoAnswer`]:
//!
//! | # | step | failure |
//! | --- | --- | --- |
//! | 1 | `lstat` of the path fails (missing, unreadable) or finds no socket | `Absent` |
//! | 2 | `connect` → `ConnectionRefused` or `NotFound` | `Refused` |
//! | 3 | `connect` → another error | `Io` |
//! | 4 | the credential read fails with `ENOTCONN` (the peer already closed; task 037.01) | `Closed` |
//! | 5 | the peer's uid is not `uid`, or can't be read for a reason other than `ENOTCONN` | `Peer` |
//! | 6 | a write fails | `Closed` |
//! | 7 | end of file before a whole reply | `Closed` |
//! | 8 | a zero or oversize length, a body [`decode_reply`] refuses, a first reply other than `Hello { version: 1 }`, a second other than `Activated {}` | `BadReply` |
//! | 9 | the budget passes ([`HandoverClient::activate`]) | `Timeout` |
//!
//! Rows 4–5 are [`check_peer`]; they return before any write.
//!
//! The only request this module builds after `Hello` is `Activate`: [`exchange`] takes an
//! [`ActivateTarget`], not a request.

use std::io;
use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use ocui_core::control::{
    ActivateTarget, CONTROL_PROTOCOL_VERSION, ControlReply, ControlRequest, decode_reply,
};
use ocui_core::instance::NoAnswer;
use ocui_core::ipc::{FrameLen, HEADER_LEN, encode};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

/// One exchange with the Agent at `path`, whose socket must belong to `uid` (module table,
/// rows 1–8).
///
/// # Errors
/// The [`NoAnswer`] of the first failing row.
pub async fn exchange(path: &Path, uid: u32, what: ActivateTarget) -> Result<(), NoAnswer> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_socket() => {}
        _ => return Err(NoAnswer::Absent),
    }
    let mut stream = match UnixStream::connect(path).await {
        Ok(s) => s,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
            ) =>
        {
            return Err(NoAnswer::Refused);
        }
        Err(_) => return Err(NoAnswer::Io),
    };
    check_peer(stream.peer_cred().map(|c| c.uid()), uid)?;
    send(
        &mut stream,
        &ControlRequest::Hello {
            version: CONTROL_PROTOCOL_VERSION,
        },
    )
    .await?;
    match read_reply(&mut stream).await? {
        ControlReply::Hello { version } if version == CONTROL_PROTOCOL_VERSION => {}
        _ => return Err(NoAnswer::BadReply),
    }
    send(&mut stream, &ControlRequest::Activate { what }).await?;
    match read_reply(&mut stream).await? {
        ControlReply::Activated {} => Ok(()),
        _ => Err(NoAnswer::BadReply),
    }
}

/// The peer check of one exchange (module table, rows 4–5): `cred` is the result of reading the
/// connected peer's uid; only that uid equal to `uid` goes on.
///
/// # Errors
/// The row's [`NoAnswer`].
pub fn check_peer(cred: io::Result<u32>, uid: u32) -> Result<(), NoAnswer> {
    match cred {
        Ok(peer) if peer == uid => Ok(()),
        Err(e)
            if e.raw_os_error() == Some(libc::ENOTCONN)
                || e.kind() == io::ErrorKind::NotConnected =>
        {
            Err(NoAnswer::Closed)
        }
        // Another uid, or any other read error.
        Ok(_) | Err(_) => Err(NoAnswer::Peer),
    }
}

async fn send(stream: &mut UnixStream, request: &ControlRequest) -> Result<(), NoAnswer> {
    let frame = encode(request).map_err(|_| NoAnswer::BadReply)?;
    stream.write_all(&frame).await.map_err(|_| NoAnswer::Closed)
}

async fn read_reply(stream: &mut UnixStream) -> Result<ControlReply, NoAnswer> {
    let mut header = [0u8; HEADER_LEN];
    stream
        .read_exact(&mut header)
        .await
        .map_err(|_| NoAnswer::Closed)?;
    let len = FrameLen::from_header(header).map_err(|_| NoAnswer::BadReply)?;
    let mut body = len.buffer();
    stream
        .read_exact(&mut body)
        .await
        .map_err(|_| NoAnswer::Closed)?;
    decode_reply(&body).map_err(|_| NoAnswer::BadReply)
}

/// The hand-over client of one launch: the socket path, the uid it must belong to, and a
/// one-worker tokio runtime the exchanges run on (the caller's thread only waits).
pub struct HandoverClient {
    runtime: tokio::runtime::Runtime,
    path: PathBuf,
    uid: u32,
}

impl HandoverClient {
    /// A client of the socket at `path` that must belong to `uid`.
    ///
    /// # Errors
    /// When the runtime can't start.
    pub fn new(path: PathBuf, uid: u32) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .context("cannot start the hand-over runtime")?;
        Ok(Self { runtime, path, uid })
    }

    /// One [`exchange`] as a task on the runtime's worker, within `budget` (row 9: `Timeout`).
    ///
    /// # Errors
    /// The exchange's [`NoAnswer`], or `Timeout`; `Io` when the task fails.
    pub fn activate(&self, what: ActivateTarget, budget: Duration) -> Result<(), NoAnswer> {
        let path = self.path.clone();
        let uid = self.uid;
        let task = self.runtime.spawn(async move {
            tokio::time::timeout(budget, exchange(&path, uid, what))
                .await
                .unwrap_or(Err(NoAnswer::Timeout))
        });
        self.runtime.block_on(task).unwrap_or(Err(NoAnswer::Io))
    }

    /// The thread the exchanges run on (tests: it is not the caller's).
    #[must_use]
    pub fn worker_thread(&self) -> std::thread::ThreadId {
        self.runtime
            .block_on(self.runtime.spawn(async { std::thread::current().id() }))
            .unwrap_or_else(|_| std::thread::current().id())
    }
}
