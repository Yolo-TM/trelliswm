// Generates the C++ side of the cxx bridge. When FRACTAL_CXXBRIDGE_DIR is set
// (by CMake), the generated header and cxx.h are copied there so the KWin shim
// has a fixed include path.
use std::{env, fs, path::PathBuf};

fn main() {
    cxx_build::bridge("src/ffi.rs")
        .std("c++20")
        .compile("fractal-core-bridge");
    println!("cargo:rerun-if-changed=src/ffi.rs");
    println!("cargo:rerun-if-env-changed=FRACTAL_CXXBRIDGE_DIR");

    if let Ok(dir) = env::var("FRACTAL_CXXBRIDGE_DIR") {
        let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("cxxbridge/include");
        let dest = PathBuf::from(dir);
        fs::create_dir_all(dest.join("fractal-core/src")).unwrap();
        fs::create_dir_all(dest.join("rust")).unwrap();
        fs::copy(out.join("fractal-core/src/ffi.rs.h"), dest.join("fractal-core/src/ffi.rs.h")).unwrap();
        fs::copy(out.join("rust/cxx.h"), dest.join("rust/cxx.h")).unwrap();
    }
}
