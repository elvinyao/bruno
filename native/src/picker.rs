//! Native file and message dialogs, shown off the UI thread so the window
//! keeps drawing (and the app keeps working) while one is up.
//!
//! A dialog is opened under an [`Id`] with [`open`]; the frame code that
//! opened it collects what was chosen with [`answer`], which returns it
//! once, in a later frame. Only one dialog per id is up at a time.
use eframe::egui::{Context, Id};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

enum State<T> {
    Waiting,
    Done(Option<T>),
}

/// The dialog's answer as it arrives, kept in the context's data.
struct Slot<T>(Arc<Mutex<State<T>>>);

impl<T> Clone for Slot<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

fn key<T: 'static>(id: Id) -> Id {
    id.with(("picker", std::any::type_name::<T>()))
}

/// Show `dialog` (a blocking `rfd` call) on a thread of its own. Nothing
/// happens while a dialog under `id` is still up.
pub fn open<T: Send + 'static>(
    ctx: &Context,
    id: Id,
    dialog: impl FnOnce() -> Option<T> + Send + 'static,
) {
    let key = key::<T>(id);
    if ctx.data(|d| d.get_temp::<Slot<T>>(key)).is_some() {
        return;
    }
    let slot = Slot(Arc::new(Mutex::new(State::Waiting)));
    ctx.data_mut(|d| d.insert_temp(key, slot.clone()));
    let repaint = ctx.clone();
    let spawned = std::thread::Builder::new()
        .name("file-dialog".into())
        .spawn(move || {
            let chosen = dialog();
            *slot.0.lock().unwrap_or_else(PoisonError::into_inner) = State::Done(chosen);
            repaint.request_repaint();
        });
    if spawned.is_err() {
        ctx.data_mut(|d| d.remove::<Slot<T>>(key));
    }
}

/// What was chosen in the dialog opened under `id`: once, when it has
/// closed. None while it is up, when it was cancelled, or when none was
/// opened.
pub fn answer<T: Send + 'static>(ctx: &Context, id: Id) -> Option<T> {
    let key = key::<T>(id);
    let slot = ctx.data(|d| d.get_temp::<Slot<T>>(key))?;
    let mut state = slot.0.lock().unwrap_or_else(PoisonError::into_inner);
    if matches!(*state, State::Waiting) {
        return None;
    }
    let State::Done(chosen) = std::mem::replace(&mut *state, State::Waiting) else {
        return None;
    };
    drop(state);
    ctx.data_mut(|d| d.remove::<Slot<T>>(key));
    chosen
}

/// A save dialog's answer, to call on the dialog's thread: the path the
/// user chose in `dialog`, or None when they cancelled. In tests the
/// answer comes from [`fake_save_files`] when one is set for `ctx`.
pub fn save_file(
    ctx: &Context,
    dialog: rfd::FileDialog,
) -> Box<dyn FnOnce() -> Option<PathBuf> + Send> {
    #[cfg(test)]
    if let Some(fake) = ctx.data(|d| d.get_temp::<FakeSave>(fake_key())) {
        return Box::new(move || (fake.0)());
    }
    let _ = ctx;
    Box::new(move || dialog.save_file())
}

/// Answers given in place of the save dialog, for tests.
#[cfg(test)]
#[derive(Clone)]
struct FakeSave(Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>);

#[cfg(test)]
fn fake_key() -> Id {
    Id::new("picker-fake-save-file")
}

/// Make every [`save_file`] for `ctx` answer with `answer`, called on the
/// dialog's thread (it may block to keep the "dialog" up), instead of
/// showing a dialog.
#[cfg(test)]
pub fn fake_save_files(
    ctx: &Context,
    answer: impl Fn() -> Option<PathBuf> + Send + Sync + 'static,
) {
    ctx.data_mut(|d| d.insert_temp(fake_key(), FakeSave(Arc::new(answer))));
}

/// Whether [`fake_save_files`] answers for `ctx`.
#[cfg(test)]
pub fn has_fake_save(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<FakeSave>(fake_key())).is_some()
}

/// Whether a dialog opened under `id` is still up or its answer not yet
/// taken.
pub fn is_open<T: Send + 'static>(ctx: &Context, id: Id) -> bool {
    ctx.data(|d| d.get_temp::<Slot<T>>(key::<T>(id))).is_some()
}

/// Whether a dialog opened under `id` is still up.
#[cfg(test)]
pub fn waiting<T: Send + 'static>(ctx: &Context, id: Id) -> bool {
    ctx.data(|d| d.get_temp::<Slot<T>>(key::<T>(id)))
        .is_some_and(|slot| {
            matches!(
                *slot.0.lock().unwrap_or_else(PoisonError::into_inner),
                State::Waiting
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait_for<T: Send + 'static>(ctx: &Context, id: Id) -> Option<T> {
        let start = Instant::now();
        while waiting::<T>(ctx, id) {
            assert!(
                start.elapsed() < crate::test_time::scaled(Duration::from_secs(10)),
                "timed out"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        answer(ctx, id)
    }

    #[test]
    fn the_answer_arrives_once_and_off_the_calling_thread() {
        let ctx = Context::default();
        let id = Id::new("pick");
        let caller = std::thread::current().id();
        let (tx, rx) = std::sync::mpsc::channel();
        open(&ctx, id, move || {
            tx.send(std::thread::current().id() != caller).unwrap();
            // Still up: a second open under the same id does nothing.
            std::thread::sleep(Duration::from_millis(50));
            Some(7)
        });
        open(&ctx, id, || Some(8));
        assert!(rx.recv().unwrap());
        assert_eq!(answer::<i32>(&ctx, id), None);
        assert_eq!(wait_for::<i32>(&ctx, id), Some(7));
        assert_eq!(answer::<i32>(&ctx, id), None);
        assert!(rx.try_recv().is_err(), "the second dialog never opened");
    }

    #[test]
    fn a_cancelled_dialog_answers_none_and_can_open_again() {
        let ctx = Context::default();
        let id = Id::new("cancel");
        open::<String>(&ctx, id, || None);
        assert_eq!(wait_for::<String>(&ctx, id), None);
        assert!(!waiting::<String>(&ctx, id));
        open(&ctx, id, || Some("again".to_owned()));
        assert_eq!(wait_for::<String>(&ctx, id).as_deref(), Some("again"));
    }
}
