// Compiles the C++ shim and links Spot.
//
// Spot is found with pkg-config. If it is installed under a non-standard
// prefix, set PKG_CONFIG_PATH, e.g. PKG_CONFIG_PATH=$HOME/usr/lib/pkgconfig.
fn main() {
    let spot = pkg_config::Config::new()
        .atleast_version("2.12")
        .probe("libspot")
        .expect("Spot not found: set PKG_CONFIG_PATH to the directory holding libspot.pc");

    let mut b = cxx_build::bridge("src/main.rs");
    b.file("src/shim.cc")
        .std("c++20")
        .flag_if_supported("-Wno-unused-parameter");
    for p in &spot.include_paths {
        b.include(p);
    }
    b.compile("permissa-shim");

    // Embed the library path so the binary runs without LD_LIBRARY_PATH.
    for p in &spot.link_paths {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{}", p.display());
    }
    println!("cargo:rerun-if-changed=src/shim.cc");
    println!("cargo:rerun-if-changed=src/shim.h");
    println!("cargo:rerun-if-env-changed=PKG_CONFIG_PATH");
}
