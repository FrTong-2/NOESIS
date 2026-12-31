# NOESIS Playground

[Run online](https://frtong-2.github.io/NOESIS/) · [Language guide](../docs/LANGUAGE.md) · [中文手册](../docs/LANGUAGE.zh-CN.md)

The page compiles editable source with the same Rust compiler and reference VM as the command line. A dedicated worker owns the compiled WebAssembly module. Each run creates a fresh instance with no imported functions and a 256 MiB memory ceiling. Code and arguments stay in the browser. The worker stops after 12 seconds, including download time. Download the current source before closing the tab.

## Build locally

Run these commands from the NOESIS directory with stable Rust and Node.js 22+.

```sh
rustup target add wasm32-unknown-unknown
cargo rustc --locked --release --lib --target wasm32-unknown-unknown --crate-type cdylib -- -C link-arg=-zstack-size=16777216 -C link-arg=--max-memory=268435456 -C strip=symbols
node playground/build.mjs
python -m http.server 8000 --bind 127.0.0.1 --directory target/site
```

Open [localhost](http://127.0.0.1:8000/). Any static HTTP server that serves JavaScript modules will work. The build verifies the examples in both modes, checks diagnostics, and bundles the licenses. It publishes only the generated site directory. Use a URL fragment such as `#slope` to open a particular example.
