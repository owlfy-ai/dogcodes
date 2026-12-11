import type { AgentUiMessages } from "./agentUi";
import type { UiMessages } from "./locales/ui/en";
export type UiLanguage =
  | "system"
  | "zh-CN"
  | "zh-TW"
  | "en"
  | "ja"
  | "ko"
  | "fr"
  | "de"
  | "es"
  | "pt-BR"
  | "ru"
  | "it";

export type ResolvedLanguage = Exclude<UiLanguage, "system">;

export interface LanguageInfo {
  id: UiLanguage;
  label: string;
  nativeLabel: string;
}

export interface TranslationDict extends UiMessages {
  agentUi: AgentUiMessages;
  common: {
    systemDefault: string;
    light: string;
    dark: string;
    save: string;
    saving: string;
    cancel: string;
    confirm: string;
    delete: string;
    retry: string;
    close: string;
    copy: string;
    copied: string;
    loading: string;
    error: string;
  };
  preferences: {
    title: string;
    open: string;
    language: string;
    theme: string;
    scale: string;
    usage: string;
    upgrade: string;
    disconnect: string;
    system: string;
    quotaDisplay: string;
    showRemaining: string;
    showUsed: string;
    remaining: string;
    used: string;
    zoomIn: string;
    zoomOut: string;
    actualSize: string;
  };
  backgroundService: {
    closeTitle: string;
    closeWarning: string;
    closeConfirm: string;
    restart: string;
    confirmTitle: string;
    warning: string;
    failed: string;
  };
  languages: Record<UiLanguage, string>;
  nav: {
    newConversation: string;
    conversations: string;
    creating: string;
    agentManagement: string;
    mainNav: string;
    toggleSidebar: string;
    history: string;
    pin: string;
    unpin: string;
    archive: string;
    rename: string;
    deleteTask: string;
    newProject: string;
    createProject: string;
    editProject: string;
    sortBy: string;
    sectionSortBy: string;
    recentUpdated: string;
    manualSort: string;
    pinnedSection: string;
    projectsSection: string;
    archivedSection: string;
  };
  header: {
    temporaryWorkspace: string;
    toggleTerminal: string;
    collapseTerminal: string;
    toggleReview: string;
    detachedReview: string;
  };
  welcome: {
    greeting: string;
    readyAgentSelected: string;
    noAgentAvailable: string;
    dropFiles: string;
    retry: string;
    openFolder: string;
    selectProject: string;
  };
  voiceInput: Record<string, string>;
  composer: {
    steer: string;
    steerSuccess: string;
    followupQueued: string;
    followupFailed: string;
    steerAccepted: string;
    steerRejected: string;
    steerUnconfirmed: string;
    placeholder: string;
    addAttachment: string;
    send: string;
    stop: string;
    localExecution: string;
    selectAgent: string;
    nextRoundAgent: string;
    currentAgent: string;
    quotaExhausted: string;
    tooltipShortcuts: string;
    quotaOut: string;
    quotaNoOtherAgent: string;
    quotaOutUntil: string;
    quotaSwitch: string;
    quotaSwitchTooltip: string;
    quotaResumeTooltip: string;
    enableInManagement: string;
  };
  turn: {
    copy: string;
    copied: string;
    undo: string;
    fork: string;
    thinking: string;
    duration: string;
    tokens: string;
  };
  terminal: {
    title: string;
    projectTerminal: string;
    starting: string;
    connecting: string;
    adjustHeight: string;
    newTerminal: string;
    closeTerminal: string;
    reconnecting: string;
  };
  review: {
    changes: string;
    stage: string;
    unstage: string;
    discard: string;
    commitAndPush: string;
    generateCommit: string;
    selectCommitAgent: string;
    selectCommitLanguage: string;
    commitLanguage: string;
    allFiles: string;
  };
  remoteDevices: {
    title: string;
    subtitle: string;
    setupTitle: string;
    description: string;
    stepOpen: string;
    stepScan: string;
    service: string;
    serviceUpdateRequired: string;
    connected: string;
    disconnected: string;
    connecting: string;
    generate: string;
    regenerate: string;
    processing: string;
    loading: string;
    trustNote: string;
    scanTitle: string;
    expires: string;
    qrAlt: string;
    qrPlaceholder: string;
    qrHint: string;
    expiredTitle: string;
    expired: string;
    copy: string;
    copied: string;
    qrFailed: string;
    copyFailed: string;
    requestFailed: string;
    pairedDevices: string;
    phone: string;
    revokeDevice: string;
    revoke: string;
    emptyDevices: string;
  };
  agentManagement: {
    title: string;
    description: string;
    refreshStatus: string;
    refreshing: string;
    installedCount: string;
    quotaCalculation: string;
    refreshSuccess: string;
    refreshDone: string;
    refreshPartialShort: string;
    refreshFailedShort: string;
    noRefreshableShort: string;
    refreshFailed: string;
    fetchingList: string;
    noRefreshable: string;
    progress: string;
  };
  agentWelcome: {
    title: string;
    continue: string;
    notInstalled: string;
    ready: string;
    loggedIn: string;
    connected: string;
    testing: string;
    demoData: string;
    authPending: string;
  };
}
