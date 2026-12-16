fn main() {
    println!("cargo:rerun-if-changed=src/status.m");
    cc::Build::new()
        .file("src/status.m")
        .flag("-fobjc-arc")
        .compile("status");
    println!("cargo:rustc-link-lib=framework=Carbon");
    println!("cargo:rustc-link-lib=framework=Cocoa");
}
