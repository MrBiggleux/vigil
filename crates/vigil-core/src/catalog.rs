//! A small encyclopedia of common processes, so cryptic executable names
//! (`MsMpEng.exe`, `vmmem`, `dwm.exe`…) become something a human recognises.
//!
//! Keys are the lowercase executable name without the `.exe` suffix.

use crate::model::Category;

pub struct KnownApp {
    pub key: &'static str,
    pub name: &'static str,
    pub category: Category,
    pub description: &'static str,
    pub tip: Option<&'static str>,
}

macro_rules! app {
    ($key:literal, $name:literal, $cat:ident, $desc:literal) => {
        KnownApp {
            key: $key,
            name: $name,
            category: Category::$cat,
            description: $desc,
            tip: None,
        }
    };
    ($key:literal, $name:literal, $cat:ident, $desc:literal, $tip:literal) => {
        KnownApp {
            key: $key,
            name: $name,
            category: Category::$cat,
            description: $desc,
            tip: Some($tip),
        }
    };
}

pub const KNOWN_APPS: &[KnownApp] = &[
    // Browsers
    app!("chrome", "Google Chrome", Browser,
        "Web browser. Each tab and extension runs in its own process, which is why you see many of them.",
        "Close tabs you are not using, or turn on Memory Saver in Chrome settings → Performance."),
    app!("msedge", "Microsoft Edge", Browser,
        "Web browser. Each tab and extension runs in its own process, which is why you see many of them.",
        "Turn on Sleeping Tabs (Settings → System and performance) so idle tabs give memory back."),
    app!("msedgewebview2", "Edge WebView2", Browser,
        "A built-in mini browser that other apps (Teams, Outlook, widgets…) use to draw their interface.",
        "Its usage really belongs to the app hosting it — look at Teams or Outlook first."),
    app!("firefox", "Mozilla Firefox", Browser,
        "Web browser. Splits tabs across several processes for stability.",
        "Type about:processes in the address bar to see which tab is the heaviest."),
    app!("brave", "Brave", Browser, "Web browser based on Chromium."),
    app!("opera", "Opera", Browser, "Web browser based on Chromium."),
    // Communication
    app!("ms-teams", "Microsoft Teams", Communication,
        "Chat and meetings. Built on web technologies, so it behaves a lot like a browser.",
        "Teams often holds 1–2 GB. Fully quitting and restarting it once a day releases memory it no longer needs."),
    app!("teams", "Microsoft Teams (classic)", Communication,
        "Chat and meetings, previous generation.",
        "Classic Teams is heavier than the new one — switching to new Teams usually saves memory."),
    app!("slack", "Slack", Communication, "Team chat, built on web technologies (Electron)."),
    app!("zoom", "Zoom", Communication, "Video meetings. Video encoding is processor-hungry during calls."),
    app!("discord", "Discord", Communication, "Voice and text chat, built on web technologies."),
    app!("outlook", "Microsoft Outlook (classic)", Office,
        "Email and calendar. Indexes and syncs your mailbox in the background.",
        "Large mailboxes and many shared calendars make Outlook slower — archiving old mail helps."),
    app!("olk", "Microsoft Outlook (new)", Office, "Email and calendar, web-based version."),
    // Office
    app!("winword", "Microsoft Word", Office, "Word processor."),
    app!("excel", "Microsoft Excel", Office,
        "Spreadsheets. Big workbooks with many formulas recalculate on the processor.",
        "Switch calculation to manual (Formulas → Calculation Options) while editing very large workbooks."),
    app!("powerpnt", "Microsoft PowerPoint", Office, "Presentations."),
    app!("onenote", "Microsoft OneNote", Office, "Note taking."),
    app!("onedrive", "Microsoft OneDrive", Background,
        "Keeps your files in sync with the cloud. Busy while uploading or downloading.",
        "If it is busy for a long time, pause syncing during heavy work from its tray icon."),
    // Development
    app!("code", "Visual Studio Code", Development,
        "Code editor. Extensions and language servers each add their own processes.",
        "Disable extensions you do not need for this workspace — each one costs memory."),
    app!("devenv", "Visual Studio", Development,
        "Full IDE. Loading large solutions and background analysis use a lot of memory.",
        "Turn off full-solution analysis and close unused tool windows for large solutions."),
    app!("servicehub.roslyncodeanalysisservice", "Roslyn code analysis", Development,
        "Visual Studio's C# analyzer, running in the background as you type."),
    app!("servicehub.host.dotnet.x64", "Visual Studio service host", Development,
        "Background helper for Visual Studio features."),
    app!("msbuild", "MSBuild", Development, "Builds .NET projects. Short spikes during builds are expected."),
    app!("vbcscompiler", "C# compiler server", Development,
        "Keeps the C# compiler warm between builds so builds start faster."),
    app!("dotnet", ".NET host", Development, "Runs .NET applications, tools and builds."),
    app!("node", "Node.js", Development,
        "Runs JavaScript tools: dev servers, Angular/React builds, language servers…",
        "Several dev servers left running (ng serve, vite…) each keep their memory — stop the ones you are done with."),
    app!("java", "Java", Development, "Runs Java applications."),
    app!("idea64", "IntelliJ IDEA", Development, "JetBrains IDE."),
    app!("rider64", "JetBrains Rider", Development, "JetBrains .NET IDE."),
    app!("sqlservr", "SQL Server", Development,
        "Database engine. By design it keeps as much memory as it is allowed to, for caching.",
        "On a workstation, cap it with 'max server memory' so it leaves room for everything else."),
    app!("ssms", "SQL Server Management Studio", Development, "Database management tool."),
    app!("docker desktop", "Docker Desktop", Development, "Container tooling interface."),
    app!("vmmem", "Virtual machines (WSL / Docker)", Development,
        "Memory and processor used by a Linux virtual machine — WSL or Docker Desktop.",
        "Limit it with a .wslconfig file (memory=4GB), or run 'wsl --shutdown' when you are done."),
    app!("vmmemwsl", "WSL virtual machine", Development,
        "Memory and processor used by the Windows Subsystem for Linux.",
        "Limit it with a .wslconfig file (memory=4GB), or run 'wsl --shutdown' when you are done."),
    app!("git", "Git", Development, "Version control."),
    // Security
    app!("msmpeng", "Microsoft Defender Antivirus", Security,
        "Scans files as they are opened or written. Builds and package installs trigger lots of scanning.",
        "If it is busy during builds, ask IT whether your source and package folders can be excluded from real-time scanning."),
    app!("mpdefendercoreservice", "Defender core service", Security, "Part of Microsoft Defender."),
    app!("nissrv", "Defender network inspection", Security, "Inspects network traffic for threats."),
    app!("securityhealthservice", "Windows Security", Security, "Reports the health of your protections."),
    // Media
    app!("spotify", "Spotify", Media, "Music streaming."),
    app!("vlc", "VLC", Media, "Media player."),
    // Windows itself
    app!("system", "Windows kernel", System,
        "The core of Windows, including drivers. High usage usually points to a driver or heavy disk activity."),
    app!("registry", "Windows registry", System, "Holds Windows' configuration database in memory."),
    app!("memory compression", "Memory compression", System,
        "Windows squeezes rarely used memory here instead of writing it to disk. Large values mean RAM is tight.",
        "This is a symptom, not a cause: free memory elsewhere and it will shrink on its own."),
    app!("svchost", "Windows services", System,
        "A shared container that runs dozens of Windows services (updates, networking, audio…)."),
    app!("dwm", "Desktop Window Manager", System,
        "Draws everything you see on screen, including transparency and animations.",
        "Many high-resolution monitors or a lot of animated content increase its work."),
    app!("explorer", "Windows Explorer", System, "The taskbar, Start menu and file windows."),
    app!("searchindexer", "Windows Search indexer", Background,
        "Builds an index of your files so search is fast. Busy after many files change.",
        "It slows down automatically when you are active; let it finish, or exclude large build folders in Indexing Options."),
    app!("searchhost", "Windows Search", System, "The search box interface."),
    app!("csrss", "Client/Server Runtime", System, "Essential Windows process — do not end it."),
    app!("lsass", "Local Security Authority", System, "Handles sign-in and security policies — do not end it."),
    app!("wininit", "Windows start-up", System, "Essential Windows process."),
    app!("winlogon", "Windows logon", System, "Handles signing in and locking the screen."),
    app!("services", "Services controller", System, "Starts and stops Windows services."),
    app!("smss", "Session manager", System, "Essential Windows process."),
    app!("audiodg", "Windows audio engine", System, "Mixes and processes sound."),
    app!("tiworker", "Windows Update installer", Background,
        "Installs Windows updates. Can be heavy for a while after updates download.",
        "Let it finish — it stops on its own once updates are installed."),
    app!("wmiprvse", "WMI provider host", System,
        "Answers system-information queries from other programs (management tools, monitoring agents)."),
    app!("runtimebroker", "Runtime broker", System, "Checks permissions for Store apps."),
    app!("textinputhost", "Text input", System, "Touch keyboard, emoji panel and input methods."),
    app!("startmenuexperiencehost", "Start menu", System, "The Start menu."),
    app!("shellexperiencehost", "Shell experience", System, "Notification centre, clock and other taskbar pop-ups."),
    app!("ctfmon", "Text services", System, "Keyboard layouts and input methods."),
    app!("conhost", "Console host", System, "Hosts command-line windows."),
    app!("widgets", "Windows widgets", Background, "The widgets board."),
    app!("phoneexperiencehost", "Phone Link", Background, "Connects your phone to Windows."),
];

/// Looks up a process by its executable name (`"MsMpEng.exe"`, `"chrome"`…).
pub fn lookup(exe_name: &str) -> Option<&'static KnownApp> {
    let key = normalize(exe_name);
    KNOWN_APPS.iter().find(|app| app.key == key)
}

/// `"MsMpEng.exe"` → `"msmpeng"`.
pub fn normalize(exe_name: &str) -> String {
    let lower = exe_name.trim().to_lowercase();
    lower
        .strip_suffix(".exe")
        .map(str::to_owned)
        .unwrap_or(lower)
}

/// Best-effort display name for something we do not know: `"my-tool.exe"` → `"my-tool"`.
pub fn fallback_name(exe_name: &str) -> String {
    let trimmed = exe_name.trim();
    let stem = trimmed
        .strip_suffix(".exe")
        .or_else(|| trimmed.strip_suffix(".EXE"))
        .unwrap_or(trimmed);
    let mut chars = stem.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Unknown".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_known_apps_case_insensitively() {
        assert_eq!(
            lookup("MsMpEng.exe").unwrap().name,
            "Microsoft Defender Antivirus"
        );
        assert_eq!(lookup("chrome").unwrap().category, Category::Browser);
        assert!(lookup("definitely-not-a-thing.exe").is_none());
    }

    #[test]
    fn keys_are_normalized_and_unique() {
        let mut keys: Vec<_> = KNOWN_APPS.iter().map(|a| a.key).collect();
        for key in &keys {
            assert_eq!(*key, normalize(key), "catalog key {key} is not normalized");
        }
        keys.sort_unstable();
        let before = keys.len();
        keys.dedup();
        assert_eq!(before, keys.len(), "duplicate catalog key");
    }

    #[test]
    fn builds_fallback_names() {
        assert_eq!(fallback_name("my-tool.exe"), "My-tool");
        assert_eq!(fallback_name(""), "Unknown");
    }
}
