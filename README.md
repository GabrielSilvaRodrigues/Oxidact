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
production server. Form inputs update `{name}` bindings; local `<db>` blocks
execute `SET key = :parameter` and `GET key` statements in browser
`localStorage`. `lang` (`kv`, `sql`, or `nosql`) records the requested intent;
local `SET` and `GET` statements use the same Oxidact storage backend regardless
of that value. Remote blocks with `src` send `POST` requests containing
`{"id":"...","lang":"...","params":{...}}` so the endpoint can use the intent,
and require the endpoint to allow browser CORS requests.

To print generated Rust instead:

```sh
cargo run -p oxd-cli -- build example/index.oml example/tema.oss
```

Generated Rust runs local `SET` and `GET` operations through
`oxd_core::KvStore` for all `lang` values; the declared language is intent
metadata, not a backend selector. `GET` returns bindings in the `HashMap`
returned by `render()`. Rust generation rejects `<db src>` blocks rather than
emitting remote operations that would not execute; external sources are
Web-preview only. Desktop stores data under the platform user data directory
(`XDG_DATA_HOME` on Linux, Application Support on macOS, and `%APPDATA%` on
Windows); iOS uses the app container under `$HOME/Library/Application Support`.
Android hosts must set `OXIDACT_DATA_DIR` to the app-private files directory
before calling `render()`. The Web runtime continues to use browser
`localStorage`.
Storage replacement uses a same-directory rename so a failed update leaves the
prior value intact.
Generated Rust currently provides persistence and template/style data only; it
does not render a native desktop or mobile UI. The `run` command is a browser
preview, not a WebView-based mobile/desktop runtime.

The compiler validates style classes against the built-in
`crates/oxd-std/styles/default.oss` and the optional project theme, with theme
styles taking precedence. Specialized tags are checked by `oxd-tags`; other
lowercase HTML tags use a generic fallback. Generated code uses `oxd-core`.

For `<db>`, `src` is the canonical optional source attribute. Without it, the
operation is local; with it, an external source is declared. `href` is not an
alias. Local storage currently accepts the portable Oxidact statements
`SET key = :parameter` and `GET key` (with a `let="variable"` binding), using
the same storage semantics whether `lang` says `kv`, `sql`, or `nosql`.
