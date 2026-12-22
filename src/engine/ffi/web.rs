//! HTTPS requests and opening a web page, through Windows' own client. Calls block and run on
//! the lookup thread only (see `online`).

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum WebError {
    #[error("The address is not allowed.")]
    Address,
    #[error("The service could not be reached. Check your internet connection.")]
    Offline,
    #[error("The service took too long to answer. Try again later.")]
    Timeout,
    #[error("A secure connection could not be made.")]
    Insecure,
    #[error("The service sent more data than expected.")]
    TooLarge,
}

#[derive(Clone, Debug, Default)]
pub struct WebRequest {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    /// Sent with POST; without it the request is a GET.
    pub body: Option<Vec<u8>>,
    /// Follow redirects to other addresses. Keep this off when headers carry a sign-in.
    pub follow: bool,
    /// Largest accepted answer in bytes.
    pub limit: usize,
    /// Developer checks: also accept plain requests to this port on this computer.
    pub local_port: Option<u16>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WebResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

#[derive(Debug, PartialEq)]
struct Address<'a> {
    host: &'a str,
    port: u16,
    path: &'a str,
    secure: bool,
}

/// Accept `https://host[:port]/path`, or plain `http://127.0.0.1:port/path` for `local_port`.
fn address(url: &str, local_port: Option<u16>) -> Option<Address<'_>> {
    if url.len() > 4096 || !url.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    let (secure, rest) = match url.strip_prefix("https://") {
        Some(rest) => (true, rest),
        None => (false, url.strip_prefix("http://")?),
    };
    let split = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(split);
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, port.parse().ok().filter(|port| *port != 0)?),
        None => (authority, if secure { 443 } else { 80 }),
    };
    let named = !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    if !named || (!path.is_empty() && !path.starts_with('/')) || path.contains('#') {
        return None;
    }
    if !secure && (host != "127.0.0.1" || Some(port) != local_port) {
        return None;
    }
    Some(Address {
        host,
        port,
        path: if path.is_empty() { "/" } else { path },
        secure,
    })
}

#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(windows)]
pub fn send(request: &WebRequest) -> Result<WebResponse, WebError> {
    use std::{ffi::c_void, ptr, time::Duration, time::Instant};
    use windows_sys::Win32::{Foundation::GetLastError, Networking::WinHttp::*};

    /// A WinHTTP handle, closed once on drop.
    struct Handle(*mut c_void);
    impl Handle {
        fn new(raw: *mut c_void) -> Result<Self, WebError> {
            if raw.is_null() {
                return Err(last_error());
            }
            Ok(Self(raw))
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: The handle came from WinHTTP, is non-null and is closed only here. Children
            // are declared after their parents, so they drop first.
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
    fn last_error() -> WebError {
        // SAFETY: Reads this thread's last error code; no arguments.
        match unsafe { GetLastError() } {
            ERROR_WINHTTP_TIMEOUT => WebError::Timeout,
            ERROR_WINHTTP_SECURE_FAILURE | ERROR_WINHTTP_SECURE_FAILURE_PROXY => WebError::Insecure,
            _ => WebError::Offline,
        }
    }
    let check = |ok: i32| if ok == 0 { Err(last_error()) } else { Ok(()) };

    let to = address(&request.url, request.local_port).ok_or(WebError::Address)?;
    let mut headers = String::new();
    for (name, value) in &request.headers {
        if value.chars().any(char::is_control) {
            return Err(WebError::Address);
        }
        headers.push_str(&format!("{name}: {value}\r\n"));
    }
    let agent = wide(concat!("media-player v", env!("CARGO_PKG_VERSION")));
    let (host, path) = (wide(to.host), wide(to.path));
    let headers = wide(&headers);
    let verb = wide(if request.body.is_some() {
        "POST"
    } else {
        "GET"
    });
    let body = request.body.as_deref().unwrap_or_default();
    let body_length = u32::try_from(body.len()).map_err(|_| WebError::TooLarge)?;
    let deadline = Instant::now() + Duration::from_secs(60);

    // SAFETY: Every handle is checked for null before use and outlives its children (see
    // `Handle`). Strings are null-terminated buffers that live through this function; `body` lives
    // until the request handle closes. The session is synchronous, so each call finishes with its
    // out-pointers, all local variables, before returning. Option buffers are `u32` values passed
    // with their size. Read buffers are passed with their exact length.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            agent.as_ptr(),
            if to.secure {
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
            } else {
                WINHTTP_ACCESS_TYPE_NO_PROXY
            },
            ptr::null(),
            ptr::null(),
            0,
        ))?;
        check(WinHttpSetTimeouts(
            session.0, 10_000, 10_000, 15_000, 15_000,
        ))?;
        let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), to.port, 0))?;
        let handle = Handle::new(WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            path.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            if to.secure { WINHTTP_FLAG_SECURE } else { 0 },
        ))?;
        // Never answer sign-in requests with the Windows account, and keep no cookies.
        let options = [
            (
                WINHTTP_OPTION_DISABLE_FEATURE,
                WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES,
            ),
            (
                WINHTTP_OPTION_REDIRECT_POLICY,
                if request.follow {
                    WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP
                } else {
                    WINHTTP_OPTION_REDIRECT_POLICY_NEVER
                },
            ),
        ];
        for (option, value) in options {
            check(WinHttpSetOption(
                handle.0,
                option,
                (&raw const value).cast(),
                4,
            ))?;
        }
        check(WinHttpSendRequest(
            handle.0,
            headers.as_ptr(),
            (headers.len() - 1) as u32,
            body.as_ptr().cast(),
            body_length,
            body_length,
            0,
        ))?;
        check(WinHttpReceiveResponse(handle.0, ptr::null_mut()))?;
        let (mut status, mut size) = (0u32, 4u32);
        check(WinHttpQueryHeaders(
            handle.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            (&raw mut status).cast(),
            &mut size,
            ptr::null_mut(),
        ))?;
        let mut answer = Vec::new();
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0u32;
            check(WinHttpReadData(
                handle.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut read,
            ))?;
            if read == 0 {
                break;
            }
            if answer.len() + read as usize > request.limit {
                return Err(WebError::TooLarge);
            }
            answer.extend_from_slice(&chunk[..read as usize]);
            if Instant::now() > deadline {
                return Err(WebError::Timeout);
            }
        }
        Ok(WebResponse {
            status: status as u16,
            body: answer,
        })
    }
}

/// Show one of the app's own fixed web pages in the default browser.
#[cfg(windows)]
pub fn open_page(url: &'static str) -> bool {
    use std::ptr;
    use windows_sys::Win32::{
        System::Com::{
            COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
        },
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    };
    if address(url, None).is_none() {
        return false;
    }
    let (verb, page) = (wide("open"), wide(url));
    // SAFETY: COM is entered on this thread, as ShellExecute asks, and left once if that worked.
    // Both strings are null-terminated and outlive the call; the other pointers may be null.
    unsafe {
        let entered = CoInitializeEx(
            ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        ) >= 0;
        let result = ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            page.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        );
        if entered {
            CoUninitialize();
        }
        result as isize > 32
    }
}

#[cfg(not(windows))]
pub fn send(request: &WebRequest) -> Result<WebResponse, WebError> {
    address(&request.url, request.local_port).ok_or(WebError::Address)?;
    Err(WebError::Offline)
}
#[cfg(not(windows))]
pub fn open_page(_url: &'static str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_secure_addresses_are_accepted() {
        let good = address("https://example.org:8443/a?b=c", None).unwrap();
        assert_eq!(
            (good.host, good.port, good.path),
            ("example.org", 8443, "/a?b=c")
        );
        assert_eq!(address("https://example.org", None).unwrap().path, "/");
        for bad in [
            "http://example.org/",
            "http://127.0.0.1:80/",
            "file:///C:/x",
            "https://",
            "https://user@example.org/",
            "https://example.org/a b",
            "https://example.org/\r\nHost: x",
            "https://example.org:0/",
            "https://example.org?x",
            "https://[::1]/",
        ] {
            assert_eq!(address(bad, None), None, "{bad}");
        }
        assert!(address("http://127.0.0.1:81/x", Some(81)).is_some());
        assert!(address("http://127.0.0.1:82/x", Some(81)).is_none());
        assert!(address("http://127.0.0.1.example.org:81/x", Some(81)).is_none());
    }

    /// Answer one connection on this computer with `reply`; returns what was received.
    #[cfg(windows)]
    fn serve(reply: Vec<u8>) -> (u16, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let thread = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 4096];
            let mut text = String::new();
            while !text.contains("\r\n\r\n") {
                let count = stream.read(&mut buffer).unwrap();
                text.push_str(&String::from_utf8_lossy(&buffer[..count]));
            }
            let _ = stream.write_all(&reply);
            text
        });
        (port, thread)
    }

    #[cfg(windows)]
    #[test]
    fn answers_are_bounded_and_redirects_are_opt_in() {
        let ask = |port: u16, limit| {
            send(&WebRequest {
                url: format!("http://127.0.0.1:{port}/x"),
                headers: vec![("Api-Key", "k".into())],
                limit,
                local_port: Some(port),
                ..WebRequest::default()
            })
        };
        let ok = || b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello".to_vec();
        let (port, server) = serve(ok());
        let answer = ask(port, 5).unwrap();
        assert_eq!((answer.status, &answer.body[..]), (200, &b"hello"[..]));
        let seen = server.join().unwrap();
        assert!(
            seen.starts_with("GET /x ") && seen.contains("Api-Key: k\r\n"),
            "{seen}"
        );
        assert!(seen.contains("User-Agent: media-player v"), "{seen}");
        let (port, server) = serve(ok());
        assert_eq!(ask(port, 4), Err(WebError::TooLarge));
        server.join().unwrap();
        let (port, server) = serve(
            b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:9/\r\nContent-Length: 0\r\n\r\n"
                .to_vec(),
        );
        assert_eq!(ask(port, 5).unwrap().status, 302);
        server.join().unwrap();
    }
}
