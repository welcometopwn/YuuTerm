import {
  SessionStarts,
  RDP_TOOLS_KEY,
  changesRdpTarget,
  needsRdpReconnect,
} from "./session-starts";
import {
  useCallback,
  useMemo,
  useEffect,
  useLayoutEffect,
  useRef,
  Fragment,
  useState,
  type MouseEvent,
  type CSSProperties,
} from "react";
import { createRoot } from "react-dom/client";

import {
  brokenGateways,
  gatewayDependents,
  gatewayPath,
  viaLabel,
} from "./gateways";
import { WindowControls } from "./WindowControls";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Bot,
  BotMessageSquare,
  Plus,
  Undo2,
  Search,
  PanelLeft,
  LayoutGrid,
  GripVertical,
  Columns2,
  Square,
  Terminal as TerminalIcon,
  Folder,
  Settings2,
  ChevronDown,
  ChevronRight,
  Play,
  Unplug,
  X,
  Pencil,
  Check,
  ShieldCheck,
  Send,
  FileText,
  PanelRight,
  ArrowLeftRight,
  Route,
  ExternalLink,
  Zap,
  Maximize,
  Layers,
} from "lucide-react";

import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import {
  useWorkspaceLayout,
  updateWorkspaceLayout,
} from "./use-workspace-layout";
import {
  SIDEBAR_WIDE_FROM,
  toggleSidebarWidth,
  toolsWidth,
} from "./workspace-layout";
import { transfers } from "./transfer-queue";
import { deletions } from "./delete-queue";
import { pinnedFirst } from "./tab-order";
import { connectionState } from "./connection-state";
import { MoveToGroup } from "./MoveToGroup";
import { ManageGroup } from "./ManageGroup";

import { sessionSelection, contextSelection } from "./session-selection";
import { validMac } from "./wol";
import { statusSummary } from "./status-text";
import { RdpProbe } from "./RdpProbe";
import { RdpPane } from "./RdpPane";
import { type StorageRequest } from "./SshTools";
import { ToolsResizer } from "./ToolsResizer";
import { SplitWorkspace } from "./SplitWorkspace";
import { VncPane } from "./VncPane";

import { Broadcast } from "./Broadcast";
import { Workspaces } from "./Workspaces";
import { useWorkspaceRequests } from "./use-workspace-requests";
import {
  planRestore,
  readWorkspaces,
  restoreSummary,
  type SavedWorkspace,
} from "./saved-workspaces";
import { defaultStatistics, sessionStatistics } from "./statistics-format";
import { AiApproval, AiSession } from "./AiAccess";
import { Chat } from "./Chat";
import { autoKey } from "./network-presets";
import { useAiAccess } from "./use-ai-access";
import { Statistics } from "./Statistics";
import { ContextMenu, type MenuState } from "./ContextMenu";
import {
  blankProfile,
  tabColors,
  type TabStyle,
  type TabColor,
  connectable,
  protocolLabel,
  sessionDetail,
  behaviorOf,
  type Bootstrap,
  type Live,
  type Meta,
  type Preferences,
  type Profile,
  type Protocol,
} from "./types";

import { UpdateNotice } from "./UpdateNotice";
import {
  markFirstRun,
  startupNotice,
  type UpdateStatus,
} from "./update-notice";
import {
  parseDestination,
  explicitDestination,
  findBookmark,
  quickProfile,
} from "./quick-connect";
import {
  groupSessions,
  groupNames,
  loadCollapsed,
  loadGroupOrder,
  saveGroupOrder,
  saveCollapsed,
} from "./session-groups";
import { EditMonitor } from "./EditMonitor";
import { RestoreEdits } from "./RestoreEdits";
import { Files } from "./Files";

import { Modal } from "./Modal";
import { useAutomaticSync } from "./useAutomaticSync";
import { SessionTransfer } from "./SessionTransfer";
import { SessionIcon } from "./SessionIcon";

import {
  assignPane,
  fillPanes,
  layoutForKey,
  showTab,
  swapPane,
} from "./input-policy";
import "./style.css";
import "./settings.css";
import { applyChrome, themeFor, withTextColor } from "./themes";

import { useTabAttention } from "./use-tab-attention";

import { TabStrip } from "./TabStrip";

import { deferred } from "./deferred";

const TerminalPane = deferred(
  async () => (await import("./TerminalPane")).TerminalPane,
);
const Popout = deferred(async () => (await import("./Popout")).Popout);
const Appearance = deferred(
  async () => (await import("./Appearance")).Appearance,
);
const ProfileEditor = deferred(
  async () => (await import("./ProfileEditor")).ProfileEditor,
);
const RdpTools = deferred(async () => (await import("./RdpTools")).RdpTools);
const SshTools = deferred(async () => (await import("./SshTools")).SshTools);

const initial: Preferences = {
  version: 1,
  profiles: [],
  mocha: false,
  font_size: 14,
  statistics: defaultStatistics,
  font_family: "YuuTerm JetBrains Mono",
  scrollback_lines: 500,
  highlighting: {
    enabled: false,
    ipv4: true,
    ipv6: true,
    ipv4_color: "#89b4fa",
    ipv6_color: "#89b4fa",
    rules: [
      { keywords: "error, failed, failure, fatal, denied", color: "#f38ba8" },
      { keywords: "warning, warn, deprecated", color: "#f9e2af" },
      { keywords: "success, successful, passed, ready", color: "#a6e3a1" },
    ],
  },
};
type Paste = { id: number; text: string; send: () => void };
const QUICK_GROUP = "Quick connect · not saved";
const RECONNECT_DELAYS = [2, 5, 10, 30, 60];

function App() {
  const workspaceLayout = useWorkspaceLayout();
  const sidebar = workspaceLayout.sidebarOpen;
  const setSidebar = (open: boolean) => {
    try {
      updateWorkspaceLayout({ sidebarOpen: open });
    } catch (e) {
      error(`Could not save sidebar layout: ${e}`);
    }
  };
  const sidebarWidth = workspaceLayout.sidebarWidth;
  const setSidebarWidth = (width: number) => {
    try {
      updateWorkspaceLayout({ sidebarWidth: width });
    } catch (e) {
      error(`Could not save sidebar layout: ${e}`);
    }
  };
  const toolsPanelWidth = workspaceLayout.toolsWidth;
  const resizeTools = (width: number) => {
    try {
      updateWorkspaceLayout({ toolsWidth: toolsWidth(width) });
    } catch (e) {
      error(`Could not save tools panel width: ${e}`);
    }
  };
  const resizeSidebar = (width: number) =>
    setSidebarWidth(
      Math.max(200, Math.min(Math.max(200, window.innerWidth - 160), width)),
    );
  const toggleSidebar = () => {
    try {
      const next = toggleSidebarWidth(workspaceLayout);
      updateWorkspaceLayout({
        ...next,
        sidebarWidth: Math.max(
          200,
          Math.min(window.innerWidth - 160, next.sidebarWidth),
        ),
      });
    } catch (e) {
      error(`Could not save sidebar layout: ${e}`);
    }
  };
  const [contextMenu, setContextMenu] = useState<MenuState | null>(null);
  const [profileIconBusy, setProfileIconBusy] = useState(false);
  const closeContextMenu = useCallback(() => setContextMenu(null), []);
  const [rdpProbe, setRdpProbe] = useState(false);
  const [rdpLive, setRdpLive] = useState(false);
  const [appearance, setAppearance] = useState<Preferences | null>(null);
  const [pendingUpdate, setPendingUpdate] = useState<
    (UpdateStatus & { showCurrent?: boolean }) | null
  >(null);
  const queued = pendingUpdate?.latest ?? "";
  const [update, setUpdate] = useState<
    (UpdateStatus & { showCurrent?: boolean }) | null
  >(null);
  const [editMonitoring, setEditMonitoring] = useState(false);
  const [autoUploadIds, setAutoUploadIds] = useState<number[]>([]);
  const [noticeBottom, setNoticeBottom] = useState(12);
  const [chatOpen, setChatOpen] = useState(false);
  const [dispatchOpen, setDispatchOpen] = useState(false);
  const [workspacesOpen, setWorkspacesOpen] = useState(false);
  const [booted, setBooted] = useState(false);
  const [findRequest, setFindRequest] = useState({ id: 0, revision: 0 });
  const [popoutRequest, setPopoutRequest] = useState({ id: 0, revision: 0 });
  const [prefs, setPrefs] = useState(initial),
    [canSave, setCanSave] = useState(false),
    [notice, setNoticeText] = useState("");
  const [noticeKind, setNoticeKind] = useState<"info" | "success" | "error">(
    "info",
  );
  const [noticeRevision, setNoticeRevision] = useState(0);
  const [noticeHeld, setNoticeHeld] = useState(false);
  useEffect(() => {
    if (!notice) setNoticeHeld(false);
  }, [notice]);
  const setNotice = useCallback(
    (text: string, kind: "info" | "success" | "error" = "info") => {
      const secs = behaviorOf(prefsRef.current)[`${kind}_secs`];
      if (text && secs === 0) return;
      setNoticeText(text);
      setNoticeKind(kind);
      setNoticeRevision((n) => n + 1);
    },
    [],
  );
  const noticeSecs = behaviorOf(prefs)[`${noticeKind}_secs`];
  useEffect(() => {
    if (!notice || noticeHeld || noticeSecs === null) return;
    const timer = setTimeout(() => setNoticeText(""), noticeSecs * 1000);
    return () => clearTimeout(timer);
  }, [notice, noticeRevision, noticeHeld, noticeSecs]);
  const [filter, setFilter] = useState(""),
    [side, setSide] = useState<"sessions" | "files">("sessions");
  const [tabOrder, setOpen] = useState<number[]>([]),
    [panes, setPanes] = useState<(number | null)[]>([null, null, null, null]),
    [focused, setFocused] = useState(0),
    [layout, setLayout] = useState(1);
  const profilesById = useMemo(
    () => new Map(prefs.profiles.map((p) => [p.id, p])),
    [prefs.profiles],
  );
  const pinned = useMemo(
    () => new Set(prefs.profiles.filter((p) => p.tab?.pinned).map((p) => p.id)),
    [prefs.profiles],
  );
  const open = useMemo(() => pinnedFirst(tabOrder, pinned), [tabOrder, pinned]);
  const [closedTabs, setClosedTabs] = useState<{ id: number; index: number }[]>(
    [],
  );
  const lastClosed = closedTabs.find(
    (t) =>
      !open.includes(t.id) &&
      prefs.profiles.some((p) => p.id === t.id && connectable(p.protocol)),
  );
  const [focusRequest, setFocusRequest] = useState(0);
  // RDP bookmarks whose remote-tools side panel is open. Their SSH tools
  // sessions live in `lives` under an internal key (backend RDP_TOOLS_KEY).
  const [rdpTools, setRdpTools] = useState<number[]>([]);
  const [poppedTools, setPoppedTools] = useState<number[]>([]);
  // SSH bookmarks whose tools side panel is open, and the latest request to
  // open its storage view at a folder (from the Files menu).
  const [sshTools, setSshTools] = useState<number[]>([]);
  const [storageRequests, setStorageRequests] = useState<
    Record<number, StorageRequest>
  >({});
  const showFolderSizes = (profileId: number, path: string) => {
    setSshTools((t) => (t.includes(profileId) ? t : [...t, profileId]));
    setStorageRequests((r) => ({
      ...r,
      [profileId]: { path, revision: (r[profileId]?.revision ?? 0) + 1 },
    }));
  };

  const toolsLive = (rdpId: number) =>
    lives.find((l) => l.profileId === RDP_TOOLS_KEY + rdpId);
  const unlockKey = async (
    profileId: number,
    tools: boolean,
    current: () => boolean,
  ) =>
    current() &&
    (await invoke<boolean>("key_passphrase", { profileId, tools })) &&
    current();
  const autoTools = useRef(new Set<number>());
  const startTools = async (rdpId: number, automatic = false) => {
    const key = RDP_TOOLS_KEY + rdpId;
    if (
      editingTarget.current.has(rdpId) ||
      liveRef.current.some(
        (l) => l.profileId === key && !(automatic && l.meta?.finished),
      )
    )
      return;
    const request = starting.current.begin(key);
    if (!request) return;
    try {
      if (!automatic && !(await unlockKey(rdpId, true, request.current)))
        return;
      const started = await invoke<{
        id: number;
        protocol: Protocol;
        profileId: number;
      } | null>("rdp_tools_start", { profileId: rdpId, automatic });
      if (!started) {
        if (request.current())
          setNotice(
            "Remote tools need a sign-in. Choose Connect tools and save the password to connect automatically.",
          );
        return;
      }
      const { id, protocol, profileId } = started;
      if (!request.current()) {
        await closeLive({ id, profileId, protocol }).catch(error);
        return;
      }
      setLives((a) => [
        ...a.filter((l) => l.profileId !== profileId),
        { id, profileId, protocol },
      ]);
    } catch (e) {
      if (request.current()) error(e);
    } finally {
      request.finish();
    }
  };
  const stopTools = (rdpId: number) => {
    const key = RDP_TOOLS_KEY + rdpId;
    starting.current.cancel(key);
    const l = liveRef.current.find((live) => live.profileId === key);
    if (!l) return;
    void invoke("session_close", { id: l.id }).catch(error);
    setLives((a) => a.filter((v) => v.profileId !== l.profileId));
  };
  const [lives, renderLives] = useState<Live[]>([]),
    [draft, setDraft] = useState<Profile | null>(null),
    [settings, setSettings] = useState(false),
    [paste, setPaste] = useState<Paste | null>(null),
    [fixture, setFixture] = useState(false);
  const autoSync = useAutomaticSync(
    booted && (canSave || fixture),
    prefs,
    setPrefs,
    setNotice,
  );
  const [fixtureScope, setFixtureScope] = useState("");
  const [measureWebgl, setMeasureWebgl] = useState(false);
  const useGpu =
    !fixture ||
    fixtureScope.startsWith("local-") ||
    fixtureScope === "zsh-input" ||
    (fixtureScope === "performance" && measureWebgl);
  const [moveGroupId, setMoveGroupId] = useState<number | null>(null);
  const [manageGroup, setManageGroup] = useState<{
    name: string;
    remove: boolean;
  } | null>(null);
  const [deleteId, setDeleteId] = useState<number | null>(null);
  const [selectedSessions, setSelectedSessions] = useState<number[]>([]);
  const selectionAnchor = useRef<number | null>(null);
  const [bulkMoveIds, setBulkMoveIds] = useState<number[] | null>(null);
  const [bulkDeleteIds, setBulkDeleteIds] = useState<number[] | null>(null);
  const [actionBusy, setActionBusy] = useState(false);
  const actionWorking = useRef(false);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const [draggingSessions, setDraggingSessions] = useState(false);
  const pointerSessionDrag = useRef<{
    x: number;
    y: number;
    id: number;
    pointer: number;
    ids: number[];
    active: boolean;
    destination: { group: string; before: number | null } | null;
  } | null>(null);
  const suppressSessionClick = useRef(false);
  const [groupOrder, setGroupOrder] = useState(loadGroupOrder);
  const pointerGroupDrag = useRef<{
    x: number;
    y: number;
    name: string;
    pointer: number;
    active: boolean;
    /** Group to insert before; null = at the end. */
    destination: { before: string | null } | null;
  } | null>(null);
  useEffect(() => {
    setSelectedSessions([]);
    selectionAnchor.current = null;
  }, [filter]);
  useEffect(() => {
    setSelectedSessions((ids) => ids.filter((id) => profilesById.has(id)));
  }, [profilesById]);
  const view = settings ? (appearance ?? prefs) : prefs;
  const theme = themeFor(view.theme ?? "", view.mocha);
  useEffect(() => applyChrome(theme), [theme]);
  const openAppearance = () => {
    setAppearance(null);
    setSettings(true);
  };
  const liveRef = useRef(lives);
  // Make new IDs visible to close handlers before React commits the next render.
  const setLives = useCallback((update: (items: Live[]) => Live[]) => {
    liveRef.current = update(liveRef.current);
    renderLives(liveRef.current);
  }, []);
  const starting = useRef(new SessionStarts());
  const editingTarget = useRef(new Set<number>());
  const manuallyStopped = useRef(new Map<number, number>());
  const fixtureChecked = useRef(false);

  useEffect(() => {
    const ids = new Set(
      lives.filter((l) => l.protocol === "Ssh").map((l) => l.id),
    );
    transfers.retainConnections(ids);
    deletions.retainConnections(ids);
  }, [lives]);
  const activeId = panes[focused],
    active = activeId === null ? undefined : profilesById.get(activeId),
    activeLive = lives.find((l) => l.profileId === activeId);
  const activeRef = useRef(activeId);
  activeRef.current = activeId;
  const openRef = useRef(open);
  openRef.current = open;
  const error = (e: unknown) => setNotice(String(e), "error");
  const ai = useAiAccess(
    lives.map((l) => `${l.id}:${!!l.meta?.finished}`).join(),
    error,
  );
  const [aiSession, setAiSession] = useState<number | null>(null);
  const aiSessionLive = lives.find(
    (l) => l.id === aiSession && l.meta?.connected && !l.meta.finished,
  );
  const selectedShare = ai.shares.find((s) => s.id === aiSession);
  const aiShared = useMemo(
    () =>
      new Set(
        lives
          .filter((l) => ai.shares.some((s) => s.id === l.id))
          .map((l) => l.profileId),
      ),
    [lives, ai.shares],
  );
  const liveName = (id: number) => {
    const live = lives.find((l) => l.id === id);
    return (live && profilesById.get(live.profileId)?.name) ?? "Session";
  };
  const { attention, attend, clearAttention } = useTabAttention(
    activeId,
    open,
    behaviorOf(prefs),
  );
  const notifyCommand = (name: string, text: string) => {
    if (!notice || noticeKind === "success")
      setNotice(name + " · " + text, "success");
  };
  useEffect(() => {
    const pending = listen<string>("output-log-close-blocked", (e) =>
      setNotice(e.payload),
    );
    return () => {
      void pending.then((unlisten) => unlisten()).catch(() => {});
    };
  }, []);
  const rdpConnected = lives.some(
    (l) => l.protocol === "Rdp" && l.meta?.connected && !l.meta.finished,
  );
  const statsSignature = lives
    .map((l) => `${l.id}:${l.meta?.connected}:${l.meta?.finished}`)
    .join(",");
  useLayoutEffect(() => {
    if (!notice) return;
    const bars = Array.from(
      document.querySelectorAll<HTMLElement>(".session-statistics"),
    );
    const update = () =>
      setNoticeBottom(
        12 + Math.max(0, ...bars.map((b) => b.getBoundingClientRect().height)),
      );
    const observer = new ResizeObserver(update);
    bars.forEach((b) => observer.observe(b));
    update();
    return () => observer.disconnect();
  }, [notice, layout, sidebar, appearance, prefs, statsSignature]);
  useEffect(() => {
    void invoke<Bootstrap>("bootstrap")
      .then(async (b) => {
        setRdpProbe(b.rdp_probe);
        setRdpLive(b.rdp_live);
        setPrefs(b.prefs);
        setCanSave(b.can_save);
        setBooted(true);
        if (!b.can_save && !b.fixture) setNotice(b.notice);
        setFixture(b.fixture);
        setMeasureWebgl(!!b.measure_webgl);
        if (!b.fixture) markFirstRun(b.first_run_version);
        if (!b.fixture && b.prefs.update_check !== false)
          void invoke<UpdateStatus>("check_for_update")
            .then((status) => setUpdate(startupNotice(status)))
            .catch(() => {});
        if (b.fixture) {
          const scope = await invoke<string>("capture_scope");
          setFixtureScope(scope);
          if (scope === "changelog")
            setUpdate(
              startupNotice({
                current: "0.3.6",
                latest: "0.5.0",
                available: true,
                installable: true,
                notes: [
                  "### Added",
                  "- Pin tabs, give them a color and reopen closed tabs.",
                  "- Queue SFTP transfers and follow the SSH shell folder.",
                  "### Changed",
                  "- Keep up to 100,000 lines of terminal history.",
                  "### Fixed",
                  "- Send RDP shortcuts to the session they belong to.",
                ].join("\n"),
                current_notes: [
                  "### Added",
                  "- Schedule an update for the next time you quit YuuTerm.",
                  "### Changed",
                  "- Browse terminal themes with the arrow keys.",
                  "- Updated dependencies: tauri 2.12.7.",
                  "### Fixed",
                  "- Restore the previous window size after closing maximized.",
                  "### Security",
                  "- Verify the installer signature before starting an update.",
                  "### Removed",
                  "- Skip the extra uninstall prompt during upgrades.",
                  "**Full Changelog**: https://example.org",
                ].join("\n"),
              }),
            );
          if (scope === "workspaces-restart") return;
          if (scope === "ssh-password")
            void import("./fixture-rdp-checks")
              .then((m) => m.checkSshPassword())
              .catch(error);
          if (scope === "ssh-two")
            void import("./fixture-rdp-checks")
              .then((m) => m.checkSshTwo())
              .catch(error);
          if (scope === "quick-connect") {
            // Nothing auto-connects: the check types destinations itself.
            setSide("sessions");
            void import("./fixture-rdp-checks")
              .then((m) =>
                m.checkQuickConnect(
                  setPrefs as never,
                  () => prefsRef.current.profiles,
                ),
              )
              .catch(error);
            return;
          }
          setSide(
            scope === "files" ||
              ["Telnet", "Vnc", "Local"].includes(b.prefs.profiles[0]?.protocol)
              ? "sessions"
              : "files",
          );
          const ids = b.prefs.profiles.map((p) => p.id);
          if (scope === "rdp-splits") ids.splice(1);
          setOpen(ids);
          setPanes(ids.slice(0, 4));
          setLayout(scope === "local-readme" ? 2 : ids.length === 1 ? 1 : 4);
          ids.forEach(
            (id) =>
              void start(
                id,
                b.prefs.profiles.find((p) => p.id === id)?.protocol,
              ),
          );
          if (b.prefs.profiles[0]?.protocol === "Vnc" && scope === "vnc-real")
            void import("./fixture-vnc-real-checks")
              .then((m) => m.checkVncRealServer())
              .catch(error);
          else if (b.prefs.profiles[0]?.protocol === "Vnc")
            void import("./fixture-vnc-checks")
              .then((m) => m.checkVncFixture())
              .catch(error);
          if (b.prefs.profiles[0]?.protocol === "Rdp" && scope === "rdp-extras")
            void import("./fixture-rdp-extras")
              .then((m) => m.checkRdpExtras())
              .catch(error);
          if (b.prefs.profiles[0]?.protocol === "Rdp" && scope === "rdp-power")
            void import("./fixture-rdp-checks")
              .then((m) => m.checkRdpPower())
              .catch(error);
          if (
            b.prefs.profiles[0]?.protocol === "Rdp" &&
            scope === "rdp-network"
          )
            void import("./fixture-rdp-checks")
              .then((m) => m.checkRdpNetwork())
              .catch(error);
          if (
            b.prefs.profiles[0]?.protocol === "Rdp" &&
            scope === "rdp-refused"
          )
            void import("./fixture-rdp-checks")
              .then((m) => m.checkRdpRefused())
              .catch(error);
          if (
            b.prefs.profiles[0]?.protocol === "Rdp" &&
            scope === "gateway-rdp"
          )
            void import("./fixture-gateway-rdp")
              .then((m) => m.checkGatewayRdp())
              .catch(error);
          if (b.prefs.profiles[0]?.protocol === "Rdp" && scope === "rdp-splits")
            void import("./fixture-rdp-splits")
              .then((m) => m.checkRdpSplits(applyLayout))
              .catch(error);
          if (b.prefs.profiles[0]?.protocol === "Rdp" && scope === "rdp")
            void import("./fixture-rdp-checks")
              .then((m) => m.checkRdpFixture(applyLayout))
              .catch(error);
        }
      })
      .catch(error);
  }, []);
  useEffect(() => {
    if (
      fixture &&
      !["Vnc", "Rdp"].includes(prefs.profiles[0]?.protocol ?? "") &&
      fixtureScope !== "ssh-password" &&
      fixtureScope !== "ssh-two" &&
      !fixtureChecked.current &&
      lives.length === prefs.profiles.length &&
      lives.every(
        (l) =>
          (l.meta?.connected ||
            (["telnet-refused", "telnet-external"].includes(fixtureScope) &&
              l.meta?.finished)) &&
          (fixtureScope === "windows-openssh" ||
            fixtureScope === "linux-openssh" ||
            fixtureScope === "telnet-external" ||
            fixtureScope === "linux-ssh-tools" ||
            fixtureScope === "zsh-input" ||
            prefs.profiles[0]?.protocol === "Telnet" ||
            prefs.profiles[0]?.protocol === "Local" ||
            (l.meta.files?.length ?? 0) >= 2),
      )
    ) {
      fixtureChecked.current = true;
      void import("./fixture-checks")
        .then((m) => {
          const ids = lives
            .slice()
            .sort((a, b) => a.profileId - b.profileId)
            .map((l) => l.id);
          // "local-hold": an external script measures the idle session.
          if (fixtureScope === "local-hold") return;
          if (fixtureScope === "local-readme")
            return import("./fixture-readme").then((f) => f.captureReadme(ids));
          if (fixtureScope === "telnet-refused")
            return import("./fixture-telnet-refused").then((f) =>
              f.checkTelnetRefused(),
            );
          if (fixtureScope === "local-flood") {
            // Sustained output for the renderer measurement
            // (scripts/Test-LocalTerminal.ps1 -Flood).
            void invoke("session_input", {
              id: ids[0],
              bytes: [
                ...new TextEncoder().encode(
                  "1..3000000 | % { 'line ' + $_ + ' ' + ('x' * 90) }\r",
                ),
              ],
            });
            return;
          }
          if (fixtureScope === "local-terminal")
            return import("./fixture-local-checks").then((f) =>
              f.checkLocalTerminal(ids),
            );
          if (fixtureScope === "zsh-input")
            return import("./fixture-zsh-input").then((f) =>
              f.checkZshInput(ids),
            );
          if (
            fixtureScope === "layout-prepare" ||
            fixtureScope === "layout-restore"
          )
            return import("./fixture-file-layout").then((f) =>
              f.checkFileLayout(fixtureScope === "layout-prepare"),
            );
          if (fixtureScope === "search-flood")
            return import("./fixture-search-flood").then((f) =>
              f.checkSearchFlood(ids, setPrefs),
            );
          if (
            [
              "highlight-wrap",
              "highlight-import",
              "log-rotation",
              "serial-import",
              "bookmark-groups",
              "session-actions",
              "telnet-line",
            ].includes(fixtureScope)
          )
            return import("./fixture-terminal-features").then((f) =>
              f.checkTerminalFeatures(ids, setPrefs, fixtureScope),
            );
          if (fixtureScope === "telnet-external") return m.checkFixture(ids);
          return prefs.profiles[0]?.protocol === "Telnet" &&
            fixtureScope !== "transfer"
            ? m.checkTelnetFixture(ids, setPrefs)
            : m.checkFixture(ids);
        })
        .catch(error);
    }
  }, [fixture, fixtureScope, lives, prefs.profiles]);
  const isOpenTab = (id: number) => open.includes(id);
  const select = (id: number) => {
    setFocusRequest((n) => n + 1);
    setOpen((o) => (o.includes(id) ? o : [...o, id]));
    const at = panes.indexOf(id);
    if (at >= 0 && at < layout) setFocused(at);
    setPanes((a) => showTab(a, layout, focused, id).panes);
  };
  const [preparing, setPreparing] = useState<number[]>([]);
  const start = async (
    profileId: number,
    protocolOverride?: Protocol,
    replace = false,
  ) => {
    if (editingTarget.current.has(profileId)) return;
    const request = starting.current.begin(profileId);
    if (!request) return;
    setPreparing((a) => [...a, profileId]);
    try {
      const old = liveRef.current.find((l) => l.profileId === profileId);
      if (old && !old.meta?.finished && !replace) return;
      if (old) clearAttention(profileId);
      if (old && !old.meta?.finished) {
        // Unmount the running pane before the backend forgets its session;
        // otherwise its next placement reports "no longer exists".
        setLives((a) => a.filter((l) => l.id !== old.id));
        await new Promise((r) =>
          requestAnimationFrame(() => requestAnimationFrame(r)),
        );
      }
      if (old) await closeLive(old);
      if (!request.current()) return;
      const graphical =
        protocolOverride ?? profilesById.get(profileId)?.protocol;
      const tunnel = profilesById.get(profileId)?.wireguard;
      if (tunnel && localStorage.getItem(autoKey(tunnel)) === "1") {
        await invoke("wireguard_tunnel", { name: tunnel, action: "start" });
        if (!request.current()) return;
      }
      // Start loading xterm alongside IPC. A failed preload can retry on mount.
      if (graphical !== "Rdp" && graphical !== "Vnc")
        void TerminalPane.preload().catch(() => {});
      if (
        graphical !== "Local" &&
        graphical !== "Serial" &&
        (!(await unlockKey(profileId, false, request.current)) ||
          !request.current())
      )
        return;
      const { id, protocol, telnetLineEditing } =
        graphical === "Rdp" || graphical === "Vnc"
          ? {
              id: await invoke<number>(
                graphical === "Rdp" ? "rdp_open" : "vnc_open",
                { profileId },
              ),
              protocol: graphical,
              telnetLineEditing: false,
            }
          : await invoke<{
              id: number;
              protocol: Protocol;
              telnetLineEditing: boolean;
            }>("session_start", {
              profileId,
            });
      const live = { id, profileId, protocol, telnetLineEditing };
      if (!request.current()) {
        await closeLive(live).catch(error);
        return;
      }
      setLives((a) => [...a.filter((l) => l.profileId !== profileId), live]);
      return id;
    } catch (e) {
      if (request.current()) error(e);
    } finally {
      if (request.finish())
        setPreparing((a) => a.filter((id) => id !== profileId));
    }
  };
  // RDP sessions live in native controls with their own incarnation IDs.
  const closeLive = (l: Live) =>
    l.protocol === "Vnc"
      ? invoke("vnc_close", { id: l.id, remove: true })
      : l.protocol === "Rdp"
        ? invoke("rdp_session", { id: l.id, action: "close" })
        : invoke("session_close", { id: l.id });
  const disconnectLive = (l: Live) => {
    stopReconnect(l.profileId);
    manuallyStopped.current.set(l.profileId, l.id);
    void (
      l.protocol === "Vnc"
        ? invoke("vnc_close", { id: l.id, remove: false })
        : l.protocol === "Rdp"
          ? invoke("rdp_session", { id: l.id, action: "disconnect" })
          : invoke("session_disconnect", { id: l.id })
    ).catch(error);
  };
  const reconnects = useRef(
    new Map<
      number,
      { attempt: number; timer?: ReturnType<typeof setTimeout> }
    >(),
  );
  const stopReconnect = (profileId: number) => {
    clearTimeout(reconnects.current.get(profileId)?.timer);
    reconnects.current.delete(profileId);
  };
  useEffect(
    () => () =>
      reconnects.current.forEach((entry) => clearTimeout(entry.timer)),
    [],
  );
  const scheduleReconnect = (profileId: number) => {
    const entry = reconnects.current.get(profileId) ?? { attempt: 0 };
    clearTimeout(entry.timer);
    const name =
      prefsRef.current.profiles.find((p) => p.id === profileId)?.name ??
      "Session";
    if (entry.attempt >= RECONNECT_DELAYS.length) {
      reconnects.current.delete(profileId);
      setNotice(
        `${name}: automatic reconnect stopped after ${RECONNECT_DELAYS.length} attempts`,
        "error",
      );
      return;
    }
    const delay = RECONNECT_DELAYS[entry.attempt];
    entry.attempt += 1;
    setNotice(
      `${name}: connection lost, reconnecting in ${delay} s (attempt ${entry.attempt} of ${RECONNECT_DELAYS.length})`,
    );
    entry.timer = setTimeout(() => {
      if (
        reconnects.current.get(profileId) !== entry ||
        !openRef.current.includes(profileId)
      ) {
        stopReconnect(profileId);
        return;
      }
      void start(profileId).then((id) => {
        if (
          id === undefined &&
          reconnects.current.get(profileId) === entry &&
          !liveRef.current.some(
            (l) => l.profileId === profileId && !l.meta?.finished,
          )
        )
          scheduleReconnect(profileId);
      });
    }, delay * 1000);
    reconnects.current.set(profileId, entry);
  };
  const [closeAsk, setCloseAsk] = useState<number | null>(null);
  const requestClose = (profileId: number) => {
    const l = liveRef.current.find((l) => l.profileId === profileId);
    if (
      behaviorOf(prefsRef.current).confirm_close_connected &&
      l?.meta?.connected &&
      !l.meta.finished
    )
      setCloseAsk(profileId);
    else void close(profileId);
  };
  const cancelStart = (profileId: number) => {
    stopReconnect(profileId);
    manuallyStopped.current.delete(profileId);
    starting.current.cancel(profileId);
    setPreparing((ids) => ids.filter((id) => id !== profileId));
    void invoke("gateway_cancel", { profileId }).catch(error);
  };
  const close = async (profileId: number) => {
    cancelStart(profileId);
    const tools = liveRef.current.find(
      (l) => l.profileId === RDP_TOOLS_KEY + profileId,
    );
    const l = liveRef.current.find((l) => l.profileId === profileId);

    // Remove the tab from the UI first: its terminal and file panes stop
    // asking about the connection before the backend forgets it.
    const index = tabOrder.indexOf(profileId);
    if (index >= 0)
      setClosedTabs((items) =>
        [
          { id: profileId, index },
          ...items.filter((item) => item.id !== profileId),
        ].slice(0, 20),
      );
    const rest = openRef.current.filter((i) => i !== profileId);
    const wasActive = profileId === activeRef.current;
    const next = wasActive ? rest[rest.length - 1] : undefined;
    setLives((a) =>
      a.filter(
        (v) => v.profileId !== profileId && v.profileId !== tools?.profileId,
      ),
    );
    setRdpTools((t) => t.filter((v) => v !== profileId));
    setSshTools((t) => t.filter((v) => v !== profileId));
    setOpen((ids) => ids.filter((id) => id !== profileId));
    if (!rest.length) applyLayout(1);
    const cleared = panes.map((i) => (i === profileId ? null : i));
    const shown = next === undefined ? -1 : cleared.indexOf(next);
    // A tab already visible in another pane just takes focus; it never moves.
    if (shown >= 0 && shown < layout) setFocused(shown);
    setPanes((a) => {
      const left = a.map((i) => (i === profileId ? null : i));
      return fillPanes(
        next === undefined || (shown >= 0 && shown < layout)
          ? left
          : assignPane(left, focused, next),
        rest.length ? layout : 1,
        rest,
      );
    });
    if (wasActive) {
      // Show the last remaining tab; its files for a connected SSH session,
      // otherwise the session list (also when no tab is left: home screen).
      const nextLive = liveRef.current.find((v) => v.profileId === next);
      const nextHasFiles =
        nextLive?.protocol === "Ssh" &&
        nextLive.meta?.connected &&
        !nextLive.meta.finished;
      if (!nextHasFiles) setSide("sessions");
      else if (behaviorOf(prefsRef.current).files_on_connect) setSide("files");
    }
    if (tools) await invoke("session_close", { id: tools.id }).catch(error);
    if (l) await closeLive(l).catch(error);
  };
  const reopenTab = () => {
    if (!lastClosed) return;
    const { id, index } = lastClosed;
    setClosedTabs((items) => items.filter((t) => t.id !== id));
    setOpen((order) => [...order.slice(0, index), id, ...order.slice(index)]);
    const vacant = panes.slice(0, layout).indexOf(null);
    if (vacant === -1) select(id);
    else {
      setPanes((a) => assignPane(a, vacant, id));
      setFocused(vacant);
      setFocusRequest((n) => n + 1);
    }
    void start(id);
  };
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (
        !e.ctrlKey ||
        !e.shiftKey ||
        e.altKey ||
        e.metaKey ||
        e.key.toLowerCase() !== "t" ||
        e.isComposing ||
        document.querySelector("dialog[open]") ||
        (e.target instanceof Element && e.target.closest(".vnc-surface"))
      )
        return;
      e.preventDefault();
      e.stopPropagation();
      if (!e.repeat) reopenTab();
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  });
  const onDirectory = (id: number, shellPath: string) => {
    setLives((items) =>
      items.some(
        (l) => l.id === id && l.protocol === "Ssh" && l.shellPath !== shellPath,
      )
        ? items.map((l) =>
            l.id === id && l.protocol === "Ssh" ? { ...l, shellPath } : l,
          )
        : items,
    );
  };
  const onFollowShell = (id: number, followShell: boolean) => {
    setLives((items) =>
      items.map((l) =>
        l.id === id && l.protocol === "Ssh" ? { ...l, followShell } : l,
      ),
    );
  };
  const onMeta = (id: number, meta: Meta) => {
    const live = liveRef.current.find((l) => l.id === id);
    if (!live) return;
    const { meta: previous, profileId: owner } = live;
    // RDP remote-tools sessions show their files inside the tools panel.
    if (
      meta.protocol === "Rdp" &&
      meta.connected &&
      !previous?.connected &&
      !autoTools.current.has(id) &&
      prefsRef.current.profiles.find((p) => p.id === owner)?.rdp
        ?.tools_auto_connect
    ) {
      autoTools.current.add(id);
      setRdpTools((t) => (t.includes(owner) ? t : [...t, owner]));
      void startTools(owner, true);
    }
    if (
      owner < RDP_TOOLS_KEY &&
      meta.protocol === "Ssh" &&
      meta.connected &&
      !previous?.connected
    ) {
      if (
        owner === activeRef.current &&
        behaviorOf(prefsRef.current).files_on_connect
      )
        setSide("files");
      if (reconnects.current.has(owner)) {
        stopReconnect(owner);
        setNotice(
          `${prefsRef.current.profiles.find((p) => p.id === owner)?.name ?? "Session"} reconnected`,
          "success",
        );
      }
    }
    if (
      owner < RDP_TOOLS_KEY &&
      meta.protocol === "Ssh" &&
      meta.finished &&
      manuallyStopped.current.get(owner) !== id &&
      !previous?.finished &&
      openRef.current.includes(owner) &&
      (reconnects.current.has(owner) ||
        (meta.connection_lost && behaviorOf(prefsRef.current).auto_reconnect))
    )
      scheduleReconnect(owner);
    // The file sidebar follows the focused SSH connection: when it ends, show
    // the sessions again instead of a stale or empty file list.
    if (
      owner < RDP_TOOLS_KEY &&
      previous?.connected &&
      !meta.connected &&
      owner === activeRef.current
    )
      setSide("sessions");
    setLives((a) => a.map((l) => (l.id === id ? { ...l, meta } : l)));
  };
  const onLogging = useCallback((id: number, logging: Live["logging"]) => {
    setLives((a) => a.map((l) => (l.id === id ? { ...l, logging } : l)));
  }, []);
  const focus = (index: number) => setFocused(index);
  const focusDesktop = (index: number) => {
    setFocused(index);
    setFocusRequest((n) => n + 1);
  };
  const layoutRef = useRef({ panes, layout, focused });
  layoutRef.current = { panes, layout, focused };
  const restoreWorkspace = (workspace: SavedWorkspace) => {
    const plan = planRestore(workspace, {
      profiles: prefsRef.current.profiles,
      open: openRef.current,
      lives: liveRef.current.map((l) => ({
        profileId: l.profileId,
        finished: !!l.meta?.finished,
      })),
      viewportWidth: window.innerWidth,
    });
    if (!plan.restored.length) {
      setNotice(restoreSummary(workspace.name, plan), "error");
      return;
    }
    setWorkspacesOpen(false);
    setOpen(plan.open);
    setPanes(plan.panes);
    setLayout(plan.layout);
    setFocused(plan.focused);
    setFocusRequest((n) => n + 1);
    try {
      updateWorkspaceLayout({
        splits: plan.splits,
        sidebarOpen: plan.sidebarOpen,
        sidebarWidth: plan.sidebarWidth,
      });
    } catch (e) {
      error(`Could not save workspace layout: ${e}`);
    }
    for (const id of plan.connect)
      void start(
        id,
        prefsRef.current.profiles.find((p) => p.id === id)?.protocol,
      );
    setNotice(
      restoreSummary(workspace.name, plan),
      plan.skipped.length ? "info" : "success",
    );
  };
  useWorkspaceRequests(booted, {
    onRequest: (id) => {
      const workspace = readWorkspaces(localStorage).find((w) => w.id === id);
      if (workspace) restoreWorkspace(workspace);
      else setNotice("The requested workspace no longer exists.", "error");
    },
    isBlocked: () => !!document.querySelector("dialog[open]"),
    onDeferred: (id) => {
      const name = readWorkspaces(localStorage).find((w) => w.id === id)?.name;
      setNotice(
        `${name ? `Workspace “${name}”` : "The requested workspace"} opens after the open dialog is closed.`,
      );
    },
  });
  const applyLayout = (n: number) => {
    setLayout(n);
    setFocused((i) => Math.min(i, n - 1));
    setPanes((a) => fillPanes(a, n, openRef.current));
  };
  useEffect(() => {
    // F1/F2/F3 switch layouts everywhere; also suppresses WebView2's F3 find bar.
    const onKey = (e: KeyboardEvent) => {
      if (e.target instanceof Element && e.target.closest(".vnc-surface"))
        return;
      if (e.key === "F5" && !e.ctrlKey && !e.altKey && !e.shiftKey) {
        // Never reload the webview; F5 only refreshes the file browser, and
        // stays with the remote program while a terminal has focus.
        e.preventDefault();
        if (!(e.target instanceof Element && e.target.closest(".xterm")))
          window.dispatchEvent(new Event("yuuterm:refresh-files"));
        return;
      }
      const n = layoutForKey(e);
      if (!n) return;
      e.preventDefault();
      applyLayout(n);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);
  const save = async () => {
    if (!draft || profileIconBusy || editingTarget.current.has(draft.id))
      return;
    try {
      const before = prefsRef.current.profiles.find((p) => p.id === draft.id);
      if (changesRdpTarget(before, draft)) {
        const keys = [draft.id, RDP_TOOLS_KEY + draft.id];
        if (
          keys.some(
            (key) =>
              starting.current.has(key) ||
              liveRef.current.some((l) => l.profileId === key),
          )
        ) {
          throw new Error(
            "Close the remote desktop tab before changing its target, user or route.",
          );
        }
        editingTarget.current.add(draft.id);
      }
      const p = await invoke<Preferences>("save_profile", {
        profile: {
          ...draft,
          group: draft.group?.trim() ?? "",
          ...(draft.rdp && {
            rdp: {
              ...draft.rdp,
              tools_username: draft.rdp.tools_username?.trim() ?? "",
            },
          }),
        },
      });
      setPrefs(p);
      setDraft(null);
      setNotice("");
      // RDP negotiates clipboard sharing only while connecting, so a running
      // session reconnects to apply the change (owner decision, #23).
      const live = liveRef.current.find((l) => l.profileId === draft.id);
      if (
        draft.protocol === "Rdp" &&
        live?.protocol === "Rdp" &&
        !live.meta?.finished &&
        needsRdpReconnect(before, draft)
      )
        await start(draft.id, "Rdp", true);
    } catch (e) {
      error(e);
    } finally {
      editingTarget.current.delete(draft.id);
    }
  };
  const trust = lives.find((l) => l.meta?.trust);
  const decideTrust = (accept: boolean) => {
    if (trust)
      void invoke("session_trust", { id: trust.id, accept }).catch(error);
  };
  const duplicating = useRef(false);
  const duplicate = async (id: number) => {
    if (duplicating.current) return;
    duplicating.current = true;
    try {
      const updated = await invoke<Preferences>("duplicate_profile", {
        profileId: id,
      });
      setPrefs(updated);
      setNotice("");
    } catch (e) {
      error(e);
    } finally {
      duplicating.current = false;
    }
  };
  const [collapsed, setCollapsed] = useState(loadCollapsed);
  const toggleGroup = (name: string) =>
    setCollapsed((c) => {
      const next = new Set(c);
      if (!next.delete(name)) next.add(name);
      saveCollapsed(next);
      return next;
    });
  const prefsRef = useRef(prefs);
  prefsRef.current = prefs;
  const quickConnecting = useRef(false);
  // One click opens an unsaved PowerShell; an idle unsaved one is reused.
  const openLocal = async () => {
    if (quickConnecting.current) return;
    quickConnecting.current = true;
    try {
      const idle = prefs.profiles.find(
        (p) => p.temporary && p.protocol === "Local" && !open.includes(p.id),
      );
      let id = idle?.id;
      if (!id) {
        const names = new Set(prefs.profiles.map((p) => p.name));
        let name = "Local terminal";
        for (let n = 2; names.has(name); n++) name = `Local terminal ${n}`;
        const updated = await invoke<Preferences>("save_profile", {
          profile: {
            ...blankProfile(prefs.local_shell),
            name,
            protocol: "Local",
            port: 0,
            temporary: true,
          },
        });
        setPrefs(updated);
        id = updated.profiles.find((p) => p.temporary && p.name === name)?.id;
      }
      if (!id) throw "The local terminal could not be opened";
      select(id);
      await start(id, "Local");
    } catch (e) {
      error(e);
    } finally {
      quickConnecting.current = false;
    }
  };
  const quickConnect = async (text: string) => {
    const d = parseDestination(text);
    if (!d || quickConnecting.current) return;
    quickConnecting.current = true;
    try {
      let profile = findBookmark(prefs.profiles, d);
      if (!profile) {
        const updated = await invoke<Preferences>("save_profile", {
          profile: quickProfile(d),
        });
        setPrefs(updated);
        profile = findBookmark(updated.profiles, d);
      }
      if (!profile) throw "The quick-connect session was not saved";
      setFilter("");
      select(profile.id);
      await start(profile.id, profile.protocol);
    } catch (e) {
      error(e);
    } finally {
      quickConnecting.current = false;
    }
  };
  const matches = useMemo(() => {
    const query = filter.toLowerCase();
    return prefs.profiles.filter((p) =>
      `${p.name} ${p.host} ${p.group ?? ""}`.toLowerCase().includes(query),
    );
  }, [filter, prefs.profiles]);
  // Quick-connect sessions are listed first and are never saved to disk.
  const quickSessions = matches.filter((p) => p.temporary);
  const sidebarGroups = [
    ...(quickSessions.length
      ? [{ name: QUICK_GROUP, profiles: quickSessions }]
      : []),
    ...groupSessions(
      matches.filter((p) => !p.temporary),
      groupOrder,
    ),
  ];
  const visibleSessionIds = sidebarGroups
    .filter((g) => !g.name || !!filter.trim() || !collapsed.has(g.name))
    .flatMap((g) => g.profiles.map((p) => p.id));
  const closedProfiles = useMemo(() => {
    const ids = new Set(open);
    return prefs.profiles.filter((p) => !ids.has(p.id));
  }, [prefs.profiles, open]);
  const savedCount = prefs.profiles.filter((p) => !p.temporary).length;
  // Enter connects to a destination when it cannot be a search term or nothing
  // matched; otherwise it opens the single matching bookmark.
  const quick =
    filter.trim() && (explicitDestination(filter) || matches.length === 0)
      ? parseDestination(filter)
      : null;
  const runSessionAction = async (action: () => Promise<void>) => {
    if (actionWorking.current) return;
    actionWorking.current = true;
    setActionBusy(true);
    try {
      await action();
    } catch (e) {
      error(e);
    } finally {
      actionWorking.current = false;
      setActionBusy(false);
    }
  };
  const wakeSessions = (ids: number[]) =>
    runSessionAction(async () => {
      const result = await invoke<{
        sent: number;
        skipped: number;
        failed: number;
      }>("wake_profiles", { profileIds: ids });
      setNotice(
        `Wake packets sent to ${result.sent} computer(s). ${result.skipped} skipped, ${result.failed} failed.`,
        result.sent && !result.failed ? "success" : "error",
      );
    });
  const moveSessions = (
    ids: number[],
    group: string,
    beforeId: number | null,
  ) =>
    runSessionAction(async () => {
      const updated = await invoke<Preferences>("move_profiles", {
        profileIds: ids,
        group,
        beforeId,
      });
      setPrefs(updated);
      setCollapsed((old) => {
        const next = new Set(old);
        next.delete(group);
        saveCollapsed(next);
        return next;
      });
    });
  const moveGroupPointer = (
    event: React.PointerEvent,
    drag: NonNullable<typeof pointerGroupDrag.current>,
  ) => {
    if (
      !drag.active &&
      Math.hypot(event.clientX - drag.x, event.clientY - drag.y) < 6
    )
      return;
    if (!drag.active) {
      drag.active = true;
      event.currentTarget.setPointerCapture(event.pointerId);
    }
    event.preventDefault();
    const real = sidebarGroups.filter((g) => g.name !== QUICK_GROUP);
    const target = document
      .elementFromPoint(event.clientX, event.clientY)
      ?.closest<HTMLElement>(
        ".session-row[data-profile-id], [data-session-group], [data-session-list]",
      );
    const isCollapsed = (g: { name: string }) =>
      !!g.name && !filter.trim() && collapsed.has(g.name);
    let group: (typeof real)[number] | undefined;
    let after = false;
    if (target?.dataset.profileId) {
      const id = Number(target.dataset.profileId);
      group = real.find((g) => g.profiles.some((p) => p.id === id));
    } else if (target?.hasAttribute("data-session-group")) {
      group = real.find((g) => g.name === target.dataset.sessionGroup);
    } else if (target?.hasAttribute("data-session-list")) {
      group = real[real.length - 1];
      after = true;
    }
    if (group && !target?.hasAttribute("data-session-list")) {
      // Upper half of the whole group (header and rows) = before it, lower = after.
      const header = document.querySelector<HTMLElement>(
        `[data-session-group="${CSS.escape(group.name)}"]`,
      );
      const lastRow = isCollapsed(group)
        ? undefined
        : group.profiles[group.profiles.length - 1];
      const lastElement = lastRow
        ? document.querySelector<HTMLElement>(
            `.session-row[data-profile-id="${lastRow.id}"]`,
          )
        : null;
      const top = (header ?? target)?.getBoundingClientRect().top ?? 0;
      const bottom =
        (lastElement ?? header ?? target)?.getBoundingClientRect().bottom ??
        top;
      after = event.clientY > (top + bottom) / 2;
    }
    if (!group) {
      drag.destination = null;
      setDropTarget(null);
      return;
    }
    const next = real[real.indexOf(group) + 1];
    const before = after ? (next?.name ?? null) : group.name;
    drag.destination = before === drag.name ? null : { before };
    const lastRow = group.profiles[group.profiles.length - 1];
    setDropTarget(
      !drag.destination
        ? null
        : !after
          ? `gbefore:${group.name}`
          : isCollapsed(group) || !lastRow
            ? `gafter:${group.name}`
            : `after:${lastRow.id}`,
    );
  };
  const moveGroup = (name: string, before: string | null) => {
    const order = groupSessions(
      prefs.profiles.filter((p) => !p.temporary),
      groupOrder,
    )
      .map((g) => g.name)
      .filter((n) => n !== name);
    const at = before === null ? -1 : order.indexOf(before);
    order.splice(at < 0 ? order.length : at, 0, name);
    saveGroupOrder(order);
    setGroupOrder(order);
  };
  const groupPointerDown = (event: React.PointerEvent, name: string) => {
    if (event.button !== 0 || name === QUICK_GROUP) return;
    pointerGroupDrag.current = {
      x: event.clientX,
      y: event.clientY,
      name,
      pointer: event.pointerId,
      active: false,
      destination: null,
    };
  };
  const moveSessionPointer = (event: React.PointerEvent) => {
    const groupDrag = pointerGroupDrag.current;
    if (groupDrag) {
      if (groupDrag.pointer === event.pointerId)
        moveGroupPointer(event, groupDrag);
      return;
    }
    const drag = pointerSessionDrag.current;
    if (!drag || drag.pointer !== event.pointerId || actionWorking.current)
      return;
    if (
      !drag.active &&
      Math.hypot(event.clientX - drag.x, event.clientY - drag.y) < 6
    )
      return;
    if (!drag.active) {
      drag.active = true;
      setDraggingSessions(true);
      setSelectedSessions(drag.ids);
      event.currentTarget.setPointerCapture(event.pointerId);
    }
    event.preventDefault();
    const target = document
      .elementFromPoint(event.clientX, event.clientY)
      ?.closest<HTMLElement>(
        ".session-row[data-profile-id], [data-session-group], [data-session-list]",
      );
    const profile = target?.dataset.profileId
      ? prefs.profiles.find((p) => p.id === Number(target.dataset.profileId))
      : undefined;
    let indicator: string | null = null;
    if (profile && target) {
      const bounds = target.getBoundingClientRect();
      const lowerHalf = event.clientY > bounds.top + bounds.height / 2;
      const siblings =
        sidebarGroups.find((g) => g.profiles.some((p) => p.id === profile.id))
          ?.profiles ?? [];
      const next = lowerHalf
        ? siblings[siblings.findIndex((p) => p.id === profile.id) + 1]
        : profile;
      if (lowerHalf && !next) {
        drag.destination = { group: profile.group ?? "", before: null };
        indicator = `after:${profile.id}`;
      } else {
        drag.destination = { group: profile.group ?? "", before: next.id };
        indicator = `row:${next.id}`;
      }
    } else if (target?.hasAttribute("data-session-group")) {
      drag.destination = {
        group: target.dataset.sessionGroup ?? "",
        before: null,
      };
      indicator = `group:${drag.destination.group}`;
    } else if (target?.hasAttribute("data-session-list")) {
      const last = sidebarGroups[sidebarGroups.length - 1];
      const lastRow = last?.profiles[last.profiles.length - 1];
      drag.destination =
        last && lastRow && last.name !== QUICK_GROUP
          ? { group: last.name, before: null }
          : null;
      indicator = drag.destination ? `after:${lastRow!.id}` : null;
    } else {
      drag.destination = null;
    }
    setDropTarget(indicator);
  };
  const finishSessionPointer = (event: React.PointerEvent, cancel = false) => {
    const groupDrag = pointerGroupDrag.current;
    if (groupDrag) {
      if (groupDrag.pointer !== event.pointerId) return;
      pointerGroupDrag.current = null;
      setDropTarget(null);
      if (event.currentTarget.hasPointerCapture(event.pointerId))
        event.currentTarget.releasePointerCapture(event.pointerId);
      if (groupDrag.active) {
        event.preventDefault();
        suppressSessionClick.current = true;
        requestAnimationFrame(() => {
          suppressSessionClick.current = false;
        });
        if (!cancel && groupDrag.destination)
          moveGroup(groupDrag.name, groupDrag.destination.before);
      }
      return;
    }
    const drag = pointerSessionDrag.current;
    if (!drag || drag.pointer !== event.pointerId) return;
    pointerSessionDrag.current = null;
    setDraggingSessions(false);
    setDropTarget(null);
    if (event.currentTarget.hasPointerCapture(event.pointerId))
      event.currentTarget.releasePointerCapture(event.pointerId);
    if (drag.active) {
      event.preventDefault();
      suppressSessionClick.current = true;
      requestAnimationFrame(() => {
        suppressSessionClick.current = false;
      });
      if (!cancel && drag.destination)
        void moveSessions(
          drag.ids,
          drag.destination.group,
          drag.destination.before,
        );
    }
  };
  const sessionMenu = (event: MouseEvent, p: Profile) => {
    event.preventDefault();
    event.stopPropagation();
    const live = liveRef.current.find((l) => l.profileId === p.id);
    const connected = live && !live.meta?.finished;
    const bounds = event.currentTarget.getBoundingClientRect();
    const isTab = event.currentTarget.classList.contains("tab");
    const targets = isTab ? [p.id] : contextSelection(selectedSessions, p.id);
    if (!selectedSessions.includes(p.id)) selectionAnchor.current = p.id;
    setSelectedSessions(targets);
    if (targets.length > 1) {
      const profiles = prefs.profiles.filter((v) => targets.includes(v.id));
      setContextMenu({
        x: event.clientX || bounds.left + 12,
        y: event.clientY || bounds.top + 12,
        actions: [
          {
            label: "Connect selected sessions",
            disabled: actionBusy,
            run: () =>
              void runSessionAction(async () => {
                for (const profile of profiles) {
                  if (!connectable(profile.protocol)) continue;
                  const live = liveRef.current.find(
                    (v) => v.profileId === profile.id,
                  );
                  if (!live || live.meta?.finished) await start(profile.id);
                }
                setOpen((old) => [
                  ...new Set([
                    ...old,
                    ...profiles
                      .filter((v) => connectable(v.protocol))
                      .map((v) => v.id),
                  ]),
                ]);
              }),
          },
          {
            label: "Wake on LAN",
            disabled:
              actionBusy ||
              !profiles.some(
                (v) =>
                  v.mac_address &&
                  v.protocol !== "Local" &&
                  v.protocol !== "Serial",
              ),
            run: () => void wakeSessions(targets),
          },
          {
            label: "Move to group",
            disabled: actionBusy || (!canSave && !fixture),
            run: () => setBulkMoveIds(targets),
          },
          {
            label: "Copy hosts",
            run: () =>
              void navigator.clipboard
                .writeText(
                  [
                    ...new Set(
                      profiles
                        .filter(
                          (v) =>
                            v.protocol !== "Local" && v.protocol !== "Serial",
                        )
                        .map((v) => v.host)
                        .filter(Boolean),
                    ),
                  ].join("\n"),
                )
                .catch(error),
          },
          {
            label: "Delete sessions",
            destructive: true,
            disabled:
              actionBusy ||
              (!canSave && !fixture && profiles.some((v) => !v.temporary)),
            run: () => setBulkDeleteIds(targets),
          },
        ],
      });
      return;
    }
    const changeTab = (patch: Partial<TabStyle>) => {
      const style = { pinned: false, color: null, ...p.tab, ...patch };
      void invoke<Preferences>("set_tab_style", { profileId: p.id, style })
        .then(setPrefs)
        .catch(error);
    };
    const locked = !canSave && !fixture && !p.temporary;
    setContextMenu({
      x: event.clientX || bounds.left + 12,
      y: event.clientY || bounds.top + 12,
      swatches: isTab
        ? [null, ...(Object.keys(tabColors) as TabColor[])].map((color) => ({
            label: color ? color + " tab" : "Reset tab color",
            color: color ? tabColors[color] : null,
            disabled: locked,
            selected: (p.tab?.color ?? null) === color,
            run: () => changeTab({ color }),
          }))
        : undefined,
      actions: [
        ...(isTab
          ? [
              {
                label: p.tab?.pinned ? "Unpin tab" : "Pin tab",
                disabled: locked,
                run: () => changeTab({ pinned: !p.tab?.pinned }),
              },
            ]
          : []),
        ...(isTab && connected
          ? []
          : [
              {
                label: connected ? "Show session" : "Connect",
                disabled: !connectable(p.protocol),
                run: () => {
                  select(p.id);
                  if (!connected) void start(p.id);
                },
              },
            ]),
        {
          label: "Disconnect",
          disabled: !connected,
          run: () => {
            if (live) disconnectLive(live);
          },
        },
        ...(p.temporary
          ? [
              {
                label: "Save session",
                run: () =>
                  void invoke<Preferences>("save_profile", {
                    profile: { ...p, temporary: false },
                  })
                    .then((updated) => {
                      setPrefs(updated);
                      setNotice(`${p.name} saved`, "success");
                    })
                    .catch(error),
              },
            ]
          : []),
        { label: "Edit session", run: () => setDraft(structuredClone(p)) },
        {
          label: "Wake on LAN",
          disabled:
            actionBusy ||
            !p.mac_address ||
            p.protocol === "Local" ||
            p.protocol === "Serial",
          run: () => void wakeSessions([p.id]),
        },
        {
          label: "Move to group",
          disabled: !canSave && !fixture,
          run: () => setMoveGroupId(p.id),
        },
        ...(p.protocol === "Rdp" ||
        p.protocol === "Vnc" ||
        (p.protocol === "Ssh" &&
          (p.ssh.auth === "Password" || p.ssh.auth === "KeyFile"))
          ? [
              {
                label:
                  p.protocol === "Ssh" && p.ssh.auth === "KeyFile"
                    ? "Forget saved passphrase"
                    : "Forget saved password",
                run: () => {
                  void invoke<Preferences>("forget_saved_password", {
                    profileId: p.id,
                  })
                    .then((updated) => {
                      setPrefs(updated);
                      setNotice(
                        (p.protocol === "Ssh" && p.ssh.auth === "KeyFile"
                          ? "Saved passphrase removed for "
                          : "Saved password removed for ") + p.name,
                        "success",
                      );
                    })
                    .catch(error);
                },
              },
            ]
          : []),
        {
          label: "Duplicate session",
          disabled: !canSave && !fixture,
          run: () => {
            void duplicate(p.id);
          },
        },
        {
          label: "Copy host",
          run: () => {
            void navigator.clipboard.writeText(p.host).catch(error);
          },
        },
        {
          label: p.temporary ? "Remove session" : "Delete session",
          destructive: true,
          disabled: !canSave && !fixture && !p.temporary,
          run: () => setDeleteId(p.id),
        },
      ],
    });
  };
  if (rdpProbe) return <RdpProbe live={rdpLive} />;
  return (
    <div
      className={`app ${sidebar ? "" : "sidebar-hidden"}`}
      onPointerMove={moveSessionPointer}
      onPointerUp={(e) => finishSessionPointer(e)}
      onPointerCancel={(e) => finishSessionPointer(e, true)}
      style={{ "--sidebar-width": `${sidebarWidth}px` } as CSSProperties}
      onContextMenu={(event) => {
        if (
          (event.target as HTMLElement).closest(
            "input, textarea, [contenteditable=true]",
          )
        )
          return;
        event.preventDefault();
        if (document.querySelector("dialog[open]")) return;
        setContextMenu({
          x: event.clientX,
          y: event.clientY,
          actions: [
            {
              label: "New session",
              run: () => setDraft(blankProfile(prefs.local_shell)),
            },
            { label: "Settings", run: openAppearance },
          ],
        });
      }}
    >
      {contextMenu && (
        <ContextMenu menu={contextMenu} onClose={closeContextMenu} />
      )}
      <header className="topbar" data-tauri-drag-region>
        <div className="brand" data-tauri-drag-region>
          <TerminalIcon size={19} />
          <strong>YuuTerm</strong>
          {__YUUTERM_DEV_BUILD__ && (
            <span className="dev-build">{__YUUTERM_DEV_BUILD__}</span>
          )}
        </div>
        <WindowControls />
      </header>
      <aside className="sidebar">
        <div className="side-top">
          <div className="new-row">
            <button
              className="new-session"
              onClick={() => setDraft(blankProfile(prefs.local_shell))}
            >
              <Plus size={16} />
              New session
            </button>
            <button
              className="new-session local-terminal"
              aria-label="Open local terminal"
              title="Local terminal (not saved)"
              onClick={() => void openLocal()}
            >
              <TerminalIcon size={16} />
            </button>
          </div>
          <div className="side-tabs">
            <button
              className={side === "sessions" ? "selected" : ""}
              onClick={() => setSide("sessions")}
            >
              Sessions
            </button>
            <button
              className={side === "files" ? "selected" : ""}
              onClick={() => setSide("files")}
            >
              Files
            </button>
          </div>
        </div>
        {side === "sessions" ? (
          <>
            <div className="search">
              <Search size={14} />
              <input
                aria-label="Find a session"
                placeholder="Find a session or user@host"
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key !== "Enter") return;
                  e.preventDefault();
                  if (quick) {
                    if (quick.protocol === "Rdp") e.currentTarget.blur();
                    void quickConnect(filter);
                  } else if (matches.length === 1) {
                    if (matches[0].protocol === "Rdp") e.currentTarget.blur();
                    select(matches[0].id);
                    if (connectable(matches[0].protocol))
                      void start(matches[0].id);
                  }
                }}
              />
            </div>
            <div className="section-label">
              SAVED SESSIONS
              <SessionTransfer
                autoSync={autoSync}
                enabled={canSave || fixture}
                count={savedCount}
                onImported={setPrefs}
                error={error}
              />
            </div>
            <div
              className="session-list"
              data-session-list=""
              role="listbox"
              aria-label="Saved sessions"
              aria-multiselectable="true"
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  setSelectedSessions([]);
                  selectionAnchor.current = null;
                }
              }}
            >
              {selectedSessions.length > 1 && (
                <div className="session-selection-count" role="status">
                  {selectedSessions.length} selected
                </div>
              )}
              {draggingSessions &&
                !sidebarGroups.some(
                  (g) => !g.name && g.profiles.length > 0,
                ) && (
                  <div
                    className={`session-dropzone ${dropTarget === "group:" ? "drop-target" : ""}`}
                    aria-label="Move sessions to Ungrouped"
                    data-session-group=""
                  >
                    Ungrouped
                  </div>
                )}
              {sidebarGroups.map((g) => {
                const open =
                  !g.name || !!filter.trim() || !collapsed.has(g.name);
                return (
                  <Fragment key={`group:${g.name}`}>
                    {!g.name && (
                      <div
                        className={`session-dropzone draggable ${dropTarget === "group:" ? "drop-target" : ""} ${dropTarget === "gbefore:" ? "drop-before" : ""} ${dropTarget === "gafter:" ? "drop-after" : ""}`}
                        aria-label="Move sessions to Ungrouped"
                        data-session-group=""
                        title="Drag to move the ungrouped sessions"
                        onPointerDown={(e) => groupPointerDown(e, "")}
                      >
                        Ungrouped
                      </div>
                    )}
                    {g.name && (
                      <button
                        className={`session-group ${dropTarget === `group:${g.name}` ? "drop-target" : ""} ${dropTarget === `gbefore:${g.name}` ? "drop-before" : ""} ${dropTarget === `gafter:${g.name}` ? "drop-after" : ""}`}
                        data-session-group={g.name}
                        onPointerDown={(e) => groupPointerDown(e, g.name)}
                        aria-expanded={open}
                        title={open ? "Collapse group" : "Expand group"}
                        onClick={() => {
                          if (suppressSessionClick.current) return;
                          toggleGroup(g.name);
                        }}
                        onContextMenu={(event) => {
                          event.preventDefault();
                          event.stopPropagation();
                          if (g.profiles.every((p) => p.temporary)) return;
                          setContextMenu({
                            x: event.clientX,
                            y: event.clientY,
                            actions: [
                              {
                                label: "Rename group",
                                disabled: !canSave && !fixture,
                                run: () =>
                                  setManageGroup({
                                    name: g.name,
                                    remove: false,
                                  }),
                              },
                              {
                                label: "Delete group",
                                destructive: true,
                                disabled: !canSave && !fixture,
                                run: () =>
                                  setManageGroup({
                                    name: g.name,
                                    remove: true,
                                  }),
                              },
                            ],
                          });
                        }}
                      >
                        {open ? (
                          <ChevronDown size={13} />
                        ) : (
                          <ChevronRight size={13} />
                        )}
                        <span>{g.name}</span>
                        <small>{g.profiles.length}</small>
                      </button>
                    )}
                    {open &&
                      g.profiles.map((p) => {
                        const l = lives.find((l) => l.profileId === p.id);
                        return (
                          <div
                            className={`session-row ${activeId === p.id ? "active" : ""} ${g.name ? "grouped" : ""} ${selectedSessions.includes(p.id) ? "selected" : ""} ${dropTarget === `row:${p.id}` ? "drop-before" : ""} ${dropTarget === `after:${p.id}` ? "drop-after" : ""}`}
                            data-profile-id={p.id}
                            role="option"
                            aria-selected={selectedSessions.includes(p.id)}
                            draggable={false}
                            onPointerDown={(e) => {
                              if (
                                e.button !== 0 ||
                                actionBusy ||
                                (!canSave && !fixture) ||
                                (e.target as HTMLElement).closest(".edit")
                              )
                                return;
                              pointerSessionDrag.current = {
                                x: e.clientX,
                                y: e.clientY,
                                id: p.id,
                                pointer: e.pointerId,
                                ids: contextSelection(selectedSessions, p.id),
                                active: false,
                                destination: null,
                              };
                            }}
                            key={p.id}
                            onContextMenu={(event) => sessionMenu(event, p)}
                          >
                            <button
                              className="session-select"
                              onClick={(e) => {
                                if (suppressSessionClick.current) return;
                                const anchor = selectionAnchor.current;
                                if (
                                  !e.shiftKey ||
                                  anchor === null ||
                                  !visibleSessionIds.includes(anchor)
                                )
                                  selectionAnchor.current = p.id;
                                setSelectedSessions((ids) =>
                                  sessionSelection(
                                    ids,
                                    p.id,
                                    e.ctrlKey || e.metaKey,
                                    {
                                      shift: e.shiftKey,
                                      anchor,
                                      order: visibleSessionIds,
                                    },
                                  ),
                                );
                                // Single click never opens a tab; double-click connects.
                                if (
                                  !e.ctrlKey &&
                                  !e.metaKey &&
                                  !e.shiftKey &&
                                  isOpenTab(p.id)
                                )
                                  select(p.id);
                              }}
                              onDoubleClick={(e) => {
                                if (e.ctrlKey || e.metaKey || e.shiftKey)
                                  return;
                                select(p.id);
                                if (connectable(p.protocol)) void start(p.id);
                              }}
                              title="Double-click to connect"
                            >
                              <span
                                className={`dot ${l?.meta?.connected ? "connected" : ""}`}
                              />
                              {p.icon && (
                                <SessionIcon icon={p.icon} size={16} />
                              )}
                              <span className="session-info">
                                <span>
                                  {p.name}
                                  {(!!p.proxy || !!p.gateways?.length) && (
                                    <Route
                                      className="gateway-marker"
                                      size={12}
                                      aria-label={
                                        p.proxy
                                          ? "Uses proxy"
                                          : "Uses SSH gateway"
                                      }
                                    />
                                  )}
                                </span>
                                <small>
                                  {protocolLabel(p.protocol)}
                                  {sessionDetail(p)
                                    ? ` · ${sessionDetail(p)}`
                                    : ""}
                                </small>
                              </span>
                            </button>
                            <button
                              className="icon edit"
                              title={`Edit ${p.name}`}
                              aria-label={`Edit ${p.name}`}
                              onClick={() => setDraft(structuredClone(p))}
                            >
                              <Pencil size={13} />
                            </button>
                          </div>
                        );
                      })}
                  </Fragment>
                );
              })}
              {prefs.profiles.length === 0 && (
                <div className="side-empty">
                  Your connections live here.
                  <br />
                  Add a session to get started.
                </div>
              )}
            </div>
            <footer className="sessions-footer">
              <span>
                {savedCount} saved {savedCount === 1 ? "session" : "sessions"}
              </span>
              <span className="app-version">v{__YUUTERM_VERSION__}</span>
            </footer>
          </>
        ) : ["Telnet", "Serial", "Rdp", "Vnc"].includes(
            activeLive?.protocol ?? active?.protocol ?? "",
          ) ? (
          <div className="side-empty">
            File browsing is available for SSH sessions.
          </div>
        ) : (
          <Files
            key={activeLive?.id ?? "none"}
            expandable
            expanded={sidebarWidth >= SIDEBAR_WIDE_FROM}
            onResize={toggleSidebar}
            live={activeLive}
            onFollowShell={onFollowShell}
            error={error}
            notify={(text) => setNotice(text, "success")}
            onFolderSizes={
              activeLive
                ? (path) => showFolderSizes(activeLive.profileId, path)
                : undefined
            }
            onEditOpened={() => setEditMonitoring(true)}
            onFocusTerminal={() => setFocusRequest((n) => n + 1)}
            autoUpload={autoUploadIds.includes(activeLive?.id ?? -1)}
            onAskUploads={() =>
              setAutoUploadIds((ids) =>
                ids.filter((id) => id !== activeLive?.id),
              )
            }
          />
        )}
        <div
          className="sidebar-resizer"
          role="separator"
          aria-label="Resize sidebar"
          aria-orientation="vertical"
          aria-valuemin={200}
          aria-valuemax={Math.max(200, window.innerWidth - 160)}
          aria-valuenow={sidebarWidth}
          tabIndex={0}
          title="Drag to resize sidebar; double-click to reset"
          onPointerDown={(event) => {
            if (event.button !== 0) return;
            event.preventDefault();
            event.currentTarget.setPointerCapture(event.pointerId);
          }}
          onPointerMove={(event) => {
            if (event.currentTarget.hasPointerCapture(event.pointerId))
              resizeSidebar(
                event.clientX -
                  event.currentTarget.closest(".app")!.getBoundingClientRect()
                    .left,
              );
          }}
          onPointerUp={(event) => {
            if (event.currentTarget.hasPointerCapture(event.pointerId))
              event.currentTarget.releasePointerCapture(event.pointerId);
          }}
          onDoubleClick={() => setSidebarWidth(248)}
          onKeyDown={(event) => {
            if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key))
              return;
            event.preventDefault();
            resizeSidebar(
              event.key === "Home"
                ? 200
                : event.key === "End"
                  ? window.innerWidth - 160
                  : sidebarWidth + (event.key === "ArrowRight" ? 20 : -20),
            );
          }}
        />
      </aside>
      <main className="main">
        <div className="workspace-bar">
          <TabStrip
            flash={behaviorOf(prefs).tab_flash}
            open={open}
            pinned={pinned}
            shared={aiShared}
            profiles={profilesById}
            activeId={activeId}
            attention={attention}
            setOpen={setOpen}
            sessionMenu={sessionMenu}
            select={select}
            requestClose={requestClose}
          />
          <div className="top-actions">
            <div className="workspace-actions">
              {lastClosed && (
                <button
                  className="icon"
                  aria-label="Reopen closed tab"
                  title={
                    "Reopen " +
                    profilesById.get(lastClosed.id)?.name +
                    " · Ctrl+Shift+T"
                  }
                  onClick={reopenTab}
                >
                  <Undo2 size={15} />
                </button>
              )}
              <button
                className="icon"
                title="Send to terminals"
                aria-label="Send to terminals"
                onClick={() => setDispatchOpen(true)}
              >
                <Send size={15} />
              </button>
              <span className="tool-divider" aria-hidden="true" />
              <button
                className="icon"
                title={
                  sidebar && side === "files"
                    ? "Back to sessions"
                    : "Show remote files"
                }
                aria-label="Show remote files"
                aria-pressed={sidebar && side === "files"}
                onClick={() => {
                  setSide(sidebar && side === "files" ? "sessions" : "files");
                  setSidebar(true);
                }}
              >
                <Folder />
              </button>
              <button
                className="icon"
                title="Saved workspaces"
                aria-label="Saved workspaces"
                aria-haspopup="dialog"
                onClick={() => setWorkspacesOpen(true)}
              >
                <Layers size={15} />
              </button>
              <details className="view-menu">
                <summary title="Workspace layout">
                  <LayoutGrid size={15} />
                  <ChevronDown size={11} />
                </summary>
                <div className="menu">
                  <label>VIEW LAYOUT</label>
                  {[
                    [1, "Single pane", Square, "F1"],
                    [2, "Two panes", Columns2, "F2"],
                    [4, "Four panes", LayoutGrid, "F3"],
                  ].map(([n, label, Icon, key]) => {
                    const I = Icon as typeof Square;
                    return (
                      <button
                        key={Number(n)}
                        data-shortcut={String(key)}
                        title={`${String(label)} (${String(key)})`}
                        onClick={(e) => {
                          applyLayout(Number(n));
                          e.currentTarget
                            .closest("details")
                            ?.removeAttribute("open");
                        }}
                      >
                        <I size={15} />
                        {String(label)}
                        {layout === n && <Check size={13} />}
                      </button>
                    );
                  })}
                </div>
              </details>
              <span className="tool-divider" aria-hidden="true" />
              <button
                className="icon"
                title={chatOpen ? "Hide AI chat" : "Open AI chat"}
                aria-label="AI chat"
                aria-pressed={chatOpen}
                onClick={() => setChatOpen((open) => !open)}
              >
                <BotMessageSquare />
              </button>
            </div>
            <button
              className="icon"
              title="Toggle sidebar"
              aria-label="Toggle sidebar"
              aria-expanded={sidebar}
              onClick={() => setSidebar(!sidebar)}
            >
              <PanelLeft />
            </button>
            <button
              className="icon"
              title="Settings"
              aria-label="Settings"
              onClick={openAppearance}
            >
              <Settings2 />
            </button>
          </div>
        </div>
        <SplitWorkspace
          panes={panes}
          splits={workspaceLayout.splits}
          layout={layout}
          onError={error}
          onMove={(source, destination) => {
            const id = panes[source];
            if (id == null) return;
            setPanes((current) =>
              current[source] === id
                ? swapPane(current, destination, id)
                : current,
            );
            focusDesktop(destination);
          }}
        >
          {open.map((id) => {
            const p = profilesById.get(id);
            if (!p) return null;
            const index = panes.indexOf(id),
              visible = index >= 0 && index < layout,
              l = lives.find((l) => l.profileId === id);
            const currentProtocol = l?.protocol ?? p.protocol;
            return (
              <section
                data-pane-index={visible ? index : undefined}
                data-profile-id={id}
                data-profile-protocol={p.protocol}
                data-live-protocol={l?.protocol}
                data-live-id={l?.id}
                className={`pane ${focused === index ? "focused" : ""}`}
                key={id}
                style={{
                  display: visible ? "flex" : "none",
                  gridColumn: layout === 1 ? 1 : (index % 2) + 1,
                  gridRow: 1,
                }}
              >
                <div className="pane-bar">
                  <button
                    className="pane-title"
                    aria-description={
                      layout > 1 ? "Drag to move or swap panes" : undefined
                    }
                    onClick={() =>
                      currentProtocol === "Rdp"
                        ? focusDesktop(index)
                        : focus(index)
                    }
                    title={
                      layout > 1
                        ? `${connectionState(l)} · Drag to move or swap panes`
                        : connectionState(l)
                    }
                  >
                    {layout > 1 && (
                      <GripVertical size={13} aria-hidden="true" />
                    )}
                    <span
                      className={`dot ${l?.meta?.connected ? "connected" : ""}`}
                    />
                    {connectionState(l)}
                  </button>
                  {layout > 1 && open.length > 1 && (
                    <button
                      className="icon"
                      title="Switch session in this pane"
                      aria-label="Switch session in this pane"
                      onClick={(event) => {
                        const at = event.currentTarget.getBoundingClientRect();
                        setContextMenu({
                          x: at.left,
                          y: at.bottom + 4,
                          actions: open
                            .filter((other) => other !== id)
                            .map((other) => {
                              const shown = panes.indexOf(other);
                              const name =
                                profilesById.get(other)?.name ?? "Session";
                              return {
                                label:
                                  shown >= 0 && shown < layout
                                    ? `${name} (swap with pane ${shown + 1})`
                                    : name,
                                run: () => {
                                  setPanes((a) => swapPane(a, index, other));
                                  setFocused(index);
                                  setFocusRequest((n) => n + 1);
                                },
                              };
                            }),
                        });
                      }}
                    >
                      <ArrowLeftRight size={14} />
                    </button>
                  )}
                  <span
                    className="endpoint"
                    title={
                      layout > 1 ? "Drag to move or swap panes" : undefined
                    }
                  >
                    {l?.meta?.endpoint ??
                      `${p.username ? `${p.username}@` : ""}${p.host}`}
                  </span>
                  {viaLabel(p, prefs.profiles) && (
                    <span
                      className="endpoint-via"
                      title={gatewayPath(p, prefs.profiles)}
                    >
                      {viaLabel(p, prefs.profiles)}
                    </span>
                  )}
                  {l &&
                    currentProtocol !== "Rdp" &&
                    currentProtocol !== "Vnc" && (
                      <button
                        className="icon"
                        title="Find in terminal (Ctrl+F)"
                        aria-label="Find in terminal"
                        onClick={() => {
                          focus(index);
                          setFindRequest((r) => ({
                            id: l.id,
                            revision: r.revision + 1,
                          }));
                        }}
                      >
                        <Search size={14} />
                      </button>
                    )}
                  {l &&
                    !l.meta?.finished &&
                    !l.telnetLineEditing &&
                    currentProtocol !== "Rdp" &&
                    currentProtocol !== "Vnc" && (
                      <button
                        className="icon"
                        title="Open in own window"
                        aria-label="Open in own window"
                        disabled={!l.meta?.connected}
                        onClick={() =>
                          setPopoutRequest((r) => ({
                            id: l.id,
                            revision: r.revision + 1,
                          }))
                        }
                      >
                        <ExternalLink size={14} />
                      </button>
                    )}
                  {l?.logging?.active && (
                    <span
                      className="logging-indicator"
                      role="img"
                      aria-label="Output logging enabled"
                      title={
                        l.logging.path
                          ? `Logging to ${l.logging.path}`
                          : "Opening output log…"
                      }
                    >
                      <FileText size={14} />
                    </span>
                  )}
                  {currentProtocol === "Rdp" && (
                    <button
                      className="icon"
                      aria-label="Full screen"
                      title="Full screen · Move to the top edge to restore · Ctrl+Alt+End for Windows security"
                      disabled={!l?.meta?.connected || l.meta.finished}
                      onClick={() => {
                        if (!l) return;
                        focusDesktop(index);
                        void invoke("rdp_session", {
                          id: l.id,
                          action: "full_screen",
                          bounds: null,
                          scale: Math.round(window.devicePixelRatio * 100),
                        }).catch(error);
                      }}
                    >
                      <Maximize size={14} />
                    </button>
                  )}
                  {currentProtocol === "Rdp" && (
                    <button
                      className={`icon ${rdpTools.includes(id) ? "active" : ""}`}
                      aria-label="Remote tools"
                      title="Remote tools (files, PowerShell, restart over OpenSSH)"
                      aria-pressed={rdpTools.includes(id)}
                      onClick={() => {
                        if (rdpTools.includes(id)) focusDesktop(index);
                        setRdpTools((t) =>
                          t.includes(id)
                            ? t.filter((v) => v !== id)
                            : [...t, id],
                        );
                      }}
                    >
                      <PanelRight size={14} />
                    </button>
                  )}
                  {currentProtocol === "Ssh" && ai.enabled && l && (
                    <button
                      className={`icon ai-access-action ${aiShared.has(id) ? "ai-shared" : ""}`}
                      aria-label="AI access"
                      title={
                        aiShared.has(id)
                          ? "Shared with AI tools"
                          : "Share with AI tools"
                      }
                      aria-pressed={aiShared.has(id)}
                      disabled={!l.meta?.connected || l.meta.finished}
                      onClick={() => setAiSession(l.id)}
                    >
                      <Bot size={14} />
                    </button>
                  )}
                  {currentProtocol === "Ssh" && (
                    <button
                      className={`icon ${sshTools.includes(id) ? "active" : ""}`}
                      aria-label="Remote tools"
                      title="Remote tools (commands, folder sizes)"
                      aria-pressed={sshTools.includes(id)}
                      onClick={() =>
                        setSshTools((t) =>
                          t.includes(id)
                            ? t.filter((v) => v !== id)
                            : [...t, id],
                        )
                      }
                    >
                      <PanelRight size={14} />
                    </button>
                  )}
                  {currentProtocol === "Serial" && l && !l.meta?.finished && (
                    <button
                      className="icon"
                      aria-label="Send break"
                      title="Send break (250 ms; e.g. for bootloaders and password recovery)"
                      disabled={!l.meta?.connected}
                      onClick={() =>
                        void invoke("session_break", { id: l.id })
                          .then(() => setNotice("Break sent", "success"))
                          .catch(error)
                      }
                    >
                      <Zap size={14} />
                    </button>
                  )}
                  {l && !l.meta?.finished ? (
                    <button
                      className="icon"
                      aria-label="Disconnect"
                      title="Disconnect"
                      onClick={() => disconnectLive(l)}
                    >
                      <Unplug size={14} />
                    </button>
                  ) : (
                    <button
                      className="connect"
                      disabled={!connectable(p.protocol)}
                      onClick={() => void start(p.id)}
                    >
                      <Play size={12} />
                      {l ? "Reconnect" : "Connect"}
                    </button>
                  )}
                </div>
                {currentProtocol === "Telnet" && (
                  <div className="plaintext-warning">
                    TELNET · Unencrypted — input, passwords and output can be
                    read on the network.
                  </div>
                )}
                {l?.meta?.status && (!l.meta.connected || l.meta.finished) && (
                  <div
                    className={`connection-message ${l.meta.finished ? "ended" : ""}`}
                  >
                    {statusSummary(l.meta.status)}
                  </div>
                )}
                {currentProtocol === "Rdp" && (l || rdpTools.includes(id)) ? (
                  // One stable container: opening the tools panel must not
                  // remount the RDP pane (a remount would reconnect).
                  <div
                    className="rdp-split"
                    style={
                      {
                        "--tools-width": `${toolsPanelWidth}px`,
                      } as CSSProperties
                    }
                  >
                    {l ? (
                      <RdpPane
                        // A reconnect is a new native session: fresh component state.
                        key={l.id}
                        live={l}
                        visible={visible}
                        active={visible && focused === index}
                        focusRequest={focusRequest}
                        onMeta={onMeta}
                        onError={error}
                        onFocus={() => focusDesktop(index)}
                      />
                    ) : (
                      <div className="rdp-surface">Not connected</div>
                    )}
                    {rdpTools.includes(id) && (
                      <ToolsResizer
                        width={toolsPanelWidth}
                        onWidth={resizeTools}
                      />
                    )}
                    {rdpTools.includes(id) && (
                      <RdpTools
                        profile={p}
                        rdpId={l && !l.meta?.finished ? l.id : undefined}
                        live={toolsLive(id)}
                        onConnect={() => startTools(id)}
                        onDisconnect={() => stopTools(id)}
                        layout={prefs.rdp_commands}
                        shellPopped={poppedTools.includes(
                          toolsLive(id)?.id ?? -1,
                        )}
                        error={error}
                        statistics={
                          toolsLive(id) && (
                            <Statistics
                              key={toolsLive(id)!.id}
                              id={toolsLive(id)!.id}
                              settings={{
                                ...defaultStatistics,
                                metrics: ["Cpu", "Memory"],
                                interval: 2,
                              }}
                              processes={false}
                            />
                          )
                        }
                        onPopOut={() =>
                          setPopoutRequest((r) => ({
                            id: toolsLive(id)?.id ?? 0,
                            revision: r.revision + 1,
                          }))
                        }
                        onClose={() => {
                          stopTools(id);
                          setRdpTools((t) => t.filter((v) => v !== id));
                          focusDesktop(index);
                        }}
                        files={
                          toolsLive(id) && (
                            <Files
                              key={toolsLive(id)!.id}
                              live={toolsLive(id)}
                              onFollowShell={onFollowShell}
                              error={error}
                              notify={(text) => setNotice(text, "success")}
                              onEditOpened={() => setEditMonitoring(true)}
                              onFocusTerminal={() => {}}
                              autoUpload={false}
                              onAskUploads={() => {}}
                            />
                          )
                        }
                        terminal={
                          toolsLive(id) && (
                            <TerminalPane
                              key={toolsLive(id)!.id}
                              title={`${p.name} tools`}
                              popoutRequest={
                                popoutRequest.id === toolsLive(id)!.id
                                  ? popoutRequest.revision
                                  : 0
                              }
                              onPopped={(popped) => {
                                const toolsId = toolsLive(id)?.id;
                                if (toolsId === undefined) return;
                                setPoppedTools((t) =>
                                  popped
                                    ? t.includes(toolsId)
                                      ? t
                                      : [...t, toolsId]
                                    : t.filter((v) => v !== toolsId),
                                );
                              }}
                              findRequest={0}
                              active={false}
                              focusRequest={0}
                              live={toolsLive(id)!}
                              protocol="Ssh"
                              fontSize={prefs.font_size}
                              fontFamily={view.font_family}
                              scrollbackLines={prefs.scrollback_lines}
                              cursorStyle={prefs.cursor_style}
                              steadyCursor={prefs.steady_cursor}
                              theme={theme.terminal}
                              highlighting={view.highlighting}
                              behavior={behaviorOf(prefs)}
                              onCompletion={(text) =>
                                notifyCommand(p.name, text)
                              }
                              onAttention={(kind) => attend(p.id, kind)}
                              onMeta={onMeta}
                              onDirectory={onDirectory}
                              onLogging={onLogging}
                              onError={error}
                              onPaste={(pid, text, send) =>
                                setPaste({ id: pid, text, send })
                              }
                              onFocus={() => focus(index)}
                              fixture={fixture}
                              fixtureProbe={fixtureScope !== "telnet-external"}
                              gpu={useGpu}
                            />
                          )
                        }
                      />
                    )}
                  </div>
                ) : l && currentProtocol === "Vnc" ? (
                  <VncPane
                    key={l.id}
                    live={l}
                    visible={visible}
                    active={visible && focused === index}
                    focusRequest={focusRequest}
                    onMeta={onMeta}
                    onError={error}
                    onFocus={() => focus(index)}
                  />
                ) : currentProtocol === "Ssh" &&
                  (l || sshTools.includes(id)) ? (
                  // One stable container: toggling the tools panel must not
                  // remount the terminal.
                  <div
                    className="rdp-split"
                    style={
                      {
                        "--tools-width": `${toolsPanelWidth}px`,
                      } as CSSProperties
                    }
                  >
                    {l ? (
                      <TerminalPane
                        title={p.name}
                        popoutRequest={
                          popoutRequest.id === l.id ? popoutRequest.revision : 0
                        }
                        findRequest={
                          findRequest.id === l.id ? findRequest.revision : 0
                        }
                        active={visible && focused === index}
                        focusRequest={focusRequest}
                        live={l}
                        protocol={currentProtocol}
                        fontSize={
                          p.font_size ??
                          (Number.isFinite(view.font_size) &&
                          view.font_size >= 8 &&
                          view.font_size <= 32
                            ? view.font_size
                            : prefs.font_size)
                        }
                        fontFamily={p.font_family || view.font_family}
                        scrollbackLines={prefs.scrollback_lines}
                        cursorStyle={prefs.cursor_style}
                        steadyCursor={prefs.steady_cursor}
                        theme={withTextColor(theme.terminal, p.font_color)}
                        highlighting={view.highlighting}
                        behavior={behaviorOf(prefs)}
                        onCompletion={(text) => notifyCommand(p.name, text)}
                        onAttention={(kind) => attend(p.id, kind)}
                        onMeta={onMeta}
                        onDirectory={onDirectory}
                        onLogging={onLogging}
                        onError={error}
                        onPaste={(id, text, send) =>
                          setPaste({ id, text, send })
                        }
                        onFocus={() => focus(index)}
                        fixture={fixture}
                        fixtureProbe={fixtureScope !== "telnet-external"}
                        gpu={useGpu}
                      />
                    ) : (
                      <div className="rdp-surface">Not connected</div>
                    )}
                    {sshTools.includes(id) && (
                      <ToolsResizer
                        width={toolsPanelWidth}
                        onWidth={resizeTools}
                      />
                    )}
                    {sshTools.includes(id) && (
                      <SshTools
                        profile={p}
                        live={l}
                        storageRequest={storageRequests[id]}
                        layout={prefs.ssh_commands}
                        onClose={() =>
                          setSshTools((t) => t.filter((v) => v !== id))
                        }
                        onFocusTerminal={() => {
                          focus(index);
                          setFocusRequest((n) => n + 1);
                        }}
                        onOpenInFiles={(path) => {
                          if (!l) return;
                          focus(index);
                          setSide("files");
                          void invoke("session_browse", {
                            id: l.id,
                            path,
                          }).catch(error);
                        }}
                        error={error}
                      />
                    )}
                  </div>
                ) : l ? (
                  <TerminalPane
                    title={p.name}
                    popoutRequest={
                      popoutRequest.id === l.id ? popoutRequest.revision : 0
                    }
                    findRequest={
                      findRequest.id === l.id ? findRequest.revision : 0
                    }
                    active={visible && focused === index}
                    focusRequest={focusRequest}
                    live={l}
                    protocol={currentProtocol}
                    fontSize={
                      p.font_size ??
                      (Number.isFinite(view.font_size) &&
                      view.font_size >= 8 &&
                      view.font_size <= 32
                        ? view.font_size
                        : prefs.font_size)
                    }
                    fontFamily={p.font_family || view.font_family}
                    scrollbackLines={prefs.scrollback_lines}
                    cursorStyle={prefs.cursor_style}
                    steadyCursor={prefs.steady_cursor}
                    theme={withTextColor(theme.terminal, p.font_color)}
                    highlighting={view.highlighting}
                    behavior={behaviorOf(prefs)}
                    onCompletion={(text) => notifyCommand(p.name, text)}
                    onAttention={(kind) => attend(p.id, kind)}
                    onMeta={onMeta}
                    onDirectory={onDirectory}
                    onLogging={onLogging}
                    onError={error}
                    onPaste={(id, text, send) => setPaste({ id, text, send })}
                    onFocus={() => focus(index)}
                    fixture={fixture}
                    fixtureProbe={fixtureScope !== "telnet-external"}
                    gpu={useGpu}
                  />
                ) : (
                  <div className="pane-empty">
                    <TerminalIcon size={28} />
                    <h2>{p.name}</h2>
                    <p>
                      {p.protocol === "Ssh"
                        ? "Ready to connect securely."
                        : p.protocol === "Telnet"
                          ? "Ready to connect without encryption."
                          : p.protocol === "Serial"
                            ? "Ready to open the COM device. Connecting may change control lines."
                            : p.protocol === "Rdp"
                              ? "Ready to open the remote desktop. YuuTerm asks for credentials. Windows may ask about the server certificate."
                              : "Ready to open VNC over validated TLS. You will review unknown certificates and enter a password."}
                    </p>
                    {preparing.includes(p.id) ? (
                      <button onClick={() => cancelStart(p.id)}>
                        Cancel gateway connection
                      </button>
                    ) : (
                      connectable(p.protocol) && (
                        <button
                          className="primary"
                          onClick={() => void start(p.id)}
                        >
                          <Play size={13} />
                          Connect via {protocolLabel(p.protocol)}
                        </button>
                      )
                    )}
                    <button
                      className="text-button"
                      onClick={() => setDraft(structuredClone(p))}
                    >
                      Edit connection settings
                    </button>
                  </div>
                )}
                {l &&
                  visible &&
                  currentProtocol === "Ssh" &&
                  l.meta?.connected &&
                  !l.meta.finished && (
                    <Statistics
                      key={l.id}
                      id={l.id}
                      settings={sessionStatistics(view.statistics, p)}
                    />
                  )}
              </section>
            );
          })}
          {panes.slice(0, layout).map((p, index) =>
            p === null ? (
              <section
                key={`empty-${index}`}
                data-pane-index={index}
                className={`pane ${focused === index ? "focused" : ""}`}
                style={{
                  gridColumn: layout === 1 ? 1 : (index % 2) + 1,
                  gridRow: 1,
                }}
                onMouseDown={() => focus(index)}
              >
                {layout > 1 && (
                  <div className="empty-heading">
                    <span>PANE {index + 1}</span>
                  </div>
                )}
                <div className="pane-empty">
                  <TerminalIcon size={32} />
                  <h1>
                    {layout === 1
                      ? "Your workspace, ready."
                      : "Choose a connection"}
                  </h1>
                  <p>
                    {layout === 1
                      ? "Open a saved session or create your first connection."
                      : "Choose a saved connection below to open it in this pane."}
                  </p>
                  {layout > 1 && closedProfiles.length > 0 ? (
                    <div
                      className="pane-connections"
                      aria-label={`Connections for pane ${index + 1}`}
                    >
                      {closedProfiles.map((profile) => (
                        <button
                          key={profile.id}
                          onClick={() => {
                            setFocused(index);
                            setPanes((a) => assignPane(a, index, profile.id));
                            setOpen((o) =>
                              o.includes(profile.id) ? o : [...o, profile.id],
                            );
                            setFocusRequest((n) => n + 1);
                            if (connectable(profile.protocol))
                              void start(profile.id);
                          }}
                        >
                          <SessionIcon icon={profile.icon} size={16} />
                          <span>
                            {profile.name}
                            <small>
                              {protocolLabel(profile.protocol)}
                              {profile.host ? ` · ${profile.host}` : ""}
                            </small>
                          </span>
                        </button>
                      ))}
                    </div>
                  ) : (
                    <button
                      className="primary"
                      onClick={() => setDraft(blankProfile(prefs.local_shell))}
                    >
                      <Plus size={14} />
                      New session
                    </button>
                  )}
                  <div className="protocols">
                    SSH
                    <span />
                    TELNET
                    <span />
                    RDP
                    <span />
                    VNC
                    <span />
                    SERIAL
                  </div>
                </div>
              </section>
            ) : null,
          )}
        </SplitWorkspace>
      </main>
      <Chat ai={ai} name={liveName} open={chatOpen} setOpen={setChatOpen} />
      {notice && (
        <div
          // A native RDP desktop would cover the bottom corner; while one is
          // connected, notices sit in the tab row, which is never covered.
          className={`app-notice ${noticeKind} ${rdpConnected ? "above-rdp" : ""}`}
          role={noticeKind === "success" ? "status" : "alert"}
          onMouseEnter={() => setNoticeHeld(true)}
          onMouseLeave={() => setNoticeHeld(false)}
          style={rdpConnected ? undefined : { bottom: noticeBottom }}
        >
          <span>{notice}</span>
          <button
            className="icon"
            aria-label="Dismiss notification"
            onClick={() => setNotice("")}
          >
            <X size={14} />
          </button>
        </div>
      )}
      <RestoreEdits
        enabled={canSave || fixture}
        lives={lives}
        onManual={(id) => {
          setAutoUploadIds((ids) => ids.filter((value) => value !== id));
          setEditMonitoring(true);
        }}
      />
      <EditMonitor
        enabled={editMonitoring}
        lives={lives}
        autoIds={autoUploadIds}
        onAutoChange={setAutoUploadIds}
        error={error}
      />
      {bulkDeleteIds && (
        <Modal
          title="Delete sessions"
          onClose={actionBusy ? undefined : () => setBulkDeleteIds(null)}
        >
          <p>
            Delete {bulkDeleteIds.length} selected sessions? Their saved
            passwords are removed too. Open connections close first.
          </p>
          {gatewayDependents(prefs.profiles, bulkDeleteIds) > 0 && (
            <p className="warning">
              Used as gateway by{" "}
              {gatewayDependents(prefs.profiles, bulkDeleteIds)} other sessions.
              They keep its host, port and user as a manual gateway.
            </p>
          )}
          <div className="dialog-actions">
            <button
              className="danger"
              disabled={actionBusy}
              onClick={() =>
                void runSessionAction(async () => {
                  const ids = [...bulkDeleteIds];
                  ids.forEach(cancelStart);
                  const closing = liveRef.current.filter(
                    (l) =>
                      ids.includes(l.profileId) ||
                      ids.some((id) => l.profileId === RDP_TOOLS_KEY + id),
                  );
                  setLives((old) =>
                    old.filter((l) => !closing.some((v) => v.id === l.id)),
                  );
                  setClosedTabs((items) =>
                    items.filter((t) => !ids.includes(t.id)),
                  );
                  setOpen((old) => old.filter((id) => !ids.includes(id)));
                  setPanes((old) =>
                    old.map((id) =>
                      id !== null && ids.includes(id) ? null : id,
                    ),
                  );
                  setRdpTools((old) => old.filter((id) => !ids.includes(id)));
                  setSshTools((old) => old.filter((id) => !ids.includes(id)));
                  for (const live of closing) await closeLive(live);
                  setPrefs(
                    await invoke<Preferences>("delete_profiles", {
                      profileIds: ids,
                      detach: true,
                    }),
                  );
                  setBulkDeleteIds(null);
                  setSelectedSessions([]);
                  setNotice(`${ids.length} sessions deleted`, "success");
                })
              }
            >
              {gatewayDependents(prefs.profiles, bulkDeleteIds) > 0
                ? "Convert to manual and delete"
                : "Delete"}
            </button>
            <button
              data-initial-focus
              disabled={actionBusy}
              onClick={() => setBulkDeleteIds(null)}
            >
              Cancel
            </button>
          </div>
        </Modal>
      )}
      {bulkMoveIds && prefs.profiles.some((p) => p.id === bulkMoveIds[0]) && (
        <MoveToGroup
          key={bulkMoveIds.join(",")}
          profile={prefs.profiles.find((p) => p.id === bulkMoveIds[0])!}
          profileIds={bulkMoveIds}
          profiles={prefs.profiles}
          onSaved={setPrefs}
          onClose={() => setBulkMoveIds(null)}
        />
      )}
      {deleteId !== null &&
        (() => {
          const p = profilesById.get(deleteId);
          if (!p) return null;
          return (
            <Modal title="Delete session" onClose={() => setDeleteId(null)}>
              <p className="remote-target">{p.name}</p>
              <p>
                Delete this session? Its saved password is removed too. Open
                connections close first.
              </p>
              {gatewayDependents(prefs.profiles, [p.id]) > 0 && (
                <p className="warning">
                  Used as gateway by {gatewayDependents(prefs.profiles, [p.id])}{" "}
                  sessions. They keep its host, port and user as a manual
                  gateway.
                </p>
              )}
              <div className="dialog-actions">
                <button
                  className="danger"
                  onClick={() => {
                    setDeleteId(null);
                    void (async () => {
                      if (open.includes(p.id)) await close(p.id);
                      const updated = await invoke<Preferences>(
                        "delete_profile",
                        { profileId: p.id, detach: true },
                      );
                      setPrefs(updated);
                      setNotice(`${p.name} deleted`, "success");
                    })().catch(error);
                  }}
                >
                  {gatewayDependents(prefs.profiles, [p.id]) > 0
                    ? "Convert to manual and delete"
                    : "Delete"}
                </button>
                <button data-initial-focus onClick={() => setDeleteId(null)}>
                  Cancel
                </button>
              </div>
            </Modal>
          );
        })()}
      {manageGroup && (
        <ManageGroup
          group={manageGroup.name}
          remove={manageGroup.remove}
          onClose={() => setManageGroup(null)}
          onSaved={(updated, name) => {
            setPrefs(updated);
            setCollapsed((current) => {
              const next = new Set(current);
              const wasCollapsed = next.delete(manageGroup.name);
              if (name && wasCollapsed) next.add(name);
              saveCollapsed(next);
              return next;
            });
            setNotice(
              name ? "Group renamed" : "Group deleted; all sessions kept",
              "success",
            );
          }}
        />
      )}
      {moveGroupId !== null &&
        prefs.profiles.some((p) => p.id === moveGroupId) && (
          <MoveToGroup
            key={moveGroupId}
            profile={profilesById.get(moveGroupId)!}
            profiles={prefs.profiles}
            onSaved={setPrefs}
            onClose={() => setMoveGroupId(null)}
          />
        )}
      {draft && (
        <ProfileEditor
          value={draft}
          onChange={setDraft}
          onClose={() => setDraft(null)}
          preferences={view}
          theme={theme}
          onIconBusy={setProfileIconBusy}
          groups={groupNames(prefs.profiles)}
          profiles={prefs.profiles}
        >
          <button
            className="primary"
            disabled={
              (!canSave && !fixture) ||
              profileIconBusy ||
              !validMac(draft.mac_address ?? "") ||
              (draft.font_size !== null &&
                (!Number.isFinite(draft.font_size) ||
                  draft.font_size < 8 ||
                  draft.font_size > 32)) ||
              !draft.name.trim() ||
              (!draft.host.trim() && draft.protocol !== "Local") ||
              draft.wireguard === "" ||
              (draft.proxy?.kind === "Vpn" && !draft.proxy.host) ||
              (draft.proxy &&
                draft.proxy.kind !== "Vpn" &&
                (!draft.proxy.host ||
                  draft.proxy.port < 1 ||
                  draft.proxy.port > 65535 ||
                  !Number.isInteger(draft.proxy.port))) ||
              brokenGateways(draft, prefs.profiles).length > 0 ||
              (draft.gateways ?? []).some(
                (g) => g.kind === "Manual" && !g.host.trim(),
              )
            }
            onClick={() => void save()}
          >
            Save session
          </button>
          <button onClick={() => setDraft(null)}>Cancel</button>
        </ProfileEditor>
      )}
      {dispatchOpen && (
        <Broadcast
          lives={lives}
          profiles={prefs.profiles}
          onClose={() => setDispatchOpen(false)}
        />
      )}
      {workspacesOpen && (
        <Workspaces
          profiles={prefs.profiles}
          capture={() => ({
            open: openRef.current,
            ...layoutRef.current,
            splits: workspaceLayout.splits,
            sidebarOpen: workspaceLayout.sidebarOpen,
            sidebarWidth: workspaceLayout.sidebarWidth,
          })}
          onRestore={restoreWorkspace}
          onShortcut={(workspace) =>
            invoke<void>("workspace_shortcut", {
              id: workspace.id,
              name: workspace.name,
            })
          }
          onClose={() => setWorkspacesOpen(false)}
        />
      )}
      {update && (
        <UpdateNotice
          status={update}
          queued={queued}
          setQueued={(v) =>
            setPendingUpdate(v ? { ...update, showCurrent: false } : null)
          }
          canQuit={open.length === 0}
          onClose={() => setUpdate(null)}
        />
      )}
      {settings && (
        <Appearance
          onUpdate={setUpdate}
          pendingUpdate={pendingUpdate}
          preferences={prefs}
          canSave={canSave || fixture}
          onPreview={setAppearance}
          onClose={() => {
            setAppearance(null);
            setSettings(false);
          }}
          onSaved={(saved) => {
            setPrefs(saved);
            setAppearance(null);
            setSettings(false);
            setNotice("");
          }}
        />
      )}
      {aiSessionLive && (
        <AiSession
          key={JSON.stringify([aiSessionLive.id, selectedShare?.permissions])}
          id={aiSessionLive.id}
          session={liveName(aiSessionLive.id)}
          share={selectedShare}
          onClose={() => setAiSession(null)}
          onError={error}
        />
      )}
      {ai.approvals[0] && (
        <AiApproval
          key={ai.approvals[0].request}
          approval={ai.approvals[0]}
          session={liveName(ai.approvals[0].id)}
          waiting={ai.approvals.length - 1}
          onError={error}
        />
      )}
      {trust?.meta?.trust && (
        <Modal
          key={trust.id}
          title="Verify SSH host key"
          onClose={() => decideTrust(false)}
        >
          <div className="trust-heading">
            <ShieldCheck size={22} />
            <span>{trust.meta.trust.host}</span>
          </div>
          {trust.meta.trust.role && trust.meta.trust.role !== "Target" && (
            <p className="trust-role">{trust.meta.trust.role}</p>
          )}
          <p>
            Compare this fingerprint with a trusted source before approving.
          </p>
          <small>{trust.meta.trust.algorithm}</small>
          <code>{trust.meta.trust.fingerprint}</code>
          <p className="hint">
            YuuTerm pins the key separately. Changed keys are blocked.
          </p>
          <div className="dialog-actions">
            <button className="primary" onClick={() => decideTrust(true)}>
              Trust and save
            </button>
            <button data-initial-focus onClick={() => decideTrust(false)}>
              Reject
            </button>
          </div>
        </Modal>
      )}
      {closeAsk !== null && (
        <Modal title="Close active session" onClose={() => setCloseAsk(null)}>
          <p>
            {profilesById.get(closeAsk)?.name ?? "This tab"} is still connected.
            Closing the tab ends the connection.
          </p>
          <div className="dialog-actions">
            <button
              className="danger"
              onClick={() => {
                const id = closeAsk;
                setCloseAsk(null);
                void close(id);
              }}
            >
              Close tab
            </button>
            <button data-initial-focus onClick={() => setCloseAsk(null)}>
              Cancel
            </button>
          </div>
        </Modal>
      )}
      {paste && (
        <Modal title="Confirm terminal paste" onClose={() => setPaste(null)}>
          <p>
            This paste contains line breaks or control characters and may
            execute commands.
          </p>
          <pre>{JSON.stringify(paste.text)}</pre>
          <div className="dialog-actions">
            <button
              className="primary"
              onClick={() => {
                if (
                  liveRef.current.some(
                    (l) => l.id === paste.id && l.meta?.connected,
                  )
                )
                  paste.send();
                else
                  error(
                    "Original connection is no longer active; paste discarded.",
                  );
                setPaste(null);
              }}
            >
              Paste to original session
            </button>
            <button data-initial-focus onClick={() => setPaste(null)}>
              Cancel
            </button>
          </div>
        </Modal>
      )}
    </div>
  );
}

// Terminal pop-out windows render only their terminal.
createRoot(document.getElementById("root")!).render(
  getCurrentWebviewWindow().label.startsWith("term-") ? <Popout /> : <App />,
);
