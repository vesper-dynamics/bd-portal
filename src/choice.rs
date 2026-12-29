//! Bounded chooser request/selection model. It never opens file contents or writes.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::{
    fs, io,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
};
use zbus::zvariant::OwnedValue;

pub const CAP: usize = 4096;
pub const MAX_CHOICE: usize = 64;
pub const MAX_IPC: usize = 128 * 1024;
pub type Dict = HashMap<String, OwnedValue>;
pub type WireFilter = (String, Vec<(u32, String)>);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    OpenFile,
    OpenFolder,
    SaveFile,
    SaveFiles,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spec {
    pub app: String,
    pub title: String,
    pub mode: Mode,
    pub multiple: bool,
    pub folder: Option<PathBuf>,
    pub name: String,
    pub names: Vec<String>,
    pub filters: Vec<WireFilter>,
    pub current_filter: Option<usize>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub paths: Vec<PathBuf>,
    pub filter: Option<usize>,
    pub overwrite: bool,
    stamps: Vec<Binding>,
}
type ObjectStamp = (u64, u64, u32, u64, i64, i64, i64, i64);
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Binding {
    parent: (u64, u64),
    target: Option<ObjectStamp>,
}
impl Selection {
    pub fn prepare(
        spec: &Spec,
        paths: Vec<PathBuf>,
        filter: Option<usize>,
        overwrite: bool,
    ) -> io::Result<Self> {
        let mut choice = Self {
            paths,
            filter,
            overwrite,
            stamps: vec![],
        };
        validate_selection(spec, &choice)?;
        choice.stamps = choice
            .paths
            .iter()
            .map(|p| binding(p))
            .collect::<io::Result<_>>()?;
        verify(spec, &choice)?;
        Ok(choice)
    }
}
fn binding(path: &Path) -> io::Result<Binding> {
    let parent = path.parent().unwrap_or(path);
    let p = trusted(parent)?;
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => {
            if m.is_dir() {
                Some((m.dev(), m.ino(), m.mode(), 0, 0, 0, 0, 0))
            } else {
                Some((
                    m.dev(),
                    m.ino(),
                    m.mode(),
                    m.len(),
                    m.mtime(),
                    m.mtime_nsec(),
                    m.ctime(),
                    m.ctime_nsec(),
                ))
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    Ok(Binding {
        parent: (p.dev(), p.ino()),
        target: meta,
    })
}
#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub directory: bool,
}
fn error(s: &str) -> io::Error {
    io::Error::other(s)
}
pub fn clean(s: &str, limit: usize) -> String {
    s.chars()
        .map(|c| {
            if c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
                '�'
            } else {
                c
            }
        })
        .take(limit)
        .collect()
}
fn boolean(options: &Dict, key: &str) -> io::Result<bool> {
    options
        .get(key)
        .map(|v| bool::try_from(v).map_err(|_| error("Invalid boolean option")))
        .transpose()
        .map(|v| v.unwrap_or(false))
}
fn string(options: &Dict, key: &str) -> io::Result<String> {
    options
        .get(key)
        .map(|v| {
            <&str>::try_from(v)
                .map(str::to_owned)
                .map_err(|_| error("Invalid string option"))
        })
        .transpose()
        .map(|v| v.unwrap_or_default())
}
fn array<T>(options: &Dict, key: &str) -> io::Result<Option<Vec<T>>>
where
    Vec<T>: TryFrom<OwnedValue>,
{
    options
        .get(key)
        .map(|v| {
            v.try_clone()
                .map_err(|_| error("Invalid option"))
                .and_then(|v| Vec::<T>::try_from(v).map_err(|_| error("Invalid array option")))
        })
        .transpose()
}
fn byte_path(bytes: Vec<u8>) -> io::Result<PathBuf> {
    let Some(bytes) = bytes.strip_suffix(&[0]) else {
        return Err(error("Filename bytes must be NUL-terminated"));
    };
    if bytes.is_empty() || bytes.contains(&0) || bytes.len() > 4096 {
        return Err(error("Invalid filename bytes"));
    }
    let s = std::str::from_utf8(bytes).map_err(|_| error("Non-UTF-8 suggestion unsupported"))?;
    if clean(s, 4096) != s {
        return Err(error("Unsafe filename label"));
    }
    Ok(PathBuf::from(s))
}
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name != "."
        && name != ".."
        && !name.contains('/')
        && clean(name, 255) == name
}
impl Spec {
    pub fn parse(app: &str, title: &str, method: Mode, options: &Dict) -> io::Result<Self> {
        if options.len() > 32 || app.len() > 512 || title.len() > 512 {
            return Err(error("Request exceeds limit"));
        }
        // Unknown options and nonempty choices are unsupported rather than silently
        // reporting a result which doesn't honor an app's requested constraints.
        for key in options.keys() {
            if !matches!(
                key.as_str(),
                "accept_label"
                    | "modal"
                    | "multiple"
                    | "directory"
                    | "filters"
                    | "current_filter"
                    | "choices"
                    | "current_folder"
                    | "current_name"
                    | "current_file"
                    | "files"
            ) {
                return Err(error("Unsupported file chooser option"));
            }
        }
        if let Some(v) = options.get("choices") {
            let v = Vec::<(String, String, Vec<(String, String)>, String)>::try_from(
                v.try_clone().map_err(|_| error("Invalid choices"))?,
            )
            .map_err(|_| error("Invalid choices"))?;
            if !v.is_empty() {
                return Err(error("Custom choices not implemented"));
            }
        }
        let mode = if method == Mode::OpenFile && boolean(options, "directory")? {
            Mode::OpenFolder
        } else {
            method
        };
        let multiple =
            matches!(mode, Mode::OpenFile | Mode::OpenFolder) && boolean(options, "multiple")?;
        let mut folder = array::<u8>(options, "current_folder")?
            .map(byte_path)
            .transpose()?;
        if folder.as_ref().is_some_and(|p| !p.is_absolute()) {
            return Err(error("Folder suggestion must be absolute"));
        }
        let mut name = string(options, "current_name")?;
        if let Some(file) = array::<u8>(options, "current_file")?
            .map(byte_path)
            .transpose()?
        {
            if !file.is_absolute() {
                return Err(error("Current file must be absolute"));
            }
            if folder.is_none() {
                folder = file.parent().map(Path::to_owned);
            }
            if name.is_empty() {
                name = file
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_owned();
            }
        }
        if !name.is_empty() && !valid_name(&name) {
            return Err(error("Invalid proposed filename"));
        }
        let mut names = vec![];
        if mode == Mode::SaveFiles {
            for bytes in array::<Vec<u8>>(options, "files")?.unwrap_or_default() {
                let path = byte_path(bytes)?;
                let name = path.to_str().ok_or_else(|| error("Invalid filename"))?;
                if !valid_name(name) || names.iter().any(|n| n == name) {
                    return Err(error("Invalid or duplicated filename"));
                }
                names.push(name.to_owned());
            }
            if names.is_empty() || names.len() > MAX_CHOICE {
                return Err(error("File list limit"));
            }
        }
        let filters = array::<WireFilter>(options, "filters")?.unwrap_or_default();
        if filters.len() > 32
            || filters.iter().any(|(label, rules)| {
                label.len() > 160
                    || rules.is_empty()
                    || rules.len() > 32
                    || rules.iter().any(|(kind, p)| {
                        p.len() > 256
                            || *kind > 1
                            || (*kind == 0 && glob::Pattern::new(p).is_err())
                            || (*kind == 1 && !p.contains('/'))
                    })
            })
        {
            return Err(error("Invalid or unbounded file filter"));
        }
        let current_filter = if let Some(v) = options.get("current_filter") {
            let filter: WireFilter =
                zbus::zvariant::Value::from(v.try_clone().map_err(|_| error("Invalid filter"))?)
                    .try_into()
                    .map_err(|_| error("Invalid filter"))?;
            Some(
                filters
                    .iter()
                    .position(|f| f == &filter)
                    .ok_or_else(|| error("Unknown current filter"))?,
            )
        } else {
            None
        };
        Ok(Self {
            app: clean(app, 160),
            title: clean(title, 160),
            mode,
            multiple,
            folder,
            name,
            names,
            filters,
            current_filter,
        })
    }
}
pub fn list(folder: &Path) -> io::Result<(PathBuf, Vec<Entry>, bool)> {
    if !folder.is_absolute() {
        return Err(error("Enter an absolute folder path"));
    }
    let canonical = folder.canonicalize()?;
    if canonical != folder || !canonical.is_dir() {
        return Err(error(
            "Choose a real, canonical folder; symlinks unsupported",
        ));
    }
    let mut entries = Vec::new();
    let mut capped = false;
    for (i, e) in fs::read_dir(&canonical)?.enumerate() {
        if i >= CAP {
            capped = true;
            break;
        }
        let Ok(e) = e else { continue };
        let Ok(kind) = e.file_type() else { continue };
        let path = e.path();
        let Some(name) = e.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if name.starts_with('.') || clean(&name, 255) != name {
            continue;
        }
        if kind.is_dir() || kind.is_file() {
            entries.push(Entry {
                path,
                directory: kind.is_dir(),
            });
        }
    }
    entries.sort_by(|a, b| (!a.directory, &a.path).cmp(&(!b.directory, &b.path)));
    Ok((canonical, entries, capped))
}
fn trusted(path: &Path) -> io::Result<fs::Metadata> {
    if !path.is_absolute()
        || path.as_os_str().as_bytes().len() > 4096
        || path.to_str().is_none_or(|s| clean(s, 4096) != s)
        || path.canonicalize()? != path
    {
        return Err(error("Selection must be a canonical path"));
    }
    fs::symlink_metadata(path)
}
fn new_target(path: &Path, allow_overwrite: bool) -> io::Result<()> {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| error("Missing filename"))?;
    if !valid_name(name) {
        return Err(error("Invalid filename"));
    }
    let parent = path.parent().ok_or_else(|| error("Missing folder"))?;
    if !trusted(parent)?.is_dir() {
        return Err(error("Choose a real folder"));
    }
    match fs::symlink_metadata(path) {
        Ok(m) if allow_overwrite && m.is_file() && path.canonicalize()? == path => Ok(()),
        Ok(_) => Err(error(
            "Destination exists; review an overwrite or pick a new name",
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}
fn validate_selection(spec: &Spec, choice: &Selection) -> io::Result<()> {
    if choice.paths.is_empty()
        || choice.paths.len() > MAX_CHOICE
        || (!spec.multiple && spec.mode != Mode::SaveFiles && choice.paths.len() != 1)
    {
        return Err(error("Selection count is invalid"));
    }
    if choice.filter.is_some_and(|i| i >= spec.filters.len()) {
        return Err(error("Unknown filter"));
    }
    if matches!(spec.mode, Mode::OpenFile | Mode::SaveFile) && choice.filter.is_some() {
        let mime = mime_globs();
        if choice
            .paths
            .iter()
            .any(|path| !filter_accepts(spec, choice.filter, path, &mime))
        {
            return Err(error("Selected path does not match chosen filter"));
        }
    }
    if spec.mode == Mode::SaveFiles {
        if choice.paths.len() != spec.names.len() || choice.overwrite {
            return Err(error("SaveFiles must choose new distinct files"));
        }
        let folder = choice.paths[0]
            .parent()
            .ok_or_else(|| error("Missing folder"))?;
        for (path, name) in choice.paths.iter().zip(&spec.names) {
            if *path != folder.join(name) {
                return Err(error("SaveFiles names changed"));
            }
            new_target(path, false)?;
        }
    } else {
        let mut seen = std::collections::BTreeSet::new();
        for path in &choice.paths {
            if !seen.insert(path) {
                return Err(error("Duplicate selection"));
            }
            match spec.mode {
                Mode::OpenFile => {
                    if !trusted(path)?.is_file() {
                        return Err(error("Choose a regular file"));
                    }
                }
                Mode::OpenFolder => {
                    if !trusted(path)?.is_dir() {
                        return Err(error("Choose a folder"));
                    }
                }
                Mode::SaveFile => new_target(path, choice.overwrite)?,
                Mode::SaveFiles => unreachable!(),
            }
        }
    }
    Ok(())
}
pub fn verify(spec: &Spec, choice: &Selection) -> io::Result<Vec<String>> {
    validate_selection(spec, choice)?;
    let actual = choice
        .paths
        .iter()
        .map(|p| binding(p))
        .collect::<io::Result<Vec<_>>>()?;
    if choice.stamps != actual {
        return Err(error("Selection changed since review"));
    }
    Ok(choice.paths.iter().map(|p| file_uri(p)).collect())
}
pub fn file_uri(path: &Path) -> String {
    let mut result = String::from("file://");
    for b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(b) {
            result.push(char::from(*b));
        } else {
            result.push_str(&format!("%{b:02X}"));
        }
    }
    result
}

// Filters are display and selection hints, never a claim about content. MIME
// rules use the non-content-sniffing shared MIME extension table if available.
pub fn mime_globs() -> Vec<(String, glob::Pattern)> {
    use std::io::Read;
    let Ok(file) = fs::File::open("/usr/share/mime/globs2") else {
        return vec![];
    };
    let mut text = String::new();
    if file.take(512 * 1024 + 1).read_to_string(&mut text).is_err() || text.len() > 512 * 1024 {
        return vec![];
    }
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(4, ':');
            parts.next()?.parse::<u16>().ok()?;
            let mime = parts.next()?;
            let pattern = parts.next()?;
            Some((mime.to_owned(), glob::Pattern::new(pattern).ok()?))
        })
        .take(16000)
        .collect()
}
pub fn filter_accepts(
    spec: &Spec,
    index: Option<usize>,
    path: &Path,
    mime: &[(String, glob::Pattern)],
) -> bool {
    let Some(index) = index else {
        return true;
    };
    let Some((_, rules)) = spec.filters.get(index) else {
        return false;
    };
    let Some(name) = path.file_name().and_then(|x| x.to_str()) else {
        return false;
    };
    rules.iter().any(|(kind, p)| {
        if *kind == 0 {
            glob::Pattern::new(p).is_ok_and(|g| g.matches(name))
        } else if p == "*/*" {
            true
        } else {
            mime.iter().any(|(m, g)| {
                (m == p
                    || p.strip_suffix("/*").is_some_and(|prefix| {
                        m.strip_prefix(prefix)
                            .is_some_and(|rest| rest.starts_with('/'))
                    }))
                    && g.matches(name)
            })
        }
    })
}
