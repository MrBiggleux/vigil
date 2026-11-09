import type { insights as en } from "../en/insights";

export const insights: typeof en = {
  title: "Constats",
  intro:
    "Ce que Vigil a remarqué, en termes simples. Les observations sur le processeur portent sur la dernière minute : un pic bref ne déclenche pas d'alerte.",
  allQuiet: "Tout est calme",
  allQuietText: "Rien n'utilise une quantité inhabituelle de ressources en ce moment.",
  learn: {
    title: "Comprendre",
    intro: "Les termes du Gestionnaire des tâches, de Process Explorer et de RAMMap, expliqués sans jargon.",
    aka: "Aussi appelé",
    seenIn: "Où le trouver",
  },
  glossary: {
    cpu: {
      term: "Processeur (CPU)",
      aka: "% processeur, temps processeur",
      short: "La partie de l'ordinateur qui fait réellement le travail.",
      body: [
        "Imaginez une équipe de cuisiniers : chaque cœur est un cuisinier. À 100 %, tous sont occupés et les nouvelles commandes doivent attendre : c'est là que les clics et la frappe commencent à traîner.",
        "Les pics brefs sont normaux (ouvrir une application, compiler). Ce qui compte, c'est une application qui reste haut longtemps.",
      ],
      seenIn: "Gestionnaire des tâches → colonne Processeur · Process Explorer → CPU",
    },
    ram: {
      term: "Mémoire physique (mémoire vive)",
      aka: "RAM, plage de travail, mémoire utilisée",
      short: "La mémoire rapide, à court terme, où les applications ouvertes gardent ce sur quoi elles travaillent.",
      body: [
        "La mémoire vive, c'est votre bureau : plus il est grand, plus vous pouvez garder de documents ouverts en même temps. Quand il est plein, il faut ranger des choses dans un tiroir (le disque) et les ressortir plus tard, et ces allers-retours sont lents.",
        "La « plage de travail » d'une application, c'est la place qu'elle occupe sur le bureau en ce moment.",
      ],
      seenIn: "Gestionnaire des tâches → colonne Mémoire · Process Explorer → Working Set",
    },
    commit: {
      term: "Mémoire virtuelle (validée)",
      aka: "Mémoire validée, charge validée, octets privés",
      short: "La mémoire réservée par les applications, qu'elle soit en mémoire vive ou non.",
      body: [
        "Les applications réservent de la mémoire à l'avance, comme on réserve une table au restaurant. Windows garantit que chaque réservation pourra être honorée, en mémoire vive ou dans le fichier d'échange sur le disque.",
        "Le total des réservations ne peut pas dépasser la limite (mémoire vive + fichier d'échange). Quand on s'en approche, des applications peuvent refuser de s'ouvrir ou planter avec des erreurs « mémoire insuffisante », même si la mémoire vive semble aller bien.",
      ],
      seenIn: "Gestionnaire des tâches → Performance → Mémoire → Validée · Process Explorer → Private Bytes",
    },
    pagefile: {
      term: "Fichier d'échange",
      aka: "pagefile.sys, swap",
      short: "Un fichier sur le disque qui sert de débordement à la mémoire vive.",
      body: [
        "Quand la mémoire vive est pleine, Windows déplace dans le fichier d'échange la mémoire qui n'a pas servi depuis un moment. Il est bien plus lent que la mémoire vive : s'il est très sollicité, tout le système semble ramer.",
      ],
      seenIn: "Propriétés système → Paramètres système avancés → Performances → Mémoire virtuelle",
    },
    compression: {
      term: "Compression de la mémoire",
      aka: "Mémoire compressée",
      short: "Windows compresse la mémoire inactive au lieu de l'écrire sur le disque.",
      body: [
        "Compresser est plus rapide qu'écrire dans le fichier d'échange, alors Windows le fait d'abord. Un gros processus « Memory Compression » est le signe que la mémoire vive est juste, pas un problème en soi.",
      ],
      seenIn: "Gestionnaire des tâches → Performance → Mémoire → Utilisée (compressée)",
    },
    cache: {
      term: "Cache de fichiers (mémoire en attente)",
      aka: "Liste d'attente, mise en cache, fichiers mappés",
      short: "Des fichiers récemment utilisés, gardés en mémoire vive au cas où.",
      body: [
        "Une mémoire vive inutilisée est une mémoire gaspillée : Windows la remplit donc avec des fichiers que vous pourriez rouvrir. Cette mémoire est rendue aussitôt qu'une application en a besoin. C'est pourquoi la mémoire « disponible » est plus parlante que la mémoire « libre ».",
      ],
      seenIn: "Gestionnaire des tâches → Mémoire → En cache · RAMMap → Standby",
    },
    process: {
      term: "Processus ou application",
      aka: "PID, arborescence des processus",
      short: "Une application peut se composer de nombreux processus.",
      body: [
        "Un processus est un programme en cours d'exécution, avec sa propre mémoire, identifié par un numéro (PID). Les navigateurs, Teams ou VS Code en lancent beaucoup (un par onglet, extension ou auxiliaire) pour qu'un plantage n'emporte pas tout.",
        "Vigil regroupe les processus par application : vous voyez « Google Chrome : 2,6 Go » au lieu de 34 lignes séparées.",
      ],
      seenIn: "Process Explorer → arborescence des processus · Gestionnaire des tâches → onglet Détails",
    },
    disk: {
      term: "Activité du disque",
      aka: "E/S, lectures/écritures",
      short: "Ce qu'une application lit ou écrit sur le disque.",
      body: [
        "Même un SSD rapide devient un goulot d'étranglement quand plusieurs applications le sollicitent en même temps : en général les analyses antivirus, l'indexation, les outils de synchronisation et les compilations. Tout ce qui doit être chargé depuis le disque attend alors.",
      ],
      seenIn: "Gestionnaire des tâches → colonne Disque · Process Monitor → activité des fichiers",
    },
    kernel: {
      term: "Mémoire du noyau",
      aka: "Réserve paginée / non paginée",
      short: "La mémoire utilisée par Windows lui-même et par ses pilotes.",
      body: [
        "En général quelques centaines de mégaoctets. Si elle ne cesse d'augmenter au fil des jours, un pilote a peut-être une fuite de mémoire : un redémarrage soulage, et une mise à jour du pilote règle généralement le problème.",
      ],
      seenIn: "Gestionnaire des tâches → Mémoire → Réserve paginée / non paginée · RAMMap → Paged Pool",
    },
  },
};
