use crate::geometry::Viewport;

/// A resize waiting to be handled, with the generation it was submitted as.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PendingResize {
    /// The size asked for.
    pub viewport: Viewport,
    /// The number given to this resize when it was submitted.
    pub generation: u64,
}

/// Keeps only the newest of a burst of resizes, and numbers them so work started for an older
/// size can be recognised and dropped.
#[derive(Clone, Debug, Default)]
pub struct ResizeCoalescer {
    generation: u64,
    pending: Option<PendingResize>,
}

impl ResizeCoalescer {
    /// A coalescer with nothing pending.
    pub const fn new() -> Self {
        Self {
            generation: 0,
            pending: None,
        }
    }

    /// Records a resize, replacing any that is still pending, and returns its generation. Generations count up from 1.
    pub fn submit(&mut self, viewport: Viewport) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        // Zero means "nothing submitted yet", so skip it on the way round. This comes up after
        // about 18 quintillion resizes.
        if self.generation == 0 {
            self.generation = 1;
        }
        self.pending = Some(PendingResize {
            viewport,
            generation: self.generation,
        });
        self.generation
    }

    /// Takes the pending resize, if there is one, leaving none.
    pub fn take_pending(&mut self) -> Option<PendingResize> {
        self.pending.take()
    }

    /// The generation of the newest resize submitted; 0 before the first.
    pub const fn latest_generation(&self) -> u64 {
        self.generation
    }

    /// Whether `generation` is that of the newest resize submitted.
    pub const fn is_current(&self, generation: u64) -> bool {
        generation == self.generation
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rapid_resizes_keep_only_latest_request() {
        let mut coalescer = ResizeCoalescer::new();
        for width in 1..=32 {
            coalescer.submit(Viewport { width, height: 20 });
        }

        let pending = coalescer.take_pending().unwrap();
        assert_eq!(
            pending.viewport,
            Viewport {
                width: 32,
                height: 20
            }
        );
        assert_eq!(pending.generation, 32);
        assert!(coalescer.take_pending().is_none());
    }

    #[test]
    fn newer_resize_invalidates_in_progress_generation() {
        let mut coalescer = ResizeCoalescer::new();
        let old = coalescer.submit(Viewport {
            width: 80,
            height: 24,
        });
        coalescer.submit(Viewport {
            width: 120,
            height: 40,
        });

        assert!(!coalescer.is_current(old));
    }
}
