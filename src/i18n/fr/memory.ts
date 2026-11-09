import type { memory as en } from "../en/memory";

export const memory: typeof en = {
  title: "Mémoire",
  intro: (total: string, pct: string, share: string) =>
    `Vous avez ${total} de mémoire vive, dont ${pct} utilisés : ${share}.`,
  segments: {
    apps: { label: "Applications", explain: "La mémoire que vos applications utilisent activement (leurs plages de travail)." },
    kernel: { label: "Windows et pilotes", explain: "La mémoire utilisée par Windows lui-même et par les pilotes du matériel." },
    other: { label: "Autres utilisations", explain: "Mémoire partagée, mémoire compressée et gestion interne du système." },
    free: {
      label: "Disponible",
      explain:
        "Prête pour de nouvelles tâches. Une partie peut contenir des fichiers en cache, rendus aussitôt en cas de besoin.",
    },
  },
  whereTitle: "Où va votre mémoire vive",
  whereTip:
    "La mémoire physique, répartie selon qui l'utilise. Proche de la vue « Use Counts » de RAMMap, en plus simple.",
  commit: {
    title: "Mémoire virtuelle (validée)",
    tip: "La mémoire totale réservée par les applications. Windows doit pouvoir garantir chaque réservation avec la mémoire vive ou le fichier d'échange.",
    ramMarker: "Taille de votre mémoire vive",
    reserved: (v: string) => `${v} réservés`,
    formula: (ram: string, pageFile: string, limit: string) =>
      `Mémoire vive ${ram} + fichier d'échange ${pageFile} = limite ${limit}`,
    plenty: "Beaucoup de marge : les applications peuvent réserver davantage de mémoire sans problème.",
    close:
      "On approche de la limite. Si elle est atteinte, des applications risquent de ne pas s'ouvrir ou de planter avec des erreurs « mémoire insuffisante ».",
    almost: "Limite presque atteinte. Fermez des applications dès maintenant pour éviter les plantages.",
    marker:
      "Le repère indique la taille de votre mémoire vive : tout ce qui est réservé au-delà ne peut tenir que dans le fichier d'échange.",
    peak: "Pic depuis le démarrage",
    fileCache: "Cache de fichiers",
    threads: "Threads",
    handles: "Handles",
  },
  swap: {
    title: "Swap",
    text: (used: string, total: string) =>
      `${used} de swap utilisés sur ${total}. Le swap est un espace disque qui sert de débordement quand la mémoire vive manque. Les chiffres détaillés de mémoire virtuelle sont disponibles sous Windows.`,
  },
  biggest: {
    title: "Les plus gros consommateurs de mémoire",
    tip: "Barre pleine : mémoire physique (mémoire vive) utilisée. Barre claire : mémoire réservée (virtuelle).",
  },
};
