//! The first start under the new ID, as the program does it, in a made-up home.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const OLD: &str = "io.github.prestonbrown.cosmic-ext-astrograph";
const NEW: &str = "dev.kuiperbelt.Astrograph";
const ON: &str = "[Desktop Entry]\nExec=cosmic-ext-astrograph serve\n";
const OFF: &str = "[Desktop Entry]\nHidden=true\n";

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn astrograph(home: &Path, argument: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_cosmic-ext-astrograph"));
    command
        .arg(argument)
        .env_clear()
        .env("HOME", home)
        .env("XDG_RUNTIME_DIR", home)
        .env("ASTROGRAPH_SOCKET", home.join("astrograph.sock"))
        .env("ASTROGRAPH_NO_KEYS_OFFER", "1")
        .env("ASTROGRAPH_COMPOSITOR_WAIT_MS", "100")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

#[test]
fn a_first_start_takes_the_login_item_and_the_default_editor_along() {
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join(".config");
    put(&config.join(format!("autostart/{OLD}.desktop")), ON);
    put(
        &config.join("mimeapps.list"),
        &format!("[Default Applications]\nimage/png={OLD}.editor.desktop\n"),
    );
    assert!(
        astrograph(home.path(), "--version")
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(read(&config.join(format!("autostart/{NEW}.desktop"))), ON);
    assert!(!config.join(format!("autostart/{OLD}.desktop")).exists());
    assert_eq!(
        read(&config.join("mimeapps.list")),
        format!("[Default Applications]\nimage/png={NEW}.Editor.desktop\n")
    );
}

#[test]
fn a_login_start_that_the_user_had_turned_off_ends() {
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join(".config");
    put(&config.join(format!("autostart/{OLD}.desktop")), OFF);
    let mut service = astrograph(home.path(), "serve").spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = service.try_wait().unwrap() {
            break status;
        }
        if Instant::now() > deadline {
            let _ = service.kill();
            let _ = service.wait();
            panic!("the service kept running");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(status.success());
    assert!(!home.path().join("astrograph.sock").exists());
    assert!(
        !home
            .path()
            .join(".local/state/cosmic-ext-astrograph")
            .exists()
    );
    assert_eq!(read(&config.join(format!("autostart/{NEW}.desktop"))), OFF);
}
