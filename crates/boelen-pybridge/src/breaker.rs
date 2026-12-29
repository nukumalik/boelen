//! Circuit breaker pausing retries after 3× consecutive `@py` worker crashes (`F3-02`).

use std::time::{Duration, Instant};

/// State of a function-scoped circuit breaker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakerState {
    Closed,
    Open,
    HalfOpen,
}

/// Circuit breaker tracking consecutive crashes per `@py` function with cooldown recovery.
#[derive(Debug, Clone)]
pub struct CircuitBreaker {
    threshold: u32,
    cooldown: Duration,
    consecutive_failures: u32,
    opened_at: Option<Instant>,
    state: BreakerState,
}

impl Default for CircuitBreaker {
    fn default() -> Self {
        Self::new(3)
    }
}

impl CircuitBreaker {
    pub fn new(threshold: u32) -> Self {
        Self::with_cooldown(threshold, Duration::from_secs(30))
    }

    pub fn with_cooldown(threshold: u32, cooldown: Duration) -> Self {
        Self {
            threshold: threshold.max(1),
            cooldown,
            consecutive_failures: 0,
            opened_at: None,
            state: BreakerState::Closed,
        }
    }

    pub fn state(&self) -> BreakerState {
        self.state
    }

    pub fn allow(&self) -> bool {
        self.allow_at(Instant::now())
    }

    /// Check whether a call is permitted at `now`, transitioning `Open` -> `HalfOpen` after cooldown.
    pub fn allow_at(&self, now: Instant) -> bool {
        match self.state {
            BreakerState::Closed | BreakerState::HalfOpen => true,
            BreakerState::Open => self
                .opened_at
                .is_some_and(|t| now.saturating_duration_since(t) >= self.cooldown),
        }
    }

    /// Transition `Open` -> `HalfOpen` if cooldown has elapsed and return whether a probe is allowed.
    pub fn try_acquire(&mut self, now: Instant) -> bool {
        match self.state {
            BreakerState::Closed | BreakerState::HalfOpen => true,
            BreakerState::Open => {
                if self
                    .opened_at
                    .is_some_and(|t| now.saturating_duration_since(t) >= self.cooldown)
                {
                    self.state = BreakerState::HalfOpen;
                    true
                } else {
                    false
                }
            }
        }
    }

    pub fn record_success(&mut self) {
        self.consecutive_failures = 0;
        self.opened_at = None;
        self.state = BreakerState::Closed;
    }

    /// Record a crash; returns `true` when the breaker trips open.
    pub fn record_crash(&mut self) -> bool {
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        if self.consecutive_failures >= self.threshold || self.state == BreakerState::HalfOpen {
            self.state = BreakerState::Open;
            self.opened_at = Some(Instant::now());
            true
        } else {
            false
        }
    }
}
