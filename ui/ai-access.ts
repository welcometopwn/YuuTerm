export type AiActivity = {
  id: number;
  at: number;
  client: string;
  action: string;
  detail: string;
  result: string;
};
export type AiPermissions = {
  terminal: boolean;
  files: boolean;
  statistics: boolean;
  commands: "off" | "ask" | "bypass";
};
export type AiShare = {
  id: number;
  permissions: AiPermissions;
  activity: AiActivity[];
};
export type AiApproval = {
  request: number;
  id: number;
  client: string;
  command: string;
};
export type AiStatus = {
  enabled: boolean;
  problem: string;
  shares: AiShare[];
  approvals: AiApproval[];
};
export const noAiAccess: AiStatus = {
  enabled: false,
  problem: "",
  shares: [],
  approvals: [],
};

type Line = {
  isWrapped: boolean;
  translateToString: (trimRight?: boolean) => string;
};
export type ScreenBuffer = {
  length: number;
  getLine: (index: number) => Line | undefined;
};

export function terminalTail(buffer: ScreenBuffer, limit: number) {
  const lines: string[] = [];
  let part = "";
  for (let i = buffer.length - 1; i >= 0 && lines.length < limit; i--) {
    const line = buffer.getLine(i);
    if (!line) continue;
    const wrapsOn = buffer.getLine(i + 1)?.isWrapped ?? false;
    part = line.translateToString(!wrapsOn) + part;
    if (line.isWrapped && i > 0) continue;
    if (part || lines.length) lines.push(part);
    part = "";
  }
  return lines.reverse().join("\n");
}

export type AiTool = {
  id: string;
  name: string;
  hint: string;
  setup: (helper: string) => string;
};
const json = (value: unknown) => JSON.stringify(value, null, 2);
export const aiTools: AiTool[] = [
  {
    id: "claude-code",
    name: "Claude Code",
    hint: "Run this once in a terminal.",
    setup: (helper) => `claude mcp add --scope user yuuterm -- "${helper}"`,
  },
  {
    id: "codex",
    name: "Codex",
    hint: "Run this once in a terminal.",
    setup: (helper) => `codex mcp add yuuterm -- "${helper}"`,
  },
  {
    id: "opencode",
    name: "OpenCode",
    hint: "Add this to opencode.json.",
    setup: (helper) =>
      json({
        mcp: { yuuterm: { type: "local", command: [helper], enabled: true } },
      }),
  },
  {
    id: "vscode",
    name: "VS Code",
    hint: "Run “MCP: Open User Configuration” in VS Code and add this.",
    setup: (helper) =>
      json({ servers: { yuuterm: { type: "stdio", command: helper } } }),
  },
  {
    id: "other",
    name: "Cursor, Claude Desktop, Gemini CLI and others",
    hint: "Add this to the MCP settings file of the tool.",
    setup: (helper) => json({ mcpServers: { yuuterm: { command: helper } } }),
  },
];
