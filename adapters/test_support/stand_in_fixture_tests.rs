use std::path::Path;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../adapters/test_support");

pub fn stand_in(path: &Path, body: &str) {
    std::fs::write(format!("{}.body", path.display()), format!("{body}\n"))
        .expect("write the stand-in body");
    if path.symlink_metadata().is_err() {
        link_fixture(path, "sourcing-launcher");
    }
}

pub fn link_fixture(path: &Path, name: &str) {
    std::os::unix::fs::symlink(format!("{FIXTURES}/{name}"), path).expect("link the fixture");
}
