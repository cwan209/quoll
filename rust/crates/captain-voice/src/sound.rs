//! Samples as the microphone gives them, brought to what the speech model takes.

/// Samples a second that the speech model takes, one channel.
pub const RATE: u32 = 16_000;

/// Shorter than this is a key touched by mistake, not speech.
const SHORTEST: usize = RATE as usize * 3 / 10;

/// One channel of several, as their mean.
#[must_use]
pub fn mono(samples: &[f32], channels: usize) -> Vec<f32> {
    if channels < 2 {
        return samples.to_vec();
    }
    #[allow(clippy::cast_precision_loss)] // a handful of channels
    let share = 1. / channels as f32;
    samples
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() * share)
        .collect()
}

/// The same sound at [`RATE`]. Tones the lower rate can't hold are taken out first: they would come
/// back as noise in the speech.
#[must_use]
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)] // positions in a recording of minutes, far inside f64
pub fn at_model_rate(samples: &[f32], rate: u32) -> Vec<f32> {
    /// Zero crossings of the filter to each side.
    const REACH: f64 = 12.;
    if rate == RATE || rate == 0 {
        return samples.to_vec();
    }
    let step = f64::from(rate) / f64::from(RATE);
    // Going up there is nothing to take out.
    let cut = (1. / step).min(1.);
    let half = REACH / cut;
    let len = (samples.len() as f64 / step) as usize;
    (0..len)
        .map(|i| {
            let at = i as f64 * step;
            let from = (at - half).ceil().max(0.) as usize;
            let to = ((at + half) as usize + 1).min(samples.len());
            let (mut sum, mut weights) = (0., 0.);
            for (k, s) in samples.iter().enumerate().take(to).skip(from) {
                let x = k as f64 - at;
                let w = sinc(x * cut) * (0.5 + 0.5 * (std::f64::consts::PI * x / half).cos());
                sum += w * f64::from(*s);
                weights += w;
            }
            if weights.abs() < 1e-9 {
                0.
            } else {
                (sum / weights) as f32
            }
        })
        .collect()
}

/// Where the sample `at` of [`RATE`] is in a recording at `rate`.
#[must_use]
pub fn at_rate(at: usize, rate: u32) -> usize {
    at * rate as usize / RATE as usize
}

/// The middle of the quietest moment in the second half, but not in the last second: the word there
/// may not be over. A recording is cut here with the least harm.
#[must_use]
pub fn quietest(samples: &[f32]) -> usize {
    const MOMENT: usize = RATE as usize / 5;
    let from = samples.len() / 2;
    let upto = samples.len().saturating_sub(RATE as usize).max(from);
    let within = samples.get(from..upto).unwrap_or_default();
    let loud = |m: &[f32]| m.iter().map(|s| s * s).sum::<f32>();
    let moments = within
        .as_chunks::<MOMENT>()
        .0
        .iter()
        .map(|m| loud(m))
        .enumerate();
    let quiet = moments.min_by(|a, b| a.1.total_cmp(&b.1));
    from + quiet.map_or(0, |(nth, _)| nth * MOMENT + MOMENT / 2)
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        return 1.;
    }
    let x = std::f64::consts::PI * x;
    x.sin() / x
}

/// What a recording is worth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Worth {
    Speech,
    TooShort,
    /// Not even the noise every microphone has: macOS gives zeros to an app that may not listen.
    Muted,
}

/// Judges a recording at [`RATE`].
#[must_use]
pub fn worth(samples: &[f32]) -> Worth {
    if samples.len() < SHORTEST {
        Worth::TooShort
    } else if samples.iter().all(|s| s.abs() < 1e-7) {
        Worth::Muted
    } else {
        Worth::Speech
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::cast_precision_loss)]
    fn tone(hz: f32, rate: u32) -> Vec<f32> {
        (0..rate)
            .map(|i| (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin())
            .collect()
    }

    #[allow(clippy::cast_precision_loss)]
    fn loudness(samples: &[f32]) -> f32 {
        let inner = &samples[200..samples.len() - 200];
        (inner.iter().map(|s| s * s).sum::<f32>() / inner.len() as f32).sqrt()
    }

    #[test]
    fn speech_keeps_its_pitch_and_loudness() {
        for rate in [48_000, 44_100, 24_000, 8_000] {
            let got = at_model_rate(&tone(1_000., rate), rate);
            let want = tone(1_000., RATE);
            assert!(got.len().abs_diff(want.len()) <= 1, "{rate}");
            for (a, b) in got.iter().zip(&want).skip(200).take(15_000) {
                assert!((a - b).abs() < 0.02, "{rate}: {a} {b}");
            }
        }
    }

    #[test]
    fn what_the_lower_rate_cannot_hold_does_not_come_back_as_noise() {
        assert!(loudness(&at_model_rate(&tone(12_000., 48_000), 48_000)) < 0.01);
    }

    #[test]
    fn two_channels_become_their_mean() {
        assert_eq!(mono(&[1., 0., 0.5, 0.5], 2), [0.5, 0.5]);
        assert_eq!(mono(&[1., 0.], 1), [1., 0.]);
    }

    #[test]
    fn a_cut_is_made_in_the_pause_and_not_in_the_last_word() {
        let mut said = vec![0.1; 160_000];
        said[100_000..108_000].fill(0.);
        said[156_000..].fill(0.);
        assert!((100_000..108_000).contains(&quietest(&said)));
        assert_eq!(quietest(&[]), 0);
        assert_eq!(at_rate(RATE as usize, 44_100), 44_100);
    }

    #[test]
    fn a_touch_and_a_shut_microphone_are_told_from_speech() {
        assert_eq!(worth(&[0.1; 1_000]), Worth::TooShort);
        assert_eq!(worth(&vec![0.; 16_000]), Worth::Muted);
        assert_eq!(worth(&tone(200., RATE)), Worth::Speech);
    }
}
