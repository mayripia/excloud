use std::ffi::{c_char, c_int, c_void, CString};
use std::path::{Path, PathBuf};

use windows::core::{w, PCSTR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

type OpenV2 = unsafe extern "system" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int;
type PrepareV2 =
    unsafe extern "system" fn(*mut c_void, *const c_char, c_int, *mut *mut c_void, *mut *mut c_char) -> c_int;
type Step = unsafe extern "system" fn(*mut c_void) -> c_int;
type ColumnText = unsafe extern "system" fn(*mut c_void, c_int) -> *const u8;
type ColumnBytes = unsafe extern "system" fn(*mut c_void, c_int) -> c_int;
type Finalize = unsafe extern "system" fn(*mut c_void) -> c_int;
type Close = unsafe extern "system" fn(*mut c_void) -> c_int;

struct Sqlite {
    open_v2: OpenV2,
    prepare_v2: PrepareV2,
    step: Step,
    column_text: ColumnText,
    column_bytes: ColumnBytes,
    finalize: Finalize,
    close: Close,
}

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;

impl Sqlite {
    fn load() -> Option<Self> {
        unsafe {
            let lib = LoadLibraryW(w!("winsqlite3.dll")).ok()?;
            let sym = |name: &'static [u8]| -> Option<*const c_void> {
                GetProcAddress(lib, PCSTR(name.as_ptr())).map(|proc| proc as *const c_void)
            };
            Some(Self {
                open_v2: std::mem::transmute(sym(b"sqlite3_open_v2\0")?),
                prepare_v2: std::mem::transmute(sym(b"sqlite3_prepare_v2\0")?),
                step: std::mem::transmute(sym(b"sqlite3_step\0")?),
                column_text: std::mem::transmute(sym(b"sqlite3_column_text\0")?),
                column_bytes: std::mem::transmute(sym(b"sqlite3_column_bytes\0")?),
                finalize: std::mem::transmute(sym(b"sqlite3_finalize\0")?),
                close: std::mem::transmute(sym(b"sqlite3_close\0")?),
            })
        }
    }

    fn read_cookie_value(&self, path: &Path, name: &str) -> Option<String> {
        unsafe {
            let cpath = CString::new(path.to_string_lossy().as_bytes()).ok()?;
            let mut db: *mut c_void = std::ptr::null_mut();
            if (self.open_v2)(cpath.as_ptr(), &mut db, 2, std::ptr::null()) != SQLITE_OK {
                if !db.is_null() {
                    (self.close)(db);
                }
                return None;
            }
            let sql = CString::new(format!(
                "SELECT value, expiry FROM moz_cookies \
                 WHERE host LIKE '%soundcloud.com' AND name = '{name}' \
                 ORDER BY expiry DESC LIMIT 1"
            ))
            .ok();
            let mut value: Option<String> = None;
            if let Some(sql) = sql {
                let mut stmt: *mut c_void = std::ptr::null_mut();
                if (self.prepare_v2)(db, sql.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) == SQLITE_OK {
                    if (self.step)(stmt) == SQLITE_ROW {
                        let text = self.text(stmt, 0);
                        if !text.is_empty() {
                            value = Some(text);
                        }
                    }
                    (self.finalize)(stmt);
                }
            }
            (self.close)(db);
            value
        }
    }

    unsafe fn text(&self, stmt: *mut c_void, idx: c_int) -> String {
        unsafe {
            let ptr = (self.column_text)(stmt, idx);
            let len = (self.column_bytes)(stmt, idx);
            if ptr.is_null() || len <= 0 {
                return String::new();
            }
            let bytes = std::slice::from_raw_parts(ptr, len as usize);
            String::from_utf8_lossy(bytes).into_owned()
        }
    }
}

pub fn find_datadome() -> Option<String> {
    let appdata = std::env::var_os("APPDATA")?;
    let profiles = PathBuf::from(appdata)
        .join("Mozilla")
        .join("Firefox")
        .join("Profiles");
    let entries = std::fs::read_dir(&profiles).ok()?;
    let mut databases: Vec<(std::time::SystemTime, PathBuf, String)> = entries
        .flatten()
        .filter_map(|entry| {
            let db = entry.path().join("cookies.sqlite");
            let modified = std::fs::metadata(&db).and_then(|meta| meta.modified()).ok()?;
            Some((modified, db, entry.file_name().to_string_lossy().into_owned()))
        })
        .collect();
    databases.sort_by(|a, b| b.0.cmp(&a.0));

    let sqlite = Sqlite::load()?;
    let tmp_dir = std::env::temp_dir().join("scplayer-cookies");
    let _ = std::fs::create_dir_all(&tmp_dir);
    for (_, db_path, profile) in databases {
        let tmp = tmp_dir.join(format!("{}.sqlite", sanitize(&profile)));
        if !copy_with_journal(&db_path, &tmp) {
            continue;
        }
        let value = sqlite.read_cookie_value(&tmp, "datadome");
        cleanup(&tmp);
        if value.is_some() {
            return value;
        }
    }
    None
}

fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '_' })
        .collect()
}

fn copy_with_journal(source: &Path, target: &Path) -> bool {
    let Ok(bytes) = std::fs::read(source) else {
        return false;
    };
    if std::fs::write(target, bytes).is_err() {
        return false;
    }
    for suffix in ["-wal", "-shm"] {
        let from = with_suffix(source, suffix);
        if from.is_file() {
            let _ = std::fs::copy(&from, with_suffix(target, suffix));
        }
    }
    true
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(suffix);
    path.with_file_name(name)
}

fn cleanup(target: &Path) {
    let _ = std::fs::remove_file(target);
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(with_suffix(target, suffix));
    }
}
