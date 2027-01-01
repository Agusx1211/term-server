//! Declarative, session-local artifact panels. Responses are immutable sidecars
//! addressed by the exact source revision the user reviewed.

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use uuid::Uuid;

use crate::{artifacts, files};

#[cfg(unix)]
pub mod cli;

const MAX_DEFINITION: u64 = 256 * 1024;
pub const MAX_RESPONSE: usize = 512 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum PanelError {
    #[error("Panel not found")]
    Missing,
    #[error("Invalid panel: {0}")]
    Invalid(String),
    #[error("This panel has changed. Review the latest version before sending.")]
    Changed,
    #[error("This version already has a response.")]
    Submitted,
    #[error("Unable to save the panel response")]
    Write(#[from] io::Error),
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Panel {
    version: u8,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    metrics: Vec<Metric>,
    #[serde(default)]
    items: Vec<Item>,
    #[serde(default)]
    choices: Vec<String>,
    #[serde(default)]
    fields: Vec<Field>,
    #[serde(default)]
    actions: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Metric {
    label: String,
    value: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    series: Vec<f64>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    id: String,
    label: String,
    #[serde(default)]
    description: String,
    image: Option<String>,
    before: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum FieldType {
    Text,
    Choice,
    Multiple,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Field {
    id: String,
    label: String,
    #[serde(rename = "type")]
    kind: FieldType,
    #[serde(default)]
    options: Vec<String>,
    #[serde(default)]
    required: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelReply {
    revision: String,
    action: String,
    #[serde(default)]
    answers: BTreeMap<String, Answer>,
    #[serde(default)]
    reviews: BTreeMap<String, Review>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
enum Answer {
    Text(String),
    Multiple(Vec<String>),
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    choice: String,
    #[serde(default)]
    note: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Response {
    submitted_at: u64,
    #[serde(flatten)]
    reply: PanelReply,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelDocument {
    panel: Panel,
    revision: String,
    response: Option<Response>,
    response_path: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Live,
    Pending,
    Submitted,
}

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    title: String,
    revision: String,
    status: Status,
    items: usize,
}

fn require(condition: bool, error: &str) -> Result<(), PanelError> {
    if condition {
        Ok(())
    } else {
        Err(PanelError::Invalid(error.to_owned()))
    }
}

fn label(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}

fn valid_options(values: &[String], limit: usize) -> bool {
    values.len() <= limit
        && values.iter().all(|v| label(v, 120))
        && values.iter().collect::<HashSet<_>>().len() == values.len()
}

fn valid_id(id: &str) -> bool {
    (1..=80).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        && !matches!(
            id,
            "__proto__"
                | "constructor"
                | "prototype"
                | "toString"
                | "valueOf"
                | "toLocaleString"
                | "hasOwnProperty"
                | "isPrototypeOf"
                | "propertyIsEnumerable"
                | "__defineGetter__"
                | "__defineSetter__"
                | "__lookupGetter__"
                | "__lookupSetter__"
        )
}

impl Panel {
    fn parse(bytes: &[u8]) -> Result<Self, PanelError> {
        let mut panel: Self = serde_json::from_slice(bytes)
            .map_err(|error| PanelError::Invalid(error.to_string().chars().take(240).collect()))?;
        require(panel.version == 1, "expected version 1")?;
        require(
            label(&panel.title, 180) && panel.description.len() <= 8192,
            "check the title and description",
        )?;
        require(
            panel.metrics.len() <= 32 && panel.fields.len() <= 32 && panel.items.len() <= 200,
            "at most 32 metrics, 32 fields and 200 review items",
        )?;
        require(
            !panel.metrics.is_empty()
                || !panel.items.is_empty()
                || !panel.fields.is_empty()
                || !panel.actions.is_empty(),
            "add at least one metric, item, field or action",
        )?;
        for metric in &panel.metrics {
            require(
                label(&metric.label, 120)
                    && label(&metric.value, 120)
                    && metric.detail.len() <= 512
                    && metric.series.len() <= 256
                    && metric
                        .series
                        .iter()
                        .all(|n| n.is_finite() && n.abs() < 1e100),
                "check the metric values and series",
            )?;
        }
        let mut ids = HashSet::new();
        for item in &panel.items {
            require(
                valid_id(&item.id)
                    && ids.insert(&item.id)
                    && label(&item.label, 200)
                    && item.description.len() <= 8192,
                "review items need unique ids and labels",
            )?;
            require(
                item.before.is_none() || item.image.is_some(),
                "a comparison needs both before and image",
            )?;
            for image in [&item.image, &item.before].into_iter().flatten() {
                require(
                    label(image, 4096) && Path::new(image).is_absolute(),
                    "use absolute paths for images",
                )?;
            }
        }
        if !panel.items.is_empty() && panel.choices.is_empty() {
            panel.choices = vec!["Approve".to_owned(), "Revise".to_owned()];
        }
        require(
            valid_options(&panel.choices, 8),
            "use up to 8 distinct review choices",
        )?;
        for field in &panel.fields {
            require(
                valid_id(&field.id) && ids.insert(&field.id) && label(&field.label, 240),
                "fields need unique ids and labels",
            )?;
            require(
                valid_options(&field.options, 50)
                    && field.options.is_empty() == matches!(field.kind, FieldType::Text),
                "choice and multiple fields need 1 to 50 distinct options",
            )?;
        }
        if panel.actions.is_empty() {
            if !panel.items.is_empty() {
                panel.actions.push("Send review".to_owned());
            } else if !panel.fields.is_empty() {
                panel.actions.push("Send answers".to_owned());
            }
        }
        require(
            valid_options(&panel.actions, 6),
            "use up to 6 distinct actions",
        )?;
        Ok(panel)
    }

    fn validate(&self, reply: &PanelReply) -> Result<(), PanelError> {
        require(
            self.actions.contains(&reply.action),
            "select an available action",
        )?;
        require(
            reply.reviews.len() == self.items.len()
                && self.items.iter().all(|item| {
                    reply
                        .reviews
                        .get(&item.id)
                        .is_some_and(|r| self.choices.contains(&r.choice) && r.note.len() <= 4096)
                }),
            "choose a decision for each item and keep notes under 4096 bytes",
        )?;
        require(
            reply
                .answers
                .keys()
                .all(|id| self.fields.iter().any(|field| field.id == *id)),
            "unknown field",
        )?;
        for field in &self.fields {
            let valid = match (&field.kind, reply.answers.get(&field.id)) {
                (_, None) => !field.required,
                (FieldType::Text, Some(Answer::Text(text))) => {
                    text.len() <= 16_384 && (!field.required || !text.trim().is_empty())
                }
                (FieldType::Choice, Some(Answer::Text(choice))) => field.options.contains(choice),
                (FieldType::Multiple, Some(Answer::Multiple(choices))) => {
                    (!field.required || !choices.is_empty())
                        && valid_options(choices, field.options.len())
                        && choices.iter().all(|choice| field.options.contains(choice))
                }
                _ => false,
            };
            require(valid, &format!("check the answer for {}", field.label))?;
        }
        Ok(())
    }
}

fn response_path(source: &Path, revision: &str) -> PathBuf {
    source.with_file_name(format!(".response-{revision}.json"))
}

fn read_definition(source: &Path) -> Result<(Panel, String), PanelError> {
    if !fs::symlink_metadata(source).is_ok_and(|meta| meta.is_file()) {
        return Err(PanelError::Missing);
    }
    let bytes = files::read_limited(source, MAX_DEFINITION)
        .map_err(|e| PanelError::Invalid(e.to_string()))?;
    Ok((Panel::parse(&bytes)?, files::version(&bytes)))
}

fn definition_summary(source: &Path) -> Result<Summary, PanelError> {
    let (panel, revision) = read_definition(source)?;
    Ok(Summary {
        title: panel.title,
        revision,
        status: if panel.actions.is_empty() {
            Status::Live
        } else {
            Status::Pending
        },
        items: panel.items.len(),
    })
}

// Inventory is polled by every browser. Cache only the small projection of
// unchanged definitions, never answers or images. Opening and submitting
// always re-read and validate the actual bytes, independent of this cache.
#[cfg(unix)]
fn cached_summary(source: &Path) -> Result<Summary, PanelError> {
    use parking_lot::Mutex;
    use std::{collections::VecDeque, os::unix::fs::MetadataExt};

    struct Entry {
        path: PathBuf,
        stamp: (u64, u64, i64, i64, u64),
        summary: Summary,
    }
    static CACHE: Mutex<VecDeque<Entry>> = Mutex::new(VecDeque::new());
    let meta = fs::symlink_metadata(source).map_err(|_| PanelError::Missing)?;
    if !meta.is_file() {
        return Err(PanelError::Missing);
    }
    let stamp = (
        meta.dev(),
        meta.ino(),
        meta.ctime(),
        meta.ctime_nsec(),
        meta.len(),
    );
    if let Some(entry) = CACHE
        .lock()
        .iter()
        .find(|e| e.path == source && e.stamp == stamp)
    {
        return Ok(entry.summary.clone());
    }
    let summary = definition_summary(source)?;
    let mut cache = CACHE.lock();
    cache.retain(|entry| entry.path != source);
    if cache.len() >= artifacts::MAX_ARTIFACTS {
        cache.pop_front();
    }
    cache.push_back(Entry {
        path: source.to_owned(),
        stamp,
        summary: summary.clone(),
    });
    Ok(summary)
}

pub fn summary(source: &Path) -> Result<Summary, PanelError> {
    #[cfg(unix)]
    let mut summary = cached_summary(source)?;
    #[cfg(not(unix))]
    let mut summary = definition_summary(source)?;
    if summary.status == Status::Pending
        && fs::symlink_metadata(response_path(source, &summary.revision)).is_ok_and(|m| m.is_file())
    {
        summary.status = Status::Submitted;
    }
    Ok(summary)
}

pub fn load(
    session: Uuid,
    artifact: Uuid,
    reply: Option<PanelReply>,
) -> Result<PanelDocument, PanelError> {
    let source = artifacts::panel_path(&artifacts::root_directory(), session, artifact)
        .ok_or(PanelError::Missing)?;
    open(&source, reply)
}

fn open(source: &Path, reply: Option<PanelReply>) -> Result<PanelDocument, PanelError> {
    let (panel, revision) = read_definition(source)?;
    let response_path = response_path(source, &revision);
    let response = if let Some(reply) = reply {
        if reply.revision != revision {
            return Err(PanelError::Changed);
        }
        panel.validate(&reply)?;
        let response = Response {
            submitted_at: crate::terminal::current_millis(),
            reply,
        };
        let bytes = serde_json::to_vec_pretty(&response).map_err(io::Error::other)?;
        require(bytes.len() <= MAX_RESPONSE, "response is too large")?;
        let mut staging = NamedTempFile::new_in(source.parent().ok_or(PanelError::Missing)?)?;
        staging.write_all(&bytes)?;
        staging.as_file().sync_all()?;
        // Never follow a supplied output path or replace a competing response.
        staging.persist_noclobber(&response_path).map_err(|e| {
            if e.error.kind() == io::ErrorKind::AlreadyExists {
                PanelError::Submitted
            } else {
                PanelError::Write(e.error)
            }
        })?;
        Some(response)
    } else {
        match fs::symlink_metadata(&response_path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Ok(meta) if meta.is_file() => {
                let bytes = files::read_limited(&response_path, MAX_RESPONSE as u64)
                    .map_err(|e| PanelError::Invalid(e.to_string()))?;
                let saved: Response = serde_json::from_slice(&bytes)
                    .map_err(|_| PanelError::Invalid("unreadable saved response".to_owned()))?;
                require(
                    saved.reply.revision == revision,
                    "incorrect response revision",
                )?;
                panel.validate(&saved.reply)?;
                Some(saved)
            }
            _ => return Err(PanelError::Invalid("invalid response file".to_owned())),
        }
    };
    Ok(PanelDocument {
        panel,
        revision,
        response,
        response_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SOURCE: &str = r#"{
        "version":1,"title":"Review exports",
        "metrics":[{"label":"Size","value":"16 KB","series":[4,8,16]}],
        "items":[{"id":"logo","label":"Primary","image":"/tmp/icon.png"}],
        "fields":[{"id":"format","type":"choice","label":"Format","options":["SVG","PNG"],"required":true},
                  {"id":"sizes","type":"multiple","label":"Sizes","options":["1x","2x"]}]
    }"#;

    fn reply(revision: &str) -> PanelReply {
        serde_json::from_value(json!({
            "revision":revision, "action":"Send review",
            "reviews":{"logo":{"choice":"Revise","note":"Use less shadow"}},
            "answers":{"format":"PNG","sizes":["1x","2x"]}
        }))
        .unwrap()
    }

    #[test]
    fn responses_are_scoped_to_the_artifact_and_definition() {
        let root = tempfile::tempdir().unwrap();
        let session = Uuid::new_v4();
        let id = Uuid::new_v4();
        let directory = root.path().join(session.to_string()).join(id.to_string());
        fs::create_dir_all(&directory).unwrap();
        let file = directory.join("demo.panel.json");
        fs::write(&file, SOURCE).unwrap();
        assert_eq!(
            artifacts::panel_path(root.path(), session, id).as_ref(),
            Some(&file)
        );
        assert!(artifacts::panel_path(root.path(), Uuid::new_v4(), id).is_none());
        let initial = summary(&file).unwrap();
        assert_eq!(initial.status, Status::Pending);
        let doc = open(&file, Some(reply(&initial.revision))).unwrap();
        assert_eq!(summary(&file).unwrap().status, Status::Submitted);
        let saved = open(&file, None).unwrap().response.unwrap();
        assert_eq!(saved.reply.reviews["logo"].note, "Use less shadow");
        assert!(matches!(
            open(&file, Some(reply(&initial.revision))),
            Err(PanelError::Submitted)
        ));
        fs::write(&file, SOURCE.replace("Primary", "Revised")).unwrap();
        assert!(matches!(
            open(&file, Some(reply(&initial.revision))),
            Err(PanelError::Changed)
        ));
        assert!(open(&file, None).unwrap().response.is_none());
        assert_eq!(summary(&file).unwrap().status, Status::Pending);
        assert!(doc.response_path.is_file());
    }

    #[test]
    fn concurrent_answers_have_exactly_one_winner() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("test.panel.json");
        fs::write(&file, SOURCE).unwrap();
        let revision = summary(&file).unwrap().revision;
        let start = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            let attempts = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        open(&file, Some(reply(&revision)))
                    })
                })
                .collect::<Vec<_>>();
            let mut winners = 0;
            for attempt in attempts {
                match attempt.join().unwrap() {
                    Ok(_) => winners += 1,
                    Err(PanelError::Submitted) => {}
                    Err(other) => panic!("unexpected failure: {other}"),
                }
            }
            assert_eq!(winners, 1);
        });
        assert_eq!(summary(&file).unwrap().status, Status::Submitted);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
    }

    #[test]
    fn validates_choices_required_fields_and_read_only_panels() {
        let panel = Panel::parse(SOURCE.as_bytes()).unwrap();
        let mut bad = reply("v1");
        bad.reviews.clear();
        assert!(panel.validate(&bad).is_err());
        let mut bad = reply("v1");
        bad.reviews.get_mut("logo").unwrap().choice = "Delete".to_owned();
        assert!(panel.validate(&bad).is_err());
        let mut bad = reply("v1");
        bad.answers.remove("format");
        assert!(panel.validate(&bad).is_err());
        let mut bad = reply("v1");
        bad.answers
            .insert("sizes".to_owned(), Answer::Multiple(vec!["3x".to_owned()]));
        assert!(panel.validate(&bad).is_err());
        let live = br#"{"version":1,"title":"Speed","metrics":[{"label":"FPS","value":"59"}]}"#;
        assert!(Panel::parse(live).unwrap().actions.is_empty());
        for malformed in [
            SOURCE.replace("/tmp/icon.png", "https://example.com/image.png"),
            SOURCE.replace("\"logo\"", "\"__proto__\""),
            SOURCE.replace("\"logo\"", "\"sizes\""),
            SOURCE.replace("\"version\":1", "\"version\":2"),
            SOURCE.replace("\"version\":1", "\"version\":1,\"script\":\"hello\""),
        ] {
            assert!(Panel::parse(malformed.as_bytes()).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn no_follow_for_inputs_or_responses() {
        let root = tempfile::tempdir().unwrap();
        let session = Uuid::new_v4();
        let id = Uuid::new_v4();
        let directory = root.path().join(session.to_string()).join(id.to_string());
        fs::create_dir_all(&directory).unwrap();
        let target = root.path().join("elsewhere");
        fs::write(&target, SOURCE).unwrap();
        let path = directory.join("test.panel.json");
        std::os::unix::fs::symlink(&target, &path).unwrap();
        assert!(artifacts::panel_path(root.path(), session, id).is_none());
        assert!(open(&path, None).is_err());
        fs::remove_file(&path).unwrap();
        fs::write(&path, SOURCE).unwrap();
        let doc = open(&path, None).unwrap();
        std::os::unix::fs::symlink(&target, doc.response_path).unwrap();
        assert!(open(&path, None).is_err());
        assert!(open(&path, Some(reply(&doc.revision))).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), SOURCE);
    }
}
