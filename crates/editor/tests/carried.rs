//! The markup window is a program of its own, and can be the first to start under the new ID.

use std::fs;
use std::process::Command;

#[test]
fn the_editor_takes_the_default_app_along() {
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join(".config");
    fs::create_dir_all(&config).unwrap();
    let list = config.join("mimeapps.list");
    fs::write(
        &list,
        "[Default Applications]\nimage/png=io.github.prestonbrown.cosmic-ext-astrograph.editor.desktop\n",
    )
    .unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_cosmic-ext-astrograph-editor"))
        .arg("--version")
        .env_clear()
        .env("HOME", home.path())
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(
        fs::read_to_string(&list).unwrap(),
        "[Default Applications]\nimage/png=dev.kuiperbelt.Astrograph.Editor.desktop\n"
    );
}
