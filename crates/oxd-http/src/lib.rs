use std::{collections::HashMap, io, time::Duration};

use oxd_core::RemoteDatabase;
use ureq::Agent;

const MAX_REQUEST_BYTES: usize = 1024 * 1024;
const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

pub struct HttpRemoteDatabase {
    agent: Agent,
}

impl Default for HttpRemoteDatabase {
    fn default() -> Self {
        Self::with_timeout(DEFAULT_TIMEOUT)
    }
}

impl HttpRemoteDatabase {
    pub fn with_timeout(timeout: Duration) -> Self {
        let config = Agent::config_builder()
            .timeout_global(Some(timeout))
            .max_redirects(0)
            .build();
        Self {
            agent: config.into(),
        }
    }
}

impl RemoteDatabase for HttpRemoteDatabase {
    fn execute(
        &mut self,
        source: &str,
        language: &str,
        operation_id: Option<&str>,
        _body: &str,
        parameters: &HashMap<String, String>,
    ) -> io::Result<Option<String>> {
        if !(source.starts_with("http://") || source.starts_with("https://")) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "remote database source must use http:// or https://",
            ));
        }

        let request_body = protocol_body(language, operation_id, parameters);
        if request_body.len() > MAX_REQUEST_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "remote database request exceeds the 1 MiB limit",
            ));
        }

        let mut response = self
            .agent
            .post(source)
            .header("Content-Type", "application/json")
            .send(request_body)
            .map_err(|error| io::Error::other(error.to_string()))?;
        let status = response.status();
        if !status.is_success() {
            return Err(io::Error::other(format!(
                "remote database returned HTTP status {status}"
            )));
        }
        let response_body = response
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_BYTES as u64)
            .read_to_vec()
            .map_err(|error| io::Error::other(error.to_string()))?;
        if response_body.is_empty() {
            return Ok(None);
        }
        String::from_utf8(response_body)
            .map(Some)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }
}

fn protocol_body(
    language: &str,
    operation_id: Option<&str>,
    parameters: &HashMap<String, String>,
) -> String {
    let mut body = String::from("{\"id\":");
    match operation_id {
        Some(id) => append_json_string(&mut body, id),
        None => body.push_str("null"),
    }
    body.push_str(",\"lang\":");
    append_json_string(&mut body, language);
    body.push_str(",\"params\":{");

    let mut entries: Vec<_> = parameters.iter().collect();
    entries.sort_unstable_by(|left, right| left.0.cmp(right.0));
    for (index, (name, value)) in entries.into_iter().enumerate() {
        if index > 0 {
            body.push(',');
        }
        append_json_string(&mut body, name);
        body.push(':');
        append_json_string(&mut body, value);
    }
    body.push_str("}}");
    body
}

fn append_json_string(output: &mut String, value: &str) {
    use std::fmt::Write as _;

    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\u{08}' => output.push_str("\\b"),
            '\u{0c}' => output.push_str("\\f"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character if character <= '\u{1f}' => {
                write!(output, "\\u{:04x}", character as u32)
                    .expect("writing to a String cannot fail");
            }
            character => output.push(character),
        }
    }
    output.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::{TcpListener, TcpStream},
        thread,
    };

    fn respond_to_one_request(
        listener: TcpListener,
        expected_body: &'static str,
        response_body: &'static str,
        response_status: u16,
    ) -> thread::JoinHandle<()> {
        thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            read_and_answer(stream, expected_body, response_body, response_status);
        })
    }

    fn read_and_answer(
        mut stream: TcpStream,
        expected_body: &str,
        response_body: &str,
        response_status: u16,
    ) {
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut reader = BufReader::new(&mut stream);
        let mut request_line = String::new();
        reader.read_line(&mut request_line).unwrap();
        assert_eq!(request_line, "POST /users HTTP/1.1\r\n");

        let mut content_length = 0;
        let mut content_type_is_json = false;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                if name.eq_ignore_ascii_case("content-length") {
                    content_length = value.trim().parse().unwrap();
                }
                if name.eq_ignore_ascii_case("content-type") {
                    content_type_is_json = value.trim() == "application/json";
                }
            }
        }
        let mut body = vec![0; content_length];
        reader.read_exact(&mut body).unwrap();
        assert_eq!(String::from_utf8(body).unwrap(), expected_body);
        assert!(content_type_is_json);

        write!(
            reader.get_mut(),
            "HTTP/1.1 {response_status} Response\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            response_body.len(),
            response_body
        )
        .unwrap();
    }

    #[test]
    fn posts_the_remote_protocol_and_returns_the_response_body() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server = respond_to_one_request(
            listener,
            r#"{"id":"load-user","lang":"sql","params":{"id":"42","name":"Ana"}}"#,
            r#"{"document":"Ana"}"#,
            200,
        );
        let mut parameters = HashMap::new();
        parameters.insert("name".to_string(), "Ana".to_string());
        parameters.insert("id".to_string(), "42".to_string());
        let mut client = HttpRemoteDatabase::with_timeout(Duration::from_secs(2));

        let response = client
            .execute(
                &format!("http://{address}/users"),
                "sql",
                Some("load-user"),
                "SELECT document FROM users WHERE id = :id",
                &parameters,
            )
            .unwrap();
        server.join().unwrap();

        assert_eq!(response.as_deref(), Some(r#"{"document":"Ana"}"#));
    }

    #[test]
    fn rejects_redirect_responses_without_following_them() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server =
            respond_to_one_request(listener, r#"{"id":null,"lang":"sql","params":{}}"#, "", 302);
        let mut client = HttpRemoteDatabase::with_timeout(Duration::from_secs(2));

        let error = client
            .execute(
                &format!("http://{address}/users"),
                "sql",
                None,
                "",
                &HashMap::new(),
            )
            .unwrap_err();
        server.join().unwrap();

        assert!(error.to_string().contains("302"));
    }

    #[test]
    fn rejects_non_http_sources_without_network_access() {
        let mut client = HttpRemoteDatabase::default();
        let error = client
            .execute("file:///tmp/database", "sql", None, "", &HashMap::new())
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }
}
