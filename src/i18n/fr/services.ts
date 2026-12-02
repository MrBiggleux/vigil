import type { services as en } from "../en/services";

const s = (v: number) => (v > 1 ? "s" : "");

export const services: typeof en = {
  title: "Services",
  subtitle:
    "Des programmes qui tournent en arrière-plan, sans fenêtre : certains viennent de Windows, d'autres ont été installés par d'autres logiciels.",
  counts: (total: number, running: number, third: number) =>
    ` ${total} service${s(total)}, dont ${running} en cours d'exécution et ${third} hors Microsoft.`,
  askAbout: (name: string) => `Interroger l'IA sur ${name}`,
  askAi: "Lesquels puis-je désactiver ?",

  filters: {
    all: "Tous",
    running: "En cours d'exécution",
    stopped: "Arrêtés",
    auto: "Démarrent avec Windows",
    thirdParty: "Hors Microsoft",
    advice: "À examiner",
    orphans: "Orphelins",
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

  orphan: "Orphelin",
  orphanTip: "Service orphelin\u202f: son programme n'existe plus.",
  removal: {
    title: "Supprimer",
    checking: "Vérification de ce qui est possible…",
    needsAdmin: "Supprimer un service exige les droits d'administrateur.",
    refused: "Vigil ne supprimera pas ce service",
    orphanText: (path: string) =>
      `Service orphelin\u202f: son programme n'existe plus (${path}). Le supprimer retire seulement une entrée morte de Windows.`,
    orphanNoPath: "Service orphelin\u202f: il n'indique aucun programme. Le supprimer retire seulement une entrée morte de Windows.",
    uninstallText: (program: string, publisher: string | null) =>
      `Ce service appartient à ${program}${publisher ? ` (${publisher})` : ""}. Son propre programme de désinstallation retire le service proprement, avec les fichiers du programme.`,
    uninstall: (program: string) => `Désinstaller ${program}…`,
    deleteText:
      "Supprimer retire le service de Windows\u202f; les fichiers du programme restent en place. Le désactiver est réversible et suffit généralement.",
    delete: "Supprimer le service…",
    disableInstead: "Désactiver plutôt",
  },
  removeDialog: {
    deleteTitle: (name: string) => `Supprimer le service «\u00a0${name}\u00a0»\u202f?`,
    uninstallTitle: (program: string) => `Désinstaller ${program}\u202f?`,
    what: "De quoi il s'agit",
    publisher: "Éditeur",
    signature: "Signature",
    signedBy: (who: string) => `Signé par ${who}`,
    unsigned: "Non signé",
    invalid: "Signature invalide",
    unknown: "Non vérifiée",
    program: "Programme",
    missing: " — introuvable",
    state: "État",
    running: "En cours\u202f: il sera d'abord arrêté",
    stopped: "Arrêté",
    consequences: "Ce qui va se passer",
    deleteOrphan: "Windows oublie ce service. Rien d'autre ne change\u202f: son programme a déjà disparu.",
    deleteFull:
      "Windows arrête puis oublie ce service. Ce qui en dépend cesse de fonctionner\u202f; son programme reste sur le disque. Si Windows le tient encore, il disparaîtra au prochain redémarrage.",
    uninstallBody: (program: string) =>
      `Vigil ouvre le programme de désinstallation de ${program}\u202f; Windows peut demander l'accord d'un administrateur. Suivez ses étapes\u202f: il retire le programme, ses fichiers et son service.`,
    saferTitle: "Plus sûr\u202f: le désactiver",
    saferBody: "Un service désactivé ne peut plus démarrer, et vous pouvez le réactiver à tout moment.",
    backup: "Avant de supprimer, Vigil sauvegarde la configuration du service pour pouvoir la restaurer depuis cette vue.",
    typeToConfirm: (name: string) => `Tapez ${name} pour confirmer`,
    confirmDelete: "Supprimer",
    confirmUninstall: "Ouvrir la désinstallation",
  },
  deleted: {
    title: "Services supprimés",
    hint: "Vigil a gardé leur configuration. Restaurer exige les droits d'administrateur, puis un redémarrage.",
    when: (date: string) => `Supprimé ${date}`,
    pending: "Retiré au prochain redémarrage",
    restore: "Restaurer",
    forget: "Oublier",
    gone: "Le programme n'est plus là\u202f: restaurer le service ne servirait à rien.",
    needsAdmin: "Exige les droits d'administrateur.",
  },

  preview: {
    removal: {
      essential: "Ce service est essentiel à Windows\u202f: Vigil ne le supprimera jamais.",
      windows: "Il fait partie de Windows (son programme est dans le dossier Windows ou signé par Microsoft Windows). Désactivez-le plutôt si vous n'en avez pas besoin.",
      agent: "Il appartient à un agent de sécurité ou de gestion\u202f: il protège votre PC ou est géré par votre service informatique. Demandez-leur s'il vous gêne.",
      deleted: "Service supprimé.",
      restored: "Restauré. Redémarrez le PC pour que Windows recharge le service.",
      uninstallOpened: (program: string) => `Le programme de désinstallation de ${program} est ouvert\u202f: suivez ses étapes.`,
    },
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
