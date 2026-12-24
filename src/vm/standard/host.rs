//! Per-execution handles stay on the TVM thread. Workers receive owned
//! arguments and OS handles only, never Tara slots or reference counts.
mod http;
mod sqlite;
use super::*;
use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, Read},
    net::{SocketAddr, TcpListener, TcpStream, UdpSocket},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_BYTES: usize = 1024 * 1024;
const MAX_HANDLES: usize = 128;

type Result<T> = std::result::Result<T, String>;
pub(in crate::vm) type Job = Box<dyn FnOnce() -> Result<Reply> + Send>;

pub(in crate::vm) enum Resource {
    Database(Arc<Mutex<rusqlite::Connection>>),
    Server(Arc<TcpListener>),
    Request(TcpStream),
    Listener(Arc<TcpListener>),
    Stream(Arc<Mutex<BufReader<TcpStream>>>, TcpStream),
    Datagram(Arc<UdpSocket>),
}
pub(in crate::vm) enum Reply {
    Open(Resource),
    Incoming(TcpStream, serde_json::Value),
    Count(i64),
    Text(String),
    Data(serde_json::Value),
    Done,
}

#[derive(Default)]
pub(in crate::vm) struct Host {
    handles: HashMap<i64, Resource>,
    next: i64,
    client: Option<ureq::Agent>,
}

fn socket(address: &str) -> Result<SocketAddr> {
    address
        .parse()
        .map_err(|_| "expected an IP address and port".into())
}

fn listen(address: &str) -> io::Result<Arc<TcpListener>> {
    let listener = TcpListener::bind(socket(address).map_err(io::Error::other)?)?;
    listener.set_nonblocking(true)?;
    Ok(Arc::new(listener))
}

fn accept(listener: &TcpListener) -> io::Result<TcpStream> {
    let start = Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false)?;
                return Ok(stream);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                if start.elapsed() >= TIMEOUT {
                    return Err(io::Error::other("accept timed out"));
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(e) => return Err(e),
        }
    }
}

fn stream(s: TcpStream) -> io::Result<Reply> {
    s.set_read_timeout(Some(TIMEOUT))?;
    s.set_write_timeout(Some(TIMEOUT))?;
    let input = BufReader::new(s.try_clone()?);
    Ok(Reply::Open(Resource::Stream(
        Arc::new(Mutex::new(input)),
        s,
    )))
}

fn read_line(reader: &mut BufReader<TcpStream>) -> io::Result<Reply> {
    let deadline = Instant::now() + TIMEOUT;
    let mut bytes = Vec::new();
    loop {
        let wait = deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(|| io::Error::other("TCP read timed out"))?;
        if reader.buffer().is_empty() {
            reader.get_ref().set_read_timeout(Some(wait))?;
        }
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            break;
        }
        let newline = chunk.iter().position(|&b| b == b'\n');
        let n = newline.map_or(chunk.len(), |i| i + 1);
        if bytes.len() + n > MAX_BYTES {
            reader.consume(n);
            return Err(io::Error::other("TCP line exceeds 1 MiB"));
        }
        bytes.extend_from_slice(&chunk[..n]);
        reader.consume(n);
        if newline.is_some() {
            break;
        }
    }
    let mut line = String::from_utf8(bytes).map_err(io::Error::other)?;
    if line.is_empty() {
        return Err(io::Error::other("end of TCP stream"));
    }
    if line.ends_with('\n') {
        line.pop();
        if line.ends_with('\r') {
            line.pop();
        }
    }
    Ok(Reply::Text(line))
}

fn job(f: impl FnOnce() -> io::Result<Reply> + Send + 'static) -> Result<Job> {
    Ok(Box::new(move || f().map_err(|e| e.to_string())))
}

impl Host {
    pub(in crate::vm) fn finish(
        &mut self,
        result: Result<Reply>,
        kind: Kind,
        limits: &mut Limits,
    ) -> Result<Value> {
        let value = match result {
            Err(e) => return sum::pack(kind, 1, text(limits, &e)?, limits),
            Ok(Reply::Incoming(stream, mut data)) => {
                if self.handles.len() >= MAX_HANDLES {
                    return sum::pack(kind, 1, text(limits, "too many open handles")?, limits);
                }
                self.next += 1;
                data["Id"] = self.next.into();
                self.handles.insert(self.next, Resource::Request(stream));
                json::wrap(data, limits)?
            }
            Ok(Reply::Open(resource)) => {
                if self.handles.len() >= MAX_HANDLES {
                    return sum::pack(kind, 1, text(limits, "too many open handles")?, limits);
                }
                self.next += 1;
                self.handles.insert(self.next, resource);
                Value::Int(self.next)
            }
            Ok(Reply::Count(n)) => Value::Int(n),
            Ok(Reply::Text(s)) => text(limits, &s)?,
            Ok(Reply::Data(data)) => json::wrap(data, limits)?,
            Ok(Reply::Done) => Value::Nil,
        };
        sum::pack(kind, 0, value, limits)
    }

    pub(in crate::vm) fn start(
        &mut self,
        service: Service,
        args: &[Value],
        limits: &mut Limits,
    ) -> Result<Job> {
        use Resource::*;
        use Service::*;
        work(limits, 1000)?;
        for arg in &args[..service.signature().args.len()] {
            if let Value::Str(s) = arg {
                if s.len() > MAX_BYTES {
                    return Err("I/O argument exceeds 1 MiB".into());
                }
                work(limits, s.len())?;
            }
        }
        let s = |i| string(&args[i]).as_ref();
        let id = || integer(&args[0]);
        let handle = || self.handles.get(&id()).ok_or("invalid or closed handle");
        match service {
            DbOpen => {
                let path = s(0).to_owned();
                Ok(Box::new(move || sqlite::open(&path)))
            }
            DbExecute | DbQuery => {
                let Database(conn) = handle()? else {
                    return Err("expected a database".into());
                };
                let conn = conn.clone();
                let sql = s(1).to_owned();
                let params = sqlite::parameters(json::document(&args[2]), limits)?;
                Ok(Box::new(move || {
                    let conn = conn.try_lock().map_err(|_| "database connection is busy")?;
                    sqlite::run(&conn, &sql, params, service == DbQuery)
                }))
            }
            DbClose => {
                let Database(conn) = handle()? else {
                    return Err("expected a database".into());
                };
                if Arc::strong_count(conn) > 1 {
                    return Err("database connection is busy".into());
                }
                let Some(Database(conn)) = self.handles.remove(&id()) else {
                    unreachable!()
                };
                job(move || {
                    drop(conn);
                    Ok(Reply::Done)
                })
            }
            HttpGet | HttpPost => {
                let url = s(0).to_owned();
                let body = if service == HttpPost {
                    Some((output(s(1), limits)?, s(2).to_owned()))
                } else {
                    None
                };
                let client = self
                    .client
                    .get_or_insert_with(|| {
                        ureq::Agent::config_builder()
                            .timeout_global(Some(TIMEOUT))
                            .max_redirects(0)
                            .http_status_as_error(false)
                            .proxy(None)
                            .build()
                            .into()
                    })
                    .clone();
                Ok(Box::new(move || {
                    let mut response = match body {
                        None => client.get(&url).call(),
                        Some((data, kind)) => client
                            .post(&url)
                            .header("Content-Type", kind)
                            .send(data.as_bytes()),
                    }
                    .map_err(|e| e.to_string())?;
                    let status = response.status().as_u16();
                    let bytes = response
                        .body_mut()
                        .with_config()
                        .limit(MAX_BYTES as u64)
                        .read_to_vec()
                        .map_err(|e| e.to_string())?;
                    let body = String::from_utf8(bytes).map_err(|_| "HTTP body must be UTF-8")?;
                    Ok(Reply::Data(
                        serde_json::json!({"Status":status,"Body":body}),
                    ))
                }))
            }
            HttpListen => {
                let addr = s(0).to_owned();
                job(move || Ok(Reply::Open(Server(listen(&addr)?))))
            }
            HttpAccept => {
                let Server(l) = handle()? else {
                    return Err("expected an HTTP server".into());
                };
                let l = l.clone();
                job(move || http::receive(accept(&l)?))
            }
            HttpRespond => {
                let status = u16::try_from(integer(&args[1]))
                    .ok()
                    .filter(|n| (200..=599).contains(n))
                    .ok_or("expected HTTP status 200 to 599")?;
                let body = output(s(2), limits)?;
                let is_json = boolean(&args[3]);
                if !matches!(handle()?, Request(_)) {
                    return Err("expected a pending HTTP request".into());
                }
                let Some(Request(stream)) = self.handles.remove(&id()) else {
                    unreachable!()
                };
                job(move || http::respond(stream, status, body, is_json))
            }
            TcpListen => {
                let addr = s(0).to_owned();
                job(move || Ok(Reply::Open(Listener(listen(&addr)?))))
            }
            TcpConnect => {
                let addr = socket(s(0))?;
                job(move || stream(TcpStream::connect_timeout(&addr, TIMEOUT)?))
            }
            TcpAccept => {
                let Listener(l) = handle()? else {
                    return Err("expected a TCP listener".into());
                };
                let l = l.clone();
                job(move || stream(accept(&l)?))
            }
            TcpAddress | UdpAddress | HttpAddress => {
                let addr = match (service, handle()?) {
                    (HttpAddress, Server(l)) | (TcpAddress, Listener(l)) => l.local_addr(),
                    (TcpAddress, Stream(_, s)) => s.local_addr(),
                    (UdpAddress, Datagram(d)) => d.local_addr(),
                    _ => return Err("wrong socket type".into()),
                }
                .map_err(|e| e.to_string())?;
                job(move || Ok(Reply::Text(addr.to_string())))
            }
            TcpRead => {
                let Stream(input, _) = handle()? else {
                    return Err("expected a TCP stream".into());
                };
                let input = input.clone();
                job(move || {
                    let mut reader = input
                        .try_lock()
                        .map_err(|_| io::Error::other("concurrent TCP read"))?;
                    read_line(&mut reader)
                })
            }
            TcpWrite => {
                let Stream(_, stream) = handle()? else {
                    return Err("expected a TCP stream".into());
                };
                let mut stream = stream.try_clone().map_err(|e| e.to_string())?;
                let data = output(s(1), limits)?;
                job(move || {
                    stream.write_all(data.as_bytes())?;
                    Ok(Reply::Done)
                })
            }
            UdpBind => {
                let addr = socket(s(0))?;
                job(move || {
                    let d = UdpSocket::bind(addr)?;
                    d.set_read_timeout(Some(TIMEOUT))?;
                    d.set_write_timeout(Some(TIMEOUT))?;
                    Ok(Reply::Open(Datagram(Arc::new(d))))
                })
            }
            UdpSend | UdpReceive | UdpFrom => {
                let Datagram(d) = handle()? else {
                    return Err("expected a UDP socket".into());
                };
                let d = d.clone();
                if service == UdpSend {
                    let addr = socket(s(1))?;
                    let msg = output(s(2), limits)?;
                    job(move || {
                        d.send_to(msg.as_bytes(), addr)?;
                        Ok(Reply::Done)
                    })
                } else {
                    job(move || {
                        let mut buf = vec![0u8; 65536];
                        let (n, from) = d.recv_from(&mut buf)?;
                        buf.truncate(n);
                        let msg = String::from_utf8(buf).map_err(io::Error::other)?;
                        Ok(if service == UdpFrom {
                            Reply::Data(serde_json::json!({"Address":from.to_string(),"Body":msg}))
                        } else {
                            Reply::Text(msg)
                        })
                    })
                }
            }
            TcpClose | UdpClose | HttpClose => {
                match (service, handle()?) {
                    (HttpClose, Server(_) | Request(_))
                    | (TcpClose, Listener(_) | Stream(..))
                    | (UdpClose, Datagram(_)) => {}
                    _ => return Err("wrong socket type".into()),
                }
                self.handles.remove(&id());
                job(|| Ok(Reply::Done))
            }
            _ => unreachable!("verified host service"),
        }
    }
}

fn output(data: &str, limits: &mut Limits) -> Result<String> {
    limits.output_bytes = limits
        .output_bytes
        .checked_sub(data.len())
        .ok_or("output limit exceeded")?;
    Ok(data.into())
}
