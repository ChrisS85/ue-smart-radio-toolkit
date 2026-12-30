// https.rs - does the work of the radio's https helper on this PC: http://127.0.0.1:<port>/https/<server>/<path> is fetched with Windows' own https
use crate::win;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

/// Starts the helper; its port.
pub fn start() -> std::io::Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || serve(stream));
        }
    });
    Ok(port)
}

/// A port that takes every connection and stays silent: the player feeds a sound file through one (lua\viewer\files.lua).
pub fn start_silent() -> std::io::Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut buffer = [0u8; 256];
                while matches!(stream.read(&mut buffer), Ok(n) if n > 0) {}
            });
        }
    });
    Ok(port)
}

/// The address behind a path of the helper; the picture size of /artwork/<width>/<height>/<port>/ is not used.
fn address(path: &str) -> Option<String> {
    let path = match path.strip_prefix("/artwork/") {
        Some(rest) => format!("/{}", rest.splitn(4, '/').nth(3)?),
        None => path.to_string(),
    };
    let (scheme, rest) = path.strip_prefix("/https/").map(|r| ("https", r)).or_else(|| path.strip_prefix("/http/").map(|r| ("http", r)))?;
    (!rest.is_empty() && !rest.contains([' ', '\\'])).then(|| format!("{scheme}://{rest}"))
}

/// What of the player's request goes on to the server.
fn passes_on(name: &str) -> bool {
    ["user-agent", "accept", "icy-metadata", "range", "authorization", "content-type"].contains(&name)
}

/// What of the server's answer goes back to the player.
fn comes_back(name: &str) -> bool {
    ["content-type", "content-length", "content-range", "accept-ranges", "etag", "last-modified", "cache-control"].contains(&name) || name.starts_with("icy-")
}

fn serve(mut stream: TcpStream) -> Option<()> {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let mut lines = BufReader::new(stream.try_clone().ok()?.take(16 * 1024)).lines();
    let first = lines.next()?.ok()?;
    let mut words = first.split(' ');
    let (verb, path) = (words.next()?.to_string(), words.next()?.to_string());
    let head: Vec<String> = lines.map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
    let name = |line: &String| line.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
    let mut short = |status: &str, body: &str| {
        let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        Some(())
    };
    // a page in a browser of this PC gets nothing here
    if head.iter().any(|l| name(l) == "origin" || name(l).starts_with("sec-fetch")) {
        return short("403 Forbidden", "");
    }
    if path == "/health" {
        return short("200 OK", "status: OK\n");
    }
    let Some(url) = address(&path).filter(|_| verb == "GET" || verb == "HEAD") else {
        return short("404 Not Found", "");
    };
    let headers: String = head.iter().filter(|l| passes_on(&name(l))).map(|l| format!("{l}\r\n")).collect();
    let Some(mut answer) = win::ask(&url, &verb, &headers) else {
        return short("502 Bad Gateway", "");
    };
    let back: String = answer.headers.iter().filter(|l| comes_back(&name(l))).map(|l| format!("{l}\r\n")).collect();
    let word = if answer.status < 300 { "OK" } else { "-" };
    write!(stream, "HTTP/1.1 {} {word}\r\n{back}Connection: close\r\n\r\n", answer.status).ok()?;
    let _ = stream.set_write_timeout(None); // a pause holds a station's sound back for as long as it lasts
    let mut buffer = vec![0u8; 16 * 1024];
    while let Some(n) = answer.read(&mut buffer).filter(|_| verb == "GET") {
        stream.write_all(&buffer[..n]).ok()?;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_behind_a_path() {
        assert_eq!(address("/https/a.example/b?c=d/e").as_deref(), Some("https://a.example/b?c=d/e"));
        assert_eq!(address("/http/a.example:8000/b").as_deref(), Some("http://a.example:8000/b"));
        assert_eq!(address("/artwork/143/143/80/https/a.example/p.jpg").as_deref(), Some("https://a.example/p.jpg"));
        assert_eq!(address("/health"), None);
        assert_eq!(address("/https/"), None);
        assert_eq!(address("/artwork/1"), None);
    }

    fn asked(port: u16, request: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(request.as_bytes()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn answers_the_player_and_no_browser() {
        let port = start().unwrap();
        assert!(asked(port, "GET /health HTTP/1.0\r\nHost: x\r\n\r\n").ends_with("status: OK\n"));
        assert!(asked(port, "GET /health HTTP/1.1\r\nOrigin: http://a.example\r\n\r\n").starts_with("HTTP/1.1 403"));
        assert!(asked(port, "GET /etc HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 404"));
        assert!(asked(port, "POST /https/a.example/ HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 404"));
    }

    /// A server of this PC in place of the internet: what goes on to it, what comes back, and a stream without an end.
    #[test]
    fn passes_a_stream_on_as_it_comes() {
        let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let there = server.local_addr().unwrap().port();
        let asked = std::thread::spawn(move || {
            let (mut s, _) = server.accept().unwrap();
            let head: Vec<String> = BufReader::new(s.try_clone().unwrap()).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
            s.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: audio/mpeg\r\nicy-metaint: 16000\r\nSet-Cookie: a=b\r\n\r\nfirst").unwrap();
            std::thread::sleep(Duration::from_millis(400));
            s.write_all(b"second").unwrap();
            head
        });
        let port = start().unwrap();
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET /http/127.0.0.1:{there}/live HTTP/1.0\r\nHost: 127.0.0.1:8765\r\nIcy-MetaData: 1\r\nX-Own: 1\r\n\r\n").unwrap();
        let mut begin = vec![0u8; 4096];
        let mut n = 0;
        while !begin[..n].ends_with(b"first") {
            let more = s.read(&mut begin[n..]).unwrap();
            assert!(more > 0, "{}", String::from_utf8_lossy(&begin[..n]));
            n += more;
        }
        let head = String::from_utf8_lossy(&begin[..n]).to_string();
        assert!(head.starts_with("HTTP/1.1 200") && head.contains("icy-metaint: 16000") && !head.contains("Set-Cookie"), "{head}");
        let mut rest = String::new();
        s.read_to_string(&mut rest).unwrap();
        assert_eq!(rest, "second");
        let request = asked.join().unwrap().join("\n").to_ascii_lowercase();
        assert!(request.starts_with("get /live") && request.contains("icy-metadata: 1") && !request.contains("x-own"), "{request}");
    }
}
