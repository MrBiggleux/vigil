import type { apps as en } from "../en/apps";

export const apps: typeof en = {
  title: "Applications",
  intro: (apps: number, processes: number) =>
    `${apps} applications en cours, soit ${processes} processus. Cliquez sur une ligne pour savoir de quoi il s'agit et voir les processus qui la composent.`,
  search: "Chercher une application…",
  sorts: { memory: "Mémoire", cpu: "Processeur", virtualMemory: "Mémoire virtuelle", disk: "Disque", network: "Réseau" },
  sortsInline: { memory: "mémoire", cpu: "processeur", virtualMemory: "mémoire virtuelle", disk: "disque", network: "réseau" },
  pause: "❚❚ Figer le tri",
  resume: "▶ Reprendre le tri",
  pauseTip: "Garder les lignes à leur place pendant la lecture (leurs valeurs continuent d'évoluer).",
  resumeTip: "Les lignes restent à leur place. Cliquez pour reprendre le tri en direct.",
  chart: {
    titles: {
      cpu: "Utilisation du processeur dans le temps",
      memory: "Utilisation de la mémoire dans le temps",
      virtualMemory: "Mémoire virtuelle dans le temps",
      disk: "Activité du disque dans le temps",
      network: "Trafic réseau dans le temps",
    },
    connectionsTitle: "Connexions réseau ouvertes dans le temps",
    intro: (count: number, by: string, minutes: number) =>
      `Tout le PC et les ${count} plus grosses applications en ${by}` +
      (minutes > 1 ? `, sur les ${minutes} dernières minutes` : minutes === 1 ? ", sur la dernière minute" : "") +
      ", depuis l'ouverture de Vigil (10 minutes au plus). Survolez pour comparer.",
    collecting: "Quelques mesures en cours…",
    label: (title: string, names: string) => `${title} pour ${names}`,
    processor: "Processeur",
    memory: "Mémoire",
    network: "Réseau",
    appCpuLabel: (name: string) => `${name} : utilisation du processeur dans le temps`,
    appMemoryLabel: (name: string) => `${name} : utilisation de la mémoire dans le temps`,
    appNetworkLabel: (name: string) => `${name} : trafic réseau dans le temps`,
  },
  columns: {
    app: "Application",
    processor: "Processeur",
    processorTip: "La part du processeur entier que cette application utilise en ce moment.",
    memory: "Mémoire",
    memoryTip:
      "La mémoire vive utilisée par l'application et les processus auxiliaires qu'elle a lancés (plage de travail privée) : le même chiffre que dans le Gestionnaire des tâches.",
    virtual: "Virtuelle",
    virtualTip:
      "La mémoire réservée par l'application. Elle compte dans la limite de mémoire virtuelle, même quand elle n'est pas en mémoire vive.",
    disk: "Disque",
    diskTip: "Les données lues et écrites sur le disque chaque seconde.",
    network: "Réseau",
    networkTip: "Les données reçues et envoyées sur le réseau chaque seconde (Internet et réseau local).",
    networkConnectionsTip:
      "Les connexions réseau ouvertes. Mesurer la quantité de données de chaque application demande le suivi réseau de Windows, qui exige de lancer Vigil en administrateur — ou d'ajouter votre compte au groupe « Utilisateurs du journal de performances », puis de rouvrir votre session.",
  },
  netDetail: (down: string, up: string, connections: number) =>
    `Reçu ${down}/s · envoyé ${up}/s · ${connections} connexion${connections > 1 ? "s" : ""}`,
  connections: (n: number) => `${n} conn.`,
  inChart: "Affichée dans le graphique ci-dessus",
  askAbout: (name: string) => `Interroger l'IA sur ${name}`,
  ramShare: (pct: string, category: string) => `${pct} de votre mémoire vive · catégorie : ${category}`,
  categories: {
    browser: "navigateur",
    communication: "communication",
    office: "bureautique",
    development: "développement",
    media: "multimédia",
    security: "sécurité",
    system: "système",
    background: "arrière-plan",
    other: "autre",
  },
  noMatch: (q: string) => `Aucune application ne correspond à « ${q} ».`,
  proc: {
    endTask: "Fin de tâche",
    endAppTitle: (name: string) => `Arrêter ${name} ?`,
    endAppDetail: (name: string, count: number) =>
      count > 1
        ? `Ses ${count} processus seront fermés. Le travail non enregistré dans ${name} sera perdu.`
        : `Son processus sera fermé. Le travail non enregistré dans ${name} sera perdu.`,
    process: "Processus",
    pid: "PID",
    cpu: "Proc.",
    memory: "Mémoire",
    network: "Réseau",
    commandLine: "Ligne de commande",
    clickToCopy: "Cliquer pour copier",
    notAvailable: "Non disponible (processus protégé)",
    end: "Arrêter",
    endTree: "Arrêter tout",
    endOneTitle: (name: string) => `Arrêter ${name} ?`,
    endOneDetail: (pid: number) => `Le processus ${pid} sera fermé immédiatement.`,
    endTreeTitle: (name: string) => `Arrêter ${name} et tout ce qu'il a lancé ?`,
    endTreeDetail: (pid: number) => `Le processus ${pid} et tous ses processus enfants seront fermés immédiatement.`,
    showMore: (n: number) => `Afficher ${n} processus de plus`,
    protectedNote: "Les processus protégés de Windows ne sont jamais arrêtés.",
    sortHint: "Cliquez pour trier ; une deuxième fois pour inverser, une troisième pour revenir à l'arborescence",
    resizeHint: "Faites glisser pour redimensionner ; double-cliquez pour la largeur par défaut",
    treeOrder: "Revenir à l'arborescence",
    ending: "Arrêt…",
  },
  endResult: {
    ended: (n: number) => `${n} processus arrêté${n > 1 ? "s" : ""}.`,
    failed: (n: number) =>
      `${n} n'${n > 1 ? "ont" : "a"} pas pu être arrêté${n > 1 ? "s" : ""} (sans doute lancé${n > 1 ? "s" : ""} en administrateur : lancez Vigil en administrateur pour ${n > 1 ? "les " : "l'"}arrêter).`,
    refused: (n: number) =>
      `${n} processus protégé${n > 1 ? "s" : ""} de Windows ${n > 1 ? "ont été laissés" : "a été laissé"} tranquille${n > 1 ? "s" : ""}.`,
    nothing: "Rien à arrêter.",
  },
};
