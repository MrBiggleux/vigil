import type { activity as en } from "../en/activity";

export const activity: typeof en = {
  title: "Activité",
  intro:
    "Ce qui s'est passé sur votre PC : les problèmes, le moment où ils ont disparu et ce que vous avez fait. Vigil continue de surveiller depuis la zone de notification : rien ne vous échappe pendant votre absence.",
  clear: "Effacer l'historique",
  filters: {
    all: "Tout",
    alerts: "Problèmes",
    resolved: "Retours à la normale",
    updates: "Applications installées",
    services: "Services",
    actions: "Vos actions et l'IA",
  },
  empty: "Rien à signaler",
  showMore: (n: number) => `Afficher ${n === 1 ? "l'événement plus ancien" : `les ${n} événements plus anciens`}`,
  emptyText: "Vigil enregistre un événement quand quelque chose dure assez longtemps pour compter.",
  ago: {
    justNow: "à l'instant",
    hours: (h: number) => `il y a ${h} h`,
    days: (d: number) => `il y a ${d} j`,
  },
  notify: {
    title: "Notifications",
    system: "Notifications Windows",
    systemHint: "Elles s'affichent dans le coin de l'écran et restent dans le centre de notifications.",
    about: "Me prévenir pour",
    levels: { critical: "Graves seulement", warning: "Problèmes", info: "Tout" },
    resolved: "Quand tout redevient normal",
    resolvedHint: "Pour savoir que vous pouvez cesser de vous inquiéter.",
    background: "Seulement quand Vigil est en arrière-plan",
    backgroundHint: "Quand vous regardez Vigil, les alertes s'affichent plutôt dans l'application.",
    test: "Envoyer une notification de test",
    footer:
      "Vigil attend qu'un problème dure au moins 10 secondes avant de vous prévenir, et ne répète pas la même alerte dans les 15 minutes.",
    previewAlert: "Mode aperçu : l'application de bureau affiche ici une notification Windows.",
  },
  preview: {
    elsewhere:
      "Fait sans Vigil : par l'application elle-même, Windows Update, le Microsoft Store, un administrateur, un programme d'installation ou un autre outil.",
    cleaned: {
      title: "3,6 Go libérés",
      body: "16 014 fichiers supprimés. 30 étaient en cours d'utilisation ou protégés et ont été laissés en place.",
    },
    driveFull: {
      title: "Le disque C: est presque plein",
      body: "Il se remplit : 21,4 Go libres. Gardez au moins 10 à 15 % d'espace libre pour que Windows puisse se mettre à jour et rester rapide.",
    },
    defender: {
      title: "Microsoft Defender Antivirus occupe le processeur",
      body: "Il a utilisé en moyenne 41 % du processeur ces 60 dernières secondes.\n\nS'il est très actif pendant les compilations, demandez au service informatique si vos dossiers de sources et de paquets peuvent être exclus de l'analyse en temps réel.",
    },
    defenderResolved: {
      title: "Résolu : Microsoft Defender Antivirus occupe le processeur",
      body: "Ce n'est plus le cas.",
    },
    memoryFull: {
      title: "La mémoire est presque pleine",
      body: "15,1 Go de vos 16,0 Go de mémoire sont utilisés (94 %).\n\nFermez ce que vous n'utilisez pas. Les plus gourmands en ce moment : Machines virtuelles (WSL / Docker) (3,1 Go) et Google Chrome (2,6 Go).",
    },
    ended: { title: "Docker Desktop.exe (8120) arrêté", body: "4 processus arrêtés." },
    ai: {
      title: "Analyse de l'IA prête",
      body: "La mémoire est le point faible : WSL/Docker et Chrome occupent plus d'un tiers de votre mémoire vive…",
    },
    normal: {
      title: "Votre PC est revenu à la normale",
      body: "2,7 Go de mémoire sont libres et le processeur est peu chargé.",
    },
    chrome: { title: "Google Chrome a été mis à jour en 131.0.6778.109", body: "Version précédente : 131.0.6778.86." },
    obs: { title: "OBS Studio a été installé", body: "Version 31.0.0, par OBS Project." },
    zoom: { title: "Zoom Workplace a été désinstallé", body: "Il était en version 6.2.11." },
    threeApps: { title: "3 applications ont été mises à jour" },
    teams: {
      title: "Microsoft Teams occupe 2,1 Go de mémoire",
      body: "Cela représente environ un septième de votre mémoire vive, le tout sur 9 processus.\n\nQuitter complètement Teams et le relancer une fois par jour libère la mémoire dont il n'a plus besoin.",
    },
  },
};
