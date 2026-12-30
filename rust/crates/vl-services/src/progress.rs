//! Progress and completion events sent from background actions to the UI.

use std::sync::mpsc::Sender;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshKind {
    None,
    Ports,
    Mods,
    Saves,
    Sessions,
    Play,
    Settings,
    Controllers,
    All,
}

#[derive(Debug, Clone)]
pub enum AppEvent {
    Progress {
        task: String,
        port: Option<String>,
        percent: Option<f64>,
        detail: String,
    },
    Log {
        task: String,
        line: String,
    },
    Done {
        task: String,
        port: Option<String>,
        ok: bool,
        message: String,
        refresh: RefreshKind,
    },
    /// A port's process started; its game window may appear a moment later.
    LaunchStarted {
        port: String,
        pid: u32,
    },
    /// A launched port ended, in any way; its state, report and backup are written.
    PortExited {
        port: String,
        elapsed_secs: u64,
        /// It ran with its mods, for long enough or until it crashed, so the player can tell
        /// whether they work.
        tried_mods: bool,
    },
    /// A launched port exited on its own with a non-zero code.
    LaunchFailed {
        port: String,
        exit_code: i32,
        elapsed_secs: u64,
        output: String,
    },
    /// A mod banner was cached; reload the Mods page to show it.
    ModsChanged,
    /// What is known about the mods on the ports. Only the answer to the last question counts.
    ModReports {
        asked: u64,
        reports: crate::mod_info::ModReports,
    },
    /// Ports that were not in the list before; shown as a card in the corner.
    NewPorts {
        title: String,
        text: String,
        /// The port, when it is just one.
        port: Option<String>,
        /// Title and body of the desktop notification, when a good fit is among them.
        notice: Option<(String, String)>,
    },
    /// A port update succeeded: show its release notes.
    ReleaseInstalled {
        port: String,
        release: crate::install::InstallRelease,
    },
}

/// A lightweight progress reporter handed to blocking service actions.
#[derive(Clone)]
pub struct Reporter {
    tx: Sender<AppEvent>,
    pub task: String,
    pub port: Option<String>,
}

impl Reporter {
    pub fn new(tx: Sender<AppEvent>, task: impl Into<String>, port: Option<String>) -> Self {
        Self {
            tx,
            task: task.into(),
            port,
        }
    }

    pub fn sender(&self) -> Sender<AppEvent> {
        self.tx.clone()
    }

    pub fn child(&self, task: impl Into<String>, port: Option<String>) -> Reporter {
        Reporter::new(self.tx.clone(), task, port)
    }

    pub fn progress(&self, percent: Option<f64>, detail: impl Into<String>) {
        let _ = self.tx.send(AppEvent::Progress {
            task: self.task.clone(),
            port: self.port.clone(),
            percent,
            detail: detail.into(),
        });
    }

    pub fn new_ports(
        &self,
        title: String,
        text: String,
        port: Option<String>,
        notice: Option<(String, String)>,
    ) {
        let _ = self.tx.send(AppEvent::NewPorts {
            title,
            text,
            port,
            notice,
        });
    }

    pub fn log(&self, line: impl Into<String>) {
        let line = line.into();
        crate::debug_log::write(&self.task, &line);
        let _ = self.tx.send(AppEvent::Log {
            task: self.task.clone(),
            line,
        });
    }

    /// Reports that an update landed and carries its release notes to the What's New popup.
    pub fn release_installed(&self, release: crate::install::InstallRelease) {
        let Some(port) = self
            .port
            .as_deref()
            .map(str::trim)
            .filter(|port| !port.is_empty())
        else {
            return;
        };
        let _ = self.tx.send(AppEvent::ReleaseInstalled {
            port: port.to_owned(),
            release,
        });
    }

    /// Reports completion; a port row can clear its progress bar from the same event.
    pub fn done(self, result: Result<String, String>, refresh: RefreshKind) {
        let (ok, message) = match result {
            Ok(message) => (true, message),
            Err(error) => (false, error),
        };
        crate::debug_log::write(
            &self.task,
            &format!("{}: {message}", if ok { "done" } else { "failed" }),
        );
        let _ = self.tx.send(AppEvent::Done {
            task: self.task,
            port: self.port,
            ok,
            message,
            refresh,
        });
    }
}
