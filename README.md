# Oxidact

Oxidact is an experimental compiler for `.oml` templates and `.oss` style sheets.

Run the interactive example in a browser:

```sh
cargo run -p oxd-cli -- run example/index.oml example/tema.oss
```

Open the address printed by the CLI. By default, the runtime binds to
`127.0.0.1:8080`; set `OXIDACT_ADDR`, for example `127.0.0.1:8081`, to change
it. Binding to a non-loopback address exposes the preview to that network and
should only be used on trusted networks. The development server handles up to
eight requests concurrently and applies 10-second socket timeouts; it is not a
production server and does not provide TLS. For deployment, put it behind a
maintained TLS reverse proxy and keep the Oxidact listener on loopback or a
private network. The preview bounds request lines and headers, rejects request
bodies and transfer encodings, supports `HEAD`, and sends basic browser security
headers. Form inputs update `{name}` bindings; local `<db>` blocks
are translated to document operations stored in browser `localStorage`.
`lang` (`kv`, `sql`, or `nosql`) selects the input syntax, not the storage
engine. Remote blocks with `src` send `POST` requests containing
`{"id":"...","lang":"...","params":{...}}` so the endpoint can use the intent,
and require the endpoint to allow browser CORS requests.

Example deployment behind Caddy (which manages HTTPS certificates):

```sh
# Terminal 1
OXIDACT_ADDR=127.0.0.1:8080 target/release/oxd-cli run example/index.oml example/tema.oss

# Terminal 2
caddy reverse-proxy --from oxidact.example.com --to 127.0.0.1:8080
```

To print generated Rust instead:

```sh
cargo run -p oxd-cli -- build example/index.oml example/tema.oss
```

`lang` selects the query syntax, not the storage engine. The local syntaxes
normalize to document operations and share `oxd_core::DocumentStore` in Rust
and browser `localStorage` on the Web. Collections and IDs identify records;
documents are stored as UTF-8 strings (JSON documents stay JSON text).

The supported SQL subset is one statement per `<db>`:

```sql
SELECT document FROM users WHERE id = :id
INSERT INTO users (id, document) VALUES (:id, :document)
UPDATE users SET document = :document WHERE id = :id
DELETE FROM users WHERE id = :id
```

`SELECT` requires `let="variable"`. `INSERT` fails if the ID already exists;
`UPDATE` replaces the full document and fails if the ID is missing. Values are
quoted SQL strings or named `:parameters`. The NoSQL form is one JSON command
per block:

```json
{"op":"find","collection":"users","id":":id"}
{"op":"insert","collection":"users","id":":id","document":":document"}
{"op":"update","collection":"users","id":":id","document":{"name":"Ana"}}
{"op":"delete","collection":"users","id":":id"}
```

NoSQL `find` also requires `let="variable"`. Writes and deletes require
`mutable`. The portable KV syntax remains `GET key` and `SET key = :value`;
it maps to a collection named `default`. Rust-generated applications can
provide runtime values with `render_with_params(&HashMap<String, String>)`;
`render()` uses an empty parameter map.

Rust generation exposes external `<db src>` blocks through the
`oxd_core::RemoteDatabase` trait. Implement that trait in the host and pass it
to `render_with_remote`; the adapter receives the source, syntax, operation ID,
body, and parameter values. Calling `render()` or `render_with_params()` for a
template with remote blocks returns `Unsupported`. Desktop stores data under
the platform user data directory
(`XDG_DATA_HOME` on Linux, Application Support on macOS, and `%APPDATA%` on
Windows); iOS uses the app container under `$HOME/Library/Application Support`.
Android hosts must set `OXIDACT_DATA_DIR` to the app-private files directory
before calling `render()`. `render_with_params` accepts the input values needed
by database statements; `render()` supplies no parameters. The Web runtime
continues to use browser `localStorage`.

The `oxd-http` workspace crate provides an HTTPS-capable implementation of
`RemoteDatabase`. Add it to the host application with
`oxd-http = { path = "crates/oxd-http" }`, then pass an
`oxd_http::HttpRemoteDatabase` to generated `render_with_remote` code. It sends
the Web protocol JSON (`id`, `lang`, and `params`) as a POST request, uses the
bundled Mozilla root certificates, has a 10-second default timeout, rejects
redirects, and limits request and response bodies to 1 MiB and 8 MiB. HTTP is
accepted for local development; use HTTPS for deployed services.
Storage replacement uses a same-directory rename so a failed update leaves the
prior value intact. Operations inside one local `<db>` block run through
`DocumentStore::transaction`; staged changes are visible to later statements
and are discarded if the block fails. Advisory file locks serialize access
across store instances and processes. A durable transaction journal replays a
committed block after a process interruption; storage guarantees still depend
on the filesystem honoring file and directory synchronization.
Generated Rust currently provides persistence and template/style data only; it
does not render a native desktop or mobile UI. The `run` command is a browser
preview, not a WebView-based mobile/desktop runtime.

The compiler validates style classes against the built-in
`crates/oxd-std/styles/default.oss` and the optional project theme, with theme
styles taking precedence. Specialized tags are checked by `oxd-tags`; other
lowercase HTML tags use a generic fallback. Generated code uses `oxd-core`.

For `<db>`, `src` is the canonical optional source attribute. Without it, the
operation is local; with it, an external source is declared. `href` is not an
alias. The SQL and NoSQL grammars above intentionally support a small portable
CRUD subset; they do not implement arbitrary SQL dialects or database-specific
operators. KV remains available as a compact syntax and maps to the `default`
collection.
