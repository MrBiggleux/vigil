import type { background as en } from "../en/background";

export const background: typeof en = {
  activities: {
    groupPolicy: {
      name: "Stratégies de groupe",
      explain: "Windows applique les règles définies par le service informatique : réglages de sécurité, scripts, lecteurs réseau.",
    },
    configManager: {
      name: "Configuration Manager",
      explain:
        "L'agent de gestion du service informatique : il installe des applications et des mises à jour, lance des scripts et vérifie la conformité du PC.",
    },
    intune: {
      name: "Microsoft Intune",
      explain: "La gestion à distance du service informatique : elle déploie applications, scripts et réglages sur le PC.",
    },
    installer: { name: "Installation silencieuse", explain: "Une application est installée ou mise à jour sans fenêtre (Windows Installer)." },
    windowsUpdate: {
      name: "Windows Update",
      explain: "Windows prépare ou installe des mises à jour : décompression, vérification et optimisation des fichiers.",
    },
    defender: {
      name: "Analyse antivirus",
      explain: "Microsoft Defender vérifie les fichiers, parfois une analyse complète planifiée par le service informatique.",
    },
    office: { name: "Mise à jour d'Office", explain: "Microsoft 365 / Office télécharge et applique ses mises à jour." },
    updater: {
      name: "Mise à jour d'application",
      explain: "Le programme de mise à jour d'une application (navigateur, visioconférence…) cherche ou installe une nouvelle version.",
    },
    securityAgent: {
      name: "Agent de sécurité ou d'inventaire",
      explain: "Un logiciel installé par le service informatique pour protéger ou inventorier le PC.",
    },
    telemetry: { name: "Télémétrie Windows", explain: "Windows rassemble des données de compatibilité et d'utilisation pour Microsoft." },
    dotNet: {
      name: "Optimisation .NET",
      explain: "Après une mise à jour, Windows précompile les programmes .NET pour qu'ils démarrent plus vite.",
    },
    indexing: {
      name: "Indexation de la recherche",
      explain: "Windows indexe les fichiers et les e-mails pour que la recherche soit instantanée.",
    },
    script: { name: "Script en arrière-plan", explain: "Un script tourne sans fenêtre, souvent envoyé par le service informatique." },
    service: {
      name: "Service en arrière-plan",
      explain: "Un service de Windows ou d'une application : il tourne sans fenêtre, hors de votre session.",
    },
  },
  pill: "Arrière-plan",
  forcedPill: "Imposé",
  launchedBy: (name) => `lancé par ${name}`,
  tip: (name, explain, via) => (via ? `${name}, lancé par ${via}. ${explain}` : `${name}. ${explain}`),
  filters: { all: "Toutes", mine: "Mes applications", background: "Arrière-plan" },
  filterTip:
    "Arrière-plan : services, agents du service informatique et maintenance de Windows, qui tournent sans fenêtre, souvent hors de votre session.",
  noneHere: "Rien en arrière-plan ne correspond.",
  now: (what, figures, since) => `Une tâche en arrière-plan ralentit le PC : ${what} utilise ${figures} depuis ${since}.`,
  nowHint:
    "Lancée par le service informatique ou par Windows : vous ne pouvez en général pas l'arrêter. Vigil la note dans l'Activité, et le bilan de la semaine la résume.",
  figures: (cpu, disk) =>
    cpu && disk ? `${cpu} du processeur et ${disk} de disque` : cpu ? `${cpu} du processeur` : disk ? `${disk} de disque` : "peu de ressources",
  timeline: {
    series: "Arrière-plan imposé",
    seriesHint: "En pointillés : la part prise par les tâches imposées en arrière-plan (agents du service informatique, maintenance de Windows).",
    moment: (name, cpu) => `Arrière-plan : ${name}, ${cpu} du processeur`,
    cause: "Arrière-plan",
    /** Preview data only (the desktop app gets these sentences from the engine). */
    causeTitle: (name) => `Processeur saturé par une tâche en arrière-plan\u00a0: ${name}`,
    causeDetail: (name, share) => `Cause\u00a0: ${name}, en arrière-plan (${share} du processeur en moyenne).`,
  },
  weekly: {
    title: "Arrière-plan imposé",
    hint: "Les tâches lancées par le service informatique ou par Windows qui ont ralenti le PC : à montrer au service informatique si elles tombent souvent aux heures de travail.",
    row: (episodes, duration) => `${episodes} fois · ${duration}`,
    copyTitle: "Arrière-plan imposé",
    /** Preview data only. */
    summary: (n, total, name) => `L'arrière-plan imposé a ralenti le PC ${n} fois (${total} au total), surtout ${name}.`,
  },
  activityFilter: "Arrière-plan",
  preview: {
    episode: {
      title: "Tâche en arrière-plan\u00a0: Configuration Manager (11\u00a0min)",
      body: "Configuration Manager → Installation silencieuse (msiexec.exe) a tourné 11\u00a0min\u00a0: 34\u202f% du processeur et 52\u00a0Mo/s de disque en moyenne, avec des pointes à 71\u202f% du processeur et 140\u00a0Mo/s de disque. Également actif\u00a0: Windows Update.\n\nL'agent de gestion du service informatique\u00a0: il installe des applications et des mises à jour, lance des scripts et vérifie la conformité du PC.",
    },
    policy: {
      title: "Application des stratégies de groupe\u00a0: 3\u00a0min",
      body: "Windows a mis 3\u00a0min à appliquer les stratégies ordinateur du service informatique. Windows applique les règles définies par le service informatique\u00a0: réglages de sécurité, scripts, lecteurs réseau.",
    },
  },
};
