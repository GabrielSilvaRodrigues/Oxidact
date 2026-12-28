use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::Path,
};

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
    let listener = TcpListener::bind(("127.0.0.1", 8080)).map_err(|error| {
        format!("Não foi possível iniciar o servidor em 127.0.0.1:8080: {error}")
    })?;
    println!("Oxidact runtime em http://127.0.0.1:8080 (Ctrl+C para encerrar)");
    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                if let Err(error) = handle_request(stream, html) {
                    eprintln!("Erro HTTP: {error}");
                }
            }
            Err(error) => eprintln!("Falha ao aceitar conexão: {error}"),
        }
    }
    Ok(())
}

fn handle_request(stream: TcpStream, html: &str) -> Result<(), String> {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    reader
        .read_line(&mut request_line)
        .map_err(|error| format!("Falha ao ler requisição: {error}"))?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");

    let (status, content_type, body) = match (method, path.split('?').next().unwrap_or(path)) {
        ("GET", "/" | "/index.html") => ("200 OK", "text/html; charset=utf-8", html),
        ("GET", "/favicon.ico") => ("204 No Content", "text/plain", ""),
        ("GET", _) => ("404 Not Found", "text/plain; charset=utf-8", "Not found"),
        _ => (
            "405 Method Not Allowed",
            "text/plain; charset=utf-8",
            "Method not allowed",
        ),
    };
    let stream = reader.get_mut();
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .map_err(|error| format!("Falha ao responder requisição: {error}"))?;
    stream
        .flush()
        .map_err(|error| format!("Falha ao enviar resposta: {error}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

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
}
