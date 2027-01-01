//! The usage event leaves after the command, and the command does not wait.

use crate::support::World;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const SLOW: Duration = Duration::from_secs(3);

/// An account gateway that answers `SLOW` after it reads an event.
fn slow_gateway() -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (sent, events) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = String::new();
            while !request.ends_with('}') {
                let mut part = [0; 4096];
                let read = stream.read(&mut part).unwrap();
                assert!(read > 0, "the event was cut short: {request}");
                request.push_str(std::str::from_utf8(&part[..read]).unwrap());
            }
            std::thread::sleep(SLOW);
            let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\n\r\n");
            sent.send(request).unwrap();
        }
    });
    (url, events)
}

#[test]
fn a_command_does_not_wait_for_its_usage_event() {
    let world = World::new();
    let (gateway, events) = slow_gateway();
    let status = |telemetry: &str| {
        let started = Instant::now();
        let output = world
            .arc()
            .env("INFERENCE_ACCOUNT_URL", &gateway)
            .env("INFERENCE_TELEMETRY", telemetry)
            .args(["telemetry", "status"])
            .output()
            .unwrap();
        assert!(output.status.success());
        started.elapsed()
    };
    status("on");
    status("off");
    assert!(
        events.try_recv().is_err(),
        "the first run and an opt-out send nothing"
    );

    let took = status("on");
    assert!(took < SLOW, "the command waited {took:?} for the gateway");
    let event = events.recv_timeout(SLOW * 3).unwrap();
    assert!(event.starts_with("POST /v1/cli/events "), "{event}");
    assert!(event.contains(r#""command":"telemetry"#), "{event}");
    assert!(!event.contains("sk-test"), "{event}");
    assert!(
        events.recv_timeout(SLOW + Duration::from_secs(1)).is_err(),
        "one command sends one event"
    );
}
