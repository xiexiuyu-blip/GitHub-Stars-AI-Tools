use std::{cell::Cell, time::Instant};

thread_local! {
    static ORIGIN: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub(super) struct Session(Option<Instant>);

impl Session {
    pub(super) fn start() -> Self {
        Self(ORIGIN.with(|slot| slot.replace(Some(Instant::now()))))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        ORIGIN.with(|slot| slot.set(self.0));
    }
}

pub(super) fn clock() -> Option<Instant> {
    ORIGIN.with(Cell::get)
}

pub(super) fn at(origin: Option<Instant>, stage: &'static str) {
    if let Some(started) = origin {
        eprintln!("rerank-stage {stage} us={}", started.elapsed().as_micros());
    }
}

pub(crate) fn mark(stage: &'static str) {
    at(clock(), stage);
}
