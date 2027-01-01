//! Program-reported activity. Only the canonical PTY parser consumes OSC 7501.
//! Reports are untrusted display data, never access requests or terminal input.

use std::collections::VecDeque;

use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use serde::{Deserialize, Serialize};

const MAX_SEQUENCE: usize = 4096;
const MAX_RECORDS: usize = 64;
const MAX_MESSAGE: usize = 2048;
const MAX_TITLE: usize = 192;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProgramState {
    Idle,
    Working,
    Blocked,
    Done,
    Error,
}

impl ProgramState {
    pub fn finished(self) -> bool {
        matches!(self, Self::Done | Self::Error)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgramStatus {
    pub id: String,
    pub state: ProgramState,
    pub app: Option<String>,
    pub title: Option<String>,
    pub message: Option<String>,
    pub progress: Option<u8>,
    pub kind: Option<String>,
    pub updated_at: u64,
}

#[derive(Debug, PartialEq, Eq)]
enum Report {
    Replace(ProgramStatus),
    Clear(String),
}

fn identifier(value: &str) -> bool {
    (1..=32).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.+-".contains(&b))
}

fn valid_id(id: &str) -> bool {
    id.len() <= 128 && id.split('/').count() <= 8 && id.split('/').all(identifier)
}

fn display_text(encoded: &str, max: usize) -> Option<String> {
    if encoded.len() > max.div_ceil(3) * 4 {
        return None;
    }
    let bytes = STANDARD
        .decode(encoded)
        .or_else(|_| STANDARD_NO_PAD.decode(encoded))
        .ok()?;
    if bytes.len() > max {
        return None;
    }
    let text = String::from_utf8(bytes).ok()?;
    if text.chars().any(char::is_control) {
        return None;
    }
    Some(
        text.chars()
            .filter(|c| {
                !matches!(c,
                    '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{2028}' | '\u{2029}'
                )
            })
            .collect(),
    )
}

fn parse(body: &[u8]) -> Option<Report> {
    let mut state = None;
    let mut id = "";
    let mut app = None;
    let mut title = None;
    let mut message = None;
    let mut kind = None;
    let mut progress = None;
    for pair in std::str::from_utf8(body).ok()?.split(':') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim_ascii(), value.trim_ascii());
        if key.len() > 16 {
            return None;
        }
        if !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.,+/=-".contains(&b))
        {
            // A malformed id must never turn a targeted clear into a root clear.
            if matches!(key, "id" | "msg" | "title") {
                return None;
            }
            continue;
        }
        match key {
            "state" => state = Some(value),
            "id" if valid_id(value) => id = value,
            "id" => return None,
            "msg" => message = Some(display_text(value, MAX_MESSAGE)?),
            "title" => title = Some(display_text(value, MAX_TITLE)?),
            "app" if value.len() > 32 => return None,
            "app" => app = identifier(value).then(|| value.to_owned()),
            "kind" => {
                kind = matches!(value, "permission" | "question" | "auth").then(|| value.to_owned())
            }
            "progress" => {
                progress = value
                    .parse::<u8>()
                    .ok()
                    .filter(|n| *n <= 100 && value.bytes().all(|b| b.is_ascii_digit()));
            }
            _ => {}
        }
    }
    let state = match state? {
        "clear" => return Some(Report::Clear(id.to_owned())),
        "idle" => ProgramState::Idle,
        "working" => ProgramState::Working,
        "blocked" => ProgramState::Blocked,
        "done" => ProgramState::Done,
        "error" => ProgramState::Error,
        _ => return None,
    };
    if state != ProgramState::Blocked {
        kind = None;
    }
    if !matches!(state, ProgramState::Working | ProgramState::Blocked) {
        progress = None;
    }
    Some(Report::Replace(ProgramStatus {
        state,
        id: id.to_owned(),
        app,
        title,
        message,
        kind,
        progress,
        updated_at: 0,
    }))
}

#[derive(Default)]
pub(crate) struct ProgramStatuses {
    records: VecDeque<ProgramStatus>,
    last_update: u64,
    foreground: Foreground,
}

#[derive(Default)]
enum Foreground {
    #[default]
    Shell,
    Job {
        group: i32,
        observed_through: u64,
    },
}

impl ProgramStatuses {
    /// Returns true only for the feature query. Replies never echo child data.
    pub fn observe(&mut self, sequence: &[u8]) -> bool {
        if sequence == b"\x1bc" {
            self.records.clear();
            return false;
        }
        if sequence.len() > MAX_SEQUENCE {
            return false;
        }
        let Some(body) = sequence.strip_prefix(b"\x1b]").and_then(|bytes| {
            bytes
                .strip_suffix(b"\x07")
                .or_else(|| bytes.strip_suffix(b"\x1b\\"))
        }) else {
            return false;
        };
        if body == b"133;A" || body.starts_with(b"133;A;") {
            self.finish();
        } else if let Some(report) = body.strip_prefix(b"7501;") {
            if report == b"?" {
                return true;
            }
            if let Some(report) = parse(report) {
                self.apply(report, crate::terminal::current_millis());
            }
        }
        false
    }

    fn apply(&mut self, report: Report, now: u64) {
        match report {
            Report::Clear(id) if id.is_empty() => self.records.clear(),
            Report::Clear(id) => {
                let subtree = format!("{id}/");
                self.records
                    .retain(|r| r.id != id && !r.id.starts_with(&subtree));
            }
            Report::Replace(mut record) => {
                if let Some(index) = self.records.iter().position(|r| r.id == record.id) {
                    let old = self.records.remove(index).expect("existing record");
                    record.updated_at = old.updated_at;
                    if record == old && !old.state.finished() {
                        self.records.push_back(old);
                        return;
                    }
                }
                if self.records.len() >= MAX_RECORDS {
                    self.records.pop_front();
                }
                self.last_update = now.max(self.last_update.saturating_add(1));
                record.updated_at = self.last_update;
                self.records.push_back(record);
            }
        }
    }

    // Shell integration is optional. When an observed foreground job exits,
    // retire its in-flight records even in plain shells. Reports newer than
    // the last sample may already belong to a different job.
    pub fn sample_foreground(&mut self, current: Option<i32>) {
        if let Foreground::Job {
            group,
            observed_through,
        } = self.foreground
            && current != Some(group)
        {
            self.records
                .retain(|record| record.state.finished() || record.updated_at > observed_through);
        }
        self.foreground = match current {
            Some(group) => Foreground::Job {
                group,
                observed_through: self.last_update,
            },
            None => Foreground::Shell,
        };
    }

    pub fn finish(&mut self) {
        self.records.retain(|r| r.state.finished());
        self.foreground = Foreground::Shell;
    }

    pub fn snapshot(&self) -> Vec<ProgramStatus> {
        self.records
            .iter()
            .map(|record| {
                let mut result = record.clone();
                let mut id = record.id.as_str();
                while result.app.is_none() && !id.is_empty() {
                    id = id.rsplit_once('/').map_or("", |(parent, _)| parent);
                    result.app = self
                        .records
                        .iter()
                        .find(|r| r.id == id)
                        .and_then(|r| r.app.clone());
                }
                result
            })
            .collect()
    }
}

#[cfg(unix)]
#[derive(clap::Args, Debug, Clone)]
pub struct ReportCli {
    /// A new state for this task. Clear also removes all its subtasks.
    #[arg(value_parser = ["idle", "working", "blocked", "done", "error", "clear"])]
    state: String,
    /// Optional human-readable one-line message.
    message: Option<String>,
    /// Independent task path, for example build/test.
    #[arg(long, value_parser = parse_id)]
    id: Option<String>,
    /// Short program identifier, inherited by subtasks.
    #[arg(long, value_parser = parse_app)]
    app: Option<String>,
    /// Display name of the task.
    #[arg(long)]
    title: Option<String>,
    /// Percent complete for working or blocked tasks.
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=100))]
    progress: Option<u8>,
    /// Reason for a blocked state.
    #[arg(long, value_parser = ["question", "permission", "auth"])]
    kind: Option<String>,
}

#[cfg(unix)]
fn parse_id(id: &str) -> Result<String, String> {
    valid_id(id)
        .then(|| id.to_owned())
        .ok_or_else(|| "invalid task path".to_owned())
}

#[cfg(unix)]
fn parse_app(app: &str) -> Result<String, String> {
    identifier(app)
        .then(|| app.to_owned())
        .ok_or_else(|| "invalid program identifier".to_owned())
}

#[cfg(unix)]
impl ReportCli {
    pub fn sequence(&self) -> Result<String, &'static str> {
        use std::fmt::Write;
        if self.progress.is_some() && !matches!(self.state.as_str(), "working" | "blocked") {
            return Err("--progress requires working or blocked");
        }
        if self.kind.is_some() && self.state != "blocked" {
            return Err("--kind requires blocked");
        }
        let mut sequence = format!("\x1b]7501;state={}", self.state);
        for (key, value) in [("id", &self.id), ("app", &self.app), ("kind", &self.kind)] {
            if let Some(value) = value {
                write!(sequence, ":{key}={value}").unwrap();
            }
        }
        if let Some(progress) = self.progress {
            write!(sequence, ":progress={progress}").unwrap();
        }
        for (key, value, limit) in [
            ("title", &self.title, MAX_TITLE),
            ("msg", &self.message, MAX_MESSAGE),
        ] {
            if let Some(value) = value {
                if value.len() > limit || value.chars().any(char::is_control) {
                    return Err(
                        "use one line, up to 192 bytes for the title and 2048 for the message",
                    );
                }
                write!(sequence, ":{key}={}", STANDARD.encode(value)).unwrap();
            }
        }
        sequence.push_str("\x1b\\");
        Ok(sequence)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal_state::TerminalOutputState;
    use bytes::Bytes;

    fn emit(records: &mut ProgramStatuses, report: &str) {
        assert!(!records.observe(format!("\x1b]7501;{report}\x07").as_bytes()));
    }

    #[test]
    fn reports_replace_inherit_and_clear_complete_branches() {
        let mut records = ProgramStatuses::default();
        emit(&mut records, "state=idle:app=test-suite");
        emit(&mut records, "id=unit:state=working:progress=0");
        emit(
            &mut records,
            "id=unit/build:state=blocked:progress=100:kind=auth:msg=TG9nIGlu",
        );
        emit(&mut records, "id=unit2:state=error:title=Q0k=");
        let result = records.snapshot();
        assert_eq!(result[1].progress, Some(0));
        assert_eq!(result[2].progress, Some(100));
        assert_eq!(result[2].app.as_deref(), Some("test-suite"));
        assert_eq!(result[2].kind.as_deref(), Some("auth"));
        assert_eq!(result[2].message.as_deref(), Some("Log in"));
        assert_eq!(result[3].title.as_deref(), Some("CI"));
        emit(&mut records, "id=unit:state=done:app=new");
        let result = records.snapshot();
        assert_eq!(result[1].app.as_deref(), Some("new"));
        assert_eq!(result[3].progress, None);
        emit(&mut records, "id=unit:state=clear");
        assert_eq!(
            records
                .snapshot()
                .iter()
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>(),
            ["", "unit2"]
        );
        emit(&mut records, "state=clear");
        assert!(records.snapshot().is_empty());
    }

    #[test]
    fn invalid_reports_never_overwrite_an_existing_result() {
        let mut records = ProgramStatuses::default();
        emit(&mut records, "state=done:msg=QQ==");
        let result = records.snapshot();
        for bad in [
            "id=bad//path",
            "id=oops!",
            "id=",
            "title=Cg==",
            "msg=//8=",
            "msg=Hi",
            "state=new",
            "id=1/2/3/4/5/6/7/8/9",
            "abcdefghijklmnopq=x",
        ] {
            emit(&mut records, &format!("state=clear:{bad}"));
        }
        for (key, len) in [("msg", 2049), ("title", 193)] {
            emit(
                &mut records,
                &format!("state=error:{key}={}", STANDARD.encode(vec![b'x'; len])),
            );
        }
        emit(&mut records, &format!("state=error:x={}", "b".repeat(4096)));
        assert_eq!(records.snapshot(), result);
        emit(&mut records, "state=done:msg=QQ");
        assert_eq!(records.snapshot()[0].message, result[0].message);
        assert!(records.snapshot()[0].updated_at > result[0].updated_at);
        emit(
            &mut records,
            "state=error:unknown:future=hello:state=working:progress=101:kind=auth",
        );
        let current = &records.snapshot()[0];
        assert_eq!(current.state, ProgramState::Working);
        assert!(current.progress.is_none() && current.kind.is_none() && current.message.is_none());
        assert!(current.updated_at > result[0].updated_at);
    }

    #[test]
    fn foreground_change_retires_only_in_flight_records_from_the_previous_sample() {
        let mut records = ProgramStatuses::default();
        emit(&mut records, "state=working:id=upload");
        emit(&mut records, "state=error:id=download");
        records.sample_foreground(Some(1));
        records.sample_foreground(Some(1));
        assert_eq!(records.snapshot().len(), 2);
        emit(&mut records, "state=blocked:id=test");
        records.sample_foreground(Some(2));
        let result = records.snapshot();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].id, "download");
        assert_eq!(result[1].id, "test");
        records.sample_foreground(None);
        assert_eq!(records.snapshot(), [result[0].clone()]);
    }

    #[test]
    fn records_are_bounded_by_last_use() {
        let mut records = ProgramStatuses::default();
        for n in 0..MAX_RECORDS {
            emit(&mut records, &format!("id={n}:state=working"));
        }
        emit(&mut records, "id=0:state=working");
        emit(&mut records, "id=extra:state=done");
        let result = records.snapshot();
        assert_eq!(result.len(), MAX_RECORDS);
        assert!(!result.iter().any(|r| r.id == "1"));
        assert!(result.iter().any(|r| r.id == "0"));
    }

    #[test]
    fn fragmented_reports_query_resize_reset_prompt_and_exit() {
        let mut output = TerminalOutputState::new(1024 * 1024, 24, 80);
        for b in b"\x1b]7501;?\x1b\\\x1b]7501;state=working:progress=7\x1b\\\x1b]7501;state=error:id=x\x07" {
            output.publish(Bytes::copy_from_slice(&[*b]));
        }
        assert_eq!(
            output.drain_responses(),
            [Bytes::from_static(b"\x1b]7501;?\x1b\\")]
        );
        let result = output.program_statuses();
        assert_eq!(result.len(), 2);
        output.resize(43, 110, 0, 0);
        output.sync(None);
        assert!(output.drain_responses().is_empty());
        assert_eq!(output.program_statuses(), result);
        output.publish(Bytes::from_static(b"\x1b[!p\x1b[?1049h\x1b[?1049l"));
        assert_eq!(output.program_statuses(), result);
        output.publish(Bytes::from_static(b"\x1b]133;A;cl=line\x07"));
        assert_eq!(output.program_statuses(), [result[1].clone()]);
        output.publish(Bytes::from_static(b"\x1bc"));
        assert!(output.program_statuses().is_empty());
        output.publish(Bytes::from_static(
            b"\x1b]7501;state=blocked\x07\x1b]7501;state=done:id=z\x07",
        ));
        output.mark_exited(0);
        assert_eq!(output.program_statuses().len(), 1);
        assert_eq!(output.program_statuses()[0].state, ProgramState::Done);
    }

    #[cfg(unix)]
    #[test]
    fn command_line_round_trip() {
        use crate::config::{Cli, CliCommand};
        use clap::Parser;
        let args = [
            "term-server",
            "report",
            "blocked",
            "Choose a size",
            "--kind",
            "question",
            "--id",
            "export/png",
            "--progress",
            "9",
            "--title",
            "Export",
        ];
        let Some(CliCommand::Report(cli)) = Cli::try_parse_from(args).unwrap().command else {
            panic!()
        };
        let mut records = ProgramStatuses::default();
        records.observe(cli.sequence().unwrap().as_bytes());
        let result = &records.snapshot()[0];
        assert_eq!(result.message.as_deref(), Some("Choose a size"));
        assert_eq!(result.title.as_deref(), Some("Export"));
        assert_eq!(result.progress, Some(9));
        assert!(
            Cli::try_parse_from(["term-server", "report", "done", "--id", "xx:state=idle"])
                .is_err()
        );
    }
}
