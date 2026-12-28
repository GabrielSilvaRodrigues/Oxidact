# Oxidact

## OML/OSS compiler MVP

The workspace includes an experimental Rust code generator for `.oml` templates and
`.oss` style sheets. Build the included example with:

```sh
cargo run -p oxd-cli -- build example/index.oml example/tema.oss
```

The compiler emits Rust to stdout, validates classes against the built-in
`crates/oxd-std/styles/default.oss` and the optional project theme (theme names
override defaults), and checks specialized tag attributes through `oxd-tags`.
Unrecognized lowercase HTML tag names use the generic HTML fallback. The generated
source expects the consuming Rust project to depend on `oxd-core`.

For `<db>`, `src` is the canonical optional source attribute; omitting it leaves
the operation local, while specifying it declares an external source. `href` is
not accepted as an alias. The current MVP preserves this declaration in generated
output but does not implement a database driver or network transport.

## Platform builds

The `oxidact` CLI can build the app crate for the main targets:

```sh
cargo run -p oxidact-cli -- build desktop
cargo run -p oxidact-cli -- build web
cargo run -p oxidact-cli -- build android
cargo run -p oxidact-cli -- build ios
```

Desktop writes the release executable under `target/release`. Web creates a
`pkg/` bundle with `wasm-pack` (`oxidact web` also serves it at port 8080;
open `http://localhost:8080/web/`). Android produces an APK through `cargo-apk`
and needs the Android SDK/NDK.
iOS builds a static Rust library for arm64 on macOS with Xcode; a complete IPA
still requires an Xcode app target, signing identity, and provisioning profile.
Run `cargo run -p oxidact-cli -- doctor` to see which platform tools are present.