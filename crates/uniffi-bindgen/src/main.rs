//! UniFFI's bundled generator reads the compiled `layerglass-app` static library and writes the
//! Swift code, C header, and modulemap the macOS app uses to call Rust. `scripts/core-swift.sh`
//! runs it before Xcode compiles the app. The generator is for development only and isn't bundled
//! with the app.

/// Passes command-line arguments to the UniFFI generator, such as `generate --library <static
/// library> --language swift --out-dir <folder>`.
fn main() {
    uniffi::uniffi_bindgen_main()
}
