use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::{mpsc, Arc},
};

const MAX_REQUEST_LINE_BYTES: usize = 8 * 1024;
const MAX_HEADER_LINE_BYTES: usize = 8 * 1024;
const MAX_HEADER_BYTES: usize = 32 * 1024;
const MAX_HEADER_COUNT: usize = 100;

struct ConnectionPermit(mpsc::SyncSender<()>);

impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Erro Oxidact: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 || args.len() > 4 {
        return Err(
            "Uso: cargo run -p oxd-cli -- <build|run> <arquivo.oml> [tema.oss]".to_string(),
        );
    }

    let (oml, theme) = load_project(&args[2], args.get(3).map(String::as_str))?;
    match args[1].as_str() {
        "build" => {
            let generated = oxd_codegen::generate_rust(&oml, theme.as_ref())?;
            print!("{generated}");
            Ok(())
        }
        "run" => {
            let html = oxd_codegen::generate_html(&oml, theme.as_ref())?;
            serve(&html)
        }
        command => Err(format!("Comando desconhecido: {command}; use build ou run")),
    }
}

fn load_project(
    oml_path: &str,
    theme_path: Option<&str>,
) -> Result<(oxd_parser::OmlFile, Option<oxd_parser::OssSheet>), String> {
    let oml_path = Path::new(oml_path);
    let oml_source = fs::read_to_string(oml_path)
        .map_err(|error| format!("Erro ao ler {}: {error}", oml_path.display()))?;
    let oml = oxd_parser::parse_oml(&oml_source)?;
    let theme = theme_path
        .map(|path| {
            fs::read_to_string(path)
                .map(|source| oxd_parser::parse_oss(&source))
                .map_err(|error| format!("Erro ao ler {path}: {error}"))
        })
        .transpose()?;
    Ok((oml, theme))
}

fn serve(html: &str) -> Result<(), String> {
    let address = env::var("OXIDACT_ADDR").unwrap_or_else(|_| "127.0.0.1:8080".to_string());
    let listener = TcpListener::bind(&address)
        .map_err(|error| format!("Não foi possível iniciar o servidor em {address}: {error}"))?;
    println!("Oxidact runtime em http://{address} (Ctrl+C para encerrar)");
    let html = Arc::<str>::from(html);
    let (permit_sender, permit_receiver) = mpsc::sync_channel(8);
    for _ in 0..8 {
        permit_sender
            .send(())
            .map_err(|error| format!("Falha ao iniciar limite de conexões: {error}"))?;
    }

    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                permit_receiver
                    .recv()
                    .map_err(|error| format!("Falha ao aguardar conexão disponível: {error}"))?;
                let html = Arc::clone(&html);
                let worker_permit_sender = permit_sender.clone();
                if let Err(error) = std::thread::Builder::new()
                    .name("oxidact-http".to_string())
                    .spawn(move || {
                        let _permit = ConnectionPermit(worker_permit_sender);
                        if let Err(error) = handle_request(stream, &html) {
                            eprintln!("Erro HTTP: {error}");
                        }
                    })
                {
                    let _ = permit_sender.send(());
                    return Err(format!("Falha ao iniciar atendente HTTP: {error}"));
                }
            }
            Err(error) => eprintln!("Falha ao aceitar conexão: {error}"),
        }
    }
    Ok(())
}

fn handle_request(stream: TcpStream, html: &str) -> Result<(), String> {
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .map_err(|error| format!("Falha ao configurar timeout de leitura: {error}"))?;
    stream
        .set_write_timeout(Some(std::time::Duration::from_secs(10)))
        .map_err(|error| format!("Falha ao configurar timeout de escrita: {error}"))?;
    let mut reader = BufReader::new(stream);
    let request = match read_request(&mut reader) {
        Ok(Some(request)) => request,
        Ok(None) => return Ok(()),
        Err(RequestError::TooLarge) => {
            return write_response(
                reader.get_mut(),
                "431 Request Header Fields Too Large",
                "text/plain; charset=utf-8",
                "Request too large",
                false,
            )
        }
        Err(RequestError::BadRequest) => {
            return write_response(
                reader.get_mut(),
                "400 Bad Request",
                "text/plain; charset=utf-8",
                "Bad request",
                false,
            )
        }
        Err(RequestError::Io(error)) => return Err(format!("Falha ao ler requisição: {error}")),
    };

    let path = request.path.split('?').next().unwrap_or(&request.path);
    let (status, content_type, body) = match (request.method.as_str(), path) {
        ("GET" | "HEAD", "/" | "/index.html") => ("200 OK", "text/html; charset=utf-8", html),
        ("GET" | "HEAD", "/favicon.ico") => ("204 No Content", "text/plain", ""),
        ("GET" | "HEAD", _) => ("404 Not Found", "text/plain; charset=utf-8", "Not found"),
        _ => (
            "405 Method Not Allowed",
            "text/plain; charset=utf-8",
            "Method not allowed",
        ),
    };
    let body_allowed = request.method != "HEAD";
    write_response(reader.get_mut(), status, content_type, body, body_allowed)
}

struct HttpRequest {
    method: String,
    path: String,
}

enum RequestError {
    BadRequest,
    TooLarge,
    Io(std::io::Error),
}

fn read_request(reader: &mut BufReader<TcpStream>) -> Result<Option<HttpRequest>, RequestError> {
    let Some(request_line) = read_http_line(reader, MAX_REQUEST_LINE_BYTES)? else {
        return Ok(None);
    };
    let mut parts = request_line.split_ascii_whitespace();
    let method = parts.next().ok_or(RequestError::BadRequest)?;
    let target = parts.next().ok_or(RequestError::BadRequest)?;
    let version = parts.next().ok_or(RequestError::BadRequest)?;
    if parts.next().is_some()
        || !method.bytes().all(is_http_token)
        || !target.starts_with('/')
        || target
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte == b' ')
    {
        return Err(RequestError::BadRequest);
    }
    if !matches!(version, "HTTP/1.0" | "HTTP/1.1") {
        return Err(RequestError::BadRequest);
    }

    let mut header_bytes = 0;
    let mut header_count = 0;
    let mut saw_host = false;
    let mut content_length = None;
    loop {
        let Some(line) = read_http_line(reader, MAX_HEADER_LINE_BYTES)? else {
            return Err(RequestError::BadRequest);
        };
        header_bytes += line.len() + 2;
        header_count += 1;
        if header_bytes > MAX_HEADER_BYTES || header_count > MAX_HEADER_COUNT {
            return Err(RequestError::TooLarge);
        }
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').ok_or(RequestError::BadRequest)?;
        if name.is_empty() || !name.bytes().all(is_http_token) {
            return Err(RequestError::BadRequest);
        }
        let value = value.trim();
        if value
            .bytes()
            .any(|byte| byte.is_ascii_control() && byte != b'\t')
        {
            return Err(RequestError::BadRequest);
        }
        if name.eq_ignore_ascii_case("host") {
            if saw_host || value.is_empty() {
                return Err(RequestError::BadRequest);
            }
            saw_host = true;
        } else if name.eq_ignore_ascii_case("content-length") {
            if content_length.is_some() {
                return Err(RequestError::BadRequest);
            }
            let length = value
                .parse::<usize>()
                .map_err(|_| RequestError::BadRequest)?;
            content_length = Some(length);
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err(RequestError::BadRequest);
        }
    }
    if (version == "HTTP/1.1" && !saw_host) || content_length.unwrap_or(0) != 0 {
        return Err(RequestError::BadRequest);
    }
    Ok(Some(HttpRequest {
        method: method.to_string(),
        path: target.to_string(),
    }))
}

fn read_http_line(
    reader: &mut BufReader<TcpStream>,
    max_bytes: usize,
) -> Result<Option<String>, RequestError> {
    let mut bytes = Vec::new();
    let result = (&mut *reader)
        .take((max_bytes + 1) as u64)
        .read_until(b'\n', &mut bytes)
        .map_err(RequestError::Io)?;
    if result == 0 {
        return Ok(None);
    }
    if bytes.len() > max_bytes {
        return Err(RequestError::TooLarge);
    }
    if !bytes.ends_with(b"\r\n") {
        return Err(RequestError::BadRequest);
    }
    bytes.truncate(bytes.len() - 2);
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| RequestError::BadRequest)
}

fn is_http_token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &str,
    include_body: bool,
) -> Result<(), String> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\n{}\r\n{}",
        body.len(),
        if status.starts_with("405 ") {
            "Allow: GET, HEAD\r\n"
        } else {
            ""
        },
        if include_body { body } else { "" }
    )
    .map_err(|error| format!("Falha ao responder requisição: {error}"))?;
    stream
        .flush()
        .map_err(|error| format!("Falha ao enviar resposta: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn exchange(request: &[u8], html: &'static str) -> String {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_request(stream, html).unwrap();
        });

        let mut client = TcpStream::connect(address).unwrap();
        client.write_all(request).unwrap();
        let mut response = String::new();
        BufReader::new(client)
            .read_to_string(&mut response)
            .unwrap();
        server.join().unwrap();
        response
    }

    #[test]
    fn serves_generated_page_over_http() {
        let html = "<!doctype html><title>Oxidact test</title>";
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_request(stream, html).unwrap();
        });

        let mut client = TcpStream::connect(address).unwrap();
        client
            .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut response = String::new();
        BufReader::new(client)
            .read_to_string(&mut response)
            .unwrap();
        server.join().unwrap();

        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.contains("<title>Oxidact test</title>"));
    }

    #[test]
    fn responds_with_not_found_for_unknown_paths() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_request(stream, "page").unwrap();
        });

        let mut client = TcpStream::connect(address).unwrap();
        client
            .write_all(b"GET /missing HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut response = String::new();
        BufReader::new(client)
            .read_to_string(&mut response)
            .unwrap();
        server.join().unwrap();

        assert!(response.starts_with("HTTP/1.1 404 Not Found"));
    }

    #[test]
    fn head_is_supported_and_responses_include_security_headers() {
        let response = exchange(
            b"HEAD / HTTP/1.1\r\nHost: localhost\r\n\r\n",
            "<html>content</html>",
        );

        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.contains("Content-Length: 20\r\n"));
        assert!(response.contains("X-Content-Type-Options: nosniff\r\n"));
        assert!(response.contains("X-Frame-Options: DENY\r\n"));
        assert!(response.contains("Cache-Control: no-store\r\n"));
        assert!(!response.contains("<html>content</html>"));
    }

    #[test]
    fn rejects_request_smuggling_headers_and_oversized_request_lines() {
        let transfer_encoding = exchange(
            b"POST / HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n",
            "page",
        );
        assert!(transfer_encoding.starts_with("HTTP/1.1 400 Bad Request"));

        let mut oversized = vec![b'G'; MAX_REQUEST_LINE_BYTES + 1];
        oversized.extend_from_slice(b"\r\nHost: localhost\r\n\r\n");
        let response = exchange(&oversized, "page");
        assert!(response.starts_with("HTTP/1.1 431 Request Header Fields Too Large"));
    }
}
