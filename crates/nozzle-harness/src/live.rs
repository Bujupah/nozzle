use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::brief::source_so_far;
use crate::cad::{compile_partial, Partial};
use crate::mesh::MeshBuffers;
use crate::models::Library;
use crate::stop::Stop;

/// The shortest time from one look at the part to the next.
const INTERVAL: Duration = Duration::from_millis(250);

/// Builds a part on another thread while its source is still being written.
/// Whatever arrives during a build is built next, all at once.
pub struct Live {
    text: Option<Sender<String>>,
    looks: Receiver<Partial>,
    stop: Stop,
    worker: Option<JoinHandle<()>>,
}

impl Live {
    /// `base` is the source that the new one changes, if there is one.
    pub fn start(data_dir: &Path, base: Option<String>) -> Self {
        let (text, written) = mpsc::channel();
        let (send, looks) = mpsc::channel();
        let stop = Stop::default();
        let library = Library::new(data_dir);
        let ended = stop.clone();
        let worker = thread::spawn(move || watch(&written, &send, base.as_deref(), &library, &ended));
        Self {
            text: Some(text),
            looks,
            stop,
            worker: Some(worker),
        }
    }

    pub fn write(&self, text: &str) {
        if let Some(text_tx) = &self.text {
            let _ = text_tx.send(text.to_string());
        }
    }

    /// The newest look at the part, if it changed.
    pub fn look(&self) -> Option<Partial> {
        self.looks.try_iter().last()
    }

    /// Builds whatever is left, then stops. The reply has ended.
    pub fn finish(mut self) -> Option<Partial> {
        self.text.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.looks.try_iter().last()
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop.set();
        self.text.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn watch(
    written: &Receiver<String>,
    looks: &Sender<Partial>,
    base: Option<&str>,
    library: &Library,
    stop: &Stop,
) {
    let mut reply = String::new();
    let mut built = 0;
    let mut shown: Option<(MeshBuffers, Vec<String>)> = None;
    let mut next = Instant::now();
    loop {
        if stop.is_set() {
            return;
        }
        match written.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(text) => {
                reply.push_str(&text);
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                reply.extend(written.try_iter());
                let _ = glimpse(looks, &reply, &mut built, &mut shown, base, library, stop);
                return;
            }
        }
        let source = source_so_far(&reply).unwrap_or_default();
        if source.len() == built {
            match written.recv() {
                Ok(text) => reply.push_str(&text),
                Err(_) => {
                    reply.extend(written.try_iter());
                    let _ = glimpse(looks, &reply, &mut built, &mut shown, base, library, stop);
                    return;
                }
            }
            continue;
        }
        let started = Instant::now();
        if !glimpse(looks, &reply, &mut built, &mut shown, base, library, stop) {
            return;
        }
        next = Instant::now() + started.elapsed().max(INTERVAL);
    }
}

/// Builds the source written so far. Returns false when the job has stopped.
fn glimpse(
    looks: &Sender<Partial>,
    reply: &str,
    built: &mut usize,
    shown: &mut Option<(MeshBuffers, Vec<String>)>,
    base: Option<&str>,
    library: &Library,
    stop: &Stop,
) -> bool {
    let source = source_so_far(reply).unwrap_or_default();
    if source.len() == *built && shown.is_some() {
        return true;
    }
    if shown.is_none() {
        // The part as it was is no news.
        let before = base.and_then(|b| compile_partial(b, None, library, stop).ok().flatten());
        *shown = Some((before.map(|b| b.mesh.buffers()).unwrap_or_default(), Vec::new()));
    }
    *built = source.len();
    let look = compile_partial(source, base, library, stop);
    if stop.is_set() {
        return false;
    }
    let Ok(Some(look)) = look else { return true };
    let now = Some((look.mesh.buffers(), look.added.clone()));
    if now != *shown {
        *shown = now;
        return looks.send(look).is_ok();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(live: &Live) -> Option<Partial> {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(5) {
            if let Some(look) = live.look() {
                return Some(look);
            }
            thread::sleep(Duration::from_millis(10));
        }
        None
    }

    #[test]
    fn a_part_is_built_while_it_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let live = Live::start(dir.path(), None);
        live.write("A tower.\n```openscad\nbase(); top();\nmodule base() { cube(10); }\nmod");
        assert_eq!(next(&live).unwrap().added, ["Base"]);
        live.write("ule top() { translate([0, 0, 10]) cube(5); }\n");
        let look = next(&live).unwrap();
        assert_eq!(look.mesh.bounds().size.z, 15.0);
        assert_eq!(look.added, ["Base", "Top"]);
    }

    #[test]
    fn the_part_as_it_was_is_not_shown_again() {
        let dir = tempfile::tempdir().unwrap();
        let live = Live::start(dir.path(), Some("w = 5; cube(w);".into()));
        live.write("```\nw = 5; ");
        thread::sleep(Duration::from_millis(600));
        assert!(live.look().is_none());
        live.write("cube([w, w, 9]);");
        assert_eq!(next(&live).unwrap().mesh.bounds().size.z, 9.0);
    }
}
