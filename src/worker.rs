//! Own all platform resources on a dedicated thread, only after explicit observation.
use crate::{
    clock::Clock,
    monitor::{Command, Device, Mode, Monitor, Snapshot, Source},
    rules::Rules,
    session::Session,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

/// The monitor owns consent. This second check can only veto a request if
/// a UI command arrived during a slow radio poll or session query.
pub(crate) struct QueueState {
    running: AtomicBool,
    pending: AtomicUsize,
}

impl QueueState {
    pub(crate) fn new() -> Self {
        Self {
            running: AtomicBool::new(true),
            pending: AtomicUsize::new(0),
        }
    }

    pub(crate) fn current(&self) -> bool {
        self.running.load(Ordering::Acquire) && self.pending.load(Ordering::Acquire) == 0
    }

    fn processed(&self) {
        self.pending.fetch_sub(1, Ordering::AcqRel);
    }
}

pub struct Worker {
    queue: Arc<QueueState>,
    sender: Sender<Command>,
}

impl Worker {
    pub fn start(
        rules: Rules,
        mut notify: impl FnMut(Snapshot) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let queue = Arc::new(QueueState::new());
        let active = queue.clone();
        thread::Builder::new()
            .name("perto-ble".into())
            .spawn(move || {
                let mut driver = Driver {
                    commands: receiver,
                    active: &active,
                    rules,
                    notify: &mut notify,
                };
                if let Err(error) = crate::platform::run(&mut driver)
                    && active.running.load(Ordering::Acquire)
                {
                    let mut snapshot = Snapshot::new(rules);
                    snapshot.mode = Mode::Unavailable(error);
                    snapshot.message = error.message();
                    notify(snapshot);
                }
            })?;
        Ok(Self { queue, sender })
    }

    pub fn send(&self, command: Command) -> bool {
        self.queue.pending.fetch_add(1, Ordering::AcqRel);
        if self.sender.send(command).is_err() {
            self.queue.running.store(false, Ordering::Release);
            return false;
        }
        true
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.queue.running.store(false, Ordering::Release);
    }
}

pub(crate) struct Driver<'a> {
    commands: Receiver<Command>,
    pub(crate) active: &'a Arc<QueueState>,
    rules: Rules,
    notify: &'a mut dyn FnMut(Snapshot),
}

impl Driver<'_> {
    pub(crate) fn drive(
        &mut self,
        clock: impl Clock,
        radio: impl Source,
        session: impl Session,
        catalog: Vec<Device>,
    ) {
        let mut monitor = Monitor::new(clock, radio, session, catalog, self.rules);
        let mut previous: Option<Snapshot> = None;
        let mut published = Instant::now();
        while self.active.running.load(Ordering::Acquire) {
            let first = match self.commands.recv_timeout(Duration::from_millis(100)) {
                Ok(command) => Some(command),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            monitor.check_session();
            for command in first.into_iter().chain(self.commands.try_iter()) {
                monitor.command(command);
                self.active.processed();
            }
            if !self.active.current() {
                continue;
            }
            monitor.tick();
            // Packets from neighbors arrive all day. Alone, they redraw twice a second.
            let waiting = published.elapsed() < Duration::from_millis(500)
                && previous
                    .as_ref()
                    .is_some_and(|old| old.same_but_list(monitor.status()));
            if !waiting && previous.as_ref() != Some(monitor.status()) {
                published = Instant::now();
                let snapshot = monitor.status().clone();
                (self.notify)(snapshot.clone());
                if matches!(snapshot.mode, Mode::Unavailable(_)) {
                    break;
                }
                previous = Some(snapshot);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_changes_veto_a_stale_decision_until_all_commands_are_processed() {
        let (sender, receiver) = mpsc::channel();
        let queue = Arc::new(QueueState::new());
        let worker = Worker {
            sender,
            queue: queue.clone(),
        };
        assert!(queue.current());
        assert!(worker.send(Command::Pause(true)));
        assert!(worker.send(Command::Disarm));
        assert!(!queue.current());
        receiver.try_recv().unwrap();
        queue.processed();
        assert!(!queue.current());
        receiver.try_recv().unwrap();
        queue.processed();
        assert!(queue.current());
        drop(worker);
        assert!(!queue.current());
    }
}
