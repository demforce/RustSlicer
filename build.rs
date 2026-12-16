fn main() {
    // The user's private STEP derivative is deliberately outside Git.
    println!("cargo::rustc-check-cfg=cfg(local_a1)");
    println!("cargo::rerun-if-changed=local-a1/head.bin");
    if std::path::Path::new("local-a1/head.bin").is_file() {
        println!("cargo::rustc-cfg=local_a1");
    }
}
