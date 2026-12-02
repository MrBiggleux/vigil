use super::*;

/// Local times read as UTC, for the tests.
fn utc(t: LocalTime) -> Option<u64> {
    let days = crate::health::days_from_civil(t.year, t.month, t.day);
    let days = u64::try_from(days).ok()?;
    Some((days * 86_400 + (t.hour * 3600 + t.minute * 60 + t.second) as u64) * 1000)
}

fn ms(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> u64 {
    utc(LocalTime {
        year: y,
        month: mo,
        day: d,
        hour: h,
        minute: mi,
        second: s,
    })
    .unwrap()
}

#[test]
fn teamviewer_log() {
    let text = "123456789\tJean Dupont\t01-12-2026 10:42:10\t01-12-2026 11:05:33\tsylvain\tRemoteControl\t{a1b2}\n\
                987654321\t\t02-12-2026 08:00:00\t02-12-2026 08:01:00\tsylvain\tFileTransfer\t{c3d4}\n\
                garbage line\n";
    let p = parse_teamviewer(text, &utc);
    assert_eq!(p.len(), 2);
    assert_eq!(p[0].tool, Tool::TeamViewer);
    assert_eq!(p[0].who.as_deref(), Some("Jean Dupont (ID 123 456 789)"));
    assert_eq!(p[0].started_ms, ms(2026, 12, 1, 10, 42, 10));
    assert_eq!(p[0].ended_ms, Some(ms(2026, 12, 1, 11, 5, 33)));
    assert_eq!(p[0].account.as_deref(), Some("sylvain"));
    assert_eq!(p[0].kind, SessionKind::Control);
    assert_eq!(p[1].who.as_deref(), Some("ID 987 654 321"));
    assert_eq!(p[1].kind, SessionKind::FileTransfer);
}

#[test]
fn anydesk_trace() {
    let text = "Incoming    2026-12-01, 10:12    User        541123456    541123456\n\
                Incoming    2026-12-01, 22:40    Passwd      1234567      1234567\n\
                Incoming    2026-12-02, 03:05    REJECTED    7654321      7654321\n\
                Outgoing    2026-12-02, 09:00    User        111111111    111111111\n";
    let p = parse_anydesk(text, &utc);
    assert_eq!(p.len(), 3, "outgoing connections are not access to this PC");
    assert_eq!(p[0].started_ms, ms(2026, 12, 1, 10, 12, 0));
    assert_eq!(p[0].who.as_deref(), Some("ID 541 123 456"));
    assert_eq!(p[0].kind, SessionKind::Control);
    assert!(
        p[1].how.as_deref().unwrap().contains("password")
            || p[1].how.as_deref().unwrap().contains("mot de passe")
    );
    assert_eq!(p[2].kind, SessionKind::Refused);
}

fn lsm(id: u32, at: &str, session: u32, address: &str) -> String {
    format!(
        "<Event xmlns='x'><System><Provider Name='Microsoft-Windows-TerminalServices-LocalSessionManager'/><EventID>{id}</EventID><TimeCreated SystemTime='{at}'/></System><UserData><EventXML xmlns='Event_NS'><User>PC\\sylvain</User><SessionID>{session}</SessionID><Address>{address}</Address></EventXML></UserData></Event>"
    )
}

#[test]
fn rdp_log() {
    let xml = [
        // The console logon: not remote.
        lsm(21, "2026-12-01T07:00:00.000Z", 1, "LOCAL"),
        lsm(21, "2026-12-01T10:00:00.000Z", 2, "192.168.1.20"),
        lsm(24, "2026-12-01T10:30:00.000Z", 2, "192.168.1.20"),
        lsm(25, "2026-12-01T12:00:00.000Z", 2, "10.0.0.5"),
    ]
    .concat();
    let p = parse_rdp(&xml);
    assert_eq!(p.len(), 2);
    assert_eq!(p[0].from.as_deref(), Some("192.168.1.20"));
    assert_eq!(p[0].account.as_deref(), Some("PC\\sylvain"));
    assert_eq!(p[0].ended_ms, Some(ms(2026, 12, 1, 10, 30, 0)));
    assert_eq!(p[1].from.as_deref(), Some("10.0.0.5"));
    assert_eq!(p[1].ended_ms, None, "still connected");
}

#[test]
fn live_from_processes() {
    let procs = [
        Proc {
            pid: 10,
            name: "TeamViewer.exe",
            command_line: "",
        },
        Proc {
            pid: 11,
            name: "TeamViewer_Desktop.exe",
            command_line: "",
        },
        Proc {
            pid: 12,
            name: "tv_x64.exe",
            command_line: "",
        },
        Proc {
            pid: 20,
            name: "rustdesk.exe",
            command_line: "rustdesk.exe --service",
        },
        Proc {
            pid: 21,
            name: "AnyDesk.exe",
            command_line: "",
        },
    ];
    let live = from_processes(&procs);
    assert_eq!(live.len(), 1, "an idle RustDesk service is not a session");
    assert_eq!(live[0].tool, Tool::TeamViewer);
    assert!(live[0].sure);
    assert_eq!(
        installed(&procs),
        vec![Tool::TeamViewer, Tool::AnyDesk, Tool::RustDesk]
    );
    let cm = [Proc {
        pid: 22,
        name: "rustdesk.exe",
        command_line: "\"rustdesk.exe\" --cm",
    }];
    assert_eq!(from_processes(&cm)[0].tool, Tool::RustDesk);
}

#[test]
fn live_from_sessions() {
    let sessions = [
        WinSession {
            id: 1,
            user: "sylvain".into(),
            rdp: false,
            active: true,
            ..Default::default()
        },
        WinSession {
            id: 2,
            user: "admin".into(),
            domain: "PC".into(),
            rdp: true,
            active: true,
            client_address: Some("192.168.1.20".into()),
            client_name: Some("LAPTOP-IT".into()),
        },
        // Disconnected: nobody is looking.
        WinSession {
            id: 3,
            user: "x".into(),
            rdp: true,
            active: false,
            ..Default::default()
        },
    ];
    let live = from_sessions(&sessions);
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].account.as_deref(), Some("PC\\admin"));
    assert_eq!(live[0].from.as_deref(), Some("LAPTOP-IT (192.168.1.20)"));
}

#[test]
fn ids_are_spaced() {
    assert_eq!(spaced_id("123456789"), "123 456 789");
    assert_eq!(spaced_id("1234567"), "1 234 567");
    assert_eq!(spaced_id("1234567890"), "1 234 567 890");
    assert_eq!(spaced_id("alias@ad"), "alias@ad");
}
