//! Terminal-side panel publisher. The only communication channel is the
//! terminal's existing artifact directory. No browser token or listener.

use std::{
    env, fs,
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use uuid::Uuid;

use super::{MAX_DEFINITION, Panel, PanelError, open, read_definition, require, response_path};
use crate::{artifacts, files};

#[derive(clap::Args, Debug, Clone)]
pub struct PanelCli {
    /// Filename ending in .panel.json (default review.panel.json).
    #[arg(long, conflicts_with = "wait_for")]
    name: Option<String>,
    /// Name of the tool creating this artifact.
    #[arg(long, conflicts_with = "wait_for")]
    producer: Option<String>,
    /// Wait up to this many seconds. Print the answer as JSON, or exit 2 on timeout.
    #[arg(long, value_name = "SECONDS", value_parser = clap::value_parser!(u64).range(0..=86400))]
    wait: Option<u64>,
    /// Read an existing panel's answer in this session. Without --wait, check once.
    #[arg(long, value_name = "PATH")]
    wait_for: Option<PathBuf>,
}

impl PanelCli {
    pub fn run(&self) -> Result<i32, Box<dyn std::error::Error>> {
        let session = env::var("TERM_SERVER_SESSION")
            .ok()
            .and_then(|id| id.parse::<Uuid>().ok())
            .ok_or("run this command inside a term-server terminal")?;
        let root = env::var_os("TERM_SERVER_ARTIFACTS_DIR")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or("this terminal has no absolute artifact directory")?;
        let (source, revision) = if let Some(path) = &self.wait_for {
            let id = path
                .parent()
                .and_then(Path::file_name)
                .and_then(|name| name.to_str())
                .and_then(|name| name.parse().ok())
                .ok_or("expected the path printed by term-server panel")?;
            if artifacts::panel_path(&root, session, id).as_ref() != Some(path) {
                return Err("expected a panel from this session".into());
            }
            let (panel, revision) = read_definition(path)?;
            require(
                !panel.actions.is_empty(),
                "a live dashboard does not request a response",
            )?;
            (path.clone(), revision)
        } else {
            let mut bytes = Vec::new();
            io::stdin()
                .take(MAX_DEFINITION + 1)
                .read_to_end(&mut bytes)?;
            let source = self.publish(&root, session, &bytes)?;
            if self.wait.is_none() {
                println!("{}", source.display());
                return Ok(0);
            }
            eprintln!("{}", source.display());
            (source, files::version(&bytes))
        };

        let deadline = Instant::now() + Duration::from_secs(self.wait.unwrap_or(0));
        let response = response_path(&source, &revision);
        loop {
            let current = files::read_limited(&source, MAX_DEFINITION)?;
            if files::version(&current) != revision {
                return Err(PanelError::Changed.into());
            }
            match fs::symlink_metadata(&response) {
                Ok(_) => {
                    let document = open(&source, None)?;
                    if document.revision != revision {
                        return Err(PanelError::Changed.into());
                    }
                    if let Some(saved) = document.response {
                        println!("{}", serde_json::to_string(&saved)?);
                        return Ok(0);
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                eprintln!("No response yet. The panel is still open.");
                return Ok(2);
            }
            std::thread::sleep(remaining.min(Duration::from_millis(500)));
        }
    }

    fn publish(&self, root: &Path, session: Uuid, bytes: &[u8]) -> Result<PathBuf, PanelError> {
        require(
            bytes.len() as u64 <= MAX_DEFINITION,
            "panel exceeds 256 KiB",
        )?;
        let panel = Panel::parse(bytes)?;
        require(
            self.wait.is_none() || !panel.actions.is_empty(),
            "a live dashboard does not request a response",
        )?;
        let name = self.name.as_deref().unwrap_or("review.panel.json");
        require(
            !name.starts_with('.')
                && name.ends_with(".panel.json")
                && name.len() <= 255
                && !name.contains('/')
                && !name.chars().any(char::is_control),
            "use a visible filename ending in .panel.json",
        )?;
        if let Some(producer) = &self.producer {
            require(artifacts::valid_producer(producer), "invalid producer")?;
        }
        let directory = root.join(session.to_string());
        for path in [root, &directory] {
            match fs::DirBuilder::new().mode(0o700).create(path) {
                Ok(()) => {}
                Err(error)
                    if error.kind() == io::ErrorKind::AlreadyExists
                        && fs::symlink_metadata(path)?.is_dir() => {}
                Err(error) => return Err(error.into()),
            }
        }
        let staging = tempfile::Builder::new()
            .prefix(".panel-")
            .tempdir_in(&directory)?;
        let metadata = serde_json::json!({
            "createdAt": crate::terminal::current_millis(),
            "producer": self.producer,
        });
        for (file, content) in [
            (name, bytes),
            (".artifact.json", metadata.to_string().as_bytes()),
        ] {
            let mut output = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(staging.path().join(file))?;
            output.write_all(content)?;
            output.sync_all()?;
        }
        let target = directory.join(Uuid::new_v4().to_string());
        fs::rename(staging.path(), &target)?;
        Ok(target.join(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn only_a_valid_complete_panel_becomes_visible() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("artifacts");
        let session = Uuid::new_v4();
        let mut cli = PanelCli {
            name: None,
            producer: Some("example".to_string()),
            wait: Some(5),
            wait_for: None,
        };
        let question = br#"{"version":1,"title":"Question","actions":["Yes","No"]}"#;
        let dashboard =
            br#"{"version":1,"title":"Speed","metrics":[{"label":"FPS","value":"60"}]}"#;
        assert!(cli.publish(&root, session, dashboard).is_err());
        assert!(cli.publish(&root, session, b"{}").is_err());
        for name in [".panel.json", "../bad.panel.json", "hello.json"] {
            cli.name = Some(name.to_string());
            assert!(cli.publish(&root, session, question).is_err());
        }
        assert!(!root.exists());
        cli.name = None;
        let path = cli.publish(&root, session, question).unwrap();
        assert_eq!(fs::read(&path).unwrap(), question);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let id = path
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(artifacts::panel_path(&root, session, id), Some(path));
        assert!(artifacts::panel_path(&root, Uuid::new_v4(), id).is_none());
    }
}
