//! What the vibration motor is given to play: a click's and the ticks'
//! samples, made for the frequency the motor swings at, and the share of
//! the full strength the slider gives.

use skyward_config::Strength;
use std::f32::consts::{FRAC_PI_2, TAU};

/// The rate a made click's samples are played at, the lowest the driver
/// takes: some fifty samples to each swing of the motor.
pub(crate) const RATE: u32 = 8000;

/// A made click: swings at the motor's resonant frequency under an
/// envelope that snaps up, holds near full, then eases down — a firm key
/// press with enough body to feel, not a tap or a ring.
const CLICK_SWINGS: f32 = 10.0;
/// The click lasts about this many milliseconds: long enough to read as
/// a deliberate press, short enough not to buzz.
const CLICK_MS: f32 = 50.0;
/// The share of the click spent rising to full.
const CLICK_ATTACK: f32 = 0.12;
/// The share of the click spent falling from full, after a hold at full
/// drive so the motor actually bites.
const CLICK_FALL: f32 = 0.35;
/// The ticks of the screen going off by the power key, as the phone's own
/// system plays them on the 17 Ultra, whose motor swings at [`TICKS_HZ`]:
/// two crisp ticks, the second lighter, each six half-swings at about one
/// and a half times the motor's frequency. Each half-swing of a tick is its
/// start, peak and end in milliseconds, its signed share of the full, and
/// how it rises to its peak and falls from it: as a quarter of a sine
/// raised to that power, 1 crossing zero at its steepest, higher powers
/// setting off and dying away more gently. Each of the ticks is when it
/// starts, in milliseconds, and its share of the tick in full. For another
/// motor the times go in proportion. They are made at [`TICKS_RATE`].
const TICKS_HZ: f32 = 172.7;
const TICK: [(f32, f32, f32, f32, f32, f32); 6] = [
    (0.125, 1.717, 2.375, 0.531, 2.6, 1.0),
    (2.375, 3.45, 4.5, -1.0, 1.1, 1.0),
    (4.5, 5.448, 6.375, 0.913, 1.0, 1.0),
    (6.375, 7.227, 8.063, -0.801, 1.0, 1.0),
    (8.063, 9.029, 10.025, 0.935, 1.0, 1.1),
    (10.025, 10.671, 12.167, -0.508, 1.0, 2.3),
];
const TICKS: [(f32, f32); 2] = [(0.0, 1.0), (55.125, 0.79)];
pub(crate) const TICKS_RATE: u32 = 24000;

/// The share of the click's full strength at the slider's `position`.
pub(crate) fn share(strength: &Strength, position: f32) -> f32 {
    strength.lightest * (strength.strongest / strength.lightest).powf(position.clamp(0.0, 1.0))
}

/// The stock Cirrus HAL interpolates directly between its gain limits.
pub(crate) fn linear_share(strength: &Strength, position: f32) -> f32 {
    strength.lightest + (strength.strongest - strength.lightest) * position.clamp(0.0, 1.0)
}

/// `samples` each made `share` of itself, for a driver that is given the
/// strength in the samples it plays.
pub(crate) fn scaled(samples: &[i8], share: f32) -> Vec<i8> {
    samples.iter().map(|&sample| (f32::from(sample) * share).round() as i8).collect()
}

/// A click's samples at [`RATE`] for a motor that swings at `hz`: swings
/// at that frequency under a fast-attack, long-fall envelope, as a
/// volume key's click feels against the finger. The peak is scaled back
/// to full scale so the envelope shapes the click without making the
/// whole thing quieter than the driver can play.
pub(crate) fn made(hz: f32) -> Vec<i8> {
    let at_swings = |swings: f32| (swings * RATE as f32 / hz).round() as usize;
    let by_ms = ((CLICK_MS * RATE as f32) / 1000.0).round() as usize;
    let n = at_swings(CLICK_SWINGS).min(by_ms).max(2);
    let mut samples: Vec<i8> = (0..n)
        .map(|i| {
            let u = i as f32 / (n - 1) as f32;
            let envelope = if u < CLICK_ATTACK {
                (FRAC_PI_2 * (u / CLICK_ATTACK)).sin()
            } else if u < 1.0 - CLICK_FALL {
                1.0
            } else {
                let d = (u - (1.0 - CLICK_FALL)) / CLICK_FALL;
                (1.0 - d).powf(1.4)
            };
            let wave = (TAU * hz * i as f32 / RATE as f32).sin();
            (envelope * wave * f32::from(i8::MAX)).round() as i8
        })
        .collect();
    // The envelope keeps the peak short of full; lift the whole shape so
    // the loudest sample is as far as the samples go.
    if let Some(peak) = samples.iter().map(|&s| s.unsigned_abs()).max()
        && peak > 0
        && peak < i8::MAX as u8
    {
        let k = f32::from(i8::MAX) / f32::from(peak);
        for s in &mut samples {
            *s = (f32::from(*s) * k).round() as i8;
        }
    }
    samples
}

/// The ticks at [`TICKS_RATE`] for a motor that swings at `hz`, still
/// between them.
pub(crate) fn ticks(hz: f32) -> Vec<i8> {
    let scale = TICKS_HZ / hz;
    let at = |ms: f32| (ms * scale * TICKS_RATE as f32 / 1000.0).round() as usize;
    let (last, _) = TICKS[TICKS.len() - 1];
    let mut samples = vec![0i8; at(last + TICK[TICK.len() - 1].2)];
    for (offset, strength) in TICKS {
        for (start, peak, end, share, rise, fall) in TICK {
            let (start, peak, end) = (start + offset, peak + offset, end + offset);
            for (i, sample) in samples.iter_mut().enumerate().take(at(end)).skip(at(start)) {
                let t = i as f32 * 1000.0 / TICKS_RATE as f32 / scale;
                let (way, power) = if t < peak { ((t - start) / (peak - start), rise) } else { ((end - t) / (end - peak), fall) };
                let k = (FRAC_PI_2 * way.clamp(0.0, 1.0)).sin().powf(power);
                *sample = (strength * share * k * f32::from(i8::MAX)).round() as i8;
            }
        }
    }
    samples
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_made_click_rises_fast_and_falls_slow_like_a_key_press() {
        let samples = made(172.4);
        assert!(samples.len() >= 2);
        assert_eq!(samples[0], 0, "it starts still");
        assert_eq!(*samples.last().unwrap(), 0, "it ends still");
        let peak = samples.iter().copied().map(i8::unsigned_abs).max().unwrap();
        assert!(peak > 100, "it still drives the motor in the middle: {peak}");
        // Peak sits early-ish: short attack, a hold, then a fall.
        let at = samples.iter().position(|&s| s.unsigned_abs() == peak).unwrap();
        assert!(at * 2 < samples.len(), "the peak is in the first half: {at}/{}", samples.len());
        // Duration is that of a key press, not a tick or a buzz.
        let ms = samples.len() as f32 * 1000.0 / RATE as f32;
        assert!((40.0..60.0).contains(&ms), "click lasts {ms:.1} ms");
        let mut rose = false;
        let mut fell = false;
        for w in samples.windows(2) {
            let (a, b) = (w[0].unsigned_abs(), w[1].unsigned_abs());
            if b > a + 8 {
                rose = true;
            }
            if rose && b + 8 < a {
                fell = true;
            }
        }
        assert!(rose && fell, "it rises then falls under the envelope");
    }

    #[test]
    fn the_screen_going_off_ticks_twice_crisply_the_second_lighter() {
        let at = |ms: f32| (ms * TICKS_RATE as f32 / 1000.0).round() as usize;
        let samples = ticks(TICKS_HZ);
        let (first, second) = (&samples[..at(12.167)], &samples[at(55.125)..]);
        assert_eq!(samples.len(), at(55.125 + 12.167));
        assert!(samples[at(12.167)..at(55.125)].iter().all(|&s| s == 0), "still between");
        let halves = |s: &[i8]| 1 + s.iter().filter(|&&s| s != 0).map(|&s| s > 0).collect::<Vec<_>>().windows(2).filter(|w| w[0] != w[1]).count();
        assert_eq!((halves(first), halves(second)), (6, 6), "six half-swings each");
        let motor = TICKS_RATE as f32 / TICKS_HZ / 2.0;
        assert!((at(12.167 - 0.125) as f32 / 6.0) < motor, "each quicker than the motor's own");
        assert_eq!(first.iter().min(), Some(&-i8::MAX), "the first swings to the full");
        for (i, (&a, &b)) in first.iter().zip(second).enumerate() {
            assert!((f32::from(a) * 0.79 - f32::from(b)).abs() <= 1.0, "the second is the first at 0.79: {a} and {b} at {i}");
        }
        assert_eq!(ticks(TICKS_HZ * 2.0).len(), samples.len().div_ceil(2), "a motor twice as quick ticks in half the time");
    }

    #[test]
    fn the_slider_spans_the_strengths_each_step_the_same_factor() {
        let s = Strength { lightest: 0.25, strongest: 1.0 };
        assert_eq!((share(&s, 0.0), share(&s, 1.0)), (0.25, 1.0));
        assert!((share(&s, 0.5) - 0.5).abs() < 1e-6);
        assert!((share(&s, 0.25) / share(&s, 0.0) - share(&s, 1.0) / share(&s, 0.75)).abs() < 1e-6, "each step the same factor");
        assert_eq!((share(&s, -1.0), share(&s, 2.0)), (0.25, 1.0), "no further than its ends");
    }

    #[test]
    fn the_cirrus_slider_spans_the_stock_gain_range_linearly() {
        let strength = Strength { lightest: 0.34, strongest: 1.0 };
        let gain = |position| (linear_share(&strength, position) * 100.0).round() as i32;
        assert_eq!([-1.0, 0.0, 0.5, 1.0, 2.0].map(gain), [34, 34, 67, 100, 100]);
    }

    #[test]
    fn samples_made_a_share_of_themselves_swing_the_same_way_less_far() {
        let click = made(172.4);
        assert_eq!(scaled(&click, 1.0), click, "the whole of them is as they were made");
        assert!(scaled(&click, 0.0).iter().all(|&s| s == 0), "none of them is still");
        let s = Strength { lightest: 0.15, strongest: 1.0 };
        let peaks: Vec<i8> = [0.0, 0.5, 1.0]
            .iter()
            .map(|&position| scaled(&click, share(&s, position)).iter().map(|&s| s.unsigned_abs()).max().unwrap() as i8)
            .collect();
        let full = click.iter().map(|&s| s.unsigned_abs()).max().unwrap() as i8;
        assert_eq!(peaks[2], full, "the slider's top is the click as made");
        assert!(peaks[0] < peaks[1] && peaks[1] < peaks[2], "the slider's ends and its middle: {peaks:?}");
        for (&was, &now) in click.iter().zip(&scaled(&click, 0.415)) {
            assert!(now.unsigned_abs() <= was.unsigned_abs() && (now == 0 || now.signum() == was.signum()), "{was} became {now}");
        }
        let ticking = ticks(TICKS_HZ);
        assert!(ticking.iter().zip(&scaled(&ticking, 0.415)).all(|(&was, &now)| was != 0 || now == 0), "still between the ticks");
    }
}
