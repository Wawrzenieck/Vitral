//! Pomodoro: foco, pausa curta e, a cada N focos, pausa longa.

use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Focus,
    Short,
    Long,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Phase::Focus => "Foco",
            Phase::Short => "Pausa curta",
            Phase::Long => "Pausa longa",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    /// Minutos de cada fase.
    pub focus: u32,
    pub short: u32,
    pub long: u32,
    /// Pausa longa a cada quantos focos.
    pub every: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self { focus: 25, short: 5, long: 15, every: 4 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Idle,
    Running { end: Instant },
    Paused { left: Duration },
}

#[derive(Clone, Debug)]
pub struct Pomodoro {
    pub cfg: Config,
    pub phase: Phase,
    pub state: State,
    /// Focos feitos desde a última pausa longa.
    pub cycle: u32,
    /// Focos completos hoje (zerado pelo app na virada do dia).
    pub done: u32,
}

impl Pomodoro {
    pub fn new(cfg: Config) -> Self {
        Self { cfg, phase: Phase::Focus, state: State::Idle, cycle: 0, done: 0 }
    }

    pub fn total(&self) -> Duration {
        let m = match self.phase {
            Phase::Focus => self.cfg.focus,
            Phase::Short => self.cfg.short,
            Phase::Long => self.cfg.long,
        };
        Duration::from_secs(m.max(1) as u64 * 60)
    }

    /// Tempo que falta (None se parado).
    pub fn left(&self, now: Instant) -> Option<Duration> {
        match self.state {
            State::Idle => None,
            State::Running { end } => Some(end.saturating_duration_since(now)),
            State::Paused { left } => Some(left),
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self.state, State::Running { .. })
    }

    pub fn is_active(&self) -> bool {
        !matches!(self.state, State::Idle)
    }

    /// Começa (ou continua, se pausado).
    pub fn start(&mut self, now: Instant) {
        self.state = match self.state {
            State::Paused { left } => State::Running { end: now + left },
            State::Running { end } => State::Running { end },
            State::Idle => State::Running { end: now + self.total() },
        };
    }

    pub fn pause(&mut self, now: Instant) {
        if let State::Running { end } = self.state {
            self.state = State::Paused { left: end.saturating_duration_since(now) };
        }
    }

    pub fn stop(&mut self) {
        self.state = State::Idle;
        self.phase = Phase::Focus;
        self.cycle = 0;
    }

    /// Pula para a próxima fase (já correndo).
    pub fn skip(&mut self, now: Instant) {
        self.advance(false);
        self.state = State::Running { end: now + self.total() };
    }

    /// A fase acabou? Avança e já começa a próxima. Devolve a fase que acabou.
    pub fn check(&mut self, now: Instant) -> Option<Phase> {
        let State::Running { end } = self.state else { return None };
        if now < end {
            return None;
        }
        let ended = self.phase;
        self.advance(true);
        self.state = State::Running { end: now + self.total() };
        Some(ended)
    }

    fn advance(&mut self, completed: bool) {
        self.phase = match self.phase {
            Phase::Focus => {
                if completed {
                    self.done += 1;
                }
                self.cycle += 1;
                if self.cycle >= self.cfg.every.max(1) {
                    self.cycle = 0;
                    Phase::Long
                } else {
                    Phase::Short
                }
            }
            Phase::Short | Phase::Long => Phase::Focus,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles() {
        let t0 = Instant::now();
        let mut p = Pomodoro::new(Config { focus: 1, short: 1, long: 2, every: 2 });
        p.start(t0);
        assert_eq!(p.left(t0), Some(Duration::from_secs(60)));
        let mut t = t0 + Duration::from_secs(60);
        assert_eq!(p.check(t), Some(Phase::Focus));
        assert_eq!(p.phase, Phase::Short);
        t += Duration::from_secs(60);
        assert_eq!(p.check(t), Some(Phase::Short));
        t += Duration::from_secs(60);
        assert_eq!(p.check(t), Some(Phase::Focus));
        assert_eq!(p.phase, Phase::Long);
        assert_eq!(p.done, 2);
        p.pause(t + Duration::from_secs(30));
        assert_eq!(p.left(t + Duration::from_secs(999)), Some(Duration::from_secs(90)));
        p.stop();
        assert!(!p.is_active());
    }
}
