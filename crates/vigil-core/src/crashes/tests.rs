use super::*;

const T0: u64 = 1_763_500_000_000; // 2025-11-18, a fixed "now"

fn iso(ms: u64) -> String {
    // Only used with whole seconds, near T0: build from eventlog's own parser in reverse.
    let secs = ms / 1000;
    let days = secs / 86_400;
    let rem = secs % 86_400;
    // 2025-11-18 is day 20410 since the epoch.
    let day_of_month = 18 + (days as i64 - 20_410);
    format!(
        "2025-11-{day_of_month:02}T{:02}:{:02}:{:02}.0000000Z",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    )
}

fn event(provider: &str, id: u32, at: u64, data: &str) -> String {
    format!(
        "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='{provider}' Guid='{{x}}'/><EventID Qualifiers='0'>{id}</EventID><TimeCreated SystemTime='{}'/><Computer>SECRET-PC</Computer></System><EventData>{data}</EventData></Event>",
        iso(at)
    )
}

fn kp41(at: u64, code: u32, button: &str) -> String {
    event(
        "Microsoft-Windows-Kernel-Power",
        41,
        at,
        &format!("<Data Name='BugcheckCode'>{code}</Data><Data Name='BugcheckParameter1'>0x3</Data><Data Name='BugcheckParameter2'>0xffffa0</Data><Data Name='BugcheckParameter3'>0x0</Data><Data Name='BugcheckParameter4'>0x0</Data><Data Name='SleepInProgress'>0</Data><Data Name='PowerButtonTimestamp'>{button}</Data>"),
    )
}

const H: u64 = 3_600_000;

fn logs() -> Logs {
    let crash1 = T0 - 2 * H; // blue screen 0x9F
    let crash2 = T0 - 3 * 24 * H; // sudden stop
    Logs {
        crashes: [
            kp41(crash1, 159, "0"),
            event(
                "Microsoft-Windows-WER-SystemErrorReporting",
                1001,
                crash1 + 40_000,
                "<Data Name='param1'>0x0000009f (0x0000000000000003, 0xffffa0, 0x0, 0x0)</Data><Data Name='param2'>C:\\Windows\\MEMORY.DMP</Data><Data Name='param3'>abc</Data>",
            ),
            kp41(crash2, 0, "0"),
        ]
        .concat(),
        clues: [
            // A graphics reset 10 min before the blue screen, twice.
            event("Display", 4101, crash1 - 10 * 60_000, "<Data>nvlddmkm</Data>"),
            event("Display", 4101, crash1 - 8 * 60_000, "<Data>nvlddmkm</Data>"),
            // A driver installed the day before.
            format!(
                "<Event xmlns='x'><System><Provider Name='Microsoft-Windows-UserPnp'/><EventID>20001</EventID><TimeCreated SystemTime='{}'/></System><UserData><InstallDeviceID><DriverName>oem42.inf</DriverName><DriverVersion>32.0.15.6094</DriverVersion><DriverProvider>NVIDIA</DriverProvider><DeviceInstanceID>PCI\\VEN_10DE&amp;SERIAL123</DeviceInstanceID><DriverDescription>NVIDIA GeForce RTX 4060 Laptop GPU</DriverDescription></InstallDeviceID></UserData></Event>",
                iso(crash1 - 20 * H)
            ),
            // Throttling just before the sudden stop.
            event("Microsoft-Windows-Kernel-Processor-Power", 37, crash2 - 5 * 60_000, "<Data>0</Data>"),
            // A corrected processor error, weeks before.
            event("Microsoft-Windows-WHEA-Logger", 19, T0 - 20 * 24 * H, ""),
        ]
        .concat(),
        apps: [
            event("Application Error", 1000, T0 - H, "<Data>Teams.exe</Data><Data>1.0</Data><Data>0</Data><Data>C:\\Windows\\System32\\KERNELBASE.dll</Data>"),
            event("Application Error", 1000, T0 - 5 * H, "<Data>Teams.exe</Data><Data>1.0</Data><Data>0</Data><Data>KERNELBASE.dll</Data>"),
            event("Application Hang", 1002, T0 - 6 * H, "<Data>C:\\Program Files\\Outlook\\OUTLOOK.EXE</Data>"),
        ]
        .concat(),
        readable: true,
    }
}

#[test]
fn a_blue_screen_logged_twice_is_one_incident() {
    let f = parse(&logs(), &|t| Some(t - 3 * 60_000));
    assert_eq!(f.incidents.len(), 2);
    let blue = &f.incidents[0];
    assert_eq!(blue.kind, IncidentKind::BlueScreen);
    assert_eq!(blue.stop_code, Some(0x9F));
    assert!(blue.dump);
    assert_eq!(blue.params.len(), 4);
    assert_eq!(blue.last_alive_ms, Some(blue.logged_ms - 3 * 60_000));
    assert_eq!(f.incidents[1].kind, IncidentKind::SuddenStop);
    assert_eq!(f.incidents[1].stop_code, None);
}

#[test]
fn clues_are_merged_and_named() {
    let f = parse(&logs(), &|_| None);
    let resets: Vec<_> = f
        .clues
        .iter()
        .filter(|c| c.kind == ClueKind::GraphicsReset)
        .collect();
    assert_eq!(resets.len(), 1);
    assert_eq!(resets[0].count, 2);
    let driver = f
        .clues
        .iter()
        .find(|c| c.kind == ClueKind::DriverInstalled)
        .unwrap();
    let what = driver.what.as_deref().unwrap();
    assert!(what.contains("NVIDIA GeForce RTX 4060") && what.contains("32.0.15.6094"));
    assert!(!what.contains("SERIAL"), "no device instance id");
}

#[test]
fn apps_are_counted_without_paths() {
    let f = parse(&logs(), &|_| None);
    let teams = f.apps.iter().find(|a| a.app == "Teams.exe").unwrap();
    assert_eq!((teams.crashes, teams.hangs), (2, 0));
    assert_eq!(teams.module.as_deref(), Some("KERNELBASE.dll"));
    assert!(f
        .apps
        .iter()
        .any(|a| a.app == "OUTLOOK.EXE" && a.hangs == 1));
}

#[test]
fn the_reading_points_to_the_graphics_driver() {
    let f = parse(&logs(), &|t| Some(t - 3 * 60_000));
    let r = assess(&f, &|_| None, T0);
    assert_eq!(r.verdict, Verdict::Problem); // two crashes in a week
    let blue = &r.incidents[0];
    assert!(blue
        .code
        .as_deref()
        .unwrap()
        .starts_with("DRIVER_POWER_STATE_FAILURE"));
    assert_eq!(blue.causes[0], Cause::Driver);
    assert!(blue.clues.iter().any(|c| c.kind == ClueKind::GraphicsReset));
    assert!(blue
        .clues
        .iter()
        .any(|c| c.kind == ClueKind::DriverInstalled));
    // The sudden stop: power, heat, hardware — and the throttling before it.
    let stop = &r.incidents[1];
    assert!(stop.causes.contains(&Cause::Heat));
    assert!(stop.clues.iter().any(|c| c.kind == ClueKind::Throttled));
    assert!(!r.suspects.is_empty());
    assert_eq!(r.suspects[0].score, 100);
}

#[test]
fn no_crash_is_good_news() {
    let mut l = logs();
    l.crashes.clear();
    let f = parse(&l, &|_| None);
    let r = assess(&f, &|_| None, T0);
    assert_eq!(r.verdict, Verdict::Good);
    assert!(r.suspects.is_empty());
    assert!(r.summary.contains("Teams.exe"));
}

#[test]
fn the_dossier_says_what_matters_and_nothing_private() {
    let f = parse(&logs(), &|t| Some(t - 3 * 60_000));
    let load = LoadBefore {
        last_ms: T0 - 2 * H - 4 * 60_000,
        cpu_max: 97.0,
        memory_max: 81.0,
        commit_max: Some(70.0),
        apps: vec![("Google Chrome".into(), 2100, 12.0)],
    };
    let r = assess(
        &f,
        &|t| (t + 10 * 60_000 > T0 - 2 * H).then(|| load.clone()),
        T0,
    );
    let text = dossier(
        &r,
        &f,
        &|ms| format!("t{}", ms / 1000),
        &["Graphics driver: NVIDIA 32.0.15.6094".into()],
    );
    assert!(text.contains("0x0000009F DRIVER_POWER_STATE_FAILURE"));
    assert!(text.contains("graphics driver timeout and recovery (TDR) (×2)"));
    assert!(text.contains("processor up to 97%"));
    assert!(text.contains("Teams.exe: 2 crash(es)"));
    assert!(text.contains("faulting module KERNELBASE.dll"));
    assert!(text.contains("Graphics driver: NVIDIA"));
    for private in ["SECRET-PC", "C:\\", "MEMORY.DMP", "SERIAL"] {
        assert!(!text.contains(private), "{private} leaked:\n{text}");
    }
}

#[test]
fn stop_codes_parse_in_every_spelling() {
    assert_eq!(parse_code("159"), Some(0x9F));
    assert_eq!(parse_code("0x9f"), Some(0x9F));
    assert_eq!(parse_code("0x00000124 (0x0, 0x1)"), Some(0x124));
    assert_eq!(parse_code("0xc000021a"), Some(0xC000021A));
    assert!(stop_code(0x124).is_some());
    assert_eq!(hex(0x9F), "0x0000009F");
}
