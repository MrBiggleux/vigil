import type { ai as en } from "../en/ai";

export const ai: typeof en = {
  panel: {
    title: "Assistant IA",
    chooseModel: "choisir un modèle",
    newConversation: "Nouvelle conversation",
    aiSettings: "Réglages de l'IA",
    emptyTitle: "Un deuxième avis",
    emptyText:
      "L'IA de votre choix lit les mesures en direct de cet écran et vous explique ce qui se passe, avec des mots simples.",
    analyzeView: "Analyser cette vue",
    analyzeApp: (name: string) => `Analyser ${name}`,
    analyzeService: (name: string) => `Présenter le service ${name}`,
    liveAnalysis: (reason: string) => `Analyse en direct — ${reason}`,
    pickFirst: "Choisissez d'abord un fournisseur et un modèle dans les ",
    pickFirstLink: "réglages",
    pickFirstEnd: ".",
    dataSent: "Données envoyées",
    stopped: "Arrêté.",
    reanalyze: "Analyser de nouveau avec des données fraîches",
    placeholder: "Posez une question sur ce que vous voyez…",
    stop: "Arrêter",
    send: "Envoyer",
    setupFirst: (needsKey: boolean) =>
      `Choisissez d'abord un modèle${needsKey ? " et enregistrez une clé d'API" : ""}, puis posez de nouveau votre question.`,
  },
  settings: {
    githubToken: "Jeton GitHub",
    apiKey: "Clé d'API",
    optional: "(facultatif)",
    keySaved: "•••••••• enregistrée — saisissez-en une autre pour la remplacer",
    pasteKey: "Collez votre clé",
    save: "Enregistrer",
    remove: "Supprimer",
    keySavedStatus: "Clé enregistrée en lieu sûr.",
    keyRemovedStatus: "Clé supprimée.",
    modelsAvailable: (n: number) => (n <= 1 ? `${n} modèle disponible.` : `${n} modèles disponibles.`),
    storedIn: (vault: string) => `Conservée dans ${vault}, jamais en clair.`,
    vaultWindows: "le Gestionnaire d'identification de Windows",
    vaultMac: "le trousseau de macOS",
    vaultOther: "le trousseau du système",
    serverAddress: "Adresse du serveur",
    localServerHint: "Ollama : http://localhost:11434/v1 · LM Studio : http://localhost:1234/v1",
    openAiServerHint:
      "À modifier seulement pour un service compatible OpenAI (Azure, OpenRouter, une passerelle d'entreprise…).",
    model: "Modèle",
    loadModels: "Charger les modèles",
    liveAnalysis: "Analyse en direct",
    liveAnalysisHint:
      "Demander automatiquement une analyse quand l'état de votre PC se dégrade (au plus une fois toutes les 5 minutes).",
    privacy:
      "🔒 Seul un résumé des mesures est envoyé : noms des applications et chiffres d'utilisation des ressources. Le nom de votre ordinateur, les chemins de fichiers et vos documents ne sont jamais inclus. Le texte exact est visible sous « Données envoyées » dans chaque réponse.",
    previewNothingSent: " (Mode aperçu : rien n'est réellement envoyé.)",
  },
  copilot: {
    looking: "Recherche de GitHub Copilot CLI…",
    notInstalled: "GitHub Copilot CLI n'est pas installé",
    installIntro:
      "Vigil dialogue avec Copilot grâce à l'outil officiel de GitHub en ligne de commande. Installez-le une fois, puis revenez ici :",
    orNode: "ou, avec Node.js : ",
    checkAgain: "Vérifier de nouveau",
    defaultName: "GitHub Copilot CLI",
    subscription: "Nécessite un abonnement GitHub Copilot (Free, Pro, Business ou Enterprise).",
    switchAccountTitle: "Se connecter avec un autre compte GitHub",
    switchAccount: "Changer de compte",
    signIn: "Se connecter avec GitHub",
    notSignedIn: "Pas encore connecté.",
    askingCode: "Demande d'un code de connexion à GitHub…",
    waitingApproval: "En attente de votre approbation sur GitHub…",
    notCompleted: "La connexion n'a pas abouti.",
    steps: "1. Ouvrez la page d'appareil de GitHub · 2. Saisissez ce code · 3. Approuvez",
    copied: "Copié ✓",
    copyCode: "Copier le code",
    openGithub: "Ouvrir GitHub",
    safety:
      "Copilot répond à partir des données envoyées par Vigil, dans un dossier vide, sans permission d'exécuter des outils ni de toucher à vos fichiers. Votre connexion GitHub est conservée par Copilot CLI dans le magasin d'identifiants du système.",
    signedInAs: (login: string, host: string) => `Connecté en tant que ${login}${host}`,
    signedIn: "Connecté avec GitHub",
    usingGh: (login: string | null) => `Utilise la connexion de GitHub CLI${login ? ` (${login})` : ""}`,
    usingSavedToken: "Utilise le jeton GitHub enregistré ci-dessous",
    usingVariable: (name: string) => `Utilise la variable ${name}`,
  },
  providers: {
    anthropic: {
      vendor: "Anthropic",
      keyHint: "Créez une clé sur console.anthropic.com → API keys.",
      modelHint: "claude-opus-5-5",
    },
    openAi: {
      vendor: "OpenAI ou compatible",
      keyHint:
        "Créez une clé sur platform.openai.com → API keys. Tout service compatible OpenAI fonctionne aussi.",
      modelHint: "« Charger les modèles » pour en choisir un",
    },
    gemini: {
      vendor: "Google",
      keyHint: "Créez une clé sur aistudio.google.com → Get API key.",
      modelHint: "« Charger les modèles » pour en choisir un",
    },
    copilot: {
      vendor: "GitHub · par Copilot CLI",
      keyHint:
        "En général inutile : connectez-vous avec GitHub ci-dessus. Sinon, un jeton à granularité fine avec l'autorisation « Copilot Requests » (les jetons classiques ghp_ ne sont pas acceptés).",
      modelHint: "auto",
    },
    local: {
      name: "Local",
      vendor: "Ollama · LM Studio",
      keyHint: "Rien ne quitte votre ordinateur. Une clé n'est nécessaire que si votre serveur en demande une.",
      modelHint: "par ex. llama3.2, qwen2.5…",
    },
  },
  answerLanguage:
    "Language: always answer in French (français), whatever the language of the data or of earlier messages, in plain words for a non-technical person, using « vous ». Keep app, product, process and service names exactly as they are. Write sizes with French units (Go, Mo, Ko).",
  analyzeApp: (name: string) =>
    `Regardez ${name}. Son utilisation des ressources est-elle normale pour ce genre d'application, contribue-t-elle à la lenteur de mon ordinateur, et que puis-je faire ?`,
  analyzeService: (display: string, name: string) =>
    `Présentez le service Windows « ${display} » (${name}) en termes simples : ce qu'il fait, qui le fournit (Windows, un pilote, une application installée sur ce PC — nommez-la si vous la connaissez) et pourquoi il tournerait ici. Ensuite : est-il utile sur ce PC, son utilisation des ressources est-elle normale, et puis-je le passer sans risque en Manuel ou Désactivé — qu'est-ce qui cesserait de fonctionner ? Dites à quel point vous êtes sûr ; si vous ne connaissez pas ce service, dites-le plutôt que de deviner d'après son nom. Signalez quand l'accord du service informatique est probablement nécessaire sur un PC professionnel, et ne suggérez jamais de désactiver un logiciel de sécurité.`,
  explainInsight: (title: string, detail: string) =>
    `Expliquez-moi ce constat et ce que je devrais faire : « ${title} ». ${detail}`,
  statusChanged: (headline: string) => `L'état de mon PC vient de passer à « ${headline} ».`,
  instructions: {
    overview:
      "Analysez l'état actuel de mon ordinateur. Qu'est-ce qui le ralentit, s'il y a quelque chose, et que dois-je faire en premier ?",
    apps: "Passez en revue les applications en cours d'exécution. Lesquelles vaut-il la peine de fermer ou de reconfigurer, et pourquoi ?",
    memory:
      "Analysez la situation de ma mémoire. La mémoire est-elle le goulot d'étranglement, où part-elle, et comment en libérer ?",
    updates:
      "Regardez les mises à jour disponibles pour mes logiciels. Lesquelles vaut-il la peine d'installer maintenant (correctifs de sécurité, navigateurs, environnements d'exécution), lesquelles peuvent attendre, et y a-t-il des risques (versions majeures, applications à fermer d'abord) ? Précisez quand l'accord du service informatique sera probablement nécessaire sur un PC professionnel.",
    services:
      "Passez en revue mes services Windows. Quels services en cours d'exécution ou automatiques vaut-il la peine de passer en Manuel ou Désactivé pour économiser des ressources, lesquels dois-je garder, et à quoi servent ceux d'éditeurs tiers ? Précisez quand l'accord du service informatique sera probablement nécessaire.",
    activity:
      "Résumez ce qui s'est passé récemment sur mon PC d'après l'historique d'activité : ce qui a mal tourné, ce qui s'est réglé tout seul, ce que j'ai fait, et si quelque chose demande mon attention maintenant.",
    system:
      "Passez en revue le matériel et les logiciels de cet ordinateur. Convient-il à un usage professionnel, qu'est-ce qui est dépassé ou usé, et qu'est-ce qui apporterait la plus grande amélioration ?",
    crashes:
      "Enquêtez sur les plantages de ce PC, à partir des données de plantage (journaux d'événements de Windows) et des mesures de Vigil. Pour chaque plantage, ou groupe de plantages semblables : la cause la plus probable (matériel, un pilote, graphique, disque, mémoire, alimentation, surchauffe ou logiciel), les indices qui l'appuient, votre degré de certitude, et ce que signifie le code d'arrêt en termes simples. Donnez ensuite des étapes concrètes dans l'ordre, des plus sûres (mettre à jour un pilote nommé, vérifier les températures et les aérations, lancer le diagnostic de mémoire Windows ou une vérification du disque, chercher une mise à jour du micrologiciel/BIOS) à celles qui demandent un technicien ou le service informatique, et ce qui permettrait de trancher (par exemple le fichier de vidage mémoire analysé par le service informatique). Passez ensuite en revue les applications qui ont planté, se sont figées ou n'ont pas pu démarrer, les plus touchées d'abord : la cause probable (le module fautif est l'endroit où l'erreur a été constatée — les bibliothèques de Windows comme KERNELBASE.dll ou ntdll.dll ne font que signaler une erreur de l'application ; un pilote graphique, un logiciel de sécurité ou un module complémentaire désignent l'extérieur), ce que signifie le code d'erreur, les régularités (après une mise à jour, au démarrage, mémoire pleine, même module dans plusieurs applications) et quoi essayer. N'inventez jamais de pilotes, de modules ni d'événements absents des données.",
    storage:
      "Regardez ce qui remplit mon disque. Quels dossiers ou fichiers vaut-il la peine de nettoyer, auxquels ne faut-il pas toucher, et comment (outils intégrés d'abord) ?",
    insights:
      "Passez en revue les constats de Vigil : lesquels comptent, lesquels puis-je ignorer, et que dois-je faire ?",
    timeline:
      "Regardez les ralentissements de cette période. Quand mon PC a-t-il peiné, quelles applications en étaient la cause, y a-t-il une régularité (heure de la journée, même application), et que devrais-je changer ?",
    weekly:
      "Passez en revue mon bilan de la semaine : était-ce une bonne semaine pour mon PC, qu'est-ce qui a causé les ralentissements, par quoi commencer, et y a-t-il quelque chose à signaler au service informatique ?",
    learn:
      "À partir de mes chiffres actuels, expliquez les notions les plus importantes pour comprendre les performances de mon ordinateur.",
  },
  suggestions: {
    overview: [
      "Pourquoi mon PC semble-t-il lent en ce moment ?",
      "Que dois-je fermer en premier ?",
      "Y a-t-il quelque chose d'anormal ?",
    ],
    apps: [
      "Quelle application pose le plus de problèmes ?",
      "Qu'est-ce qui tourne en arrière-plan en ce moment ?",
      "Lesquelles puis-je fermer sans risque ?",
    ],
    memory: [
      "Ai-je besoin de plus de mémoire vive ?",
      "Pourquoi autant de mémoire est-elle utilisée ?",
      "Dois-je modifier mon fichier d'échange ?",
    ],
    updates: [
      "Quelles mises à jour sont importantes ?",
      "Puis-je tout mettre à jour maintenant sans risque ?",
      "De quelles applications ai-je rarement besoin ?",
    ],
    services: [
      "Quels services puis-je passer en Manuel ?",
      "À quoi sert ce service tiers ?",
      "Quelque chose ici ralentit-il mon PC ?",
    ],
    activity: ["Résumez ce qui s'est passé pendant mon absence", "Ces problèmes suivent-ils un schéma ?"],
    timeline: ["Pourquoi mon PC a-t-il ramé cet après-midi ?", "Des tâches du service informatique m'ont-elles ralenti ?", "Ces ralentissements suivent-ils un schéma ?"],
    system: [
      "Cet ordinateur est-il suffisant pour mon travail ?",
      "Qu'est-ce qui le rendrait plus rapide ?",
      "Quelque chose de dépassé ou d'usé ?",
    ],
    crashes: ["Pourquoi mon PC plante-t-il ?", "Pourquoi mes applications plantent-elles ?", "Est-ce matériel ou logiciel ?", "Que dire au service informatique ?"],
    storage: [
      "Que puis-je supprimer sans risque ?",
      "Pourquoi ce dossier est-il si gros ?",
      "Vaut-il la peine de nettoyer mes fichiers temporaires ?",
    ],
    insights: ["Lequel de ces constats compte le plus ?", "Expliquez-moi ces constats simplement"],
    weekly: ["Par quoi commencer cette semaine ?", "Pourquoi mon PC a-t-il ramé cette semaine ?", "Faut-il le signaler au service informatique ?"],
    learn: [
      "Expliquez la mémoire virtuelle avec une image",
      "Quelle différence entre la mémoire vive et la mémoire engagée ?",
    ],
  },
  preview: {
    answer: (focus: string | undefined) => `**Mode aperçu** — cette réponse est simulée. Dans l'application de bureau, le fournisseur de votre choix la rédige à partir des données en direct.

### Ce qui se passe
C'est la mémoire qui bloque, pas le processeur : **13,3 Go sur 16 Go** sont utilisés et Windows compresse déjà de la mémoire (environ 600 Mo) pour tenir le coup.${
      focus ? `\n\nÀ propos de **${focus}** : c'est l'un des plus gros consommateurs, mais pas le seul.` : ""
    }

### Que faire, dans l'ordre
1. **Arrêtez WSL/Docker quand vous ne vous en servez pas** (\`wsl --shutdown\`) — libère environ 3 Go d'un coup.
2. **Fermez les onglets Chrome inutiles**, ou activez l'économiseur de mémoire — 34 processus occupent 2,6 Go.
3. **Quittez et relancez Teams** une fois par jour — il accumule de la mémoire peu à peu.

### Bon à savoir
L'activité de Microsoft Defender est probablement liée à vos compilations. Exclure vos dossiers de sources demande l'accord du service informatique : demandez-le-lui plutôt que de modifier le réglage vous-même.`,
    requestingCode: "Demande d'un code d'appareil à GitHub…",
    signedInAs: (login: string) => `Connecté en tant que ${login}`,
  },
};
