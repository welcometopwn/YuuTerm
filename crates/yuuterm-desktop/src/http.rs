use std::ffi::c_void;
use windows::{
    Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DISABLE_AUTHENTICATION,
        WINHTTP_DISABLE_COOKIES, WINHTTP_DISABLE_REDIRECTS, WINHTTP_FLAG_ESCAPE_DISABLE,
        WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_OPTION_DISABLE_FEATURE,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
        WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders,
        WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
        WinHttpSetTimeouts,
    },
    core::{HSTRING, PCWSTR},
};
use zeroize::Zeroizing;

const TIMEOUT_MS: i32 = 10_000;
const TOTAL_SECS: u64 = 180;

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

pub(super) struct Request<'a> {
    pub agent: &'a str,
    pub method: &'a str,
    pub host: &'a str,
    pub port: u16,
    pub secure: bool,
    pub path: &'a str,
    pub headers: &'a str,
    pub body: &'a [u8],
    pub limit: usize,
    pub follow: bool,
}

pub(super) enum Failure {
    Internal(&'static str),
    Unreachable,
    NoAnswer,
    Cancelled,
    TimedOut,
    TooLarge,
}

pub(super) struct Response {
    pub status: u32,
    pub body: Vec<u8>,
}

pub(super) fn send(options: &Request, cancelled: impl Fn() -> bool) -> Result<Response, Failure> {
    let started = std::time::Instant::now();
    let fail = Failure::Internal;
    unsafe {
        let session = Handle(WinHttpOpen(
            &HSTRING::from(options.agent),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if session.0.is_null() {
            return Err(fail("start"));
        }
        WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS)
            .map_err(|_| fail("timeouts"))?;
        let connection = Handle(WinHttpConnect(
            session.0,
            &HSTRING::from(options.host),
            options.port,
            0,
        ));
        if connection.0.is_null() {
            return Err(fail("connect"));
        }
        let mut flags = WINHTTP_OPEN_REQUEST_FLAGS(0);
        if options.secure {
            flags |= WINHTTP_FLAG_SECURE;
        }
        if !options.follow {
            flags |= WINHTTP_FLAG_ESCAPE_DISABLE;
        }
        let request = Handle(WinHttpOpenRequest(
            connection.0,
            &HSTRING::from(options.method),
            &HSTRING::from(options.path),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        ));
        if request.0.is_null() {
            return Err(fail("request"));
        }
        if !options.follow {
            let disabled = WINHTTP_DISABLE_REDIRECTS
                | WINHTTP_DISABLE_COOKIES
                | WINHTTP_DISABLE_AUTHENTICATION;
            WinHttpSetOption(
                Some(request.0),
                WINHTTP_OPTION_DISABLE_FEATURE,
                Some(&disabled.to_ne_bytes()),
            )
            .map_err(|_| fail("options"))?;
        }
        let headers: Zeroizing<Vec<u16>> = Zeroizing::new(options.headers.encode_utf16().collect());
        let length = u32::try_from(options.body.len()).map_err(|_| Failure::TooLarge)?;
        WinHttpSendRequest(
            request.0,
            Some(&headers),
            (length > 0).then_some(options.body.as_ptr().cast()),
            length,
            length,
            0,
        )
        .map_err(|_| Failure::Unreachable)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(|_| Failure::NoAnswer)?;
        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut size,
            std::ptr::null_mut(),
        )
        .map_err(|_| fail("status"))?;
        let mut body = Vec::new();
        if !(200..300).contains(&status) {
            return Ok(Response { status, body });
        }
        loop {
            if cancelled() {
                return Err(Failure::Cancelled);
            }
            if started.elapsed().as_secs() > TOTAL_SECS {
                return Err(Failure::TimedOut);
            }
            let mut available = 0u32;
            WinHttpQueryDataAvailable(request.0, &mut available).map_err(|_| fail("read"))?;
            if available == 0 {
                return Ok(Response { status, body });
            }
            if body.len() + available as usize > options.limit {
                return Err(Failure::TooLarge);
            }
            let start = body.len();
            body.resize(start + available as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(
                request.0,
                body[start..].as_mut_ptr().cast(),
                available,
                &mut read,
            )
            .map_err(|_| fail("read"))?;
            if read == 0 {
                return Err(fail("incomplete response"));
            }
            body.truncate(start + read as usize);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "Contacts the public GitHub API"]
    fn secure_requests_reach_a_real_server() {
        let get = |host, follow| {
            super::send(
                &super::Request {
                    agent: "YuuTerm",
                    method: "GET",
                    host,
                    port: 443,
                    secure: true,
                    path: "/",
                    headers: "Accept: */*",
                    body: &[],
                    limit: 4 * 1024 * 1024,
                    follow,
                },
                || false,
            )
        };
        assert_eq!(get("api.github.com", true).ok().unwrap().status, 200);
        assert_eq!(get("www.github.com", false).ok().unwrap().status, 301);
        assert!(get("expired.badssl.com", false).is_err());
    }
}
