use crate::ssh::Handler;
use anyhow::{Context, Result, bail, ensure};
use russh::{ChannelMsg, client};
use russh_sftp::{
    client::{RawSftpSession, error::Error as SftpError},
    protocol::{FileAttributes, OpenFlags, StatusCode},
};
use serde::Serialize;
use std::{collections::VecDeque, time::Duration};
use tokio_util::sync::CancellationToken;

pub const COMMAND_LIMIT: usize = 16 * 1024;
pub const READ_LIMIT: u32 = 256 * 1024;
pub const MAX_TIMEOUT: Duration = Duration::from_secs(600);
const OUTPUT_HEAD: usize = 96 * 1024;
const OUTPUT_TAIL: usize = 32 * 1024;
const FILE_TIMEOUT: Duration = Duration::from_secs(25);
const LIST_LIMIT: usize = 2000;

#[derive(Debug)]
pub enum Request {
    Run {
        command: String,
        timeout: Duration,
    },
    List {
        path: String,
    },
    Read {
        path: String,
        offset: u64,
        limit: u32,
    },
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Entry {
    pub name: String,
    pub kind: &'static str,
    pub size: Option<u64>,
    pub modified: Option<u32>,
}

#[derive(Debug, PartialEq)]
pub enum Reply {
    Run {
        output: String,
        exit_code: Option<u32>,
        dropped: usize,
    },
    List {
        path: String,
        entries: Vec<Entry>,
        more: bool,
    },
    Read {
        path: String,
        data: Vec<u8>,
        size: Option<u64>,
        end: bool,
    },
}

impl Request {
    pub fn validate(&self) -> Result<(), &'static str> {
        match self {
            Self::Run { command, timeout } => {
                if command.trim().is_empty() || command.len() > COMMAND_LIMIT {
                    return Err("The command must contain 1 byte to 16 KiB");
                }
                if command.chars().any(hidden) {
                    return Err("The command contains hidden or control characters");
                }
                if timeout.is_zero() || *timeout > MAX_TIMEOUT {
                    return Err("The timeout must be 1 to 600 seconds");
                }
            }
            Self::List { path } | Self::Read { path, .. } => {
                if path.is_empty() || path.len() > 4096 || path.contains('\0') {
                    return Err("Invalid remote path");
                }
                if matches!(self, Self::Read { limit, .. } if *limit == 0 || *limit > READ_LIMIT) {
                    return Err("The read limit must be 1 byte to 256 KiB");
                }
            }
        }
        Ok(())
    }
}

fn hidden(c: char) -> bool {
    (c.is_control() && c != '\n' && c != '\t')
        || matches!(
            c,
            '\u{ad}'
                | '\u{61c}'
                | '\u{115f}'
                | '\u{1160}'
                | '\u{17b4}'
                | '\u{17b5}'
                | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fffb}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}

#[derive(Default)]
struct Output {
    head: Vec<u8>,
    tail: VecDeque<u8>,
    dropped: usize,
}

impl Output {
    fn push(&mut self, bytes: &[u8]) {
        let room = (OUTPUT_HEAD - self.head.len()).min(bytes.len());
        self.head.extend_from_slice(&bytes[..room]);
        self.tail.extend(&bytes[room..]);
        let excess = self.tail.len().saturating_sub(OUTPUT_TAIL);
        self.tail.drain(..excess);
        self.dropped += excess;
    }

    fn text(self) -> String {
        let tail: Vec<u8> = self.tail.into();
        if self.dropped == 0 {
            return String::from_utf8_lossy(&[self.head, tail].concat()).into_owned();
        }
        format!(
            "{}\n[{} bytes left out]\n{}",
            String::from_utf8_lossy(&self.head),
            self.dropped,
            String::from_utf8_lossy(&tail)
        )
    }
}

pub(crate) async fn run(
    connection: &client::Handle<Handler>,
    request: Request,
    cancel: &CancellationToken,
) -> Result<Reply> {
    request.validate().map_err(anyhow::Error::msg)?;
    match request {
        Request::Run { command, timeout } => execute(connection, &command, timeout, cancel).await,
        Request::List { path } => {
            files(connection, cancel, async |sftp| list(sftp, &path).await).await
        }
        Request::Read {
            path,
            offset,
            limit,
        } => {
            files(connection, cancel, async |sftp| {
                read(sftp, &path, offset, limit).await
            })
            .await
        }
    }
}

async fn execute(
    connection: &client::Handle<Handler>,
    command: &str,
    timeout: Duration,
    cancel: &CancellationToken,
) -> Result<Reply> {
    let mut channel =
        tokio::time::timeout(Duration::from_secs(10), connection.channel_open_session())
            .await
            .context("Opening the command channel timed out")??;
    let mut output = Output::default();
    let mut exit_code = None;
    let ended = tokio::select! {
        _ = cancel.cancelled() => Err("Cancelled; the command may still be running on the server"),
        result = tokio::time::timeout(timeout, async {
            channel.exec(true, command).await?;
            loop {
                match channel.wait().await {
                    Some(ChannelMsg::Failure) => bail!("The server refused to run the command"),
                    Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                        output.push(&data)
                    }
                    Some(ChannelMsg::ExitStatus { exit_status }) => exit_code = Some(exit_status),
                    Some(ChannelMsg::Close) | None => return Ok(()),
                    _ => {}
                }
            }
        }) => match result {
            Ok(result) => Ok(result?),
            Err(_) => Err("Timed out; the command may still be running on the server"),
        },
    };
    let stopped = ended.err();
    if stopped.is_some() {
        let _ =
            tokio::time::timeout(Duration::from_secs(1), channel.signal(russh::Sig::TERM)).await;
    }
    let _ = tokio::time::timeout(Duration::from_secs(1), channel.close()).await;
    if let Some(reason) = stopped {
        let text = output.text();
        if text.is_empty() {
            bail!("{reason}");
        }
        bail!("{reason}. Output so far:\n{text}");
    }
    let dropped = output.dropped;
    Ok(Reply::Run {
        output: output.text(),
        exit_code,
        dropped,
    })
}

async fn files(
    connection: &client::Handle<Handler>,
    cancel: &CancellationToken,
    work: impl AsyncFnOnce(&RawSftpSession) -> Result<Reply>,
) -> Result<Reply> {
    let attempt = async {
        let mut channel = connection.channel_open_session().await?;
        channel.request_subsystem(true, "sftp").await?;
        crate::ssh::request_success(&mut channel)
            .await
            .context("The server offers no SFTP")?;
        let sftp = RawSftpSession::new_with_config(
            channel.into_stream(),
            russh_sftp::client::Config {
                max_packet_len: 256 * 1024,
                request_timeout_secs: 10,
                ..Default::default()
            },
        );
        sftp.init().await?;
        let result = work(&sftp).await;
        let _ = sftp.close_session();
        result
    };
    tokio::select! {
        _ = cancel.cancelled() => bail!("Cancelled"),
        result = tokio::time::timeout(FILE_TIMEOUT, attempt) => result.context("The file request timed out")?,
    }
}

async fn canonical(sftp: &RawSftpSession, path: &str) -> Result<String> {
    let path = sftp
        .realpath(path)
        .await?
        .files
        .into_iter()
        .next()
        .context("The server returned no path")?
        .filename;
    ensure!(
        path.len() <= 4096 && !path.contains('\0'),
        "The server returned an invalid path"
    );
    Ok(path)
}

async fn list(sftp: &RawSftpSession, path: &str) -> Result<Reply> {
    let path = canonical(sftp, path).await?;
    let mut entries: Vec<_> = crate::files::list(sftp, &path)
        .await?
        .into_iter()
        .map(|(name, attrs)| Entry {
            name,
            kind: if attrs.is_symlink() {
                "link"
            } else if attrs.is_dir() {
                "directory"
            } else if attrs.is_regular() {
                "file"
            } else {
                "other"
            },
            size: attrs.size,
            modified: attrs.mtime,
        })
        .collect();
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    let more = entries.len() > LIST_LIMIT;
    entries.truncate(LIST_LIMIT);
    Ok(Reply::List {
        path,
        entries,
        more,
    })
}

async fn read(sftp: &RawSftpSession, path: &str, offset: u64, limit: u32) -> Result<Reply> {
    let path = canonical(sftp, path).await?;
    let attrs = sftp.lstat(&path).await?.attrs;
    ensure!(attrs.is_regular(), "Only regular files can be read");
    let handle = sftp
        .open(&path, OpenFlags::READ, FileAttributes::default())
        .await?
        .handle;
    let result = async {
        let mut data = Vec::new();
        while data.len() < limit as usize {
            let missing = (limit as usize - data.len()).min(32 * 1024);
            let position = offset
                .checked_add(data.len() as u64)
                .context("Invalid file offset")?;
            match sftp.read(&handle, position, missing as u32).await {
                Ok(block) if block.data.is_empty() => return Ok((data, true)),
                Ok(block) => {
                    ensure!(
                        block.data.len() <= missing,
                        "The server sent more than requested"
                    );
                    data.extend_from_slice(&block.data);
                }
                Err(SftpError::Status(s)) if s.status_code == StatusCode::Eof => {
                    return Ok((data, true));
                }
                Err(e) => return Err(e.into()),
            }
        }
        let end = attrs
            .size
            .is_some_and(|size| offset + data.len() as u64 == size);
        Ok::<_, anyhow::Error>((data, end))
    }
    .await;
    let _ = sftp.close(handle).await;
    let (data, end) = result?;
    Ok(Reply::Read {
        path,
        data,
        size: attrs.size,
        end,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(text: &str) -> Request {
        Request::Run {
            command: text.into(),
            timeout: Duration::from_secs(5),
        }
    }

    #[test]
    fn commands_with_hidden_text_are_refused() {
        assert!(command("df -h\n\tuptime").validate().is_ok());
        assert!(command("echo Grüße 你好").validate().is_ok());
        for text in [
            "",
            "  ",
            "ls\r rm x",
            "ls \u{1b}[2K",
            "ls \u{202e}x",
            "ls\u{200b}",
            "ls\u{3164}",
            "ls \u{e0041}",
            "ls\0",
        ] {
            assert!(command(text).validate().is_err(), "{text:?}");
        }
        assert!(command(&"x".repeat(COMMAND_LIMIT + 1)).validate().is_err());
    }

    #[test]
    fn limits_are_checked_before_any_request() {
        for seconds in [0, 601] {
            assert!(
                Request::Run {
                    command: "ls".into(),
                    timeout: Duration::from_secs(seconds)
                }
                .validate()
                .is_err()
            );
        }
        for (path, limit) in [("", 1), ("a\0b", 1), ("/a", 0), ("/a", READ_LIMIT + 1)] {
            assert!(
                Request::Read {
                    path: path.into(),
                    offset: 0,
                    limit
                }
                .validate()
                .is_err()
            );
        }
    }

    #[test]
    fn long_output_keeps_the_start_and_the_end() {
        let mut output = Output::default();
        output.push(b"first ");
        output.push(&vec![b'x'; OUTPUT_HEAD + OUTPUT_TAIL]);
        output.push(b" last");
        assert_eq!(output.dropped, 11);
        let text = output.text();
        assert!(text.starts_with("first x") && text.ends_with("x last"));
        assert!(text.contains("[11 bytes left out]"));
        let mut short = Output::default();
        short.push("Grüße".as_bytes());
        assert_eq!(short.text(), "Grüße");
    }
}
