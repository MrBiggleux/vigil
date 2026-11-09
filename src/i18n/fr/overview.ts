import type { overview as en } from "../en/overview";

export const overview: typeof en = {
  analyzeWithAi: "Analyser avec l'IA",
  status: { busy: "Chargé", hot: "Très élevé" },
  cpu: {
    title: "Processeur",
    tip: "L'effort que fournit le processeur en ce moment. Au-delà de 80 % pendant longtemps, tout semble lent.",
    allCoresFree: (cores: number) => `Les ${cores} cœurs ont de la marge.`,
    busyCores: (busy: number, cores: number) =>
      `${busy} cœur${busy > 1 ? "s" : ""} sur ${cores} ${busy > 1 ? "sont occupés" : "est occupé"} à plus de la moitié.`,
  },
  memory: {
    title: "Mémoire physique",
    tip: "La mémoire vive : la mémoire rapide où les applications gardent ce sur quoi elles travaillent. Au-delà d'environ 85 %, Windows commence à déplacer des données sur le disque.",
    inUse: (used: string, total: string) => `${used} utilisés sur ${total}`,
    available: (free: string) => `${free} disponibles`,
  },
  virtual: {
    title: "Mémoire virtuelle",
    swapTitle: "Swap",
    tip: "La mémoire réservée par les applications (mémoire vive + fichier d'échange). Si elle atteint la limite, des applications plantent ou refusent de s'ouvrir.",
    swapTip: "De la mémoire déplacée sur le disque, faute de mémoire vive suffisante.",
    reserved: (v: string) => `${v} réservés`,
    limit: (v: string) => `limite ${v}`,
    swapUsed: (used: string, total: string) => `${used} utilisés sur ${total}`,
  },
  disk: {
    title: "Activité du disque",
    tip: "Les données que les applications lisent et écrivent sur vos disques chaque seconde. Les longues rafales ralentissent l'ouverture et l'enregistrement.",
    readWritten: (read: string, written: string) => `${read} lus · ${written} écrits`,
    busiest: (name: string) => `Le plus actif : ${name}`,
    quiet: "Rien ne sollicite beaucoup le disque.",
  },
  network: {
    title: "Réseau",
    tip: "Les données reçues et envoyées chaque seconde par tout le PC (Internet et réseau local), et l'application qui en utilise le plus.",
    tipConnections:
      "Les données reçues et envoyées chaque seconde par tout le PC. Les chiffres par application demandent le suivi réseau de Windows (Vigil lancé en administrateur) ; en attendant, l'application qui a le plus de connexions ouvertes est indiquée.",
    receivedSent: (down: string, up: string) => `${down} reçus · ${up} envoyés`,
    busiest: (name: string) => `Le plus actif : ${name}`,
    mostConnections: (name: string, n: number) => `Le plus de connexions : ${name} (${n})`,
    quiet: "Rien ne sollicite beaucoup le réseau.",
  },
  consumers: {
    title: "Qui utilise quoi",
    memory: "Mémoire",
    processor: "Processeur",
    allApps: "Toutes les applications →",
    cpu: "du processeur",
  },
  noticed: {
    title: "Ce que Vigil a remarqué",
    allInsights: "Tous les constats →",
    none: "Rien d'inquiétant pour le moment.",
  },
  hero: {
    uptime: (d: string) => `allumé depuis ${d}`,
  },
  away: {
    happened: (n: number) =>
      n > 1 ? `${n} événements pendant votre absence` : `1 événement pendant votre absence`,
    problems: (n: number) => ` — dont ${n} problème${n > 1 ? "s" : ""}`,
    latest: (title: string, ago: string) => ` Dernier : ${title} (${ago})`,
    see: "Voir l'activité →",
  },
  toast: { dismiss: "Fermer" },
  insightCard: {
    severity: { critical: "À traiter", warning: "À regarder", info: "Bon à savoir" },
    askTitle: "Interroger l'IA à ce sujet",
    ask: "Demander à l'IA",
  },
  mock: {
    apps: {
      chrome: {
        description:
          "Navigateur web. Chaque onglet et chaque extension tourne dans son propre processus : c'est pour cela qu'il y en a autant.",
        tip: "Fermez les onglets inutiles, ou activez l'économiseur de mémoire dans les paramètres de Chrome → Performances.",
      },
      vmmem: {
        name: "Machines virtuelles (WSL / Docker)",
        description: "Mémoire et processeur utilisés par une machine virtuelle Linux : WSL ou Docker Desktop.",
        tip: "Limitez-la avec un fichier .wslconfig (memory=4GB), ou lancez « wsl --shutdown » quand vous avez fini.",
      },
      teams: {
        description: "Messagerie et réunions. Construit avec des technologies web, il se comporte beaucoup comme un navigateur.",
        tip: "Teams occupe souvent 1 à 2 Go. Le quitter complètement et le relancer une fois par jour libère la mémoire dont il n'a plus besoin.",
      },
      devenv: {
        description:
          "Environnement de développement complet. Les grosses solutions et l'analyse en arrière-plan consomment beaucoup de mémoire.",
      },
      defender: {
        description:
          "Analyse les fichiers à leur ouverture ou à leur écriture. Les compilations et les installations de paquets déclenchent beaucoup d'analyses.",
        tip: "S'il est très actif pendant les compilations, demandez au service informatique si vos dossiers de sources et de paquets peuvent être exclus de l'analyse en temps réel.",
      },
      node: {
        description: "Exécute des outils JavaScript : serveurs de développement, builds Angular/React, serveurs de langage…",
      },
      code: { description: "Éditeur de code. Les extensions et les serveurs de langage ajoutent chacun leurs processus." },
      outlook: { description: "Messagerie et calendrier. Indexe et synchronise votre boîte aux lettres en arrière-plan." },
      compression: {
        name: "Compression de la mémoire",
        description:
          "Windows compresse ici la mémoire peu utilisée au lieu de l'écrire sur le disque. Une valeur élevée signifie que la mémoire vive manque.",
      },
      svchost: {
        name: "Services Windows",
        description: "Un conteneur partagé qui fait tourner des dizaines de services Windows (mises à jour, réseau, son…).",
      },
      dwm: {
        name: "Gestionnaire de fenêtres du Bureau",
        description: "Dessine tout ce que vous voyez à l'écran, y compris la transparence et les animations.",
      },
      explorer: { name: "Explorateur Windows", description: "La barre des tâches, le menu Démarrer et les fenêtres de fichiers." },
      onedrive: {
        description: "Synchronise vos fichiers avec le cloud. Actif pendant les envois et les téléchargements.",
      },
      search: {
        name: "Indexeur de Windows Search",
        description:
          "Crée un index de vos fichiers pour que la recherche soit rapide. Actif après de nombreuses modifications de fichiers.",
      },
      spotify: { description: "Musique en streaming." },
    },
    summary: (memory: string, share: string, cpu: string | null, processes: number) =>
      `Occupe ${memory} de mémoire (${share} de votre mémoire vive)` +
      (cpu ? ` et utilise ${cpu} du processeur` : " et sollicite à peine le processeur") +
      (processes > 1 ? `, le tout sur ${processes} processus.` : "."),
    memoryTight: {
      title: "La mémoire commence à manquer",
      detail: (used: string, total: string, pct: string) =>
        `${used} de vos ${total} de mémoire sont utilisés (${pct}). Quand la mémoire manque, Windows déplace des données sur le disque, bien plus lent : c'est la cause la plus fréquente d'un ordinateur qui rame.`,
      suggestion: (list: string[]) =>
        `Fermez ce que vous n'utilisez pas. Les plus gourmands en ce moment : ${list.join(" et ")}.`,
    },
    defenderBusy: {
      title: "Microsoft Defender Antivirus occupe le processeur",
      detail: (pct: string) =>
        `Il a utilisé en moyenne ${pct} du processeur ces 60 dernières secondes. Il analyse les fichiers à leur ouverture ou à leur écriture. Les compilations et les installations de paquets déclenchent beaucoup d'analyses.`,
    },
    appMemory: {
      title: (name: string, memory: string) => `${name} occupe ${memory} de mémoire`,
      detail: (share: string, processes: number) =>
        `Cela représente ${share} de votre mémoire vive${processes > 1 ? `, le tout sur ${processes} processus` : ""}.`,
    },
    chromeProcesses: {
      title: "Google Chrome fait tourner 34 processus",
      detail:
        "Les applications modernes se découpent en nombreux petits processus (un par onglet, extension ou module) pour qu'un plantage n'emporte pas tout. Chacun a son propre coût, et ils s'additionnent.",
    },
    health: { headline: "Votre PC est chargé", subline: "La mémoire commence à manquer." },
  },
};
