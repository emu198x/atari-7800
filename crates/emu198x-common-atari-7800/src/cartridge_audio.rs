//! Mixing a cartridge's POKEY with the console's TIA.
//!
//! The console joins the two passively. The cartridge connector's audio pin
//! reaches the audio line through C10 and R5, the TIA through C14 and R6, so
//! each counts in proportion to the other's resistor and neither can clip:
//!
//! | Board | R5, cartridge | R6, TIA | Cartridge's share |
//! |---|---|---|---|
//! | NTSC, Atari drawing C025231-001 rev. A, 1984 | 6.8 k | 18 k | 0.73 |
//! | PAL, Atari Japan drawing C070854 rev. 2, 1986 | 6.8 k | 6.8 k | 0.50 |
//!
//! Three things are assumed, because no source found gives them: that a POKEY
//! at full volume swings the pin as far as the TIA does, that both chips pull
//! the same way, and that the coupling capacitors' bass loss, which depends on
//! the modulator's input, is small.

use crate::Atari7800Region;
use serde::{Deserialize, Serialize};

/// The TIA's level, averaged over the interval of each POKEY output sample.
///
/// The TIA changes level only at its audio clocks, so its output is a held
/// level, not a sampled wave. Averaging that over the POKEY's own intervals
/// puts both chips on one timeline without interpolating.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CartridgeAudioMixer {
    tia_level: f32,
    sum: f64,
    clocks: u32,
    #[serde(skip)]
    tia: Vec<f32>,
}

impl CartridgeAudioMixer {
    /// The TIA has moved to a new level, held until the next call.
    pub(crate) fn set_tia_level(&mut self, level: f32) {
        self.tia_level = level;
    }

    /// Count one oscillator period of the held level.
    pub(crate) fn tick(&mut self) {
        self.sum += f64::from(self.tia_level);
        self.clocks += 1;
    }

    /// The POKEY has finished an output sample, so finish the TIA's as well.
    pub(crate) fn end_sample(&mut self) {
        self.tia.push((self.sum / f64::from(self.clocks)) as f32);
        self.sum = 0.0;
        self.clocks = 0;
    }

    /// Forget finished TIA samples whose POKEY samples have been taken.
    pub(crate) fn discard(&mut self) {
        self.tia.clear();
    }

    /// Mix finished samples, given the POKEY's for the same intervals.
    pub(crate) fn mix(&mut self, region: Atari7800Region, mut pokey: Vec<f32>) -> Vec<f32> {
        debug_assert_eq!(self.tia.len(), pokey.len());
        let share = cartridge_share(region);
        for (sample, tia) in pokey.iter_mut().zip(self.tia.drain(..)) {
            *sample = share * *sample + (1.0 - share) * tia;
        }
        pokey
    }
}

/// How much of the audio line the cartridge's pin sets, from 0 to 1.
fn cartridge_share(region: Atari7800Region) -> f32 {
    let (cartridge_kohm, tia_kohm) = match region {
        Atari7800Region::Ntsc => (6.8, 18.0),
        Atari7800Region::Pal => (6.8, 6.8),
    };
    tia_kohm / (cartridge_kohm + tia_kohm)
}
