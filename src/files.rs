use std::{
    env, fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use ignore::WalkBuilder;
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use thiserror::Error;

pub const MAX_EDIT_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_REQUEST_BYTES: usize = 6 * 1024 * 1024;
/// Ceiling for a single multipart file-upload request body. Generous so large
/// files can be dropped without a round-trip through copyparty.
pub const MAX_UPLOAD_BYTES: usize = 8 * 1024 * 1024 * 1024;
const MAX_DIRECTORY_ENTRIES: usize = 1_000;
const DEFAULT_SEARCH_RESULTS: usize = 100;
const MAX_SEARCH_RESULTS: usize = 250;
/// Hard ceiling on how many filesystem entries a single search visits. A query
/// with few matches would otherwise walk every entry under the root, which on a
/// large `$HOME` is millions of gitignore-parsing stats per keystroke.
const SEARCH_ENTRY_BUDGET: usize = 200_000;
/// Wall-clock ceiling for a single search walk.
const SEARCH_TIME_BUDGET: Duration = Duration::from_secs(2);
/// How many times an upload retries a fresh ` (N)` name when the one it
/// reserved was taken by something else while the bytes were streaming in.
const MAX_UPLOAD_NAME_ATTEMPTS: usize = 32;

#[derive(Debug, Error)]
pub enum FileError {
    #[error("invalid Markdown comment or unsupported document")]
    InvalidComment,
    #[error("file path is empty")]
    EmptyPath,
    #[error("remote file URIs are not supported")]
    RemoteFileUri,
    #[error("file path is not valid UTF-8")]
    InvalidEncoding,
    #[error("file or directory was not found")]
    NotFound,
    #[error("path is not a regular file")]
    NotAFile,
    #[error("path is not a directory")]
    NotADirectory,
    #[error("file name is unsafe")]
    UnsafeFileName,
    #[error("file exceeds the supported size limit")]
    TooLarge,
    #[error("file is binary or is not valid UTF-8")]
    NotText,
    #[error("file does not support an inline preview")]
    NotPreviewable,
    #[error("file changed on disk; reload it before saving")]
    Conflict,
    #[error("filesystem operation failed")]
    Io(#[source] std::io::Error),
}

impl From<std::io::Error> for FileError {
    fn from(error: std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::NotFound => Self::NotFound,
            _ => Self::Io(error),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub path: String,
    pub name: String,
    pub kind: &'static str,
    pub size: u64,
    pub modified_at: u64,
    pub mime: String,
    pub image: bool,
    pub pdf: bool,
    pub audio: bool,
    pub video: bool,
    pub editable: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryListing {
    pub path: String,
    pub parent: Option<String>,
    pub entries: Vec<FileEntry>,
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSearchResults {
    pub root: String,
    pub entries: Vec<FileEntry>,
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDocument {
    pub path: String,
    pub name: String,
    pub mime: String,
    pub modified_at: u64,
    pub version: String,
    pub content: String,
}

pub struct FileAsset {
    pub path: PathBuf,
    pub name: String,
    pub mime: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadedFile {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

fn home_directory() -> Result<PathBuf, FileError> {
    env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or(FileError::NotFound)
}

fn decode_input_path(raw: &str) -> Result<PathBuf, FileError> {
    let raw = raw.trim().trim_matches(['\'', '"']);
    if raw.is_empty() {
        return Err(FileError::EmptyPath);
    }
    let decoded = if let Some(uri) = raw.strip_prefix("file://") {
        let path = if let Some(path) = uri.strip_prefix("localhost/") {
            format!("/{path}")
        } else if uri.starts_with('/') {
            uri.to_owned()
        } else {
            return Err(FileError::RemoteFileUri);
        };
        percent_decode_str(&path)
            .decode_utf8()
            .map_err(|_| FileError::InvalidEncoding)?
            .into_owned()
    } else {
        raw.to_owned()
    };
    if decoded == "~" {
        return home_directory();
    }
    if let Some(relative) = decoded.strip_prefix("~/") {
        return Ok(home_directory()?.join(relative));
    }
    Ok(PathBuf::from(decoded))
}

pub fn resolve_existing(raw: &str, cwd: Option<&str>) -> Result<PathBuf, FileError> {
    let path = decode_input_path(raw)?;
    let path = if path.is_absolute() {
        path
    } else {
        let base = cwd
            .map(decode_input_path)
            .transpose()?
            .unwrap_or(home_directory()?);
        base.join(path)
    };
    Ok(path.canonicalize()?)
}

fn modified_at(metadata: &fs::Metadata) -> u64 {
    metadata
        .modified()
        .unwrap_or(SystemTime::UNIX_EPOCH)
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(u64::MAX)
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_else(|| path.to_str().unwrap_or("/"))
        .to_owned()
}

fn mime_for(path: &Path) -> String {
    let mime = mime_guess::from_path(path)
        .first_or_octet_stream()
        .essence_str()
        .to_owned();
    match mime.as_str() {
        // The registered type for AAC in an MP4 container. Browsers sniff the
        // guessed `audio/m4a`, but Safari refuses to play it when served.
        "audio/m4a" | "audio/x-m4a" => "audio/mp4".to_owned(),
        _ => mime,
    }
}

fn supported_image(mime: &str) -> bool {
    matches!(
        mime,
        "image/png"
            | "image/jpeg"
            | "image/gif"
            | "image/webp"
            | "image/bmp"
            | "image/avif"
            | "image/svg+xml"
            | "image/x-icon"
            | "image/vnd.microsoft.icon"
    )
}

/// Audio containers and codecs a browser's `<audio>` element plays natively.
/// Matched on the mime type, not on the `audio/` prefix, so formats the
/// browser cannot decode stay ordinary downloads instead of dead players.
fn supported_audio(mime: &str) -> bool {
    matches!(
        mime,
        "audio/mpeg"
            | "audio/mp3"
            | "audio/mp4"
            | "audio/m4a"
            | "audio/x-m4a"
            | "audio/aac"
            | "audio/aacp"
            | "audio/wav"
            | "audio/wave"
            | "audio/x-wav"
            | "audio/vnd.wave"
            | "audio/ogg"
            | "audio/opus"
            | "audio/flac"
            | "audio/x-flac"
            | "audio/webm"
    )
}

/// Video containers a browser's `<video>` element plays natively. Not the whole
/// `video/` prefix: `.ts` guesses as MPEG transport stream, which would turn
/// every TypeScript file into a video.
fn supported_video(mime: &str) -> bool {
    matches!(
        mime,
        "video/mp4"
            | "video/x-m4v"
            | "video/webm"
            | "video/ogg"
            | "video/quicktime"
            | "video/x-matroska"
    )
}

fn entry(path: &Path) -> Result<FileEntry, FileError> {
    let metadata = fs::metadata(path)?;
    let is_directory = metadata.is_dir();
    let mime = if is_directory {
        "inode/directory".to_owned()
    } else {
        mime_for(path)
    };
    let image = !is_directory && supported_image(&mime);
    let pdf = !is_directory && mime == "application/pdf";
    let audio = !is_directory && supported_audio(&mime);
    let video = !is_directory && supported_video(&mime);
    Ok(FileEntry {
        path: path.to_string_lossy().into_owned(),
        name: display_name(path),
        kind: if is_directory { "directory" } else { "file" },
        size: metadata.len(),
        modified_at: modified_at(&metadata),
        mime,
        image,
        pdf,
        audio,
        video,
        editable: metadata.is_file()
            && !image
            && !pdf
            && !audio
            && !video
            && metadata.len() <= MAX_EDIT_BYTES,
    })
}

pub fn metadata(raw: &str, cwd: Option<&str>) -> Result<FileEntry, FileError> {
    entry(&resolve_existing(raw, cwd)?)
}

pub fn list_directory(raw: &str, cwd: Option<&str>) -> Result<DirectoryListing, FileError> {
    let directory = resolve_existing(raw, cwd)?;
    if !directory.is_dir() {
        return Err(FileError::NotADirectory);
    }
    let mut entries = fs::read_dir(&directory)?
        .filter_map(Result::ok)
        .filter_map(|item| entry(&item.path()).ok())
        .collect::<Vec<_>>();
    entries.sort_by(|left, right| {
        left.kind
            .cmp(right.kind)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    let truncated = entries.len() > MAX_DIRECTORY_ENTRIES;
    entries.truncate(MAX_DIRECTORY_ENTRIES);
    Ok(DirectoryListing {
        path: directory.to_string_lossy().into_owned(),
        parent: directory
            .parent()
            .map(|path| path.to_string_lossy().into_owned()),
        entries,
        truncated,
    })
}

fn skipped_directory(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| matches!(name, ".git" | "node_modules" | "target" | ".cache"))
}

/// Cooperative cancellation for [`search_cancellable`]. `search` runs inside a
/// blocking task, which keeps running after the HTTP request future is dropped,
/// so the handler flips this flag on drop to stop an abandoned walk instead of
/// letting several of them pile up behind a debounced search box.
#[derive(Clone, Default)]
pub struct SearchCancel(Arc<AtomicBool>);

impl SearchCancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Work budget for a single search walk.
#[derive(Clone, Copy)]
struct SearchBudget {
    max_entries: usize,
    time_budget: Duration,
}

impl Default for SearchBudget {
    fn default() -> Self {
        Self {
            max_entries: SEARCH_ENTRY_BUDGET,
            time_budget: SEARCH_TIME_BUDGET,
        }
    }
}

pub fn search(
    raw_root: &str,
    cwd: Option<&str>,
    query: &str,
    requested_limit: Option<usize>,
) -> Result<FileSearchResults, FileError> {
    search_cancellable(raw_root, cwd, query, requested_limit, &SearchCancel::new())
}

pub fn search_cancellable(
    raw_root: &str,
    cwd: Option<&str>,
    query: &str,
    requested_limit: Option<usize>,
    cancel: &SearchCancel,
) -> Result<FileSearchResults, FileError> {
    search_within(
        raw_root,
        cwd,
        query,
        requested_limit,
        SearchBudget::default(),
        cancel,
    )
}

fn search_within(
    raw_root: &str,
    cwd: Option<&str>,
    query: &str,
    requested_limit: Option<usize>,
    budget: SearchBudget,
    cancel: &SearchCancel,
) -> Result<FileSearchResults, FileError> {
    let root = resolve_existing(raw_root, cwd)?;
    if !root.is_dir() {
        return Err(FileError::NotADirectory);
    }
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Err(FileError::EmptyPath);
    }
    let limit = requested_limit
        .unwrap_or(DEFAULT_SEARCH_RESULTS)
        .clamp(1, MAX_SEARCH_RESULTS);
    let mut matches = Vec::new();
    let mut truncated = false;
    let started = Instant::now();
    let mut visited = 0usize;
    let pruner = cancel.clone();
    let walker = WalkBuilder::new(&root)
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .filter_entry(move |candidate| {
            if pruner.cancelled() {
                return false;
            }
            candidate.depth() == 0 || !skipped_directory(candidate.path())
        })
        .build();
    for candidate in walker.filter_map(Result::ok).skip(1) {
        if cancel.cancelled() {
            truncated = true;
            break;
        }
        visited += 1;
        if visited > budget.max_entries || started.elapsed() >= budget.time_budget {
            truncated = true;
            break;
        }
        let name = candidate.file_name().to_string_lossy();
        if !name.to_lowercase().contains(&needle) {
            continue;
        }
        if matches.len() == limit {
            truncated = true;
            break;
        }
        if let Ok(item) = entry(candidate.path()) {
            matches.push(item);
        }
    }
    matches.sort_by(|left, right| {
        let left_prefix = !left.name.to_lowercase().starts_with(&needle);
        let right_prefix = !right.name.to_lowercase().starts_with(&needle);
        left_prefix
            .cmp(&right_prefix)
            .then_with(|| left.path.len().cmp(&right.path.len()))
            .then_with(|| left.path.cmp(&right.path))
    });
    Ok(FileSearchResults {
        root: root.to_string_lossy().into_owned(),
        entries: matches,
        truncated,
    })
}

pub(crate) fn version(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>, FileError> {
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() {
        return Err(FileError::NotAFile);
    }
    if metadata.len() > limit {
        return Err(FileError::TooLarge);
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(FileError::TooLarge);
    }
    Ok(bytes)
}

pub fn read_document(raw: &str, cwd: Option<&str>) -> Result<FileDocument, FileError> {
    let path = resolve_existing(raw, cwd)?;
    let metadata = fs::metadata(&path)?;
    let bytes = read_limited(&path, MAX_EDIT_BYTES)?;
    if bytes.contains(&0) {
        return Err(FileError::NotText);
    }
    let content = String::from_utf8(bytes.clone()).map_err(|_| FileError::NotText)?;
    Ok(FileDocument {
        path: path.to_string_lossy().into_owned(),
        name: display_name(&path),
        mime: mime_for(&path),
        modified_at: modified_at(&metadata),
        version: version(&bytes),
        content,
    })
}

#[derive(Serialize, Deserialize)]
pub struct MarkdownComment {
    pub id: uuid::Uuid,
    pub offset: u32,
    pub version: String,
    pub quote: String,
    pub body: String,
}

#[derive(Serialize, Deserialize)]
struct ReviewFile {
    document: String,
    comments: Vec<MarkdownComment>,
}

#[derive(Serialize)]
pub struct MarkdownReview {
    path: PathBuf,
    #[serde(flatten)]
    file: ReviewFile,
}

pub fn markdown_review(
    directory: &Path,
    raw: &str,
    cwd: Option<&str>,
    comment: Option<MarkdownComment>,
) -> Result<MarkdownReview, FileError> {
    static WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let document = read_document(raw, cwd)?;
    let extension = Path::new(&document.name)
        .extension()
        .and_then(|ext| ext.to_str());
    if !extension
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
    {
        return Err(FileError::InvalidComment);
    }
    let path = directory.join(format!("{}.json", version(document.path.as_bytes())));
    let _guard = WRITE_LOCK
        .lock()
        .map_err(|_| std::io::Error::other("review lock unavailable"))?;
    let mut file: ReviewFile = match fs::File::open(&path) {
        Ok(file) => serde_json::from_reader(file).map_err(std::io::Error::other)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => ReviewFile {
            document: document.path,
            comments: Vec::new(),
        },
        Err(error) => return Err(error.into()),
    };
    if let Some(comment) = comment {
        if file.comments.iter().any(|item| item.id == comment.id) {
            return Ok(MarkdownReview { path, file });
        }
        if comment.version != document.version {
            return Err(FileError::Conflict);
        }
        if comment.quote.trim().is_empty()
            || comment.body.trim().is_empty()
            || comment.quote.len() > 8192
            || comment.body.len() > 8192
            || file.comments.len() >= 500
        {
            return Err(FileError::InvalidComment);
        }
        file.comments.push(comment);
        fs::create_dir_all(directory)?;
        let mut temp = NamedTempFile::new_in(directory)?;
        serde_json::to_writer_pretty(&mut temp, &file).map_err(std::io::Error::other)?;
        temp.as_file().sync_all()?;
        temp.persist(&path)
            .map_err(|err| FileError::Io(err.error))?;
    }
    Ok(MarkdownReview { path, file })
}

pub fn file_asset(raw: &str, cwd: Option<&str>) -> Result<FileAsset, FileError> {
    let path = resolve_existing(raw, cwd)?;
    if !path.is_file() {
        return Err(FileError::NotAFile);
    }
    let mime = mime_for(&path);
    Ok(FileAsset {
        name: display_name(&path),
        path,
        mime,
    })
}

pub fn preview_asset(raw: &str, cwd: Option<&str>) -> Result<FileAsset, FileError> {
    let asset = file_asset(raw, cwd)?;
    let previewable = supported_image(&asset.mime)
        || supported_audio(&asset.mime)
        || supported_video(&asset.mime)
        || asset.mime == "application/pdf";
    if !previewable {
        return Err(FileError::NotPreviewable);
    }
    Ok(asset)
}

pub fn save_document(
    raw: &str,
    cwd: Option<&str>,
    content: String,
    expected_version: &str,
) -> Result<FileDocument, FileError> {
    if content.len() as u64 > MAX_EDIT_BYTES {
        return Err(FileError::TooLarge);
    }
    let path = resolve_existing(raw, cwd)?;
    let current = read_limited(&path, MAX_EDIT_BYTES)?;
    if version(&current) != expected_version {
        return Err(FileError::Conflict);
    }
    let metadata = fs::metadata(&path)?;
    let parent = path.parent().ok_or(FileError::NotFound)?;
    let mut temporary = NamedTempFile::new_in(parent)?;
    temporary
        .as_file()
        .set_permissions(metadata.permissions())?;
    temporary.write_all(content.as_bytes())?;
    temporary.as_file().sync_all()?;
    temporary
        .persist(&path)
        .map_err(|error| FileError::Io(error.error))?;
    read_document(path.to_string_lossy().as_ref(), None)
}

/// Resolves an upload destination directory (optionally relative to `cwd`),
/// creating it (and any missing parents) on demand.
pub fn resolve_upload_directory(raw: &str, cwd: Option<&str>) -> Result<PathBuf, FileError> {
    let path = decode_input_path(raw)?;
    let path = if path.is_absolute() {
        path
    } else {
        let base = cwd
            .map(decode_input_path)
            .transpose()?
            .unwrap_or(home_directory()?);
        base.join(path)
    };
    if !path.is_dir() {
        fs::create_dir_all(&path)?;
    }
    if !path.is_dir() {
        return Err(FileError::NotADirectory);
    }
    Ok(path)
}

/// Rejects file names that would escape the upload directory (path separators,
/// `.`/`..`, empty) or that are not valid UTF-8. Defense in depth: the returned
/// name is also reduced to its basename.
fn safe_file_name(raw: &str) -> Result<String, FileError> {
    if raw.contains('/') || raw.contains('\\') || raw == "." || raw == ".." {
        return Err(FileError::UnsafeFileName);
    }
    let name = Path::new(raw)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(FileError::InvalidEncoding)?;
    if name.is_empty() || name == "." || name == ".." || name.contains('\0') {
        return Err(FileError::UnsafeFileName);
    }
    Ok(name.to_owned())
}

/// Finds a non-colliding sibling path for `target`, appending ` (N)` before the
/// extension when the name is already taken, so an upload never silently
/// overwrites an existing file.
fn file_name_of(path: &Path, fallback: &str) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(fallback)
        .to_owned()
}

fn unique_path(target: &Path) -> PathBuf {
    if !target.exists() {
        return target.to_owned();
    }
    let stem = target
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("file");
    let extension = target.extension().and_then(|ext| ext.to_str());
    let mut counter = 1;
    loop {
        let candidate = match extension {
            Some(extension) => target.with_file_name(format!("{stem} ({counter}).{extension}")),
            None => target.with_file_name(format!("{stem} ({counter})")),
        };
        if !candidate.exists() {
            return candidate;
        }
        counter += 1;
    }
}

/// An in-flight upload: bytes are streamed into a temporary file in the target
/// directory, SHA-256 hashed as they arrive, then atomically persisted. The
/// temporary file is cleaned up automatically if the upload never finishes.
pub struct PendingUpload {
    temporary: NamedTempFile,
    hasher: Sha256,
    /// The name the request asked for, resolved inside the target directory.
    /// Kept so a collision detected at persist time can pick the next free
    /// ` (N)` variant from the original name instead of stacking suffixes.
    requested: PathBuf,
    target: PathBuf,
    name: String,
    written: u64,
}

impl PendingUpload {
    pub fn start(directory: &Path, raw_name: &str) -> Result<Self, FileError> {
        let name = safe_file_name(raw_name)?;
        let requested = directory.join(&name);
        let target = unique_path(&requested);
        let stored_name = file_name_of(&target, &name);
        let temporary = NamedTempFile::new_in(directory)?;
        Ok(Self {
            temporary,
            hasher: Sha256::new(),
            requested,
            target,
            name: stored_name,
            written: 0,
        })
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<(), FileError> {
        self.temporary.write_all(bytes)?;
        self.hasher.update(bytes);
        self.written += bytes.len() as u64;
        Ok(())
    }

    /// Flushes and atomically links the temporary file into place without ever
    /// replacing an existing file. The name reserved by [`Self::start`] can be
    /// taken while the bytes stream in (a concurrent upload, or a command
    /// running in a pane), so a collision here picks the next free ` (N)` name
    /// and retries. The stored name is reported back in [`UploadedFile`].
    pub fn finish(self) -> Result<UploadedFile, FileError> {
        self.temporary.as_file().sync_all()?;
        let Self {
            mut temporary,
            hasher,
            requested,
            mut target,
            mut name,
            written,
        } = self;
        let digest = format!("{:x}", hasher.finalize());
        for _ in 0..MAX_UPLOAD_NAME_ATTEMPTS {
            match temporary.persist_noclobber(&target) {
                Ok(_) => {
                    return Ok(UploadedFile {
                        path: target.to_string_lossy().into_owned(),
                        name,
                        size: written,
                        sha256: digest,
                    });
                }
                Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                    temporary = error.file;
                    target = unique_path(&requested);
                    name = file_name_of(&target, &name);
                }
                Err(error) => return Err(FileError::Io(error.error)),
            }
        }
        Err(FileError::Io(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "upload destination kept being taken",
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_comments_are_isolated_retryable_and_revision_checked() {
        let root = tempfile::tempdir().unwrap();
        let draft = root.path().join("draft.md");
        let other = root.path().join("other.md");
        fs::write(&draft, "# draft").unwrap();
        fs::write(&other, "# draft").unwrap();
        let dir = root.path().join("reviews");
        let draft = draft.to_str().unwrap();
        let id = uuid::Uuid::new_v4();
        let comment = |id| MarkdownComment {
            id,
            version: version(b"# draft"),
            offset: 0,
            quote: "draft".into(),
            body: "Revise this".into(),
        };
        let first = markdown_review(&dir, draft, None, Some(comment(id))).unwrap();
        assert_eq!(first.file.comments.len(), 1);
        assert!(first.path.is_file());
        assert_eq!(
            markdown_review(&dir, draft, None, Some(comment(id)))
                .unwrap()
                .file
                .comments
                .len(),
            1
        );
        assert!(
            markdown_review(&dir, other.to_str().unwrap(), None, None)
                .unwrap()
                .file
                .comments
                .is_empty()
        );
        fs::write(draft, "new text").unwrap();
        assert!(matches!(
            markdown_review(&dir, draft, None, Some(comment(uuid::Uuid::new_v4()))),
            Err(FileError::Conflict)
        ));
        assert_eq!(
            markdown_review(&dir, draft, None, None)
                .unwrap()
                .file
                .comments[0]
                .quote,
            "draft"
        );
    }

    #[test]
    fn resolves_percent_encoded_local_file_uri() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("space name.txt");
        fs::write(&path, "hello").unwrap();
        let uri = format!("file://{}", path.to_string_lossy().replace(' ', "%20"));
        assert_eq!(
            resolve_existing(&uri, None).unwrap(),
            path.canonicalize().unwrap()
        );
    }

    #[test]
    fn resolves_relative_paths_from_the_supplied_working_directory() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("note.txt");
        fs::write(&path, "hello").unwrap();
        let cwd = directory.path().to_str().unwrap();
        let expected = path.canonicalize().unwrap();

        assert_eq!(resolve_existing("note.txt", Some(cwd)).unwrap(), expected);
        assert_eq!(resolve_existing("./note.txt", Some(cwd)).unwrap(), expected);
    }

    #[test]
    fn saves_atomically_and_rejects_a_stale_version() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("note.rs");
        fs::write(&path, "fn before() {}\n").unwrap();
        let first = read_document(path.to_str().unwrap(), None).unwrap();
        let saved = save_document(
            path.to_str().unwrap(),
            None,
            "fn after() {}\n".into(),
            &first.version,
        )
        .unwrap();
        assert_eq!(saved.content, "fn after() {}\n");
        assert!(matches!(
            save_document(path.to_str().unwrap(), None, "stale".into(), &first.version),
            Err(FileError::Conflict)
        ));
    }

    #[test]
    fn search_skips_dependency_and_build_directories() {
        let directory = tempfile::tempdir().unwrap();
        fs::create_dir(directory.path().join("src")).unwrap();
        fs::create_dir(directory.path().join("node_modules")).unwrap();
        fs::write(directory.path().join("src/needle.rs"), "").unwrap();
        fs::write(directory.path().join("node_modules/needle.js"), "").unwrap();
        let result = search(directory.path().to_str().unwrap(), None, "needle", None).unwrap();
        assert_eq!(result.entries.len(), 1);
        assert!(result.entries[0].path.ends_with("src/needle.rs"));
    }

    #[test]
    fn pdf_files_are_previewable_but_not_editable() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("document.pdf");
        fs::write(&path, b"%PDF-1.7\n").unwrap();

        let metadata = metadata(path.to_str().unwrap(), None).unwrap();
        assert!(metadata.pdf);
        assert!(!metadata.editable);
        assert_eq!(
            preview_asset(path.to_str().unwrap(), None).unwrap().mime,
            "application/pdf"
        );
    }

    #[test]
    fn audio_and_video_files_are_previewable_but_not_editable() {
        let directory = tempfile::tempdir().unwrap();
        for (name, mime, audio, video) in [
            ("song.mp3", "audio/mpeg", true, false),
            ("take one.wav", "audio/wav", true, false),
            ("voice.m4a", "audio/mp4", true, false),
            ("loop.ogg", "audio/ogg", true, false),
            ("track.flac", "audio/flac", true, false),
            ("clip.mp4", "video/mp4", false, true),
            ("clip.webm", "video/webm", false, true),
            ("screen recording.mov", "video/quicktime", false, true),
        ] {
            let path = directory.path().join(name);
            fs::write(&path, b"media bytes").unwrap();

            let metadata = metadata(path.to_str().unwrap(), None).unwrap();
            assert_eq!(metadata.audio, audio, "{name} audio flag");
            assert_eq!(metadata.video, video, "{name} video flag");
            assert!(
                !metadata.image && !metadata.pdf,
                "{name} is neither image nor pdf"
            );
            assert!(
                !metadata.editable,
                "{name} must not open in the text editor"
            );
            let asset = preview_asset(path.to_str().unwrap(), None).unwrap();
            assert_eq!(asset.mime, mime, "{name} mime");
        }
    }

    #[test]
    fn source_and_unplayable_media_files_stay_out_of_the_players() {
        let directory = tempfile::tempdir().unwrap();
        // `.ts` guesses as an MPEG transport stream; it is TypeScript here.
        for name in ["main.ts", "notes.txt", "movie.avi", "movie.wmv", "tune.mid"] {
            let path = directory.path().join(name);
            fs::write(&path, b"plain").unwrap();

            let metadata = metadata(path.to_str().unwrap(), None).unwrap();
            assert!(!metadata.audio && !metadata.video, "{name} is not playable");
            assert!(
                matches!(
                    preview_asset(path.to_str().unwrap(), None),
                    Err(FileError::NotPreviewable)
                ),
                "{name} has no inline preview"
            );
        }
    }

    #[test]
    fn resolves_and_creates_upload_directory() {
        let directory = tempfile::tempdir().unwrap();
        let nested = directory.path().join("a/b/c");
        let resolved = resolve_upload_directory(nested.to_str().unwrap(), None).unwrap();
        assert_eq!(resolved, nested.canonicalize().unwrap());
        assert!(nested.is_dir());
    }

    #[test]
    fn upload_writes_atomically_and_reports_a_hash() {
        let directory = tempfile::tempdir().unwrap();
        let mut pending = PendingUpload::start(directory.path(), "hello.txt").unwrap();
        pending.write(b"hello ").unwrap();
        pending.write(b"world").unwrap();
        let uploaded = pending.finish().unwrap();

        let target = directory.path().join("hello.txt");
        assert_eq!(fs::read(&target).unwrap(), b"hello world");
        assert_eq!(uploaded.size, 11);
        assert_eq!(uploaded.sha256, version(b"hello world"));
        assert_eq!(uploaded.path, target.to_string_lossy());
    }

    #[test]
    fn upload_never_overwrites_an_existing_file() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join("note.txt"), "original").unwrap();

        let mut first = PendingUpload::start(directory.path(), "note.txt").unwrap();
        first.write(b"new").unwrap();
        let first_result = first.finish().unwrap();
        assert!(first_result.path.ends_with("note (1).txt"));

        let mut second = PendingUpload::start(directory.path(), "note.txt").unwrap();
        second.write(b"newer").unwrap();
        let second_result = second.finish().unwrap();
        assert!(second_result.path.ends_with("note (2).txt"));

        assert_eq!(
            fs::read(directory.path().join("note.txt")).unwrap(),
            b"original"
        );
        assert_eq!(
            fs::read(directory.path().join("note (1).txt")).unwrap(),
            b"new"
        );
        assert_eq!(
            fs::read(directory.path().join("note (2).txt")).unwrap(),
            b"newer"
        );
    }

    #[test]
    fn upload_does_not_clobber_a_file_created_while_it_streams() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("results.csv");

        // The name is free when the upload starts, so it reserves "results.csv".
        let mut pending = PendingUpload::start(directory.path(), "results.csv").unwrap();
        pending.write(b"uploaded").unwrap();
        // Something else takes the name before the last byte arrives.
        fs::write(&target, "written by a pane").unwrap();
        let uploaded = pending.finish().unwrap();

        assert!(uploaded.path.ends_with("results (1).csv"));
        assert_eq!(uploaded.name, "results (1).csv");
        assert_eq!(fs::read(&target).unwrap(), b"written by a pane");
        assert_eq!(
            fs::read(directory.path().join("results (1).csv")).unwrap(),
            b"uploaded"
        );
    }

    #[test]
    fn upload_retries_past_several_names_taken_while_it_streams() {
        let directory = tempfile::tempdir().unwrap();
        let mut pending = PendingUpload::start(directory.path(), "notes.txt").unwrap();
        pending.write(b"uploaded").unwrap();
        for name in ["notes.txt", "notes (1).txt", "notes (2).txt"] {
            fs::write(directory.path().join(name), "taken").unwrap();
        }
        let uploaded = pending.finish().unwrap();

        assert!(uploaded.path.ends_with("notes (3).txt"));
        for name in ["notes.txt", "notes (1).txt", "notes (2).txt"] {
            assert_eq!(fs::read(directory.path().join(name)).unwrap(), b"taken");
        }
    }

    #[test]
    fn search_stops_at_the_entry_budget_and_reports_truncation() {
        let directory = tempfile::tempdir().unwrap();
        for index in 0..40 {
            fs::write(directory.path().join(format!("file-{index}.txt")), "").unwrap();
        }
        let budget = SearchBudget {
            max_entries: 10,
            time_budget: Duration::from_secs(60),
        };
        let result = search_within(
            directory.path().to_str().unwrap(),
            None,
            "no-such-name",
            None,
            budget,
            &SearchCancel::new(),
        )
        .unwrap();
        assert!(result.entries.is_empty());
        assert!(result.truncated);

        // The same walk finishes without truncation when the budget allows it.
        let complete = search(
            directory.path().to_str().unwrap(),
            None,
            "no-such-name",
            None,
        )
        .unwrap();
        assert!(!complete.truncated);
    }

    #[test]
    fn search_stops_when_the_time_budget_is_exhausted() {
        let directory = tempfile::tempdir().unwrap();
        for index in 0..8 {
            fs::write(directory.path().join(format!("needle-{index}.txt")), "").unwrap();
        }
        let budget = SearchBudget {
            max_entries: usize::MAX,
            time_budget: Duration::ZERO,
        };
        let result = search_within(
            directory.path().to_str().unwrap(),
            None,
            "needle",
            None,
            budget,
            &SearchCancel::new(),
        )
        .unwrap();
        assert!(result.entries.is_empty());
        assert!(result.truncated);
    }

    #[test]
    fn search_stops_early_once_cancelled() {
        let directory = tempfile::tempdir().unwrap();
        for index in 0..8 {
            fs::write(directory.path().join(format!("needle-{index}.txt")), "").unwrap();
        }
        let cancel = SearchCancel::new();
        cancel.cancel();
        let result = search_cancellable(
            directory.path().to_str().unwrap(),
            None,
            "needle",
            None,
            &cancel,
        )
        .unwrap();
        assert!(result.entries.is_empty());

        let uncancelled = search(directory.path().to_str().unwrap(), None, "needle", None).unwrap();
        assert_eq!(uncancelled.entries.len(), 8);
    }

    #[test]
    fn upload_rejects_unsafe_file_names() {
        let directory = tempfile::tempdir().unwrap();
        assert!(matches!(
            PendingUpload::start(directory.path(), "../escape.txt"),
            Err(FileError::UnsafeFileName)
        ));
        assert!(matches!(
            PendingUpload::start(directory.path(), "a/b/c.txt"),
            Err(FileError::UnsafeFileName)
        ));
        assert!(matches!(
            PendingUpload::start(directory.path(), ".."),
            Err(FileError::UnsafeFileName)
        ));
        // Nothing escapes the upload directory.
        assert!(!directory.path().join("escape.txt").exists());
        assert!(!directory.path().join("c.txt").exists());
    }
}
