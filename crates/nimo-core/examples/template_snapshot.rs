fn main() {
    let files = nimo_core::scaffold::files("Snapshot Film", "demo").unwrap();
    for (path, bytes) in files {
        println!("{} {}", path.display(), nimo_core::fs::hash_bytes(&bytes));
    }
}
