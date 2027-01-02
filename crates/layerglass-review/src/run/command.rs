//! Prepares the tool's arguments and standard input. Stores attachments in a directory private to
//! this run.

use std::collections::hash_map::RandomState;
use std::env;
use std::fs::{self, DirBuilder, OpenOptions};
use std::hash::BuildHasher;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use layerglass_core::agents::Argument;

use super::{Job, environment::Variables};

/// Keeps temporary files through startup, pipe reads, and process group exit.
#[derive(Default)]
pub(super) struct Attachments {
    folder: Option<PathBuf>,
}

impl Attachments {
    /// Passes fixed arguments and the values substituted for placeholders to the program in order,
    /// preserving the original path bytes.
    pub(super) fn prepare(
        &mut self,
        job: &Job<'_>,
        mut variables: Variables,
    ) -> io::Result<Command> {
        let agent = job.agent;
        let home = (!agent.default_home).then_some(agent.home.as_path());
        let mut launch = agent.command.launch(&job.task, home, &agent.servers);
        agent.command.configure_runtime(&agent.program, &mut launch);
        let mut command = Command::new(&agent.program);
        command
            .current_dir(job.task.folder)
            .stdin(if launch.prompt_on_stdin {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env_clear();
        for key in launch.remove_environment {
            variables.remove(std::ffi::OsStr::new(key));
        }
        command
            .envs(variables)
            .envs(launch.environment)
            .env("PWD", job.task.folder)
            .env_remove("OLDPWD")
            .env_remove("SHLVL")
            .env_remove("_");
        if let Some(home) = agent.command.private_home(&agent.program, &agent.home) {
            self.write(home.settings, home.text)?;
            command.env("HOME", self.folder()?).envs(home.environment);
        }
        let schema = || {
            job.schema
                .ok_or_else(|| io::Error::other("missing JSON schema"))
        };
        for arg in launch.arguments {
            match arg {
                Argument::Text(value) => command.arg(value),
                Argument::Prompt => command.arg(job.prompt),
                Argument::Schema => command.arg(schema()?),
                Argument::SchemaFile => command.arg(self.write("schema.json", schema()?)?),
                Argument::File { name, text } => command.arg(self.write(name, &text)?),
            };
        }
        Ok(command)
    }

    /// Only the current user can see attachments from the first write until the process group
    /// exits.
    fn folder(&mut self) -> io::Result<&Path> {
        Ok(match self.folder {
            Some(ref folder) => folder,
            None => {
                let id = RandomState::new().hash_one(());
                let path = env::temp_dir().join(format!("layerglass-{id:016x}"));
                DirBuilder::new().mode(0o700).create(&path)?;
                self.folder.insert(path)
            }
        })
    }

    /// Accepts only relative paths within the temporary directory. Never overwrites existing files
    /// or links.
    pub(super) fn write(&mut self, name: &str, text: &str) -> io::Result<PathBuf> {
        let relative = Path::new(name);
        if relative.file_name().is_none()
            || !relative
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)))
        {
            return Err(io::Error::other("invalid attachment name"));
        }
        let folder = self.folder()?;
        let path = folder.join(name);
        if let Some(dir) = path.parent().filter(|dir| *dir != folder) {
            DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        }
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?
            .write_all(text.as_bytes())?;
        Ok(path)
    }

    /// Removes the temporary directory before returning to the caller and reports any failure to
    /// remove it.
    pub(super) fn remove(&mut self) -> io::Result<()> {
        if let Some(folder) = &self.folder {
            fs::remove_dir_all(folder)?;
            self.folder = None;
        }
        Ok(())
    }
}

impl Drop for Attachments {
    /// Cleans up attachments even if the stack unwinds during a progress callback.
    fn drop(&mut self) {
        let _ = self.remove();
    }
}
