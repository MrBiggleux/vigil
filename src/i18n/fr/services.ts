import type { services as en } from "../en/services";

const s = (v: number) => (v > 1 ? "s" : "");

export const services: typeof en = {
  title: "Services",
  subtitle:
    "Des programmes qui tournent en arrière-plan, sans fenêtre : certains viennent de Windows, d'autres ont été installés par d'autres logiciels.",
  counts: (total: number, running: number, third: number) =>
    ` ${total} service${s(total)}, dont ${running} en cours d'exécution et ${third} hors Microsoft.`,
  askAi: "Lesquels puis-je désactiver ?",

  filters: {
    all: "Tous",
    running: "En cours d'exécution",
    stopped: "Arrêtés",
    auto: "Démarrent avec Windows",
    thirdParty: "Hors Microsoft",
    advice: "À examiner",
  },
  risk: {
    essential: "Essentiel",
    careful: "Prudence",
    safe: "Modifiable sans risque",
    onDemand: "À démarrer au besoin",
  },
  start: {
    automatic: "Automatique",
    automaticDelayed: "Automatique (différé)",
    manual: "Manuel",
    disabled: "Désactivé",
    system: "Système",
  },
  states: {
    Running: "En cours",
    Stopped: "Arrêté",
    Paused: "En pause",
    "Start Pending": "Démarrage…",
    "Stop Pending": "Arrêt…",
    "Pause Pending": "Mise en pause…",
    "Continue Pending": "Reprise…",
  },

  adminTitle: "Modifier les services nécessite les droits d'administrateur.",
  adminHint:
    "Vous pouvez tout consulter dès maintenant. Pour démarrer, arrêter ou reconfigurer des services, relancez Vigil en tant qu'administrateur.",
  restartAsAdmin: "Relancer en tant qu'administrateur",
  search: "Rechercher un service…",

  columns: { service: "Service", status: "État", starts: "Démarrage", memory: "Mémoire" },
  reading: "Lecture des services…",
  noMatch: "Aucun service ne correspond.",
  thirdParty: "tiers",

  facts: {
    name: "Nom",
    runsAs: "Compte",
    process: "Processus",
    shared: " · partagé avec d'autres services",
    notRunning: "Non démarré",
    program: "Programme",
  },
  sharedMemoryNote: "* Mémoire du processus hôte partagé, pas de ce seul service.",
  actions: {
    start: "Démarrer",
    resume: "Reprendre",
    restart: "Redémarrer",
    stop: "Arrêter",
    pause: "Suspendre",
  },
  starts: "Démarrage",
  working: "En cours…",

  confirm: {
    stop: (name: string) => `Arrêter « ${name} » ?`,
    restart: (name: string) => `Redémarrer « ${name} » ?`,
    disable: (name: string) => `Désactiver « ${name} » ?`,
    sharedProcess:
      "Il partage un processus avec d'autres services Windows ; seul ce service est concerné.",
    disableDetail: (tip: string | null) =>
      `Il ne pourra plus démarrer du tout, même si quelque chose en a besoin. ${tip ?? "Vous pouvez le remettre sur Manuel à tout moment."}`,
    defaultDetail: "Les applications qui en dépendent risquent de ne plus fonctionner jusqu'à ce qu'il redémarre.",
    confirm: "Confirmer",
  },

  preview: {
    adminAlert: "Aperçu : Windows demanderait l'autorisation d'administrateur.",
    stopped: "Arrêté.",
    started: "Démarré.",
    startTypeSet: (label: string) => `Type de démarrage réglé sur ${label}.`,
    advice: {
      sql: {
        summary: "Un serveur de base de données. Il réserve de la mémoire même quand vous ne l'utilisez pas.",
        tip: "Sur un poste de travail, mettez-le sur Manuel et démarrez-le quand vous en avez besoin : cela libère de la mémoire le reste du temps.",
      },
      docker: {
        summary: "Le service d'arrière-plan de Docker Desktop.",
        tip: "Mettez-le sur Manuel si vous n'utilisez pas de conteneurs tous les jours.",
      },
      search: {
        summary:
          "L'indexeur de Windows Search : il accélère la recherche de fichiers, et travaille beaucoup après de nombreux changements de fichiers.",
        tip: "Si vous ne cherchez jamais vos fichiers depuis Démarrer ou l'Explorateur, le mettre sur Manuel économise du processeur et de l'activité disque.",
      },
      sysmain: {
        summary: "SysMain (anciennement Superfetch) précharge en mémoire les applications que vous utilisez le plus.",
        tip: "Utile sur un disque dur ; sur un SSD rapide, il apporte peu. Mettez-le sur Manuel s'il fait beaucoup travailler le disque.",
      },
      spooler: {
        summary: "Spouleur d'impression : il gère l'impression.",
        tip: "Si vous n'imprimez jamais, Désactivé convient très bien, et cela ferme une voie d'attaque courante.",
      },
      telemetry: {
        summary: "Envoie à Microsoft des données de diagnostic et d'utilisation (télémétrie).",
        tip: "Peut être désactivé sur un PC personnel. Sur un PC professionnel, le service informatique le gère peut-être.",
      },
      updater: {
        summary: "Tient une application à jour en arrière-plan.",
        tip: "Manuel suffit : l'application se met quand même à jour quand vous l'ouvrez.",
      },
      windowsUpdate: {
        summary: "Windows Update : télécharge et installe les mises à jour.",
        tip: "Laissez-le sur Manuel (le réglage par défaut de Windows). Le désactiver bloque les mises à jour de sécurité.",
      },
      audio: {
        summary: "Le son de Windows.",
        tip: "L'arrêter coupe tout le son ; le redémarrer corrige souvent les problèmes audio.",
      },
      core: {
        summary: "Un élément central de Windows (sécurité, réseau, connexion ou le système lui-même).",
        tip: "Laissez-le tel quel. Vigil ne l'arrêtera pas et ne le désactivera pas.",
      },
      xbox: {
        summary: "Services Xbox pour les jeux et les manettes.",
        tip: "Désactivez-les sur un PC professionnel sans jeux.",
      },
    },
  },
};
