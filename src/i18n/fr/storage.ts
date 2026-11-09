import type { storage as en } from "../en/storage";

const n = (v: number) => v.toLocaleString("fr-FR");
const s = (v: number) => (v > 1 ? "s" : "");

export const storage: typeof en = {
  title: "Stockage",
  subtitle: "Voyez ce qui remplit vos disques, dossier par dossier, et supprimez sans risque les fichiers jetables.",
  tabs: { usage: "Espace occupé", cleanup: "Nettoyage" },

  analyze: "Analyser",
  analyzeFolder: "Analyser un dossier…",
  analyzing: (path: string) => `Analyse de ${path}`,
  starting: "Démarrage…",
  stop: "Arrêter",
  measured: "Mesuré",
  files: "Fichiers",
  folders: "Dossiers",
  focusSummary: (size: string, files: number, dirs: number) =>
    `${size} · ${n(files)} fichier${s(files)} · ${n(dirs)} dossier${s(dirs)}`,
  stoppedEarly: "Analyse interrompue : les chiffres sont partiels. ",
  scannedIn: (seconds: string) => `Analysé en ${seconds} s.`,
  unreadable: (count: number) =>
    count > 1
      ? ` ${n(count)} dossiers n'ont pas pu être lus (lancez Vigil en tant qu'administrateur pour les inclure).`
      : ` ${n(count)} dossier n'a pas pu être lu (lancez Vigil en tant qu'administrateur pour l'inclure).`,
  zoomHint: " Double-cliquez sur un dossier pour zoomer dessus.",
  largestFiles: "Fichiers les plus gros",
  largestFilesTip:
    "Les 100 plus gros fichiers trouvés. Les gros fichiers .vhdx, .iso, .ost ou de sauvegarde réservent souvent des surprises.",
  show: "Afficher",
  idleTitle: "Où est passé mon espace disque\u202f?",
  idleBody:
    "Choisissez un disque ou un dossier. Vigil mesure chaque dossier (en utilisant tous les cœurs du processeur) et les classe du plus gros au plus petit, comme TreeSize. Rien n'est modifié sur votre disque.",
  segment: (name: string, size: string) => `${name}\u202f: ${size}`,

  tree: {
    folder: "Dossier",
    size: "Taille",
    share: "Part",
    files: "Fichiers",
    filesHere: (count: number) => `${n(count)} fichier${s(count)} directement dans ce dossier`,
    partial: "partiel",
    partialTip: "Certains sous-dossiers n'ont pas pu être lus (accès refusé)",
    zoom: "Zoomer",
    zoomTip: "Zoomer sur ce dossier",
    show: "Afficher",
    showTip: "Afficher dans l'Explorateur",
  },

  cleanup: {
    nothing: "Rien à nettoyer",
    measuring: "Mesure en cours…",
    fileCount: (count: number) => `${n(count)} fichier${s(count)}`,
    recentKept: (count: number, size: string) =>
      count > 1
        ? ` · ${n(count)} fichiers récents (${size}) seront conservés`
        : ` · ${n(count)} fichier récent (${size}) sera conservé`,
    freedLine: (size: string, count: number) => `✓ ${size} libérés (${n(count)} fichier${s(count)})`,
    inUse: (count: number) => ` · ${n(count)} en cours d'utilisation, ignoré${s(count)}`,
    denied: (count: number) =>
      ` · ${n(count)} nécessite${count > 1 ? "nt" : ""} les droits d'administrateur`,
    failed: (count: number) => ` · ${n(count)} impossible${s(count)} à supprimer`,
    freedTotal: (size: string) => `${size} libérés`,
    skipped: (count: number) =>
      count > 1
        ? `${n(count)} fichiers ont été ignorés, car ils sont en cours d'utilisation ou protégés : c'est normal.`
        : `${n(count)} fichier a été ignoré, car il est en cours d'utilisation ou protégé : c'est normal.`,
    allCleaned: "Tout ce qui était sélectionné a été nettoyé.",
    canBeFreed: (size: string) => `${size} peuvent être libérés`,
    footerHint: (files: number, places: number) =>
      `${n(files)} fichier${s(files)} dans ${places} emplacement${s(places)} sélectionné${s(places)}. Les fichiers en cours d'utilisation ne sont jamais forcés.`,
    cleaning: "Nettoyage…",
    cleanUp: "Nettoyer",
    confirmTitle: (count: number) => `Supprimer ${n(count)} fichier${s(count)}\u202f?`,
    confirmBody: (size: string, names: string) =>
      `Environ ${size} provenant de\u202f: ${names}. Les fichiers supprimés ne passent pas par la Corbeille et ne peuvent pas être récupérés. Les fichiers en cours d'utilisation ne seront pas touchés.`,
    deleteFiles: "Supprimer les fichiers",
  },

  pickFolderTitle: "Choisissez un dossier à analyser",
  preview: {
    pickFolder: "Dossier à analyser (aperçu)",
    reveal: (path: string) => `Afficherait dans l'Explorateur\u202f:\n${path}`,
    verdictFull: (free: string) =>
      `Presque plein : ${free} libres. Gardez au moins 10 à 15\u202f% d'espace libre pour que Windows puisse se mettre à jour et rester rapide.`,
    verdictRoomy: (free: string) => `Largement assez de place : ${free} libres.`,
    userTemp: {
      name: "Vos fichiers temporaires",
      description:
        "Restes de programmes d'installation, de mises à jour et d'applications, dans votre dossier Temp personnel. Les applications sont censées les supprimer, mais oublient souvent.",
      note: "Les fichiers modifiés depuis moins de 24 heures sont conservés, au cas où une application les utiliserait encore.",
    },
    windowsTemp: {
      name: "Fichiers temporaires de Windows",
      description: "Fichiers temporaires créés par Windows lui-même et par les services.",
      note: "La plupart nécessitent les droits d'administrateur ; lancez Vigil en tant qu'administrateur pour les inclure.",
    },
    aspnetTemp: {
      name: "Fichiers ASP.NET temporaires",
      description:
        "Copies compilées de sites web ASP.NET. Elles sont recréées automatiquement au prochain démarrage du site, ce qui prend quelques secondes de plus.",
      note: "Les fichiers utilisés par un site en cours d'exécution (IIS, IIS Express, débogage Visual Studio) sont verrouillés et ignorés. Arrêtez-les d'abord pour libérer davantage.",
    },
  },
};
