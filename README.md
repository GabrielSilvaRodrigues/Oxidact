# Oxidact

Oxidact is an experimental compiler for `.oml` templates and `.oss` style sheets.

Build the included example and print generated Rust to stdout:

```sh
cargo run -p oxd-cli -- build example/index.oml example/tema.oss
```

The compiler validates style classes against the built-in
`crates/oxd-std/styles/default.oss` and the optional project theme, with theme
styles taking precedence. Specialized tags are checked by `oxd-tags`; other
lowercase HTML tags use a generic fallback. Generated code uses `oxd-core`.

For `<db>`, `src` is the canonical optional source attribute. Without it, the
operation is local; with it, an external source is declared. `href` is not an
alias. The MVP preserves the declaration in generated output but does not yet
implement database drivers or network transport.