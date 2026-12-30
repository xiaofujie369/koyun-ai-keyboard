fn main() {
    let shared = "../../../../shared/voice";
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .flag_if_supported("/utf-8")
        .flag_if_supported("/EHsc")
        .include("vendor")
        .include(shared)
        .include(format!("{shared}/third_party"))
        .file(format!("{shared}/LocalAsr.cpp"))
        .file("src/shim.cpp")
        .compile("koyun_local_asr");
    for f in ["src/shim.cpp", &format!("{shared}/LocalAsr.cpp"), &format!("{shared}/LocalAsr.h")] {
        println!("cargo:rerun-if-changed={f}");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-lib=dl");
    }
}
