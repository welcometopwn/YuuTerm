use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{io, path::Path, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree},
        Security::{
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
                SDDL_REVISION_1,
            },
            GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY,
            TOKEN_USER, TokenUser,
        },
        System::{
            Pipes::GetNamedPipeServerProcessId,
            Threading::{
                GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
    },
    core::{PCWSTR, PWSTR},
};

pub const REQUEST_LIMIT: u64 = 128 * 1024;
const RESPONSE_LIMIT: u64 = 8 * 1024 * 1024;
const PIPE_BUSY: i32 = 231;
const IDENTIFY_ONLY: u32 = 0x0001_0000;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    pub client: String,
    pub tool: String,
    pub arguments: serde_json::Value,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Answer {
    pub ok: bool,
    pub text: String,
}

pub fn name(folder: &Path) -> io::Result<String> {
    let folder = folder.canonicalize()?.to_string_lossy().to_lowercase();
    let digest = yuuterm_ssh::hex::lower(Sha256::digest(folder.as_bytes()));
    Ok(format!(r"\\.\pipe\YuuTerm-ai-{}", &digest[..32]))
}

fn process_user(process: HANDLE) -> windows::core::Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
        let mut buffer = [0u64; 16];
        let mut size = 0;
        let read = GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut size,
        );
        let _ = CloseHandle(token);
        read?;
        let mut text = PWSTR::null();
        ConvertSidToStringSidW((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text)?;
        let user = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(user?)
    }
}

pub fn serve(name: &str, first: bool) -> io::Result<NamedPipeServer> {
    let user = process_user(unsafe { GetCurrentProcess() })?;
    let rule: Vec<u16> = format!("D:P(A;;GA;;;{user})")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    unsafe {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(rule.as_ptr()),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )?;
        let mut attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let server = ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(name, (&raw mut attributes).cast());
        LocalFree(Some(HLOCAL(descriptor.0)));
        server
    }
}

fn same_user(client: &NamedPipeClient) -> bool {
    use std::os::windows::io::AsRawHandle;
    unsafe {
        let mut pid = 0;
        if GetNamedPipeServerProcessId(HANDLE(client.as_raw_handle()), &mut pid).is_err() {
            return false;
        }
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let owner = process_user(process);
        let _ = CloseHandle(process);
        matches!(
            (owner, process_user(GetCurrentProcess())),
            (Ok(owner), Ok(own)) if owner == own
        )
    }
}

async fn open(name: &str) -> io::Result<NamedPipeClient> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        match ClientOptions::new()
            .security_qos_flags(IDENTIFY_ONLY)
            .open(name)
        {
            Err(e)
                if e.raw_os_error() == Some(PIPE_BUSY)
                    && tokio::time::Instant::now() < deadline =>
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            result => return result,
        }
    }
}

pub async fn read_line(
    stream: impl tokio::io::AsyncRead + Unpin,
    limit: u64,
) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    BufReader::new(stream.take(limit))
        .read_until(b'\n', &mut line)
        .await?;
    if line.pop() != Some(b'\n') {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(line)
}

pub async fn write_line(
    stream: &mut (impl tokio::io::AsyncWrite + Unpin),
    value: &impl Serialize,
) -> io::Result<()> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    stream.write_all(&line).await?;
    stream.flush().await
}

pub async fn ask(name: &str, call: &Call) -> Answer {
    let attempt = async {
        let mut client = open(name).await?;
        if !same_user(&client) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        write_line(&mut client, call).await?;
        let line = read_line(&mut client, RESPONSE_LIMIT).await?;
        Ok::<Answer, io::Error>(serde_json::from_slice(&line)?)
    };
    attempt.await.unwrap_or_else(|e| Answer {
        ok: false,
        text: match e.kind() {
            io::ErrorKind::NotFound => {
                "YuuTerm is not running, or AI access is turned off in its settings.".into()
            }
            io::ErrorKind::UnexpectedEof | io::ErrorKind::BrokenPipe => {
                "YuuTerm closed the request. AI access may have been turned off.".into()
            }
            _ => format!("Cannot reach YuuTerm: {e}"),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn requests_reach_only_a_running_server_of_the_same_user() {
        let folder = tempfile::tempdir().unwrap();
        let name = name(folder.path()).unwrap();
        let call = Call {
            client: "test".into(),
            tool: "list_sessions".into(),
            arguments: serde_json::json!({}),
        };
        let missing = ask(&name, &call).await;
        assert!(!missing.ok && missing.text.contains("not running"));
        let mut server = serve(&name, true).unwrap();
        assert!(serve(&name, true).is_err());
        let running = tokio::spawn(async move {
            server.connect().await.unwrap();
            let line = read_line(&mut server, REQUEST_LIMIT).await.unwrap();
            let call: Call = serde_json::from_slice(&line).unwrap();
            write_line(
                &mut server,
                &Answer {
                    ok: true,
                    text: call.tool,
                },
            )
            .await
            .unwrap();
            let _ = server.read_u8().await;
        });
        let answer = ask(&name, &call).await;
        assert!(answer.ok && answer.text == "list_sessions");
        running.await.unwrap();
    }

    #[tokio::test]
    async fn incomplete_or_oversized_lines_are_refused() {
        assert_eq!(read_line(&b"{}\n"[..], 10).await.unwrap(), b"{}");
        assert!(read_line(&b"{}"[..], 10).await.is_err());
        assert!(read_line(&b"0123456789\n"[..], 10).await.is_err());
    }
}
