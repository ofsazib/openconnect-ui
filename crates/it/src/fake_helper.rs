//! Test-only: a scripted, in-process stand-in for the Helper behind an Agent `Link` (task
//! 030.02: no socket). Its `FrameTransport` decodes each sent frame, answers `Hello` with
//! `Hello{2}`, then each later request with the next scripted reply, and records each request's
//! `type`. A `ProvideOtp` (task 018) is refused with `Error{OutOfOrder}` and the link ended: the
//! make it gateway never asks for a one-time code. Out of scripted replies, the link ends.

use std::sync::{Arc, Mutex};

use agent::runtime::link::{LINK_QUEUE, Link};
use ocui_core::ipc::{
    FrameTransport, LinkClosed, LinkEvent, PROTOCOL_VERSION, Reply, Request, decode_request,
    encode, split_frame,
};
use ocui_core::redact::Zeroizing;
use tokio::sync::mpsc;

/// A fake's recorded request kinds (after `Hello`), in order.
pub type Seen = Arc<Mutex<Vec<&'static str>>>;

fn kind(request: &Request) -> &'static str {
    match request {
        Request::Hello { .. } => "Hello",
        Request::Ping {} => "Ping",
        Request::Connect { .. } => "Connect",
        Request::Disconnect {} => "Disconnect",
        Request::Status {} => "Status",
        Request::Subscribe {} => "Subscribe",
        Request::ProbeFingerprint { .. } => "ProbeFingerprint",
        Request::Suspend {} => "Suspend",
        Request::Kick {} => "Kick",
        Request::ProvideOtp { .. } => "ProvideOtp",
        Request::KillSwitchOff {} => "KillSwitchOff",
    }
}

struct Script {
    replies: std::vec::IntoIter<Reply>,
    tx: Option<mpsc::Sender<LinkEvent>>,
    seen: Seen,
}

struct FakeOut(Mutex<Script>);

impl FrameTransport for FakeOut {
    fn send(&self, frame: &[u8]) -> Result<(), LinkClosed> {
        let mut script = self.0.lock().unwrap();
        let Some(tx) = script.tx.clone() else {
            return Err(LinkClosed);
        };
        let request = split_frame(frame).and_then(decode_request).unwrap();
        let reply = if matches!(request, Request::Hello { .. }) {
            Some(Reply::Hello {
                protocol_version: PROTOCOL_VERSION,
            })
        } else if matches!(request, Request::ProvideOtp { .. }) {
            script.seen.lock().unwrap().push(kind(&request));
            let refusal = Reply::Error {
                code: ocui_core::ipc::IpcError::OutOfOrder,
            };
            let _ = tx.try_send(LinkEvent::Frame(Zeroizing::new(encode(&refusal).unwrap())));
            script.tx = None;
            return Ok(());
        } else {
            script.seen.lock().unwrap().push(kind(&request));
            script.replies.next()
        };
        match reply {
            Some(r) => {
                let _ = tx.try_send(LinkEvent::Frame(Zeroizing::new(encode(&r).unwrap())));
            }
            None => script.tx = None,
        }
        Ok(())
    }

    fn cancel(&self) {
        self.0.lock().unwrap().tx = None;
    }
}

/// A fake that sends `replies` in order, one per request after `Hello`: its `Link` and what it
/// saw.
pub fn start(replies: Vec<Reply>) -> (Link, Seen) {
    let (tx, rx) = mpsc::channel(LINK_QUEUE);
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let out = FakeOut(Mutex::new(Script {
        replies: replies.into_iter(),
        tx: Some(tx),
        seen: Arc::clone(&seen),
    }));
    (Link::new(Box::new(out), rx), seen)
}
