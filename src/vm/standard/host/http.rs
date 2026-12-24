//! One bounded HTTP request per connection. Reject unsupported framing
//! before reading a body. No pipelining, upgrades or transfer encodings.
use super::*;

pub(super) fn receive(mut stream: TcpStream) -> io::Result<Reply> {
    let deadline = Instant::now() + TIMEOUT;
    let mut bytes = Vec::with_capacity(2048);
    let mut chunk = [0; 2048];
    let mut end = None;
    let mut total = 0;
    let mut method = String::new();
    let mut path = String::new();
    loop {
        let wait = deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(|| io::Error::other("HTTP read timed out"))?;
        stream.set_read_timeout(Some(wait))?;
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            return Err(io::Error::other("incomplete HTTP request"));
        }
        let scan = bytes.len().saturating_sub(3);
        bytes.extend_from_slice(&chunk[..n]);
        if end.is_none() {
            if bytes[scan..].windows(4).any(|w| w == b"\r\n\r\n") {
                let mut headers = [httparse::EMPTY_HEADER; 64];
                let mut request = httparse::Request::new(&mut headers);
                let httparse::Status::Complete(offset) =
                    request.parse(&bytes).map_err(io::Error::other)?
                else {
                    return Err(io::Error::other("incomplete HTTP headers"));
                };
                if offset > 16384 {
                    return Err(io::Error::other("HTTP headers exceed 16 KiB"));
                }
                method = request.method.unwrap().to_owned();
                let target = request.path.unwrap();
                if !target.starts_with('/') {
                    return Err(io::Error::other("expected an HTTP path"));
                }
                path = target.split('?').next().unwrap().into();
                let mut length = None;
                for h in request.headers {
                    if h.name.eq_ignore_ascii_case("Transfer-Encoding")
                        || h.name.eq_ignore_ascii_case("Expect")
                    {
                        return Err(io::Error::other("unsupported HTTP framing"));
                    }
                    if h.name.eq_ignore_ascii_case("Content-Length") {
                        if length.is_some() || !h.value.iter().all(u8::is_ascii_digit) {
                            return Err(io::Error::other("invalid Content-Length"));
                        }
                        let n = std::str::from_utf8(h.value)
                            .map_err(io::Error::other)?
                            .parse::<usize>()
                            .map_err(io::Error::other)?;
                        if n > MAX_BYTES {
                            return Err(io::Error::other("HTTP body exceeds 1 MiB"));
                        }
                        length = Some(n);
                    }
                }
                end = Some(offset);
                total = offset + length.unwrap_or_default();
            } else if bytes.len() >= 16384 {
                return Err(io::Error::other("HTTP headers exceed 16 KiB"));
            }
        }
        if let Some(start) = end {
            if bytes.len() >= total {
                let body = std::str::from_utf8(&bytes[start..total]).map_err(io::Error::other)?;
                return Ok(Reply::Incoming(
                    stream,
                    serde_json::json!({"Method":method,"Path":path,"Body":body}),
                ));
            }
        }
    }
}

pub(super) fn respond(
    mut stream: TcpStream,
    status: u16,
    body: String,
    is_json: bool,
) -> io::Result<Reply> {
    stream.set_write_timeout(Some(TIMEOUT))?;
    let kind = if is_json {
        "application/json"
    } else {
        "text/plain; charset=utf-8"
    };
    let reason = ureq::http::StatusCode::from_u16(status)
        .unwrap()
        .canonical_reason()
        .unwrap_or("");
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {kind}\r\nConnection: close\r\n"
    )?;
    if matches!(status, 204 | 304) {
        stream.write_all(b"\r\n")?;
    } else {
        write!(stream, "Content-Length: {}\r\n\r\n", body.len())?;
        stream.write_all(body.as_bytes())?;
    }
    Ok(Reply::Done)
}

#[test]
fn reject_ambiguous_and_oversized_requests() {
    for headers in [
        "Content-Length: 1\r\nContent-Length: 2",
        "Transfer-Encoding: chunked",
        "Content-Length: 1048577",
        "Content-Length: -1",
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, _) = listener.accept().unwrap();
        write!(
            client,
            "POST / HTTP/1.1\r\nHost: localhost\r\n{headers}\r\n\r\n"
        )
        .unwrap();
        assert!(receive(stream).is_err());
    }
}
