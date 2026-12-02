// Texts of the ai area (AI panel, Settings › AI assistant, prompts shown to the user).
// English is the reference; fr/ai.ts mirrors these keys.
//
// The data block sent to the model (aiContext.ts) stays in English on purpose:
// the model reads it fine in any language, and only its answer follows the user's language.
export const ai = {
  panel: {
    title: "AI assistant",
    chooseModel: "choose a model",
    newConversation: "New conversation",
    aiSettings: "AI settings",
    emptyTitle: "Get a second opinion",
    emptyText: "Your chosen AI reads the live numbers on this screen and explains what is going on, in plain words.",
    analyzeView: "Analyze this view",
    analyzeApp: (name: string) => `Analyze ${name}`,
    analyzeService: (name: string) => `Present the service ${name}`,
    liveAnalysis: (reason: string) => `Live analysis — ${reason}`,
    pickFirst: "First, pick a provider and model in ",
    pickFirstLink: "settings",
    pickFirstEnd: ".",
    dataSent: "Data sent",
    stopped: "Stopped.",
    reanalyze: "Re-analyze with fresh data",
    placeholder: "Ask about what you see…",
    stop: "Stop",
    send: "Send",
    setupFirst: (needsKey: boolean) => `Choose a model${needsKey ? " and save an API key" : ""} first, then ask again.`,
  },
  settings: {
    githubToken: "GitHub token",
    apiKey: "API key",
    optional: "(optional)",
    keySaved: "•••••••• saved — type to replace",
    pasteKey: "Paste your key",
    save: "Save",
    remove: "Remove",
    keySavedStatus: "Key saved securely.",
    keyRemovedStatus: "Key removed.",
    modelsAvailable: (n: number) => (n === 1 ? "1 model available." : `${n} models available.`),
    storedIn: (vault: string) => `Stored in ${vault}, never in plain text.`,
    vaultWindows: "Windows Credential Manager",
    vaultMac: "macOS Keychain",
    vaultOther: "the system keyring",
    serverAddress: "Server address",
    localServerHint: "Ollama: http://localhost:11434/v1 · LM Studio: http://localhost:1234/v1",
    openAiServerHint: "Change only for an OpenAI-compatible service (Azure, OpenRouter, a company gateway…).",
    model: "Model",
    loadModels: "Load models",
    liveAnalysis: "Live analysis",
    liveAnalysisHint: "Automatically ask for an analysis when your PC's health gets worse (at most every 5 minutes).",
    privacy:
      "🔒 Only a summary of measurements is sent: app names and resource figures. Your machine name, file paths and documents are never included. You can see the exact text under “Data sent” in each answer.",
    previewNothingSent: " (Preview mode: nothing is actually sent.)",
  },
  copilot: {
    looking: "Looking for GitHub Copilot CLI…",
    notInstalled: "GitHub Copilot CLI is not installed",
    installIntro: "Vigil talks to Copilot through GitHub's official command-line tool. Install it once, then come back here:",
    orNode: "or, with Node.js: ",
    checkAgain: "Check again",
    defaultName: "GitHub Copilot CLI",
    subscription: "Needs a GitHub Copilot subscription (Free, Pro, Business or Enterprise).",
    switchAccountTitle: "Sign in with another GitHub account",
    switchAccount: "Switch account",
    signIn: "Sign in with GitHub",
    notSignedIn: "Not signed in yet.",
    askingCode: "Asking GitHub for a sign-in code…",
    waitingApproval: "Waiting for you to approve on GitHub…",
    notCompleted: "Sign-in did not complete.",
    steps: "1. Open GitHub's device page · 2. Enter this code · 3. Approve",
    copied: "Copied ✓",
    copyCode: "Copy code",
    openGithub: "Open GitHub",
    safety:
      "Copilot answers from the data Vigil sends, in an empty folder, with no permission to run tools or touch your files. Your GitHub sign-in is kept by the Copilot CLI in the system credential store.",
    signedInAs: (login: string, host: string) => `Signed in as ${login}${host}`,
    signedIn: "Signed in with GitHub",
    usingGh: (login: string | null) => `Using GitHub CLI's sign-in${login ? ` (${login})` : ""}`,
    usingSavedToken: "Using the GitHub token saved below",
    usingVariable: (name: string) => `Using the ${name} variable`,
  },
  providers: {
    anthropic: { vendor: "Anthropic", keyHint: "Create a key at console.anthropic.com → API keys.", modelHint: "claude-opus-5-5" },
    openAi: {
      vendor: "OpenAI or compatible",
      keyHint: "Create a key at platform.openai.com → API keys. Any OpenAI-compatible endpoint works too.",
      modelHint: "Use “Load models” to pick one",
    },
    gemini: {
      vendor: "Google",
      keyHint: "Create a key at aistudio.google.com → Get API key.",
      modelHint: "Use “Load models” to pick one",
    },
    copilot: {
      vendor: "GitHub · via Copilot CLI",
      keyHint:
        "Usually not needed: sign in with GitHub above. Alternatively, a fine-grained token with the “Copilot Requests” permission (classic ghp_ tokens are not accepted).",
      modelHint: "auto",
    },
    local: {
      name: "Local",
      vendor: "Ollama · LM Studio",
      keyHint: "Nothing leaves your computer. A key is only needed if your server requires one.",
      modelHint: "e.g. llama3.2, qwen2.5…",
    },
  },
  /** Extra line added to the system prompt; empty in English (the prompt is already in English). */
  answerLanguage: "",
  /** Instruction behind "Analyze" for one app. */
  analyzeApp: (name: string) =>
    `Look at ${name}. Is its resource use normal for this kind of app, is it part of why my computer is slow, and what can I do about it?`,
  /** Instruction behind "Ask AI about this service". */
  analyzeService: (display: string, name: string) =>
    `Present the Windows service "${display}" (${name}) in plain words: what it does, who provides it (Windows, a driver, an app installed on this PC — name it if you know it), and why it would be running here. Then: is it needed on this PC, is its resource use normal, and can I safely set it to Manual or Disabled — what would stop working if I did? Say how sure you are; if you don't know this service, say so rather than guessing from its name. Mention when IT approval is likely needed on a work PC, and never suggest disabling security software.`,
  /** Question sent by "Ask" on an observation. */
  explainInsight: (title: string, detail: string) =>
    `Explain this observation and what I should do about it: "${title}". ${detail}`,
  /** Why the live analysis started on its own. */
  statusChanged: (headline: string) => `My PC's status just changed to "${headline}".`,
  /** Instruction behind "Analyze this view", per view. */
  instructions: {
    overview: "Analyze my computer's current state. What is slowing it down, if anything, and what should I do first?",
    apps: "Review the apps currently running. Which ones are worth closing or reconfiguring, and why?",
    memory: "Analyze my memory situation. Is memory the bottleneck, where does it go, and how can I free some?",
    updates:
      "Look at my available software updates. Which are worth installing now (security fixes, browsers, runtimes), which can wait, and are there risks (major versions, apps that need closing first)? Mention when IT approval is likely needed on a work PC.",
    services:
      "Review my Windows services. Which running or automatic services are worth setting to Manual or Disabled to save resources, which must I keep, and what do the third-party ones do? Mention when IT approval is likely needed.",
    activity:
      "Summarize what happened on my PC recently from the activity history: what went wrong, what fixed itself, what I did, and whether anything needs attention now.",
    system:
      "Review this computer's hardware and software. Is it adequate for professional work, what is outdated or worn, and what would bring the biggest improvement?",
    crashes:
      "Investigate why this PC crashed, using the crash data (Windows event logs) and Vigil's measurements. For each crash, or group of similar crashes: the most likely cause (hardware, a driver, graphics, disk, memory, power, overheating or software), the evidence for it, how sure you are, and what the stop code means in plain words. Then give concrete steps in order, from the safest (update a named driver, check temperatures and vents, run Windows Memory Diagnostic or a disk check, look for a firmware/BIOS update) to what needs a technician or IT, and what would settle the question (for example the memory dump analysed by IT). Then go through the apps that crashed, froze or couldn't start, most affected first: the likely cause (the faulting module is where the error was noticed — Windows libraries such as KERNELBASE.dll or ntdll.dll only report an error raised by the app; a graphics driver, a security product or an add-in point outside it), what the error code means, any pattern (after an update, at startup, memory full, the same module in several apps), and what to try. Never invent drivers, modules or events that are not in the data.",
    storage:
      "Look at what fills my disk. Which folders or files are worth cleaning, which must not be touched, and how (built-in tools first)?",
    insights: "Go through Vigil's observations: which ones matter, which can I ignore, and what should I do?",
    timeline:
      "Look at the slowdowns of this period. When did my PC struggle, which apps were behind it, is there a pattern (time of day, same app), and what should I change?",
    weekly:
      "Go through my weekly report: was it a good week for my PC, what caused the slowdowns, what should I do first, and is anything worth telling IT about?",
    learn: "Based on my current numbers, explain the most important concepts to understand my computer's performance.",
  },
  /** Suggestion chips in the empty panel, per view. */
  suggestions: {
    overview: ["Why does my PC feel slow right now?", "What should I close first?", "Is anything abnormal?"],
    apps: ["Which app is the biggest problem?", "What is running in the background right now?", "Which of these can I safely close?"],
    memory: ["Do I need more RAM?", "Why is so much memory in use?", "Should I change my page file?"],
    updates: ["Which updates are important?", "Is it safe to update everything now?", "Which apps do I rarely need?"],
    services: ["Which services can I set to Manual?", "What is this third-party service?", "Is anything here slowing my PC?"],
    activity: ["Summarize what happened while I was away", "Is there a pattern in these problems?"],
    timeline: ["Why was my PC slow this afternoon?", "Did IT tasks in the background slow me down?", "Is there a pattern in these slowdowns?"],
    system: ["Is this computer good enough for my work?", "What would make it faster?", "Anything outdated or worn out?"],
    crashes: ["Why does my PC keep crashing?", "Why do my apps crash?", "Is it hardware or software?", "What should I tell IT?"],
    storage: ["What can I safely delete?", "Why is this folder so big?", "Is it worth cleaning my temp files?"],
    insights: ["Which of these matters most?", "Explain these observations simply"],
    weekly: ["What should I do first this week?", "Why was my PC slow this week?", "Is this worth reporting to IT?"],
    learn: ["Explain virtual memory with an analogy", "What is the difference between RAM and commit?"],
  },
  preview: {
    answer: (focus: string | undefined) => `**Preview mode** — this is a simulated answer. In the desktop app, your chosen provider writes it from the live data.

### What is going on
Memory is the bottleneck, not the processor: **13.3 GB of 16 GB** is in use and Windows is already compressing memory (about 600 MB) to cope.${
      focus ? `\n\nAbout **${focus}**: it is one of the larger consumers, but not the only one.` : ""
    }

### What to do, in order
1. **Shut down WSL/Docker when you are not using it** (\`wsl --shutdown\`) — frees ~3 GB at once.
2. **Close Chrome tabs you don't need**, or enable Memory Saver — 34 processes hold 2.6 GB.
3. **Quit and restart Teams** once a day — it slowly accumulates memory.

### Worth knowing
Microsoft Defender's activity is probably linked to your builds. Excluding your source folders needs IT approval — ask them rather than changing it yourself.`,
    requestingCode: "Requesting a device code from GitHub…",
    signedInAs: (login: string) => `Signed in as ${login}`,
  },
};
