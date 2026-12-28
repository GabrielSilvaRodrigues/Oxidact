# Oxidact

Oxidact is an experimental compiler for `.oml` templates and `.oss` style sheets.

Run the interactive example in a browser:

```sh
cargo run -p oxd-cli -- run example/index.oml example/tema.oss
```

Open `http://127.0.0.1:8080` on the same device. The runtime binds to loopback
only. Form inputs update `{name}` bindings; local `<db lang="kv">` blocks execute
`SET key = :parameter` statements in browser `localStorage`. Remote blocks with
`src` send `POST` requests containing `{"id":"...","params":{...}}` and require
the endpoint to allow browser CORS requests.

To print generated Rust instead:

```sh
cargo run -p oxd-cli -- build example/index.oml example/tema.oss
```

Generated Rust runs local `lang="kv"` `SET` and `GET` operations through
`oxd_core::KvStore`; `GET` returns bindings in the `HashMap` returned by
`render()`. Desktop stores data under the platform user data directory
(`XDG_DATA_HOME` on Linux, Application Support on macOS, and `%APPDATA%` on
Windows); iOS uses the app container under `$HOME/Library/Application Support`.
Android hosts must set `OXIDACT_DATA_DIR` to the app-private files directory
before calling `render()`. The Web runtime continues to use browser `localStorage`.
Generated Rust currently provides persistence and template/style data only; it
does not render a native desktop or mobile UI. The `run` command is a browser
preview, not a WebView-based mobile/desktop runtime.

The compiler validates style classes against the built-in
`crates/oxd-std/styles/default.oss` and the optional project theme, with theme
styles taking precedence. Specialized tags are checked by `oxd-tags`; other
lowercase HTML tags use a generic fallback. Generated code uses `oxd-core`.

For `<db>`, `src` is the canonical optional source attribute. Without it, the
operation is local; with it, an external source is declared. `href` is not an
alias. Local Rust storage supports `SET key = :parameter` and `GET key` (with a
`let="variable"` binding);
the web runtime supports the same operation and HTTP POST dispatch for external
sources.