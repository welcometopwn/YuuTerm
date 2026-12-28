use crate::{
    credentials::Secret,
    http::{self, Failure},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use quick_xml::{Reader, XmlVersion, events::Event};
use tauri::Url;
use zeroize::Zeroizing;

const FOLDER: &str = "YuuTerm";
const MAX_LIST: usize = 4 * 1024 * 1024;
const PROPFIND: &[u8] =
    br#"<?xml version="1.0" encoding="utf-8"?><propfind xmlns="DAV:"><prop><resourcetype/></prop></propfind>"#;

pub struct Client {
    base: Url,
    authorization: Zeroizing<String>,
}

pub fn address(text: &str) -> Result<Url, String> {
    let mut url = Url::parse(text.trim())
        .map_err(|_| "Enter the full WebDAV address, starting with https://")?;
    if url.scheme() != "https" && !(cfg!(test) && url.host_str() == Some("127.0.0.1")) {
        return Err("The WebDAV address must start with https://".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Leave the user name and password out of the address".into());
    }
    if url.host_str().is_none()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.as_str().len() > 2000
    {
        return Err("Use the WebDAV address, not the address of a page in the browser".into());
    }
    let path = url.path().trim_end_matches('/').to_owned();
    let path = if path.rsplit('/').next() == Some(FOLDER) {
        format!("{path}/")
    } else {
        format!("{path}/{FOLDER}/")
    };
    url.set_path(&path);
    Ok(url)
}

impl Client {
    pub fn new(base: Url, username: &str, secret: &Secret) -> Result<Self, String> {
        if username.is_empty() || username.contains(':') || username.chars().any(char::is_control) {
            return Err("Enter the user name of your WebDAV account".into());
        }
        let login = Zeroizing::new(format!("{username}:{}", secret.expose_for_authentication()));
        let encoded = Zeroizing::new(STANDARD.encode(login.as_bytes()));
        Ok(Self {
            base,
            authorization: Zeroizing::new(format!("Authorization: Basic {}", *encoded)),
        })
    }

    fn send(
        &self,
        method: &str,
        name: &str,
        headers: &str,
        body: &[u8],
        limit: usize,
    ) -> Result<http::Response, String> {
        let headers = Zeroizing::new(format!("{}{headers}", *self.authorization));
        http::send(
            &http::Request {
                agent: "YuuTerm",
                method,
                host: self.base.host_str().unwrap_or_default(),
                port: self.base.port_or_known_default().unwrap_or(443),
                secure: self.base.scheme() == "https",
                path: &format!("{}{name}", self.base.path()),
                headers: &headers,
                body,
                limit,
                follow: false,
            },
            || false,
        )
        .map_err(|e| {
            match e {
                Failure::Unreachable => {
                    "No secure connection to the WebDAV server. Check the address, the network and the certificate."
                }
                Failure::NoAnswer | Failure::TimedOut => "The WebDAV server did not answer in time",
                Failure::TooLarge => "The answer of the WebDAV server is too large",
                Failure::Internal(_) | Failure::Cancelled => "The WebDAV request failed",
            }
            .into()
        })
    }

    pub fn list(&self) -> Result<Option<Vec<String>>, String> {
        let response = self.send(
            "PROPFIND",
            "",
            "\r\nDepth: 1\r\nContent-Type: application/xml; charset=utf-8",
            PROPFIND,
            MAX_LIST,
        )?;
        match response.status {
            207 => names(&response.body).map(Some),
            404 => Ok(None),
            other => Err(explain(other)),
        }
    }

    pub fn create(&self) -> Result<(), String> {
        match self.send("MKCOL", "", "", &[], MAX_LIST)?.status {
            200..=299 | 405 => Ok(()),
            409 => Err("The address does not exist on the WebDAV server".into()),
            other => Err(explain(other)),
        }
    }

    pub fn read(&self, name: &str, limit: usize) -> Result<Vec<u8>, String> {
        let response = self.send("GET", name, "", &[], limit)?;
        match response.status {
            200 => Ok(response.body),
            other => Err(explain(other)),
        }
    }

    pub fn write(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        match self
            .send(
                "PUT",
                name,
                "\r\nContent-Type: application/octet-stream",
                bytes,
                MAX_LIST,
            )?
            .status
        {
            200..=299 => Ok(()),
            other => Err(explain(other)),
        }
    }
}

fn explain(status: u32) -> String {
    match status {
        401 => "The WebDAV server refused the sign-in. The app password may be wrong or expired."
            .into(),
        403 => "This account may not use that folder on the WebDAV server".into(),
        404 | 409 => "The sync folder is missing on the WebDAV server".into(),
        300..=399 => {
            "The WebDAV server redirects to another address. Enter the final address.".into()
        }
        405 | 501 => "This address does not offer WebDAV".into(),
        423 | 425 => "The WebDAV server is still processing a file. Try again shortly.".into(),
        429 | 503 => "The WebDAV server is busy. Try again later.".into(),
        507 => "The WebDAV storage is full".into(),
        other => format!("The WebDAV server answered {other}"),
    }
}

fn names(xml: &[u8]) -> Result<Vec<String>, String> {
    const INVALID: &str = "This address does not answer like a WebDAV folder";
    let text = std::str::from_utf8(xml).map_err(|_| INVALID)?;
    let mut reader = Reader::from_str(text);
    let mut names = Vec::new();
    let mut href: Option<String> = None;
    let mut multistatus = false;
    loop {
        match reader.read_event().map_err(|_| INVALID)? {
            Event::Start(e) => match e.local_name().as_ref() {
                "multistatus" => multistatus = true,
                "href" => href = Some(String::new()),
                _ => {}
            },
            Event::Text(t) => {
                if let Some(href) = &mut href {
                    href.push_str(&t.xml_content(XmlVersion::Implicit1_0));
                }
            }
            Event::End(e) if e.local_name().as_ref() == "href" => {
                let href = href.take().unwrap_or_default();
                let name = href.trim().rsplit('/').next().unwrap_or_default();
                if safe_name(name) {
                    names.push(name.to_owned());
                }
            }
            Event::GeneralRef(_) => {
                if let Some(href) = &mut href {
                    href.push('&');
                }
            }
            Event::DocType(_) => return Err(INVALID.into()),
            Event::Eof => break,
            _ => {}
        }
    }
    if !multistatus {
        return Err(INVALID.into());
    }
    names.sort();
    names.dedup();
    Ok(names)
}

fn safe_name(name: &str) -> bool {
    name.len() <= 128
        && !name.starts_with('.')
        && name.ends_with(".ytsync")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{
        collections::BTreeMap,
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        sync::{Arc, Mutex},
    };

    type Files = Arc<Mutex<Option<BTreeMap<String, Vec<u8>>>>>;
    pub(crate) struct Server {
        pub url: String,
        pub password: String,
        pub files: Files,
        pub requests: Arc<Mutex<Vec<String>>>,
    }

    fn password() -> String {
        format!("{:032x}", getrandom::u64().unwrap())
    }

    pub(crate) fn serve() -> Server {
        let password = password();
        let expected = format!("Basic {}", STANDARD.encode(format!("demo:{password}")));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/dav/space$1%21a", listener.local_addr().unwrap());
        let files: Files = Default::default();
        let requests: Arc<Mutex<Vec<String>>> = Default::default();
        let (store, log) = (files.clone(), requests.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut head = Vec::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    head.push(line.trim_end().to_owned());
                }
                if head.is_empty() {
                    continue;
                }
                let header = |name: &str| {
                    head.iter()
                        .filter_map(|l| l.split_once(": "))
                        .find(|(n, _)| n.eq_ignore_ascii_case(name))
                        .map(|(_, v)| v.to_owned())
                };
                let length = header("content-length").map_or(0, |v| v.parse().unwrap());
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                log.lock().unwrap().push(head[0].clone());
                let mut line = head[0].split(' ');
                let (method, path) = (line.next().unwrap(), line.next().unwrap());
                let mut files = store.lock().unwrap();
                let base = "/dav/space$1%21a/YuuTerm/";
                let (status, extra, answer) = if header("authorization").as_ref() != Some(&expected)
                {
                    ("401 Unauthorized", "", Vec::new())
                } else if path.starts_with("/moved/") {
                    ("302 Found", "Location: /stolen\r\n", Vec::new())
                } else if let Some(name) = path.strip_prefix(base) {
                    match (method, files.as_mut()) {
                        ("MKCOL", None) => {
                            *files = Some(BTreeMap::new());
                            ("201 Created", "", Vec::new())
                        }
                        ("MKCOL", Some(_)) => ("405 Method Not Allowed", "", Vec::new()),
                        (_, None) => ("404 Not Found", "", Vec::new()),
                        ("PROPFIND", Some(files)) => {
                            let entries: String = std::iter::once(base.to_owned())
                                .chain(files.keys().map(|n| format!("{base}{n}")))
                                .map(|h| format!("<d:response><d:href>{h}</d:href></d:response>"))
                                .collect();
                            (
                                "207 Multi-Status",
                                "",
                                format!(
                                    "<d:multistatus xmlns:d=\"DAV:\">{entries}</d:multistatus>"
                                )
                                .into_bytes(),
                            )
                        }
                        ("PUT", Some(files)) => {
                            files.insert(name.into(), body);
                            ("201 Created", "", Vec::new())
                        }
                        ("GET", Some(files)) => match files.get(name) {
                            Some(bytes) => ("200 OK", "", bytes.clone()),
                            None => ("404 Not Found", "", Vec::new()),
                        },
                        _ => ("405 Method Not Allowed", "", Vec::new()),
                    }
                } else {
                    ("404 Not Found", "", Vec::new())
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    answer.len()
                );
                let _ = stream.write_all(&answer);
            }
        });
        Server {
            url,
            password,
            files,
            requests,
        }
    }

    pub(crate) fn client(url: &str, password: &str) -> Client {
        let secret = Secret::new(password.into()).unwrap();
        Client::new(address(url).unwrap(), "demo", &secret).unwrap()
    }

    #[test]
    fn a_folder_is_created_written_listed_and_read() {
        let server = serve();
        let client = client(&server.url, &server.password);
        assert!(client.list().unwrap().is_none());
        client.create().unwrap();
        client.create().unwrap();
        assert!(client.list().unwrap().unwrap().is_empty());
        let bytes: Vec<u8> = (0..300_000u32).map(|i| i as u8).collect();
        client.write("yuuterm-a.ytsync", &bytes).unwrap();
        assert_eq!(client.list().unwrap().unwrap(), ["yuuterm-a.ytsync"]);
        assert_eq!(client.read("yuuterm-a.ytsync", 400_000).unwrap(), bytes);
        assert!(client.read("yuuterm-a.ytsync", 1000).is_err());
        assert!(
            server.requests.lock().unwrap()[0].starts_with("PROPFIND /dav/space$1%21a/YuuTerm/ ")
        );
    }

    #[test]
    fn a_wrong_password_and_redirects_stop_the_request() {
        let server = serve();
        let refused = client(&server.url, &password()).list().unwrap_err();
        assert!(refused.contains("refused the sign-in"));
        let origin = server.url.split("/dav").next().unwrap();
        let moved = client(&format!("{origin}/moved"), &server.password)
            .list()
            .unwrap_err();
        assert!(moved.contains("redirects"));
        assert_eq!(server.requests.lock().unwrap().len(), 2);
    }

    #[test]
    fn addresses_need_https_and_carry_no_login() {
        assert_eq!(
            address(" https://cloud.example.test/remote.php/dav/spaces/a$b!c ")
                .unwrap()
                .as_str(),
            "https://cloud.example.test/remote.php/dav/spaces/a$b!c/YuuTerm/"
        );
        assert_eq!(
            address("https://example.test/dav/YuuTerm/").unwrap().path(),
            "/dav/YuuTerm/"
        );
        for bad in [
            "",
            "cloud.example.test/dav",
            "http://cloud.example.test/dav",
            "file:///C:/x",
            "https://user:secret@example.test/dav",
            "https://example.test/files?dir=/",
            "https://example.test/#/files",
        ] {
            assert!(address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn listings_yield_only_plain_sync_file_names() {
        let xml = br#"<?xml version="1.0"?><D:multistatus xmlns:D="DAV:">
            <D:response><D:href>/dav/YuuTerm/</D:href></D:response>
            <D:response><D:href>https://evil.test/dav/yuuterm-1.ytsync</D:href></D:response>
            <D:response><D:href>/dav/YuuTerm/..%2Fother.ytsync</D:href></D:response>
            <D:response><D:href>/dav/YuuTerm/notes.txt</D:href></D:response>
        </D:multistatus>"#;
        assert_eq!(names(xml).unwrap(), ["yuuterm-1.ytsync"]);
        assert!(names(b"<html><body>Login</body></html>").is_err());
        assert!(names(b"<!DOCTYPE a [<!ENTITY b 'c'>]><multistatus/>").is_err());
    }
}
