import type { updates as en } from "../en/updates";

const s = (v: number) => (v > 1 ? "s" : "");

export const updates: typeof en = {
  title: "Mises à jour",
  summary: (updates: number, apps: number, ago: string) =>
    `${updates} mise${s(updates)} à jour disponible${s(updates)} pour ${apps} application${s(apps)} · vérifié ${ago}`,
  checkingInstalled: "Recherche des applications installées…",
  askAi: "Quelles mises à jour comptent ?",
  settings: "Réglages",
  settingsTip: "Vérifications en arrière-plan, sources, programmes d'installation téléchargés",
  checking: "Vérification…",
  checkNow: "Vérifier maintenant",
  updatingProgress: (current: number, total: number) => `Mise à jour ${current}/${total}…`,
  updateAll: (n: number) => `Tout mettre à jour (${n})`,
  updatingApp: "Mise à jour de",

  tabs: {
    updates: (n: number) => `Mises à jour (${n})`,
    all: (n: number) => `Toutes les applis (${n})`,
    held: (n: number) => `Épinglées et ignorées (${n})`,
    downloaded: (n: number) => `Téléchargées (${n})`,
    downloadedTip: "Programmes d'installation téléchargés pour les mises à jour qui ne peuvent pas s'installer en silence",
  },
  search: "Rechercher une application…",

  asking: "Recherche auprès de winget et Chocolatey des applications installées… (quelques secondes)",
  upToDate: "Tout est à jour",
  nothingHere: "Rien ici",
  upToDateHint: "Vigil vérifie de nouveau en arrière-plan et vous prévient dès qu'une nouveauté arrive.",
  alsoIn: (managers: string) => ` (aussi dans ${managers})`,
  staysOn: (major: string) => `Reste sur la ${major}.x`,
  ignored: "Ignorée",
  starting: "Démarrage…",
  updated: "À jour",
  failed: "Échec",
  wizardOpened: "Assistant ouvert",
  useWizard: "Utiliser son assistant",
  useWizardTip:
    "Certains programmes d'installation ne peuvent pas s'exécuter en silence : ouvrez plutôt l'assistant d'installation de l'application",
  update: "Mettre à jour",
  gettingInstaller: "Récupération du programme d'installation…",
  installerOpened:
    "Programme d'installation ouvert : terminez-le dans sa fenêtre, puis cliquez sur « Vérifier maintenant ».",

  downloadedHintBefore:
    "Certaines applications ne peuvent pas se mettre à jour en silence : leur programme d'installation vous demande de cliquer sur quelques écrans. Lancez-le d'ici, terminez-le dans sa fenêtre, puis ",
  checkingLower: "vérification…",
  checkAgain: "vérifiez de nouveau",
  downloadedHintAfter: ".",
  noInstallers: "Aucun programme d'installation téléchargé",
  noInstallersHint:
    "Ouvrez une application dans Mises à jour et choisissez « Installer avec son assistant » ou « Télécharger seulement ».",
  runInstaller: "Lancer l'installation",
  openDownloadFolder: "Ouvrir le dossier de téléchargement",

  detail: {
    close: "Fermer",
    installed: "Installée",
    unknown: "Inconnue",
    available: "Disponible",
    upToDate: "À jour",
    managedBy: "Gérée par",
    package: "Paquet",
    rule: "Mises à jour de cette application",
    alwaysLatest: "Toujours à jour",
    stayOn: (major: string) => `Rester sur la ${major}.x`,
    ignore: "Ignorer",
    ruleMajor:
      "Seules les mises à jour de cette version majeure sont proposées : pratique pour les versions à support étendu.",
    ruleIgnore: "Vigil ne proposera ni n'annoncera de mise à jour pour cette application.",
    ruleLatest: "Vigil propose chaque nouvelle version.",
    noNewerInMajor: (major: string, available: string) =>
      `Aucune version ${major}.x plus récente n'est disponible. La ${available} est une nouvelle version majeure.`,
    updateWithin: (major: string) => `Mettre à jour dans la ${major}.x`,
    updateTo: (version: string | null) => (version ? `Mettre à jour vers la ${version}` : "Mettre à jour vers la dernière version"),
    wizardTip:
      "Certains programmes d'installation demandent une confirmation ou ne peuvent pas s'exécuter en silence. Ouvrez plutôt son assistant d'installation et suivez les écrans.",
    installWithWizard: "Installer avec son assistant",
    chooseVersion: "Choisir une version précise…",
    latest: "La dernière",
    installVersion: "Installer cette version",
    noOlderVersions: "Ce gestionnaire de paquets ne liste pas les anciennes versions.",
    installer: "Programme d'installation",
    installerHint:
      "Pour les applications qui ne peuvent pas se mettre à jour en silence : Vigil récupère le programme d'installation et l'ouvre, puis vous le terminez dans sa fenêtre.",
    runDownloaded: "Lancer le programme d'installation téléchargé",
    downloadOnly: "Télécharger seulement",
    downloading: "Téléchargement…",
    downloaded: "Téléchargement terminé",
    loadingDetails: "Chargement des détails…",
  },

  settingsPanel: {
    background: "Vérifications en arrière-plan",
    checkInBackground: "Rechercher les mises à jour en arrière-plan",
    checkInBackgroundHint: "Même quand Vigil est dans la zone de notification.",
    minutes: (m: number) => `${m} min`,
    hours: (h: number) => `${h} h`,
    notify: "Me prévenir des nouvelles mises à jour",
    notifyHint: "Une fois par nouvelle version, dans Activité et par une notification.",
    sources: "Sources",
    installedHere: "Installé sur ce PC",
    notInstalled: "Non installé",
    downloadedInstallers: "Programmes d'installation téléchargés",
    filesAndSize: (files: number, size: string) => `${files} fichier${s(files)} · ${size}`,
    openFolder: "Ouvrir le dossier",
    emptyIt: "Le vider",
    freed: (size: string) => `${size} libérés`,
  },

  preview: {
    upgradeLines: [
      "Paquet trouvé",
      "Téléchargement 12 %",
      "Téléchargement 64 %",
      "Téléchargement 100 %",
      "Lancement de l'installation du paquet…",
      "Installation réussie",
    ],
    publisher: "Éditeur",
    description: "Description",
    descriptionValue: (name: string) => `${name} : une application populaire.`,
    homepage: "Site web",
    license: "Licence",
    licenseValue: "Propriétaire",
  },
};
