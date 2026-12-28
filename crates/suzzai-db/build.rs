// Rebuild when a migration is added, since they are embedded at compile time.
fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
