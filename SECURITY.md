# Security

## Reporting a vulnerability

Please don't open a public issue for security problems. Use **Report a
vulnerability** on the Security tab of this repository, or email
welcometopwn@outlook.com.

Tell me the version, how to reproduce it and what an attacker could do with it.
Leave out real passwords, keys and saved sessions. Only the latest preview gets
fixes, and this is a one-person project, so I can't promise a response time.

## Known limitations

- **RDP:** YuuTerm uses the Remote Desktop control built into Windows. When you
  remember a server certificate, YuuTerm checks it before your password is sent
  and blocks the connection if it changed. This check works with TLS up to 1.2;
  if a server needs anything else, YuuTerm refuses instead of connecting
  unchecked.
- **Shared RDP drives** are off by default. A remote computer can read, change and
  delete files on every drive you share with it.
- **Telnet** is not encrypted. **Serial** connections don't authenticate the
  device on the other end.
- **X11 forwarding** starts a bundled X server that only listens locally and
  uses a new cookie each time. Forwarded programs are trusted, not sandboxed.
- Testing covered a limited set of servers, devices and Windows setups.

## Privacy

YuuTerm has no telemetry. By default it requests the public release list
from GitHub on startup. Disable this in Settings > General. Opening About
also checks GitHub. Choosing Install on exit downloads the Windows installer
and a detached signature. YuuTerm checks the signature against its embedded
public key before staging and again before launch. The executable itself
has no Windows publisher signature.

Sync is off until you set it up and runs only when you select it. It writes
encrypted files to the folder or WebDAV server you choose. Saved passwords,
private keys and trusted host keys are not included. Anyone with the passphrase
and write access to the files can change your synced sessions and commands.

Terminal logs can contain sensitive output. Logging is off by default.
Plain session exports omit passwords. Encrypted backups can include saved
passwords. Protect both the file and its passphrase. Neither format transfers
trusted host keys.
