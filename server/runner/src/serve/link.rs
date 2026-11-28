//! The link between the runner and the forwarder in the serving sandbox (`sandbox/loamz_serve.py`).
//!
//! The sandbox has no network, and its loopback cannot be reached from here. So the runner listens on a private Unix socket in a folder
//! it mounts into the sandbox, and the forwarder connects out to it (the same direction as the doors of a write lease). Each
//! connection carries one request at a time. A request is always a ping or a call: the forwarder takes no address from us.
//!
//! Frames, numbers big-endian:
//!   request  = op u8 (0 ping, 1 call) | time limit in ms u32 | body length u32 | body
//!   response = kind u8 (0 answered, 1 timed out, 2 failed) | status u16 | body length u32 | body
//!
//! Bodies are never logged and never kept past the call.

use std::{
    collections::VecDeque,
    io,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
    sync::Notify,
    task::JoinHandle,
};

/// The most a body may weigh in either direction, as the server caps it.
pub const MAX_BODY: usize = 4 << 20;
/// How many connections the forwarder keeps open: also how many calls can be in flight.
pub const CONNECTIONS: usize = 8;
/// How long a call may wait for the scorer, and the little extra the runner allows for the frames to travel.
pub const CALL_LIMIT: Duration = Duration::from_secs(55);
const SLACK: Duration = Duration::from_secs(5);
/// How long to wait for a free connection before saying the model is busy.
const BUSY: Duration = Duration::from_secs(5);

const PING: u8 = 0;
const CALL: u8 = 1;

/// What came back from the scorer for one request.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    /// The scorer answered with this status and body.
    Done { status: u16, body: Vec<u8> },
    /// The scorer did not answer in the time given.
    TimedOut,
    /// The scorer could not be reached, or its answer could not be carried.
    Failed,
}

fn request_frame(op: u8, limit: Duration, body: &[u8]) -> io::Result<Vec<u8>> {
    let too_big = || io::Error::new(io::ErrorKind::InvalidInput, "the body is too large");
    let length = u32::try_from(body.len()).map_err(|_| too_big())?;
    if body.len() > MAX_BODY {
        return Err(too_big());
    }
    let millis = u32::try_from(limit.as_millis()).unwrap_or(u32::MAX);
    let mut frame = Vec::with_capacity(9 + body.len());
    frame.push(op);
    frame.extend_from_slice(&millis.to_be_bytes());
    frame.extend_from_slice(&length.to_be_bytes());
    frame.extend_from_slice(body);
    Ok(frame)
}

async fn read_answer(stream: &mut (impl AsyncReadExt + Unpin)) -> io::Result<Answer> {
    let mut head = [0_u8; 7];
    stream.read_exact(&mut head).await?;
    let (kind, status) = (head[0], u16::from_be_bytes([head[1], head[2]]));
    let length = u32::from_be_bytes([head[3], head[4], head[5], head[6]]) as usize;
    if length > MAX_BODY {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the answer is too large",
        ));
    }
    let mut body = vec![0_u8; length];
    stream.read_exact(&mut body).await?;
    match kind {
        0 => Ok(Answer::Done { status, body }),
        1 => Ok(Answer::TimedOut),
        2 => Ok(Answer::Failed),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "an answer of an unknown kind",
        )),
    }
}

/// One request and its answer on one connection.
async fn exchange(
    stream: &mut (impl AsyncReadExt + AsyncWriteExt + Unpin),
    op: u8,
    limit: Duration,
    body: &[u8],
) -> io::Result<Answer> {
    stream.write_all(&request_frame(op, limit, body)?).await?;
    stream.flush().await?;
    read_answer(stream).await
}

/// An open connection from the forwarder. When it is dropped it stops counting.
struct Conn {
    stream: UnixStream,
    live: Arc<AtomicUsize>,
}

impl Drop for Conn {
    fn drop(&mut self) {
        self.live.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The socket the forwarder connects to, and the connections it has made.
pub struct Link {
    idle: Arc<Mutex<VecDeque<Conn>>>,
    arrived: Arc<Notify>,
    live: Arc<AtomicUsize>,
    accepting: JoinHandle<()>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.accepting.abort();
    }
}

impl Link {
    /// Listens on `socket`. The caller makes the folder private and hands the socket to the sandbox's user.
    ///
    /// # Errors
    /// The socket could not be made.
    pub fn listen(socket: &Path) -> io::Result<Self> {
        let listener = UnixListener::bind(socket)?;
        let idle: Arc<Mutex<VecDeque<Conn>>> = Arc::default();
        let arrived = Arc::new(Notify::new());
        let live = Arc::new(AtomicUsize::new(0));
        let accepting = tokio::spawn({
            let (idle, arrived, live) =
                (Arc::clone(&idle), Arc::clone(&arrived), Arc::clone(&live));
            async move {
                while let Ok((stream, _)) = listener.accept().await {
                    // More than the forwarder is meant to open: not ours to serve.
                    if live.fetch_add(1, Ordering::SeqCst) >= CONNECTIONS {
                        live.fetch_sub(1, Ordering::SeqCst);
                        continue;
                    }
                    let conn = Conn {
                        stream,
                        live: Arc::clone(&live),
                    };
                    if let Ok(mut idle) = idle.lock() {
                        idle.push_back(conn);
                    }
                    arrived.notify_one();
                }
            }
        });
        Ok(Self {
            idle,
            arrived,
            live,
            accepting,
        })
    }

    /// How many connections the forwarder has open.
    #[must_use]
    pub fn connected(&self) -> usize {
        self.live.load(Ordering::SeqCst)
    }

    fn pop(&self) -> Option<Conn> {
        self.idle.lock().ok()?.pop_front()
    }

    async fn take(&self) -> Option<Conn> {
        let wait = async {
            loop {
                let notified = self.arrived.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                if let Some(conn) = self.pop() {
                    return conn;
                }
                notified.await;
            }
        };
        tokio::time::timeout(BUSY, wait).await.ok()
    }

    fn give_back(&self, conn: Conn) {
        if let Ok(mut idle) = self.idle.lock() {
            idle.push_back(conn);
        }
        self.arrived.notify_one();
    }

    async fn send(&self, op: u8, limit: Duration, body: &[u8]) -> Answer {
        let Some(mut conn) = self.take().await else {
            return Answer::Failed;
        };
        match tokio::time::timeout(limit + SLACK, exchange(&mut conn.stream, op, limit, body)).await
        {
            Ok(Ok(answer)) => {
                self.give_back(conn);
                answer
            }
            // A connection that failed or was cut short is not used again; the forwarder makes a new one.
            Ok(Err(_)) => Answer::Failed,
            Err(_) => Answer::TimedOut,
        }
    }

    /// Whether the scorer answers `GET /ping`.
    pub async fn ping(&self) -> bool {
        matches!(
            self.send(PING, Duration::from_secs(3), &[]).await,
            Answer::Done { status: 200, .. }
        )
    }

    /// One scoring call: `body` is the JSON the caller sent.
    pub async fn call(&self, body: &[u8]) -> Answer {
        self.send(CALL, CALL_LIMIT, body).await
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn answer_frame(kind: u8, status: u16, body: &[u8]) -> Vec<u8> {
        let mut frame = vec![kind];
        frame.extend_from_slice(&status.to_be_bytes());
        frame.extend_from_slice(&u32::try_from(body.len()).unwrap().to_be_bytes());
        frame.extend_from_slice(body);
        frame
    }

    #[test]
    fn a_request_is_framed_with_its_op_limit_and_length() {
        let frame = request_frame(CALL, Duration::from_millis(1500), b"{}").unwrap();
        assert_eq!(frame, [1, 0, 0, 5, 220, 0, 0, 0, 2, b'{', b'}']);
        let ping = request_frame(PING, Duration::from_secs(3), &[]).unwrap();
        assert_eq!(ping, [0, 0, 0, 11, 184, 0, 0, 0, 0]);
        assert!(request_frame(CALL, Duration::from_secs(1), &vec![0; MAX_BODY + 1]).is_err());
        assert!(request_frame(CALL, Duration::from_secs(1), &vec![0; MAX_BODY]).is_ok());
    }

    #[tokio::test]
    async fn answers_are_read_by_kind() {
        let read = |bytes: Vec<u8>| async move { read_answer(&mut &bytes[..]).await };
        assert_eq!(
            read(answer_frame(0, 200, b"[1]")).await.unwrap(),
            Answer::Done {
                status: 200,
                body: b"[1]".to_vec()
            }
        );
        assert_eq!(
            read(answer_frame(1, 0, b"")).await.unwrap(),
            Answer::TimedOut
        );
        assert_eq!(read(answer_frame(2, 0, b"")).await.unwrap(), Answer::Failed);
        assert!(read(answer_frame(9, 0, b"")).await.is_err());
        // A length past the cap is refused before anything is allocated for it.
        let mut huge = vec![0, 0, 200];
        huge.extend_from_slice(&u32::try_from(MAX_BODY + 1).unwrap().to_be_bytes());
        assert!(read(huge).await.is_err());
        // A cut-off frame is an error, not a short answer.
        let mut cut = answer_frame(0, 200, b"[1,2,3]");
        cut.truncate(cut.len() - 2);
        assert!(read(cut).await.is_err());
    }

    #[tokio::test]
    async fn a_call_goes_over_a_connection_and_the_connection_is_reused() {
        let dir = std::env::temp_dir().join(format!("loamz-link-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("relay.sock");
        let link = Link::listen(&socket).unwrap();
        // The peer plays the forwarder's side of the framing: it answers each request with its own length.
        let peer = tokio::spawn(async move {
            let mut stream = UnixStream::connect(&socket).await.unwrap();
            loop {
                let mut head = [0_u8; 9];
                stream.read_exact(&mut head).await.unwrap();
                let length = u32::from_be_bytes([head[5], head[6], head[7], head[8]]) as usize;
                let mut body = vec![0_u8; length];
                stream.read_exact(&mut body).await.unwrap();
                let reply = if head[0] == PING {
                    answer_frame(0, 200, b"")
                } else {
                    answer_frame(0, 200, length.to_string().as_bytes())
                };
                stream.write_all(&reply).await.unwrap();
            }
        });
        assert!(link.ping().await);
        assert_eq!(
            link.call(b"{\"a\":1}").await,
            Answer::Done {
                status: 200,
                body: b"7".to_vec()
            }
        );
        assert_eq!(
            link.call(b"{}").await,
            Answer::Done {
                status: 200,
                body: b"2".to_vec()
            }
        );
        assert_eq!(link.connected(), 1);
        peer.abort();
        drop(link);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
