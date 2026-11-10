// Identity cards of running apps (Apps › an app's detail).
export const identity = {
  title: "Identity card",
  checking: "Reading the file's details…",
  noExe: "Windows doesn't say which file this app runs (protected process).",
  fields: {
    publisher: "Publisher",
    product: "Product",
    version: "Version",
    signature: "Signature",
    location: "Location",
    installedAs: "Installed as",
  },
  sign: {
    signed: (signer: string) => `Signed by ${signer}`,
    signedCatalog: (signer: string) => `Signed by ${signer} (Windows catalog)`,
    signedNoName: "Signed",
    unsigned: "Not signed",
    invalid: "Invalid — changed after signing",
    unknown: "Couldn't be checked",
  },
  locations: {
    windows: "Windows folder",
    "program-files": "Program Files",
    "user-programs": "Your programs folder",
    "app-data": "AppData folder",
    temp: "Temporary folder",
    downloads: "Downloads",
    removable: "Removable drive",
    other: "Other folder",
  },
  copyPath: "Click to copy the full path",
  copied: "Path copied",
  online: {
    button: "Look up a description online",
    again: "Search again",
    searching: "Searching Wikidata and Wikipedia…",
    source: (source: string, when: string) => `Source: ${source}, ${when}`,
    open: "Read the article",
    none: (query: string) => `Nothing found online for “${query}”.`,
    privacy: "Only the product name is sent — never a file path, nor your name.",
  },
  pkg: {
    button: (manager: string) => `Ask ${manager} for its description`,
    loading: (manager: string) => `Asking ${manager}…`,
    none: (manager: string) => `${manager} has no description for it.`,
    from: (manager: string, text: string) => `From ${manager}: ${text}`,
  },
  caution: {
    pill: "To check",
    title: "Worth a second look",
  },
  tooltip: {
    publisher: (c: string) => `Publisher: ${c}`,
  },
  settings: {
    title: "App descriptions",
    toggle: "Look up descriptions online for unknown apps",
    hint: "From Wikidata and Wikipedia, only for the apps you open and that nothing else describes. Only the product name is sent; results are kept 30 days.",
  },
  ai: {
    product: "Product",
    publisher: "Publisher",
    signature: "Signature",
    location: "Location",
    installedAs: "Installed as",
    online: "Encyclopedia",
    caution: "Caution",
  },
  /** Simulated cards of the browser preview. */
  preview: {
    packageDescription: (name: string) => `${name}, as described by its package.`,
    cautionReason:
      "It isn't digitally signed, it isn't an installed program, and it runs from a temporary folder. Many small honest tools look like this, but so does unwanted software.",
    cautionAdvice:
      "If you don't know where it comes from: check its publisher in the file's properties, then run a scan with Windows Security (Virus & threat protection). On a work PC, ask IT.",
    itIs: (product: string) => `It is ${product}.`,
    itIsBy: (product: string, company: string) => `It is ${product}, published by ${company}.`,
    signedBy: (signer: string) => `Digitally signed by ${signer}.`,
    unsigned: "It isn't digitally signed.",
  },
};
