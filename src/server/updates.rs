use std::{collections::HashMap, sync::Mutex};
use tokio::sync::watch;

type Channel = watch::Sender<()>;

pub(super) struct Updates {
    workspace: Channel,
    threads: Mutex<HashMap<String, Channel>>,
}

impl Updates {
    pub(super) fn new() -> Self {
        Self {
            workspace: Channel::new(()),
            threads: Mutex::default(),
        }
    }

    pub(super) fn subscribe<'a>(&'a self, thread: Option<&'a str>) -> Subscription<'a> {
        let changes = match thread {
            None => self.workspace.subscribe(),
            Some(id) => {
                let mut threads = self.threads.lock().unwrap();
                match threads.get(id) {
                    Some(channel) => channel.subscribe(),
                    None => {
                        let (channel, changes) = watch::channel(());
                        threads.insert(id.to_owned(), channel);
                        changes
                    }
                }
            }
        };
        Subscription {
            updates: self,
            thread,
            changes: Some(changes),
        }
    }

    pub(super) fn publish(&self, thread: Option<&str>) {
        self.workspace.send_replace(());
        let threads = self.threads.lock().unwrap();
        match thread {
            Some(id) => {
                if let Some(channel) = threads.get(id) {
                    channel.send_replace(());
                }
            }
            None => {
                for channel in threads.values() {
                    channel.send_replace(());
                }
            }
        }
    }
}

pub(super) struct Subscription<'a> {
    updates: &'a Updates,
    thread: Option<&'a str>,
    changes: Option<watch::Receiver<()>>,
}

impl Subscription<'_> {
    pub(super) async fn changed(&mut self) {
        self.changes
            .as_mut()
            .unwrap()
            .changed()
            .await
            .expect("subscription borrows its sender");
    }
}

impl Drop for Subscription<'_> {
    fn drop(&mut self) {
        if let Some(id) = self.thread {
            let mut threads = self.updates.threads.lock().unwrap();
            drop(self.changes.take());
            if threads[id].receiver_count() == 0 {
                threads.remove(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn consumers_only_wake_for_their_scope_or_a_workspace_change() {
        let updates = Updates::new();
        let mut workspace = updates.subscribe(None);
        let mut a = updates.subscribe(Some("a"));
        let b = updates.subscribe(Some("b"));
        let mut another_b = updates.subscribe(Some("b"));
        updates.publish(Some("a"));
        assert!(!b.changes.as_ref().unwrap().has_changed().unwrap());
        a.changed().await;
        workspace.changed().await;
        drop(b);
        updates.publish(None);
        another_b.changed().await;
        a.changed().await;
        drop((a, another_b));
        assert!(updates.threads.lock().unwrap().is_empty());
    }
}
