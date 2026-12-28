use super::*;
use crate::service::protocol::Request;
use crate::service::tests::{Setup, rig};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;

fn dir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn a_second_claim_is_refused_while_the_first_lives_and_allowed_after() {
    let d = dir();
    let sock = d.path().join("a.sock");
    let first = claim(&sock).unwrap();
    assert!(matches!(claim(&sock), Err(ClaimError::AlreadyRunning)));
    drop(first);
    assert!(!sock.exists(), "the socket is removed with the claim");
    assert!(claim(&sock).is_ok());
}

#[test]
fn something_that_is_not_a_socket_is_never_deleted() {
    let d = dir();
    let sock = d.path().join("a.sock");
    std::fs::write(&sock, b"precious").unwrap();
    assert!(matches!(claim(&sock), Err(ClaimError::NotOurs(_))));
    assert_eq!(std::fs::read(&sock).unwrap(), b"precious");
}

#[test]
fn the_socket_is_for_its_owner_only() {
    let d = dir();
    let sock = d.path().join("a.sock");
    let (_c, _l) = claim(&sock).unwrap();
    let mode = std::fs::metadata(&sock).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode & 0o077, 0, "mode {mode:o}");
    assert_ne!(mode & 0o200, 0, "the owner can connect");
}

fn one_request(service: &Service, line: &[u8], read_time: Duration) -> String {
    let (server, mut client) = UnixStream::pair().unwrap();
    client.write_all(line).unwrap();
    let service = service.clone();
    let t = std::thread::spawn(move || serve_connection(server, &service, read_time));
    let mut out = String::new();
    client
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    client.read_to_string(&mut out).unwrap();
    t.join().unwrap();
    out
}

#[test]
fn a_client_of_another_user_is_turned_away_before_its_request_is_read() {
    let r = rig(Setup::default());
    let (server, mut client) = UnixStream::pair().unwrap();
    client.write_all(b"screen\n").unwrap();
    let other = unsafe { libc::geteuid() } + 1;
    serve_connection_for(server, &r.service, READ_TIME, other);
    let mut out = String::new();
    client
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    client.read_to_string(&mut out).unwrap();
    assert_eq!(out, "error not your service\n");
    assert_eq!(
        r.service.handle(Request::Status),
        protocol::Reply::Ok("idle".into())
    );
}

/// Bytes that start like a PNG; the service checks the signature only.
fn fake_png(n: usize) -> Vec<u8> {
    let mut v = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    v.extend((0..n).map(|i| (i % 251) as u8));
    v
}

fn hold_request(size: usize, body: &[u8]) -> Vec<u8> {
    let mut v = format!("hold {size}\n").into_bytes();
    v.extend_from_slice(body);
    v
}

#[test]
fn a_held_picture_goes_to_the_clipboard_byte_for_byte() {
    let r = rig(Setup::default());
    let png = fake_png(3000);
    let line = hold_request(png.len(), &png);
    assert_eq!(one_request(&r.service, &line, READ_TIME), "ok holding\n");
    assert_eq!(r.clipboard_got(), vec![png]);
}

#[test]
fn a_picture_cut_short_is_not_held() {
    let r = rig(Setup::default());
    let png = fake_png(500);
    let line = hold_request(png.len() + 100, &png);
    let (server, mut client) = UnixStream::pair().unwrap();
    client.write_all(&line).unwrap();
    client.shutdown(std::net::Shutdown::Write).unwrap();
    let service = r.service.clone();
    let t = std::thread::spawn(move || serve_connection(server, &service, READ_TIME));
    let mut out = String::new();
    client.read_to_string(&mut out).unwrap();
    t.join().unwrap();
    assert_eq!(out, "error the picture was cut short\n");
    assert!(r.clipboard_got().is_empty());
}

#[test]
fn another_users_picture_is_not_held() {
    let r = rig(Setup::default());
    let png = fake_png(10);
    let (server, mut client) = UnixStream::pair().unwrap();
    client.write_all(&hold_request(png.len(), &png)).unwrap();
    let service = r.service.clone();
    let me = unsafe { libc::geteuid() };
    let t = std::thread::spawn(move || {
        serve_connection_for(server, &service, READ_TIME, me + 1);
    });
    let mut out = String::new();
    client.read_to_string(&mut out).unwrap();
    t.join().unwrap();
    assert_eq!(out, "error not your service\n");
    assert!(r.clipboard_got().is_empty());
}

#[test]
fn held_text_goes_to_the_clipboard_as_text_byte_for_byte() {
    let r = rig(Setup::default());
    let text = "Zeile eins\nLine two \u{e9}\u{4e2d}";
    let mut line = format!("holdtext {}\n", text.len()).into_bytes();
    line.extend_from_slice(text.as_bytes());
    assert_eq!(one_request(&r.service, &line, READ_TIME), "ok holding\n");
    assert_eq!(r.clipboard_texts(), vec![text.as_bytes().to_vec()]);
    assert!(r.clipboard_got().is_empty(), "no picture was set");
}

#[test]
fn a_service_that_dies_before_answering_is_an_error_not_a_success() {
    let d = dir();
    let sock = d.path().join("s.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    let t = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut sink = [0u8; 64];
        let _ = s.read(&mut sink);
        // Killed: the connection closes without a reply.
    });
    let err = crate::client::hold(&sock, &fake_png(10), Duration::from_secs(5)).unwrap_err();
    t.join().unwrap();
    assert!(err.contains("unexpected reply"), "{err}");
}
