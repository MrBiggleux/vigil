import type { timeline as en } from "../en/timeline";

export const timeline: typeof en = {
  title: "Chronologie",
  subtitle:
    "Ce que votre PC a fait, minute par minute, même quand Vigil était dans la zone de notification. Cliquez sur un moment pour voir ce qui tournait.",
  ranges: { h1: "1 h", h6: "6 h", h24: "24 h", d7: "7 jours" },
  rangeLabel: "Période",
  loading: "Lecture de l'historique…",
  noData:
    "Rien d'enregistré pour cette période. Vigil garde une mesure toutes les 15 secondes tant qu'il tourne ; revenez dans quelques minutes.",
  coverage: (measured: string, total: string) => `Mesuré ${measured} sur ${total}`,
  slowdownCount: (n: number) => (n === 0 ? "Aucun ralentissement" : n === 1 ? "1 ralentissement" : `${n} ralentissements`),
  charts: {
    load: "Processeur et mémoire",
    loadHint:
      "Moyennes par point. En orangé : les ralentissements ; en gris : pas de mesure (Vigil fermé ou PC en veille).",
    io: "Disque et réseau",
    ioHint: "Données lues et écrites sur le disque, reçues et envoyées sur le réseau, par seconde.",
    cpu: "Processeur",
    memory: "Mémoire",
    commit: "Mémoire virtuelle",
    disk: "Disque",
    network: "Réseau",
  },
  episodes: {
    title: "Ralentissements",
    hint: "Les moments où le PC a peiné pendant au moins une minute, et pourquoi.",
    none: "Aucun ralentissement sur cette période : le PC a suivi.",
    strains: { cpu: "Processeur", memory: "Mémoire", commit: "Mémoire virtuelle" },
    show: "Voir",
  },
  moment: {
    pick: "Cliquez sur le graphique pour voir ce qui tournait à ce moment-là.",
    pickHint: "Les ralentissements sont listés plus bas ; cliquez sur l'un d'eux pour y aller.",
    title: (when: string) => `${when}`,
    running: "Ce qui tournait",
    runningHint: "Les applications qui ressortaient à ce moment-là (processeur, mémoire, disque ou réseau).",
    events: "Dans le journal d'activité à ce moment-là",
    noEvents: "Rien d'enregistré dans le journal à ce moment-là.",
    noSample: "Aucune mesure à ce moment-là : Vigil ne tournait pas ou le PC était en veille.",
    during: "Pendant un ralentissement",
    figures: { cpu: "Processeur", memory: "Mémoire", disk: "Disque", network: "Réseau" },
  },
  gap: "Pas de mesure",
  today: "aujourd'hui",
  yesterday: "hier",
  mock: {
    cpu: {
      title: "Processeur saturé",
      detail: (level: string, minutes: string, who: string) =>
        `Le processeur a tourné à ${level} en moyenne pendant ${minutes}, surtout à cause de ${who}.`,
    },
    memory: {
      title: "Mémoire presque pleine",
      detail: (level: string, minutes: string, who: string) =>
        `La mémoire était pleine à ${level} pendant ${minutes}. Les plus gros consommateurs : ${who}.`,
    },
    commit: {
      title: "Mémoire virtuelle proche de la limite",
      detail: (level: string, minutes: string, who: string) =>
        `La mémoire réservée a atteint ${level} de sa limite pendant ${minutes} ; des applications ont pu refuser de s'ouvrir. Les plus gros consommateurs : ${who}.`,
    },
  },
};
