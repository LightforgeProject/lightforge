//! The registry and DPAPI half, and the game's own process.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::ptr::{null, null_mut};
use std::time::Duration;

use lightforge_gamelogin::{Request, MAX_REQUEST_BYTES};
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, ERROR_SUCCESS, HANDLE};
use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation, QueryInformationJobObject,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
    REG_BINARY, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const LAUNCH_OPTIONS: &str = r"Software\Blizzard Entertainment\Battle.net\Launch Options";
const TOKEN_VALUE: &str = "WEB_TOKEN";

/// The second input the games pass to `CryptUnprotectData`. The same on every
/// machine, so no secret. Taken from openbnet (GPL-3.0-or-later),
/// `crates/openbnet-gamelogin/src/windows.rs`.
const ENTROPY: [u8; 16] =
    [0xc8, 0x76, 0xf4, 0xae, 0x4c, 0x95, 0x2e, 0xfe, 0xf2, 0xfa, 0x0f, 0x54, 0x19, 0xc0, 0x9c, 0x43];

/// How long the sign-in stays when the started game cannot be followed.
const STARTED_WITHIN: Duration = Duration::from_secs(60);

pub fn main() -> ExitCode {
    let Some(path) = std::env::args_os().nth(1) else {
        return fail("no request file given");
    };
    let request = match take_request(Path::new(&path)) {
        Ok(request) => request,
        Err(e) => return fail(&e),
    };

    let key = Key::create(&format!(r"{LAUNCH_OPTIONS}\{}", request.program));
    // Not fatal: without its sign-in the game shows its own login screen.
    if let Err(e) = key.as_ref().map_err(copy).and_then(|key| store(key, &request)) {
        eprintln!("lightforge-gamelogin: sign-in not stored: {e}");
    }

    let family = request.is_starter.then(Job::around_this_program);
    let mut game = Command::new(&request.exe);
    game.args(&request.args).stdin(Stdio::null());
    // The client writes its logs relative to the folder it starts in.
    if let Some(dir) = Path::new(&request.exe).parent() {
        game.current_dir(dir);
    }
    let ended = game.status();
    match family {
        Some(Ok(family)) if ended.is_ok() => family.wait_for_the_rest(),
        Some(Err(e)) => {
            eprintln!("lightforge-gamelogin: cannot follow the started game: {e}");
            std::thread::sleep(STARTED_WITHIN);
        }
        _ => {}
    }

    if let Ok(key) = &key {
        key.delete(TOKEN_VALUE);
    }
    match ended {
        Ok(status) => ExitCode::from(status.code().and_then(|code| u8::try_from(code).ok()).unwrap_or(1)),
        Err(e) => fail(&format!("could not start {}: {e}", request.exe)),
    }
}

fn fail(message: &str) -> ExitCode {
    eprintln!("lightforge-gamelogin: {message}");
    ExitCode::from(2)
}

/// Read the request and delete its file, whatever it held.
fn take_request(path: &Path) -> Result<Request, String> {
    let mut text = String::new();
    let read = File::open(path).and_then(|file| file.take(MAX_REQUEST_BYTES).read_to_string(&mut text));
    let removed = fs::remove_file(path);
    read.map_err(|e| format!("could not read the request: {e}"))?;
    removed.map_err(|e| format!("could not delete the request: {e}"))?;
    Request::parse(&text)
}

fn store(key: &Key, request: &Request) -> io::Result<()> {
    for (name, value) in &request.settings {
        let text: Vec<u8> = wide(value).into_iter().flat_map(u16::to_le_bytes).collect();
        key.set(name, REG_SZ, &text)?;
    }
    key.set(TOKEN_VALUE, REG_BINARY, &protect(request.token.as_bytes())?)
}

fn copy(error: &io::Error) -> io::Error {
    io::Error::new(error.kind(), error.to_string())
}

/// NUL-terminated UTF-16.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn length(bytes: &[u8]) -> io::Result<u32> {
    u32::try_from(bytes.len()).map_err(|_| io::ErrorKind::InvalidInput.into())
}

/// Encrypt `secret` for the prefix's Windows user.
fn protect(secret: &[u8]) -> io::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: length(secret)?, pbData: secret.as_ptr().cast_mut() };
    let entropy = CRYPT_INTEGER_BLOB { cbData: length(&ENTROPY)?, pbData: ENTROPY.as_ptr().cast_mut() };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    // SAFETY: both inputs describe live slices the call only reads, `output`
    // is ours to fill, and the other pointers may be null.
    let ok = unsafe {
        CryptProtectData(&input, null(), &entropy, null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
    };
    if ok == 0 || output.pbData.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: on success `output` is a buffer of `cbData` bytes that belongs
    // to us, freed once, after the copy.
    unsafe {
        let encrypted = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(encrypted)
    }
}

/// This program, and everything started from it since.
struct Job(HANDLE);

impl Job {
    fn around_this_program() -> io::Result<Self> {
        // SAFETY: a job needs neither a name nor security attributes.
        let job = unsafe { CreateJobObjectW(null(), null()) };
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = Self(job);
        // SAFETY: the job is open, and the pseudo handle of this process is
        // always valid.
        match unsafe { AssignProcessToJobObject(job.0, GetCurrentProcess()) } {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(job),
        }
    }

    fn wait_for_the_rest(&self) {
        while self.programs().is_some_and(|count| count > 1) {
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn programs(&self) -> Option<u32> {
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        let size = u32::try_from(size_of_val(&info)).ok()?;
        // SAFETY: the job is open and `info` has room for `size` bytes.
        let ok = unsafe {
            QueryInformationJobObject(
                self.0,
                JobObjectBasicAccountingInformation,
                (&raw mut info).cast(),
                size,
                null_mut(),
            )
        };
        (ok != 0).then_some(info.ActiveProcesses)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: opened in `around_this_program`, closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// An open key under `HKEY_CURRENT_USER`.
struct Key(HKEY);

impl Key {
    fn create(path: &str) -> io::Result<Self> {
        let path = wide(path);
        let mut key: HKEY = null_mut();
        // SAFETY: `path` is NUL-terminated and outlives the call, `key` is
        // ours to fill, and the other pointers may be null.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                null(),
                &mut key,
                null_mut(),
            )
        };
        check(status).map(|()| Self(key))
    }

    fn set(&self, name: &str, kind: u32, value: &[u8]) -> io::Result<()> {
        let name = wide(name);
        // SAFETY: the key is open, `name` is NUL-terminated and `value` is a
        // live slice of the length given.
        check(unsafe { RegSetValueExW(self.0, name.as_ptr(), 0, kind, value.as_ptr(), length(value)?) })
    }

    fn delete(&self, name: &str) {
        let name = wide(name);
        // SAFETY: the key is open and `name` is NUL-terminated.
        unsafe { RegDeleteValueW(self.0, name.as_ptr()) };
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: opened in `create`, closed once.
        unsafe { RegCloseKey(self.0) };
    }
}

fn check(status: u32) -> io::Result<()> {
    match status {
        ERROR_SUCCESS => Ok(()),
        code => Err(io::Error::from_raw_os_error(code.cast_signed())),
    }
}
