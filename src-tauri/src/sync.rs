//! Keeps output B on output A's clock. Pure decisions only; the player carries
//! them out. All times are in seconds.

/// Follower errors beyond this are fixed by seeking, smaller ones by speed.
pub const SEEK_THRESHOLD: f64 = 0.25;
/// Errors below this are left alone; chasing them would only add jitter.
pub const DEADBAND: f64 = 0.003;
/// Speed change per second of error.
pub const GAIN: f64 = 2.0;
/// Largest speed deviation. Only errors of a tenth of a second and more reach
/// it, and only for about a second, so that outputs are not heard apart for
/// long. Within 25 ms the speed differs by less than 5 %, which is inaudible.
/// mpv keeps the pitch either way.
pub const MAX_SPEED_DEVIATION: f64 = 0.20;
/// A seek lands late by roughly this much, so we aim ahead.
pub const SEEK_LEAD: f64 = 0.03;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Correction {
    /// Play at this speed (that of the main output once in sync).
    Speed(f64),
    /// Too far off: jump to this position.
    Seek(f64),
}

/// Where the follower should be while the master is at `master_pos`.
/// A positive offset makes the follower start later.
pub fn follower_target(master_pos: f64, offset_ms: f64) -> f64 {
    master_pos - offset_ms / 1000.0
}

/// Whether the follower has anything to play at `target`.
pub fn follower_active(target: f64, follower_duration: f64) -> bool {
    target >= 0.0 && target < follower_duration
}

/// What to do when the follower is at `follower_pos` but should be at `target`
/// while everything plays at `speed`. How far apart two outputs are heard
/// counts in real time, of which a second of film takes `1 / speed`.
pub fn correction(follower_pos: f64, target: f64, speed: f64) -> Correction {
    let error = (follower_pos - target) / speed;
    if error.abs() > SEEK_THRESHOLD {
        Correction::Seek(target + SEEK_LEAD * speed)
    } else if error.abs() <= DEADBAND {
        Correction::Speed(speed)
    } else {
        let deviation = (error * GAIN).clamp(-MAX_SPEED_DEVIATION, MAX_SPEED_DEVIATION);
        Correction::Speed(speed * (1.0 - deviation))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positive_offset_delays_the_follower() {
        assert_eq!(follower_target(10.0, 500.0), 9.5);
        assert_eq!(follower_target(10.0, -250.0), 10.25);
        assert_eq!(follower_target(10.0, 0.0), 10.0);
    }

    #[test]
    fn follower_waits_before_its_start_and_stops_after_its_end() {
        assert!(!follower_active(-0.1, 60.0));
        assert!(follower_active(0.0, 60.0));
        assert!(follower_active(59.9, 60.0));
        assert!(!follower_active(60.0, 60.0));
    }

    #[test]
    fn in_sync_plays_at_normal_speed() {
        assert_eq!(correction(10.002, 10.0, 1.0), Correction::Speed(1.0));
        assert_eq!(correction(9.998, 10.0, 1.0), Correction::Speed(1.0));
    }

    #[test]
    fn follower_ahead_slows_down_and_behind_speeds_up() {
        let Correction::Speed(ahead) = correction(10.02, 10.0, 1.0) else {
            panic!("expected speed")
        };
        let Correction::Speed(behind) = correction(9.98, 10.0, 1.0) else {
            panic!("expected speed")
        };
        assert!(ahead < 1.0);
        assert!(behind > 1.0);
    }

    #[test]
    fn at_another_speed_errors_count_in_real_time() {
        assert_eq!(correction(10.0, 10.0, 2.0), Correction::Speed(2.0));
        // Half a second of film is a quarter of a second at double speed.
        assert!(matches!(correction(10.4, 10.0, 2.0), Correction::Speed(s) if s < 2.0));
        assert_eq!(
            correction(10.6, 10.0, 2.0),
            Correction::Seek(10.0 + SEEK_LEAD * 2.0)
        );
        assert!(matches!(correction(10.2, 10.0, 0.5), Correction::Seek(_)));
    }

    #[test]
    fn speed_change_is_limited() {
        assert_eq!(
            correction(10.2, 10.0, 1.0),
            Correction::Speed(1.0 - MAX_SPEED_DEVIATION)
        );
        assert_eq!(
            correction(9.8, 10.0, 1.0),
            Correction::Speed(1.0 + MAX_SPEED_DEVIATION)
        );
    }

    #[test]
    fn large_errors_seek_ahead_of_the_target() {
        assert_eq!(
            correction(15.0, 10.0, 1.0),
            Correction::Seek(10.0 + SEEK_LEAD)
        );
        assert_eq!(
            correction(9.0, 10.0, 1.0),
            Correction::Seek(10.0 + SEEK_LEAD)
        );
    }

    /// Runs the controller against a simulated follower, sampled every 100 ms.
    fn simulate(error: f64, steps: usize) -> Vec<f64> {
        simulate_delayed(error, steps, 0)
    }

    /// Like `simulate`, but a new speed only takes effect `delay` steps later,
    /// the way sound that is already buffered still plays at the old speed.
    fn simulate_delayed(mut error: f64, steps: usize, delay: usize) -> Vec<f64> {
        let tick = 0.1;
        let mut history = Vec::new();
        let mut pending = vec![1.0; delay];
        for _ in 0..steps {
            match correction(error, 0.0, 1.0) {
                Correction::Speed(speed) => {
                    pending.push(speed);
                    error += (pending.remove(0) - 1.0) * tick;
                }
                Correction::Seek(position) => error = position,
            }
            history.push(error);
        }
        history
    }

    #[test]
    fn a_quarter_second_is_closed_within_two_seconds() {
        for start in [0.24, -0.24] {
            let history = simulate(start, 20);
            assert!(history[19].abs() < 0.03, "start {start}: {history:?}");
        }
    }

    #[test]
    fn small_errors_are_corrected_gently() {
        for error in [0.02, -0.02] {
            let Correction::Speed(speed) = correction(error, 0.0, 1.0) else {
                panic!("expected speed")
            };
            assert!((speed - 1.0).abs() < 0.05, "{speed}");
        }
    }

    #[test]
    fn buffered_sound_does_not_make_the_controller_swing() {
        // 200 ms until a speed change is heard.
        for start in [0.24, 0.05, -0.24] {
            let history = simulate_delayed(start, 60, 2);
            let last = history[history.len() - 1];
            assert!(
                last.abs() <= DEADBAND * 1.01,
                "start {start} ended at {last}"
            );
            let sign = start.signum();
            let overshoot = history
                .iter()
                .filter(|e| e.signum() != sign)
                .fold(0.0_f64, |worst, e| worst.max(e.abs()));
            assert!(overshoot < 0.01, "start {start} overshot by {overshoot}");
        }
    }

    #[test]
    fn controller_converges_without_overshoot() {
        for start in [0.2, 0.05, -0.05, -0.2, 3.0] {
            let history = simulate(start, 100);
            let last = history[history.len() - 1];
            assert!(
                last.abs() <= DEADBAND * 1.01,
                "start {start} ended at {last}"
            );
            let sign = history[0].signum();
            assert!(
                history
                    .iter()
                    .all(|e| e.abs() <= DEADBAND || e.signum() == sign),
                "start {start} overshot"
            );
        }
    }
}
