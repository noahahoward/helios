//! Notices when the main thread hangs. Then the stop button and the shortcut no longer work, so Helios has to stop by itself.
use crate::tunables;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::SeqCst},
        mpsc,
    },
    thread,
    time::Duration,
};

type Answer = Box<dyn FnOnce() + Send>;
type Ping = Arc<dyn Fn(Answer) + Send + Sync>;

#[derive(Clone)]
pub struct Watchdog {
    limit: Duration,
    ping: Ping,
    on_hang: Arc<dyn Fn() + Send + Sync>,
    /// Rises with every start and stop. A thread that finds another number ends.
    run: Arc<AtomicU64>,
}

impl Watchdog {
    /// `ping` asks the main thread to call the answer.
    pub fn new(limit: Duration, ping: impl Fn(Answer) + Send + Sync + 'static, on_hang: impl Fn() + Send + Sync + 'static) -> Self {
        Self { limit, ping: Arc::new(ping), on_hang: Arc::new(on_hang), run: Arc::default() }
    }

    pub fn start(&self) {
        let mine = self.run.fetch_add(1, SeqCst) + 1;
        let dog = self.clone();
        thread::spawn(move || {
            while dog.run.load(SeqCst) == mine {
                let (answer, answered) = mpsc::channel();
                (dog.ping)(Box::new(move || {
                    let _ = answer.send(());
                }));
                if answered.recv_timeout(dog.limit) == Err(mpsc::RecvTimeoutError::Timeout) {
                    if dog.run.load(SeqCst) != mine {
                        return;
                    }
                    (dog.on_hang)();
                    let _ = answered.recv(); // once per hang, however long it takes
                }
                thread::sleep(tunables::WATCHDOG_PAUSE);
            }
        });
    }

    pub fn stop(&self) {
        self.run.fetch_add(1, SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{Mutex, atomic::AtomicBool},
        time::Instant,
    };

    #[test]
    fn watchdog_trips_after_the_limit() {
        let (answers, held) = (Arc::new(AtomicBool::new(true)), Arc::new(Mutex::new(vec![])));
        let (hung, told) = mpsc::channel();
        let (yes, keep) = (answers.clone(), held.clone());
        let dog = Watchdog::new(
            Duration::from_millis(200),
            move |answer| if yes.load(SeqCst) { answer() } else { keep.lock().unwrap().push((Instant::now(), answer)) },
            move || hung.send(Instant::now()).unwrap(),
        );
        dog.start();
        assert!(told.recv_timeout(Duration::from_millis(600)).is_err(), "everything answers");
        answers.store(false, SeqCst);
        let at = told.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(at - held.lock().unwrap()[0].0 >= Duration::from_millis(195));
        assert!(told.recv_timeout(Duration::from_millis(500)).is_err(), "once per hang");
        dog.stop();
    }

    /// The task ended while the main thread was still busy. A late answer must not stop the next one.
    #[test]
    fn a_stopped_watchdog_is_quiet() {
        let ((asked, ask), (hung, told)) = (mpsc::channel(), mpsc::channel());
        let dog = Watchdog::new(Duration::from_millis(200), move |answer| asked.send(answer).unwrap(), move || hung.send(()).unwrap());
        dog.start();
        let _answer = ask.recv_timeout(Duration::from_secs(5)).unwrap();
        dog.stop();
        assert!(told.recv_timeout(Duration::from_millis(500)).is_err());
    }
}
