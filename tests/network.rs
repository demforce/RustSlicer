use orca_rust_core::network::{Action::*, Connection, Host::*};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::time::Duration;
#[test]
fn loopback_only_printer_controllers() {
    for host in [Moonraker, OctoPrint, PrusaLink] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = Connection {
            host,
            base: format!("http://{}", listener.local_addr().unwrap()),
            key: "local-test".into(),
        };
        let expected = match host {
            Moonraker => vec![
                "GET /printer/objects/query?print_stats&extruder&heater_bed",
                "POST /server/files/upload",
                "POST /printer/print/start?filename=cube.gcode",
                "POST /printer/print/pause",
                "POST /printer/print/resume",
                "POST /printer/print/cancel",
            ],
            OctoPrint => vec![
                "GET /api/job",
                "POST /api/files/local",
                "POST /api/files/local/cube.gcode",
                "POST /api/job",
                "POST /api/job",
                "POST /api/job",
            ],
            PrusaLink => vec![
                "GET /api/v1/status",
                "PUT /api/v1/files/usb/cube.gcode",
                "POST /api/v1/files/usb/cube.gcode",
                "GET /api/v1/job",
                "PUT /api/v1/job/23/pause",
                "GET /api/v1/job",
                "PUT /api/v1/job/23/resume",
                "GET /api/v1/job",
                "DELETE /api/v1/job/23",
            ],
        };
        let task = std::thread::spawn(move || {
            for (i, prefix) in expected.iter().enumerate() {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut header = String::new();
                while !header.ends_with("\r\n\r\n") {
                    assert!(reader.read_line(&mut header).unwrap() > 0);
                }
                assert!(header.starts_with(&format!("{prefix} HTTP")), "{header}");
                let lower = header.to_lowercase();
                assert!(lower.contains("x-api-key: local-test"));
                let size = lower
                    .lines()
                    .find_map(|s| s.strip_prefix("content-length: "))
                    .unwrap_or("0")
                    .parse()
                    .unwrap();
                let mut buf = vec![0; size];
                reader.read_exact(&mut buf).unwrap();
                let payload = String::from_utf8(buf).unwrap();
                if i == 1 {
                    assert!(payload.contains("; loopback"));
                    if host == PrusaLink {
                        assert!(lower.contains("print-after-upload: ?0"));
                    } else {
                        assert!(
                            payload.contains("filename=\"cube.gcode\"")
                                && !payload.contains("name=\"print\"")
                        );
                    }
                }
                if i >= 3 && host == OctoPrint {
                    assert!(payload.contains(["pause", "resume", "cancel"][i - 3]));
                }
                stream.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: 9\r\n\r\n{\"id\":23}").unwrap();
            }
        });
        for a in [
            Status,
            Upload {
                name: "cube.gcode".into(),
                data: b"; loopback".to_vec(),
            },
            Start("cube.gcode".into()),
            Pause,
            Resume,
            Cancel,
        ] {
            assert_eq!(link.execute(a).unwrap()["id"], 23);
        }
        task.join().unwrap();
    }
}
#[test]
fn rejects_bad_destinations_and_experimental_uploads() {
    let link = Connection {
        base: "http://user@localhost/dir".into(),
        ..Default::default()
    };
    assert!(link.execute(Status).is_err());
    assert!(
        link.execute(Start("../cube.gcode".into()))
            .unwrap_err()
            .contains("nome")
    );
    for flag in [
        "ORCA RUST PROCESS",
        "SIMULATION ONLY",
        "ORCA_RUST_A1_MODEL_BEGIN",
    ] {
        assert!(
            link.execute(Upload {
                name: "x.gcode".into(),
                data: flag.as_bytes().to_vec()
            })
            .unwrap_err()
            .contains("verificati")
        );
    }
}
