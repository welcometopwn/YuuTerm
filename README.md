<p align="center">
  <img src="crates/yuuterm-desktop/icons/icon.png" width="72" height="72" alt="">
</p>

<h1 align="center">YuuTerm</h1>

<p align="center">
  A terminal and remote session manager for Windows.<br>
  SSH and SFTP, RDP, VNC, Telnet, serial ports and local shells in one window.
</p>

<p align="center">
  <a href="https://github.com/welcometopwn/YuuTerm/releases"><strong>Download for Windows x64</strong></a>
  &nbsp; · &nbsp; <a href="docs/building.md">Build from source</a>
  &nbsp; · &nbsp; <a href="SECURITY.md">Security</a>
</p>

![Four SSH panes with sample output and host statistics from a local test server](docs/images/yuuterm.png)

## Features

- **Saved sessions** — Organize connections in groups, search by name or host
  and pin frequently used tabs.
- **Workspace layout** — Arrange sessions in one, two or four resizable panes.
  Move or swap panes, pop a terminal into its own window and save a workspace
  to reopen the same sessions and layout later.
- **SSH and SFTP** — Follow the shell's working directory in the file browser,
  queue transfers and edit remote files in your own editor. Connect through
  jump hosts and use SSH keys, the Windows SSH agent or X11 forwarding.
- **Remote desktops** — Run RDP full screen or beside a terminal. With OpenSSH
  on the Windows host, browse files and open PowerShell alongside RDP.
  VNC supports view-only sessions.
- **Terminal tools** — Search output, highlight keywords, log sessions and
  broadcast input to selected terminals.
- **Import and backup** — Import connections from MobaXterm, Royal TS CSV or
  mRemoteNG XML. Back up sessions and saved passwords in an encrypted file.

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
