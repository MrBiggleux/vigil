// Texts of the insights area (Insights and Learn). English is the reference; fr/insights.ts mirrors these keys.
export const insights = {
  title: "Insights",
  intro:
    "What Vigil has noticed, in plain words. Processor observations are based on the last minute, so a short spike will not raise an alarm.",
  allQuiet: "All quiet",
  allQuietText: "Nothing is using an unusual amount of resources right now.",
  learn: {
    title: "Learn",
    intro: "The words Task Manager, Process Explorer and RAMMap use — explained without jargon.",
    aka: "Also called",
    seenIn: "Where to find it",
  },
  /** Plain-English explanations of the jargon (src/lib/glossary.ts gives the order). */
  glossary: {
    cpu: {
      term: "Processor (CPU)",
      aka: "CPU %, processor time",
      short: "The part of the computer that does the actual work.",
      body: [
        "Think of it as a team of cooks in a kitchen — each core is one cook. 100% means every cook is busy and new orders have to wait, which is when clicks and typing start to lag.",
        "Short spikes are normal (opening an app, compiling). What matters is an app that stays high for a long time.",
      ],
      seenIn: "Task Manager → CPU column · Process Explorer → CPU",
    },
    ram: {
      term: "Physical memory (RAM)",
      aka: "Working set, memory in use",
      short: "Fast, short-term memory where running apps keep what they are working on.",
      body: [
        "RAM is the desk you work on: the bigger it is, the more documents can stay open at once. When the desk is full, things must be put away in a drawer (the disk) and fetched back later — that back-and-forth is slow.",
        'An app\'s "working set" is how much of the desk it currently occupies.',
      ],
      seenIn: "Task Manager → Memory column · Process Explorer → Working Set",
    },
    commit: {
      term: "Virtual memory (commit)",
      aka: "Committed, commit charge, private bytes",
      short: "Memory that apps have reserved, whether or not it currently sits in RAM.",
      body: [
        "Apps book memory in advance, like reserving tables at a restaurant. Windows guarantees each booking can be honoured, either in RAM or in the page file on disk.",
        'The total of all bookings cannot exceed the commit limit (RAM + page file). When it gets close, apps may fail to open or crash with "out of memory" errors even though RAM looks fine.',
      ],
      seenIn: "Task Manager → Performance → Memory → Committed · Process Explorer → Private Bytes",
    },
    pagefile: {
      term: "Page file",
      aka: "pagefile.sys, swap",
      short: "A file on disk that acts as overflow for RAM.",
      body: [
        "When RAM is full, Windows moves memory that has not been used for a while into the page file. It is much slower than RAM, so heavy use of it makes the whole system feel sluggish.",
      ],
      seenIn: "System Properties → Advanced → Performance → Virtual memory",
    },
    compression: {
      term: "Memory compression",
      aka: "Compressed memory",
      short: "Windows squeezes idle memory instead of writing it to disk.",
      body: [
        'Compressing is faster than writing to the page file, so Windows does it first. A large "Memory Compression" process is a symptom of RAM being tight — not a problem by itself.',
      ],
      seenIn: "Task Manager → Performance → Memory → In use (Compressed)",
    },
    cache: {
      term: "File cache (standby)",
      aka: "Standby list, cached, mapped files",
      short: "Recently used files kept in RAM just in case.",
      body: [
        'Unused RAM is wasted RAM, so Windows fills it with files you might open again. This memory is handed back instantly when an app needs it, which is why "available" memory is more meaningful than "free" memory.',
      ],
      seenIn: "Task Manager → Memory → Cached · RAMMap → Standby",
    },
    process: {
      term: "Process vs. app",
      aka: "PID, process tree",
      short: "One app can be made of many processes.",
      body: [
        "A process is a running program with its own memory, identified by a number (PID). Browsers, Teams or VS Code start many of them — one per tab, extension or helper — so that one crash does not bring everything down.",
        'Vigil groups processes by app so you see "Google Chrome: 2.6 GB" instead of 34 separate lines.',
      ],
      seenIn: "Process Explorer → process tree · Task Manager → Details tab",
    },
    disk: {
      term: "Disk activity",
      aka: "I/O, reads/writes",
      short: "How much an app is reading from or writing to the drive.",
      body: [
        "Even fast SSDs become a bottleneck when several apps hammer them at once — typically antivirus scans, indexing, sync tools and builds. Everything that needs to load from disk then waits.",
      ],
      seenIn: "Task Manager → Disk column · Process Monitor → file activity",
    },
    kernel: {
      term: "Kernel memory",
      aka: "Paged / non-paged pool",
      short: "Memory used by Windows itself and its drivers.",
      body: [
        "Usually a few hundred megabytes. If it keeps growing over days, a driver may be leaking memory — a restart helps and a driver update usually fixes it.",
      ],
      seenIn: "Task Manager → Memory → Paged / Non-paged pool · RAMMap → Paged Pool",
    },
  },
};
