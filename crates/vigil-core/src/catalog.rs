//! A small encyclopedia of common processes, so cryptic executable names
//! (`MsMpEng.exe`, `vmmem`, `dwm.exe`…) become something a human recognises.
//!
//! Keys are the lowercase executable name without the `.exe` suffix.

use crate::model::Category;

pub struct KnownApp {
    pub key: &'static str,
    /// English display name (product names are the same in every language).
    pub name: &'static str,
    pub category: Category,
    /// English, then French.
    pub description: [&'static str; 2],
    /// English, then French.
    pub tip: Option<[&'static str; 2]>,
}

impl KnownApp {
    /// The display name in the current language.
    pub fn display_name(&self) -> &'static str {
        if crate::i18n::is_fr() {
            french_name(self.key).unwrap_or(self.name)
        } else {
            self.name
        }
    }

    /// The description in the current language.
    pub fn description(&self) -> &'static str {
        pick(self.description)
    }

    /// The tip in the current language, if any.
    pub fn tip(&self) -> Option<&'static str> {
        self.tip.map(pick)
    }
}

fn pick(texts: [&'static str; 2]) -> &'static str {
    crate::tr!(texts[0], texts[1])
}

macro_rules! app {
    ($key:literal, $name:literal, $cat:ident, [$desc:literal, $desc_fr:literal]) => {
        KnownApp {
            key: $key,
            name: $name,
            category: Category::$cat,
            description: [$desc, $desc_fr],
            tip: None,
        }
    };
    ($key:literal, $name:literal, $cat:ident, [$desc:literal, $desc_fr:literal], [$tip:literal, $tip_fr:literal]) => {
        KnownApp {
            key: $key,
            name: $name,
            category: Category::$cat,
            description: [$desc, $desc_fr],
            tip: Some([$tip, $tip_fr]),
        }
    };
}

const SAME_BROWSER: [&str; 2] = [
    "Web browser. Each tab and extension runs in its own process, which is why you see many of them.",
    "Navigateur web. Chaque onglet et chaque extension tourne dans son propre processus, d'où leur grand nombre.",
];

pub const KNOWN_APPS: &[KnownApp] = &[
    // Browsers
    KnownApp {
        key: "chrome",
        name: "Google Chrome",
        category: Category::Browser,
        description: SAME_BROWSER,
        tip: Some([
            "Close tabs you are not using, or turn on Memory Saver in Chrome settings → Performance.",
            "Fermez les onglets inutilisés, ou activez l'économiseur de mémoire dans les paramètres de Chrome → Performances.",
        ]),
    },
    KnownApp {
        key: "msedge",
        name: "Microsoft Edge",
        category: Category::Browser,
        description: SAME_BROWSER,
        tip: Some([
            "Turn on Sleeping Tabs (Settings → System and performance) so idle tabs give memory back.",
            "Activez les onglets en veille (Paramètres → Système et performances) pour que les onglets inactifs rendent leur mémoire.",
        ]),
    },
    app!("msedgewebview2", "Edge WebView2", Browser,
        ["A built-in mini browser that other apps (Teams, Outlook, widgets…) use to draw their interface.",
         "Un mini-navigateur intégré que d'autres applications (Teams, Outlook, widgets…) utilisent pour afficher leur interface."],
        ["Its usage really belongs to the app hosting it — look at Teams or Outlook first.",
         "Sa consommation revient en réalité à l'application qui l'héberge\u{202f}: regardez d'abord du côté de Teams ou d'Outlook."]),
    app!("firefox", "Mozilla Firefox", Browser,
        ["Web browser. Splits tabs across several processes for stability.",
         "Navigateur web. Répartit les onglets sur plusieurs processus pour plus de stabilité."],
        ["Type about:processes in the address bar to see which tab is the heaviest.",
         "Tapez about:processes dans la barre d'adresse pour voir quel onglet est le plus lourd."]),
    app!("brave", "Brave", Browser, ["Web browser based on Chromium.", "Navigateur web basé sur Chromium."]),
    app!("opera", "Opera", Browser, ["Web browser based on Chromium.", "Navigateur web basé sur Chromium."]),
    // Communication
    app!("ms-teams", "Microsoft Teams", Communication,
        ["Chat and meetings. Built on web technologies, so it behaves a lot like a browser.",
         "Conversations et réunions. Construit avec des technologies web, il se comporte beaucoup comme un navigateur."],
        ["Teams often holds 1–2 GB. Fully quitting and restarting it once a day releases memory it no longer needs.",
         "Teams occupe souvent 1 à 2 Go. Le quitter complètement et le relancer une fois par jour libère la mémoire dont il n'a plus besoin."]),
    app!("teams", "Microsoft Teams (classic)", Communication,
        ["Chat and meetings, previous generation.",
         "Conversations et réunions, ancienne génération."],
        ["Classic Teams is heavier than the new one — switching to new Teams usually saves memory.",
         "Teams classique est plus lourd que le nouveau\u{202f}: passer au nouveau Teams économise généralement de la mémoire."]),
    app!("slack", "Slack", Communication,
        ["Team chat, built on web technologies (Electron).",
         "Messagerie d'équipe, construite avec des technologies web (Electron)."]),
    app!("zoom", "Zoom", Communication,
        ["Video meetings. Video encoding is processor-hungry during calls.",
         "Réunions vidéo. L'encodage vidéo est gourmand en processeur pendant les appels."]),
    app!("discord", "Discord", Communication,
        ["Voice and text chat, built on web technologies.",
         "Discussions vocales et écrites, construites avec des technologies web."]),
    app!("outlook", "Microsoft Outlook (classic)", Office,
        ["Email and calendar. Indexes and syncs your mailbox in the background.",
         "Messagerie et calendrier. Indexe et synchronise votre boîte aux lettres en arrière-plan."],
        ["Large mailboxes and many shared calendars make Outlook slower — archiving old mail helps.",
         "Une grosse boîte aux lettres et de nombreux calendriers partagés ralentissent Outlook\u{202f}: archiver les anciens messages aide."]),
    app!("olk", "Microsoft Outlook (new)", Office,
        ["Email and calendar, web-based version.",
         "Messagerie et calendrier, version web."]),
    // Office
    app!("winword", "Microsoft Word", Office, ["Word processor.", "Traitement de texte."]),
    app!("excel", "Microsoft Excel", Office,
        ["Spreadsheets. Big workbooks with many formulas recalculate on the processor.",
         "Tableur. Les gros classeurs pleins de formules sont recalculés par le processeur."],
        ["Switch calculation to manual (Formulas → Calculation Options) while editing very large workbooks.",
         "Passez le calcul en manuel (Formules → Options de calcul) pendant la modification de très gros classeurs."]),
    app!("powerpnt", "Microsoft PowerPoint", Office, ["Presentations.", "Présentations."]),
    app!("onenote", "Microsoft OneNote", Office, ["Note taking.", "Prise de notes."]),
    app!("onedrive", "Microsoft OneDrive", Background,
        ["Keeps your files in sync with the cloud. Busy while uploading or downloading.",
         "Synchronise vos fichiers avec le cloud. Occupé pendant les envois et les téléchargements."],
        ["If it is busy for a long time, pause syncing during heavy work from its tray icon.",
         "S'il reste occupé longtemps, suspendez la synchronisation pendant les travaux lourds depuis son icône de la zone de notification."]),
    // Development
    app!("code", "Visual Studio Code", Development,
        ["Code editor. Extensions and language servers each add their own processes.",
         "Éditeur de code. Les extensions et les serveurs de langage ajoutent chacun leurs propres processus."],
        ["Disable extensions you do not need for this workspace — each one costs memory.",
         "Désactivez les extensions inutiles pour cet espace de travail\u{202f}: chacune coûte de la mémoire."]),
    app!("devenv", "Visual Studio", Development,
        ["Full IDE. Loading large solutions and background analysis use a lot of memory.",
         "Environnement de développement complet. Le chargement de grosses solutions et l'analyse en arrière-plan consomment beaucoup de mémoire."],
        ["Turn off full-solution analysis and close unused tool windows for large solutions.",
         "Désactivez l'analyse de la solution complète et fermez les fenêtres d'outils inutilisées pour les grosses solutions."]),
    app!("servicehub.roslyncodeanalysisservice", "Roslyn code analysis", Development,
        ["Visual Studio's C# analyzer, running in the background as you type.",
         "L'analyseur C# de Visual Studio, qui tourne en arrière-plan pendant que vous tapez."]),
    app!("servicehub.host.dotnet.x64", "Visual Studio service host", Development,
        ["Background helper for Visual Studio features.",
         "Assistant d'arrière-plan pour les fonctions de Visual Studio."]),
    app!("msbuild", "MSBuild", Development,
        ["Builds .NET projects. Short spikes during builds are expected.",
         "Compile les projets .NET. De courts pics pendant les compilations sont normaux."]),
    app!("vbcscompiler", "C# compiler server", Development,
        ["Keeps the C# compiler warm between builds so builds start faster.",
         "Garde le compilateur C# prêt entre deux compilations pour qu'elles démarrent plus vite."]),
    app!("dotnet", ".NET host", Development,
        ["Runs .NET applications, tools and builds.",
         "Exécute les applications, outils et compilations .NET."]),
    app!("node", "Node.js", Development,
        ["Runs JavaScript tools: dev servers, Angular/React builds, language servers…",
         "Exécute des outils JavaScript\u{202f}: serveurs de développement, compilations Angular/React, serveurs de langage…"],
        ["Several dev servers left running (ng serve, vite…) each keep their memory — stop the ones you are done with.",
         "Chaque serveur de développement resté ouvert (ng serve, vite…) garde sa mémoire\u{202f}: arrêtez ceux dont vous n'avez plus besoin."]),
    app!("java", "Java", Development, ["Runs Java applications.", "Exécute des applications Java."]),
    app!("idea64", "IntelliJ IDEA", Development, ["JetBrains IDE.", "Environnement de développement JetBrains."]),
    app!("rider64", "JetBrains Rider", Development, ["JetBrains .NET IDE.", "Environnement de développement .NET de JetBrains."]),
    app!("sqlservr", "SQL Server", Development,
        ["Database engine. By design it keeps as much memory as it is allowed to, for caching.",
         "Moteur de base de données. Par conception, il garde autant de mémoire qu'on le lui permet, pour son cache."],
        ["On a workstation, cap it with 'max server memory' so it leaves room for everything else.",
         "Sur un poste de travail, plafonnez-le avec « max server memory » pour qu'il laisse de la place au reste."]),
    app!("ssms", "SQL Server Management Studio", Development,
        ["Database management tool.", "Outil de gestion de bases de données."]),
    app!("docker desktop", "Docker Desktop", Development,
        ["Container tooling interface.", "Interface des outils de conteneurs."]),
    app!("vmmem", "Virtual machines (WSL / Docker)", Development,
        ["Memory and processor used by a Linux virtual machine — WSL or Docker Desktop.",
         "Mémoire et processeur utilisés par une machine virtuelle Linux (WSL ou Docker Desktop)."],
        ["Limit it with a .wslconfig file (memory=4GB), or run 'wsl --shutdown' when you are done.",
         "Limitez-la avec un fichier .wslconfig (memory=4GB), ou lancez « wsl --shutdown » quand vous avez terminé."]),
    app!("vmmemwsl", "WSL virtual machine", Development,
        ["Memory and processor used by the Windows Subsystem for Linux.",
         "Mémoire et processeur utilisés par le Sous-système Windows pour Linux (WSL)."],
        ["Limit it with a .wslconfig file (memory=4GB), or run 'wsl --shutdown' when you are done.",
         "Limitez-la avec un fichier .wslconfig (memory=4GB), ou lancez « wsl --shutdown » quand vous avez terminé."]),
    app!("git", "Git", Development, ["Version control.", "Gestion de versions."]),
    // Security
    app!("msmpeng", "Microsoft Defender Antivirus", Security,
        ["Scans files as they are opened or written. Builds and package installs trigger lots of scanning.",
         "Analyse les fichiers à leur ouverture ou à leur écriture. Les compilations et les installations de paquets déclenchent beaucoup d'analyses."],
        ["If it is busy during builds, ask IT whether your source and package folders can be excluded from real-time scanning.",
         "S'il est très occupé pendant les compilations, demandez à votre service informatique si vos dossiers de sources et de paquets peuvent être exclus de l'analyse en temps réel."]),
    app!("mpdefendercoreservice", "Defender core service", Security,
        ["Part of Microsoft Defender.", "Composant de Microsoft Defender."]),
    app!("nissrv", "Defender network inspection", Security,
        ["Inspects network traffic for threats.", "Inspecte le trafic réseau à la recherche de menaces."]),
    app!("securityhealthservice", "Windows Security", Security,
        ["Reports the health of your protections.", "Indique l'état de vos protections."]),
    // Media
    app!("spotify", "Spotify", Media, ["Music streaming.", "Musique en streaming."]),
    app!("vlc", "VLC", Media, ["Media player.", "Lecteur multimédia."]),
    // Windows itself
    app!("system", "Windows kernel", System,
        ["The core of Windows, including drivers. High usage usually points to a driver or heavy disk activity.",
         "Le cœur de Windows, pilotes compris. Une forte consommation vient en général d'un pilote ou d'une grosse activité du disque."]),
    app!("registry", "Windows registry", System,
        ["Holds Windows' configuration database in memory.",
         "Garde en mémoire la base de configuration de Windows."]),
    app!("memory compression", "Memory compression", System,
        ["Windows squeezes rarely used memory here instead of writing it to disk. Large values mean RAM is tight.",
         "Windows y compresse la mémoire peu utilisée au lieu de l'écrire sur le disque. Une valeur élevée signifie que la mémoire vive est juste."],
        ["This is a symptom, not a cause: free memory elsewhere and it will shrink on its own.",
         "C'est un symptôme, pas une cause\u{202f}: libérez de la mémoire ailleurs et elle diminuera d'elle-même."]),
    app!("svchost", "Windows services", System,
        ["A shared container that runs dozens of Windows services (updates, networking, audio…).",
         "Un conteneur partagé qui fait tourner des dizaines de services Windows (mises à jour, réseau, son…)."]),
    app!("dwm", "Desktop Window Manager", System,
        ["Draws everything you see on screen, including transparency and animations.",
         "Dessine tout ce que vous voyez à l'écran, transparences et animations comprises."],
        ["Many high-resolution monitors or a lot of animated content increase its work.",
         "Plusieurs écrans haute résolution ou beaucoup de contenu animé augmentent son travail."]),
    app!("explorer", "Windows Explorer", System,
        ["The taskbar, Start menu and file windows.",
         "La barre des tâches, le menu Démarrer et les fenêtres de fichiers."]),
    app!("searchindexer", "Windows Search indexer", Background,
        ["Builds an index of your files so search is fast. Busy after many files change.",
         "Construit un index de vos fichiers pour que la recherche soit rapide. Occupé après de nombreuses modifications de fichiers."],
        ["It slows down automatically when you are active; let it finish, or exclude large build folders in Indexing Options.",
         "Il ralentit de lui-même quand vous êtes actif. Laissez-le finir, ou excluez les gros dossiers de compilation dans les Options d'indexation."]),
    app!("searchhost", "Windows Search", System, ["The search box interface.", "L'interface de la zone de recherche."]),
    app!("csrss", "Client/Server Runtime", System,
        ["Essential Windows process — do not end it.", "Processus essentiel de Windows\u{202f}: ne l'arrêtez pas."]),
    app!("lsass", "Local Security Authority", System,
        ["Handles sign-in and security policies — do not end it.",
         "Gère la connexion et les stratégies de sécurité\u{202f}: ne l'arrêtez pas."]),
    app!("wininit", "Windows start-up", System, ["Essential Windows process.", "Processus essentiel de Windows."]),
    app!("winlogon", "Windows logon", System,
        ["Handles signing in and locking the screen.", "Gère l'ouverture de session et le verrouillage de l'écran."]),
    app!("services", "Services controller", System,
        ["Starts and stops Windows services.", "Démarre et arrête les services Windows."]),
    app!("smss", "Session manager", System, ["Essential Windows process.", "Processus essentiel de Windows."]),
    app!("audiodg", "Windows audio engine", System, ["Mixes and processes sound.", "Mixe et traite le son."]),
    app!("tiworker", "Windows Update installer", Background,
        ["Installs Windows updates. Can be heavy for a while after updates download.",
         "Installe les mises à jour de Windows. Peut être lourd un moment après leur téléchargement."],
        ["Let it finish — it stops on its own once updates are installed.",
         "Laissez-le finir\u{202f}: il s'arrête de lui-même une fois les mises à jour installées."]),
    app!("wmiprvse", "WMI provider host", System,
        ["Answers system-information queries from other programs (management tools, monitoring agents).",
         "Répond aux demandes d'informations système d'autres programmes (outils de gestion, agents de surveillance)."]),
    app!("runtimebroker", "Runtime broker", System,
        ["Checks permissions for Store apps.", "Vérifie les autorisations des applications du Store."]),
    app!("textinputhost", "Text input", System,
        ["Touch keyboard, emoji panel and input methods.", "Clavier tactile, panneau des emojis et méthodes de saisie."]),
    app!("startmenuexperiencehost", "Start menu", System, ["The Start menu.", "Le menu Démarrer."]),
    app!("shellexperiencehost", "Shell experience", System,
        ["Notification centre, clock and other taskbar pop-ups.",
         "Centre de notifications, horloge et autres fenêtres de la barre des tâches."]),
    app!("ctfmon", "Text services", System,
        ["Keyboard layouts and input methods.", "Dispositions de clavier et méthodes de saisie."]),
    app!("conhost", "Console host", System, ["Hosts command-line windows.", "Héberge les fenêtres de ligne de commande."]),
    app!("widgets", "Windows widgets", Background, ["The widgets board.", "Le tableau des widgets."]),
    app!("phoneexperiencehost", "Phone Link", Background,
        ["Connects your phone to Windows.", "Relie votre téléphone à Windows."]),
];

/// French names for the entries whose name is not a product name.
fn french_name(key: &str) -> Option<&'static str> {
    Some(match key {
        "teams" => "Microsoft Teams (classique)",
        "outlook" => "Microsoft Outlook (classique)",
        "olk" => "Microsoft Outlook (nouveau)",
        "servicehub.roslyncodeanalysisservice" => "Analyse de code Roslyn",
        "servicehub.host.dotnet.x64" => "Hôte de services Visual Studio",
        "vbcscompiler" => "Serveur du compilateur C#",
        "dotnet" => "Hôte .NET",
        "vmmem" => "Machines virtuelles (WSL / Docker)",
        "vmmemwsl" => "Machine virtuelle WSL",
        "msmpeng" => "Antivirus Microsoft Defender",
        "mpdefendercoreservice" => "Service principal de Defender",
        "nissrv" => "Inspection réseau de Defender",
        "securityhealthservice" => "Sécurité Windows",
        "system" => "Noyau Windows",
        "registry" => "Registre Windows",
        "memory compression" => "Compression de la mémoire",
        "svchost" => "Services Windows",
        "dwm" => "Gestionnaire de fenêtres du Bureau",
        "explorer" => "Explorateur Windows",
        "searchindexer" => "Indexeur de Windows Search",
        "searchhost" => "Recherche Windows",
        "csrss" => "Processus d'exécution client-serveur",
        "lsass" => "Autorité de sécurité locale",
        "wininit" => "Démarrage de Windows",
        "winlogon" => "Ouverture de session Windows",
        "services" => "Contrôleur de services",
        "smss" => "Gestionnaire de session",
        "audiodg" => "Moteur audio Windows",
        "tiworker" => "Installateur de Windows Update",
        "wmiprvse" => "Hôte du fournisseur WMI",
        "textinputhost" => "Saisie de texte",
        "startmenuexperiencehost" => "Menu Démarrer",
        "shellexperiencehost" => "Interface de Windows",
        "ctfmon" => "Services de texte",
        "conhost" => "Hôte de la console",
        "widgets" => "Widgets Windows",
        "phoneexperiencehost" => "Mobile connecté",
        _ => return None,
    })
}

/// Looks up a process by its executable name (`"MsMpEng.exe"`, `"chrome"`…).
pub fn lookup(exe_name: &str) -> Option<&'static KnownApp> {
    lookup_key(&normalize(exe_name))
}

/// Like `lookup`, for a name already normalized (see `normalize`): no
/// allocation, a hash lookup instead of a scan (it runs for every process at
/// every tick).
pub fn lookup_key(key: &str) -> Option<&'static KnownApp> {
    static INDEX: std::sync::OnceLock<std::collections::HashMap<&'static str, &'static KnownApp>> =
        std::sync::OnceLock::new();
    INDEX
        .get_or_init(|| {
            let mut index = std::collections::HashMap::with_capacity(KNOWN_APPS.len());
            for app in KNOWN_APPS {
                // The first entry wins, as with the former linear scan.
                index.entry(app.key).or_insert(app);
            }
            index
        })
        .get(key)
        .copied()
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
        None => crate::tr!("Unknown", "Inconnu").into(),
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
    fn french_names_only_for_known_keys() {
        for key in [
            "teams",
            "outlook",
            "olk",
            "msmpeng",
            "system",
            "dwm",
            "explorer",
            "phoneexperiencehost",
        ] {
            assert!(lookup(key).is_some(), "{key}");
            assert!(french_name(key).is_some(), "{key}");
        }
        assert!(french_name("chrome").is_none());
        let chrome = lookup("chrome").unwrap();
        assert!(chrome.description[1].starts_with("Navigateur"));
        assert!(chrome.tip.unwrap()[1].contains("Chrome"));
    }

    #[test]
    fn builds_fallback_names() {
        assert_eq!(fallback_name("my-tool.exe"), "My-tool");
        assert_eq!(fallback_name(""), "Unknown");
    }
}
