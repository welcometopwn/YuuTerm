<p align="center">
  <img src="crates/yuuterm-desktop/icons/icon.png" width="72" height="72" alt="">
</p>

<h1 align="center">YuuTerm</h1>

<p align="center">
  A terminal and remote session manager for Windows.<br>
  SSH and SFTP, RDP, VNC, Telnet, serial ports and local shells in one window.<br>
  With built-in WireGuard and optional AI chat.
</p>

<p align="center">
  <a href="https://github.com/welcometopwn/YuuTerm/releases"><strong>Download for Windows x64</strong></a>
  &nbsp; · &nbsp; <a href="docs/building.md">Build from source</a>
  &nbsp; · &nbsp; <a href="SECURITY.md">Security</a>
</p>

![Four SSH panes with sample output and host statistics from a local test server](docs/images/yuuterm.png)

## Features

- **Saved sessions** — Session groups, search by name or host, pinned tabs
  and custom tab colors.
- **Workspaces** — Saved layouts with one, two or four panes, adjustable
  splits and pop-out terminal windows.
- **SSH** — Jump hosts, key files, Windows SSH agent support and X11 forwarding.
- **SFTP** — A file browser that follows the shell's working directory,
  queued transfers, drag and drop with Windows, file access as administrator
  and remote file editing with upload on save.
- **Remote desktops** — Full-screen RDP, view-only VNC and optional RDP tools
  for file transfers and PowerShell over OpenSSH.
- **Terminal tools** — Output search, keyword highlighting, session logs
  and input broadcasting to selected terminals.
- **Import and backup** — Session imports from MobaXterm, Royal TS CSV and
  mRemoteNG XML, plus encrypted backups of sessions and saved passwords.
- **Sync** — The same sessions, commands and appearance on several PCs through
  encrypted files in a shared folder or on a WebDAV server.
- **WireGuard** — Import a client configuration and send single sessions through
  the tunnel, without a driver, administrator rights or changes to Windows
  routes. SOCKS5 and HTTP proxies work too.
- **AI chat** — Ask about a server beside your terminals. Works with Claude Code,
  Codex, the OpenAI, Anthropic and Gemini APIs, local models and other OpenAI
  compatible providers.
- **MCP server** — Lets tools such as Claude Code, Codex or VS Code use your SSH
  connections. Off by default.

The chat and MCP tools only reach SSH sessions you share. Commands ask for
approval by default.

## Screenshots

<table>
  <tr>
    <td width="50%" align="center">
      <a href="docs/images/ansi.png"><img src="docs/images/ansi.png" alt="Two local terminals showing an ANSI sunset and six color palettes"></a>
      <br><strong>Terminal preview</strong>
    </td>
    <td width="50%" align="center">
      <a href="docs/images/themes.png"><img src="docs/images/themes.png" alt="Twelve built-in themes with a live Catppuccin Mocha preview"></a>
      <br><strong>Theme gallery</strong>
    </td>
  </tr>
  <tr>
    <td align="center">
      <a href="docs/images/rdp.png"><img src="docs/images/rdp.png" alt="RDP session editor with clipboard, audio and keyboard settings"></a>
      <br><strong>Session settings</strong>
    </td>
    <td align="center">
      <a href="docs/images/statistics.png"><img src="docs/images/statistics.png" alt="SSH host statistics with a preview of the selected metrics"></a>
      <br><strong>Host statistics</strong>
    </td>
  </tr>
</table>

## Download

[Download YuuTerm for Windows x64](https://github.com/welcometopwn/YuuTerm/releases)
as an **installer** or a **portable ZIP**.

Both versions store saved passwords in Windows Credential Manager.

Heavily vibe-coded. This is a preview, so expect bugs. The Windows builds are
unsigned and SmartScreen may warn you about an unknown publisher.

## Build from source

On Windows x64, install Rust, Node.js 23.6 or later, WebView2 and the Visual
Studio C++ Build Tools with the Windows SDK. Run these commands from the
repository root.

```powershell
npm ci
npm run desktop:build
```

See [Building and packaging](docs/building.md) for the full setup.

[MIT](LICENSE) © 2026 welcometopwn · [Third-party licenses](THIRD_PARTY_NOTICES.md)
