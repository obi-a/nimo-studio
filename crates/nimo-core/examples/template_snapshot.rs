fn main() {
    let files = nimo_core::scaffold::files("Snapshot Film", "demo").unwrap();
    for (path, bytes) in files {
        println!(
            "{} {}",
            path.to_string_lossy().replace('\\', "/"),
            nimo_core::fs::hash_bytes(&bytes)
        );
    }
}
