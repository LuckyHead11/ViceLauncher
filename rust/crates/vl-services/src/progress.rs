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
    /// A launched port exited on its own with a non-zero code.
    LaunchFailed {
        port: String,
        exit_code: i32,
        elapsed_secs: u64,
        output: String,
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

    pub fn log(&self, line: impl Into<String>) {
        let _ = self.tx.send(AppEvent::Log {
            task: self.task.clone(),
            line: line.into(),
        });
    }

    /// Reports completion; a port row can clear its progress bar from the same event.
    pub fn done(self, result: Result<String, String>, refresh: RefreshKind) {
        let (ok, message) = match result {
            Ok(message) => (true, message),
            Err(error) => (false, error),
        };
        let _ = self.tx.send(AppEvent::Done {
            task: self.task,
            port: self.port,
            ok,
            message,
            refresh,
        });
    }
}
