//! On Android the C++ standard library is linked statically (`CXXSTDLIB_*` in `.cargo/config.toml`); the static
//! `libc++` leaves the exception and RTTI support to `libc++abi`, which nothing else asks for.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        // A linker argument, not `rustc-link-lib`: the NDK clang driver knows its sysroot, rustc does not.
        println!("cargo:rustc-link-arg=-lc++abi");
    }
}
