//! Builds the menu's C++ part (CMakeLists.txt) and links it, with the system's SDL 3.

fn main() {
    let built = cmake::Config::new(".").profile("Release").build();
    println!("cargo:rustc-link-search=native={}/lib", built.display());
    println!("cargo:rustc-link-lib=static=wii-menu");
    println!("cargo:rustc-link-lib=static=recomp-menu");
    println!("cargo:rustc-link-lib=dylib=SDL3");
    println!("cargo:rustc-link-lib=dylib=stdc++");
    for path in ["CMakeLists.txt", "cpp", "../../third_party/recomp-menu"] {
        println!("cargo:rerun-if-changed={path}");
    }
}
