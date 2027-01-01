use crate::ssh::Handler;
use anyhow::{Context, Result, bail, ensure};
use russh::{Channel, ChannelMsg, client};
use std::time::Duration;
use zeroize::Zeroizing;

const READY: &str = "YUUTERM-ADMIN-READY";
const MISSING: u32 = 78;
const OUTPUT_LIMIT: usize = 16 * 1024;
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(30);
const PROTECTED: [&str; 18] = [
    "bin", "boot", "dev", "etc", "home", "lib", "lib32", "lib64", "libx32", "opt", "proc", "root",
    "run", "sbin", "srv", "sys", "usr", "var",
];
const SCRIPT: &str = r#"for f in /usr/lib/openssh/sftp-server /usr/libexec/openssh/sftp-server /usr/lib/ssh/sftp-server /usr/lib64/ssh/sftp-server /usr/libexec/ssh/sftp-server /usr/libexec/sftp-server /usr/lib/sftp-server /usr/local/libexec/sftp-server; do if [ -x "$f" ]; then echo; echo YUUTERM-ADMIN-READY; exec "$f"; fi; done; exit 78"#;

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Method {
    Sudo,
    Su,
}

pub struct Access {
    method: Method,
    password: Zeroizing<String>,
}

impl std::fmt::Debug for Access {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Access({:?}, [redacted])", self.method)
    }
}

impl Access {
    pub fn new(method: Method, password: Zeroizing<String>) -> Result<Self, &'static str> {
        if password.is_empty() || password.len() > 1024 || password.chars().any(char::is_control) {
            return Err("Enter a password of up to 1024 bytes without control characters");
        }
        Ok(Self { method, password })
    }
}

fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

fn command(method: Method) -> String {
    let inner = format!("sh -c {}", quote(SCRIPT));
    match method {
        Method::Sudo => format!("env LC_ALL=C sudo -S -k -p 'Password:' -- {inner}"),
        Method::Su => format!("env LC_ALL=C su root -c {}", quote(&inner)),
    }
}

pub(crate) fn deletable(path: &str) -> Result<()> {
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    ensure!(
        path.starts_with('/') && !parts.is_empty() && parts.iter().all(|p| *p != "." && *p != ".."),
        "Choose a concrete file or folder with an absolute path"
    );
    ensure!(
        parts.len() > 1 || !PROTECTED.contains(&parts[0]),
        "{path} is a system folder and is not deleted as administrator"
    );
    Ok(())
}

pub(crate) async fn open(
    connection: &client::Handle<Handler>,
    access: Access,
) -> Result<Channel<client::Msg>> {
    let mut channel =
        tokio::time::timeout(Duration::from_secs(10), connection.channel_open_session())
            .await
            .context("Opening the administrator channel timed out")??;
    let result = tokio::time::timeout(SIGN_IN_TIMEOUT, sign_in(&mut channel, &access))
        .await
        .unwrap_or_else(|_| Err(anyhow::anyhow!("The administrator sign-in timed out")));
    if let Err(error) = result {
        let _ = tokio::time::timeout(Duration::from_secs(1), channel.close()).await;
        return Err(error);
    }
    Ok(channel)
}

async fn sign_in(channel: &mut Channel<client::Msg>, access: &Access) -> Result<()> {
    channel.exec(true, command(access.method)).await?;
    let mut output = Vec::new();
    let mut sent = None;
    let mut code = None;
    loop {
        match channel.wait().await {
            Some(ChannelMsg::Failure) => bail!("The server refused to run the command"),
            Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                ensure!(
                    output.len() + data.len() <= OUTPUT_LIMIT,
                    "The server sent too much text during the administrator sign-in"
                );
                output.extend_from_slice(&data);
                if ready(&output) {
                    return Ok(());
                }
                match sent {
                    None if prompts(&output) => {
                        let line = Zeroizing::new(format!("{}\n", access.password.as_str()));
                        channel.data(line.as_bytes()).await?;
                        sent = Some(output.len());
                    }
                    Some(from) if prompts(&output[from..]) => bail!("{}", refusal(&output)),
                    _ => {}
                }
            }
            Some(ChannelMsg::ExitStatus { exit_status }) => code = Some(exit_status),
            Some(ChannelMsg::Close) | None => break,
            _ => {}
        }
    }
    ensure!(
        code != Some(MISSING),
        "The sftp-server program of OpenSSH was not found on the server"
    );
    bail!("{}", refusal(&output))
}

fn lines(output: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(output)
        .split(['\n', '\r'])
        .map(|line| {
            line.chars()
                .filter(|c| !c.is_control())
                .collect::<String>()
                .trim()
                .to_owned()
        })
        .collect()
}

fn ready(output: &[u8]) -> bool {
    let complete = output
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |at| at + 1);
    lines(&output[..complete]).iter().any(|line| line == READY)
}

fn prompts(output: &[u8]) -> bool {
    lines(output).last().is_some_and(|line| {
        let prompt = line.to_ascii_lowercase();
        prompt == "password:"
            || (prompt.starts_with("[sudo] password for ") && prompt.ends_with(':'))
    })
}

fn refusal(output: &[u8]) -> String {
    let text = lines(output).join("\n").to_lowercase();
    let known = [
        (
            "not in the sudoers",
            "This account may not use sudo. Try the root password",
        ),
        (
            "not allowed to",
            "This account may not use sudo for this. Try the root password",
        ),
        (
            "may not run sudo",
            "This account may not use sudo. Try the root password",
        ),
        (
            "sudo: not found",
            "The server has no sudo. Try the root password",
        ),
        ("command not found", "The server does not have this command"),
        (
            "no such file or directory",
            "The server does not have this command",
        ),
        (
            "must be run from a terminal",
            "The server allows su only in a terminal. Try sudo",
        ),
        (
            "must have a tty",
            "The server allows sudo only in a terminal. Try the root password",
        ),
        ("try again", "Wrong password"),
        ("incorrect password", "Wrong password"),
        (
            "authentication failure",
            "Wrong password, or the root account has no password",
        ),
        ("password:", "Wrong password"),
    ];
    known
        .iter()
        .find(|(sign, _)| text.contains(sign))
        // A remote error may echo the submitted password.
        .map_or("Administrator sign-in failed", |(_, message)| *message)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_folders_and_vague_paths_are_refused() {
        for path in [
            "/",
            "",
            "//",
            "relative",
            "/etc",
            "/var/",
            "//etc",
            "/a/../etc",
            "/a/./b",
        ] {
            assert!(deletable(path).is_err(), "{path:?}");
        }
        for path in ["/var/log/app/", "/data", "/etc/app.conf"] {
            assert!(deletable(path).is_ok(), "{path:?}");
        }
    }

    #[test]
    fn prompts_and_answers_are_recognised() {
        assert!(prompts(b"[sudo] password for user: "));
        assert!(prompts(b"Password: "));
        assert!(!prompts(b"boils down to these three things:"));
        assert!(!prompts(b"Verification code: "));
        assert!(!prompts(b"boils down to these three things:\r\n"));
        assert!(!prompts(b"\r\n"));
        assert!(ready(b"Password: \nYUUTERM-ADMIN-READY\n"));
        assert!(!ready(b"YUUTERM-ADMIN-READY"));
        assert!(!ready(
            b"Sorry, user a may not run 'sh -c echo; echo YUUTERM-ADMIN-READY; x'\n"
        ));
        assert_eq!(
            refusal(b"[sudo] password for a: Sorry, try again.\n[sudo] password for a: "),
            "Wrong password"
        );
        assert!(refusal(b"Password: a is not in the sudoers file.\n").contains("root password"));
        assert_eq!(
            refusal(b"\nsomething else\n"),
            "Administrator sign-in failed"
        );
    }

    #[test]
    fn the_start_script_is_valid_shell_through_both_ways() {
        let Some(shell) = ["C:/Program Files/Git/bin/sh.exe", "/bin/sh"]
            .into_iter()
            .find(|p| std::path::Path::new(p).is_file())
        else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("server"),
            "#!/bin/sh\nread line\necho \"got $line\"\n",
        )
        .unwrap();
        for (method, prefix, plain) in [
            (
                Method::Sudo,
                "env LC_ALL=C sudo -S -k -p 'Password:' --",
                "env LC_ALL=C",
            ),
            (Method::Su, "env LC_ALL=C su root -c", "sh -c"),
        ] {
            let run = |script: String| {
                use std::io::Write;
                let mut child = std::process::Command::new(shell)
                    .current_dir(dir.path())
                    .args(["-c", &script])
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::piped())
                    .spawn()
                    .unwrap();
                let _ = child.stdin.take().unwrap().write_all(b"hello\n");
                child.wait_with_output().unwrap()
            };
            let script = command(method).replace(prefix, plain);
            let found = run(script.replace("/usr/lib/openssh/sftp-server", "./server"));
            assert!(ready(&found.stdout), "{found:?}");
            assert!(
                String::from_utf8_lossy(&found.stdout).ends_with("READY\ngot hello\n"),
                "{found:?}"
            );
            let missing = run(script.replace("/sftp-server", "/yuuterm-missing"));
            assert_eq!(missing.status.code(), Some(78), "{missing:?}");
        }
    }
}
