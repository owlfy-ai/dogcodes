use std::{
    io::{Read, Write},
    net::TcpListener,
    process::{Command, Stdio},
};

#[test]
fn preview_only_accepts_one_unprivileged_loopback_port() {
    for arg in ["localhost:3000", "22", "0", "70000", "-1"] {
        let result = Command::new(env!("CARGO_BIN_EXE_dogcodes-shim"))
            .args(["preview-loopback", arg])
            .status()
            .unwrap();
        assert_eq!(result.code(), Some(64));
    }
}

#[test]
fn preview_relays_binary_after_half_close() {
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    server.set_nonblocking(true).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_dogcodes-shim"))
        .args([
            "preview-loopback",
            &server.local_addr().unwrap().port().to_string(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    let mut socket = loop {
        if let Ok((s, _)) = server.accept() {
            break s;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    socket.set_nonblocking(false).unwrap();
    socket
        .set_read_timeout(Some(std::time::Duration::from_secs(4)))
        .unwrap();
    child.stdin.take().unwrap().write_all(b"request").unwrap();
    let mut request = Vec::new();
    socket.read_to_end(&mut request).unwrap();
    assert_eq!(request, b"request");
    socket.write_all(b"response\0\xff").unwrap();
    drop(socket);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"response\0\xff");
}
