import type { identity as en } from "../en/identity";

export const identity: typeof en = {
  title: "Fiche d'identité",
  checking: "Lecture des informations du fichier…",
  noExe: "Windows ne dit pas quel fichier cette application exécute (processus protégé).",
  fields: {
    publisher: "Éditeur",
    product: "Produit",
    version: "Version",
    signature: "Signature",
    location: "Emplacement",
    installedAs: "Installé comme",
  },
  sign: {
    signed: (signer) => `Signé par ${signer}`,
    signedCatalog: (signer) => `Signé par ${signer} (catalogue Windows)`,
    signedNoName: "Signé",
    unsigned: "Non signé",
    invalid: "Invalide — modifié après signature",
    unknown: "Vérification impossible",
  },
  locations: {
    windows: "Dossier Windows",
    "program-files": "Program Files",
    "user-programs": "Votre dossier de programmes",
    "app-data": "Dossier AppData",
    temp: "Dossier temporaire",
    downloads: "Téléchargements",
    removable: "Lecteur amovible",
    other: "Autre dossier",
  },
  copyPath: "Cliquez pour copier le chemin complet",
  copied: "Chemin copié",
  online: {
    button: "Chercher une description en ligne",
    again: "Chercher à nouveau",
    searching: "Recherche sur Wikidata et Wikipédia…",
    source: (source, when) => `Source : ${source}, ${when}`,
    open: "Lire l'article",
    none: (query) => `Rien trouvé en ligne pour « ${query} ».`,
    privacy: "Seul le nom du produit est envoyé — jamais un chemin de fichier, ni votre nom.",
  },
  pkg: {
    button: (manager) => `Demander sa description à ${manager}`,
    loading: (manager) => `Interrogation de ${manager}…`,
    none: (manager) => `${manager} n'a pas de description pour lui.`,
    from: (manager, text) => `D'après ${manager}\u202f: ${text}`,
  },
  caution: {
    pill: "À vérifier",
    title: "Mérite un second regard",
  },
  tooltip: {
    publisher: (c) => `Éditeur : ${c}`,
  },
  settings: {
    title: "Descriptions des applications",
    toggle: "Chercher en ligne la description des applications inconnues",
    hint: "Sur Wikidata et Wikipédia, seulement pour les applications que vous ouvrez et que rien d'autre ne décrit. Seul le nom du produit est envoyé ; les résultats sont gardés 30 jours.",
  },
  ai: {
    product: "Produit",
    publisher: "Éditeur",
    signature: "Signature",
    location: "Emplacement",
    installedAs: "Installé comme",
    online: "Encyclopédie",
    caution: "Prudence",
  },
  preview: {
    packageDescription: (name) => `${name}, tel que décrit par son paquet.`,
    cautionReason:
      "Il n'est pas signé numériquement, ce n'est pas un programme installé, et il tourne depuis un dossier temporaire. Beaucoup de petits outils honnêtes sont dans ce cas, mais aussi des logiciels indésirables.",
    cautionAdvice:
      "Si vous ne savez pas d'où il vient : regardez son éditeur dans les propriétés du fichier, puis lancez une analyse avec Sécurité Windows (Protection contre les virus et menaces). Sur un PC professionnel, demandez au service informatique.",
    itIs: (product) => `C'est ${product}.`,
    itIsBy: (product, company) => `C'est ${product}, édité par ${company}.`,
    signedBy: (signer) => `Signé numériquement par ${signer}.`,
    unsigned: "Il n'est pas signé numériquement.",
  },
};
