//! Steps that must each succeed once per process, where a failed one is tried again by the next call (Android's
//! `Native.init`). A plain `Once` would remember a failed first try as done, and the next call would go on as if
//! everything were set up.

use std::sync::{Mutex, PoisonError};

pub(crate) struct OnceEach<const N: usize> {
    done: Mutex<[bool; N]>,
}

impl<const N: usize> OnceEach<N> {
    pub(crate) const fn new() -> Self {
        Self {
            done: Mutex::new([false; N]),
        }
    }

    /// Runs `step(i)` for every step `i` (in order) that has not yet succeeded, and stops at the first that fails.
    /// A step that succeeded is never run again, so one that may run only once per process is safe here. Callers wait
    /// for each other: two never run steps at the same time.
    pub(crate) fn run<E>(&self, mut step: impl FnMut(usize) -> Result<(), E>) -> Result<(), E> {
        let mut done = self.done.lock().unwrap_or_else(PoisonError::into_inner);
        for (i, finished) in done.iter_mut().enumerate() {
            if !*finished {
                step(i)?;
                *finished = true;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::OnceEach;

    #[test]
    fn a_step_that_failed_is_tried_again_by_the_next_call_and_one_that_worked_is_not() {
        let init = OnceEach::<3>::new();
        let mut ran = Vec::new();
        let first = init.run(|i| {
            ran.push(i);
            if i == 1 {
                Err("no certificates yet")
            } else {
                Ok(())
            }
        });
        assert_eq!(first, Err("no certificates yet"));
        assert_eq!(ran, [0, 1], "the step after the failed one waits");
        ran.clear();
        assert_eq!(
            init.run(|i| {
                ran.push(i);
                Ok::<(), &str>(())
            }),
            Ok(())
        );
        assert_eq!(
            ran,
            [1, 2],
            "the first step, which worked, is not run twice"
        );
        ran.clear();
        assert_eq!(
            init.run(|i| {
                ran.push(i);
                Ok::<(), &str>(())
            }),
            Ok(())
        );
        assert!(ran.is_empty(), "all done: nothing runs again");
    }
}
