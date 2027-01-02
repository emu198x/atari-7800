//! Compare saved states from before and after POKEY 0.1.5.
//!
//! Two parts of a saved POKEY changed on the way from 0.1.2 to 0.1.5. 0.1.4
//! corrected the two short noise tables, which a save carries with it, and
//! 0.1.5 gave the paddle scan one counter in place of eight. [`split`] takes
//! both out, so that every other byte can still be compared.

/// The paddle inputs in a saved state.
#[derive(Debug, PartialEq, Eq)]
pub struct Pots {
    pub targets: [u8; 8],
    pub latches: [u8; 8],
    pub scanning: bool,
}

pub struct Split {
    /// The state without the paddle scan and the two short noise tables.
    pub rest: Vec<u8>,
    pub pots: Pots,
    /// Whether the noise tables are the ones from before 0.1.4.
    pub old_noise: bool,
    /// Where in `rest` they were.
    cut: usize,
}

/// A short noise table as POKEY built it before 0.1.4.
fn old_table(bits: u32, tap: u32) -> Vec<u8> {
    let period = (1_u32 << bits) - 1;
    let mut shift = period;
    (0..period)
        .map(|_| {
            let output = (shift & 1) as u8;
            let feedback = ((shift >> (bits - 1)) ^ (shift >> tap)) & 1;
            shift = (shift >> 1) | (feedback << (bits - 1));
            output
        })
        .collect()
}

/// Both tables as a save holds them, each after its length.
fn saved_tables(old: bool) -> Vec<u8> {
    let digits = |text: &str| text.bytes().map(|digit| digit - b'0').collect();
    let tables: [Vec<u8>; 2] = if old {
        [old_table(4, 2), old_table(5, 2)]
    } else {
        // Avery Lee, "Altirra Hardware Reference Manual", section 5.5.
        [
            digits("000011101100101"),
            digits("0000011100100010101111011010011"),
        ]
    };
    tables
        .iter()
        .flat_map(|table| std::iter::once(table.len() as u8).chain(table.iter().copied()))
        .collect()
}

pub fn split(state: &[u8]) -> Split {
    let find = |old| {
        let tables = saved_tables(old);
        let mut found = (0..state.len()).filter(|&at| state[at..].starts_with(&tables));
        let at = found.next()?;
        assert_eq!(found.next(), None, "one POKEY");
        Some((at, at + tables.len(), old))
    };
    let (tables, end, old_noise) = find(false)
        .or_else(|| find(true))
        .expect("the POKEY's noise tables");
    // A clock count of one to three bytes comes before the tables. All but its
    // last byte have the top bit set.
    let mut clock = tables - 1;
    while state[clock - 1] >= 0x80 {
        clock -= 1;
    }
    assert!(tables - clock <= 3, "a 16-bit clock count");
    let pots = clock - 25;
    let eight = |at: usize| std::array::from_fn(|pot| state[at + pot]);
    Split {
        rest: [&state[..pots], &state[end..]].concat(),
        pots: Pots {
            targets: eight(pots),
            latches: eight(pots + 8),
            scanning: state[clock - 1] != 0,
        },
        old_noise,
        cut: pots,
    }
}

/// Whether two machines differ in nothing but the sound their noise tables
/// gave them: each channel's output bit, and POKEY's part-finished samples and
/// filter. The version byte is skipped.
pub fn same_but_for_noise(now: &Split, then: &Split) -> bool {
    let sound = now.sound_bytes();
    now.rest.len() == then.rest.len()
        && sound == then.sound_bytes()
        && (1..now.rest.len()).all(|at| now.rest[at] == then.rest[at] || sound.contains(&at))
}

/// Changes one byte at a time, all through `now`, and checks that
/// [`same_but_for_noise`] refuses each change. Only the version and the 32
/// bytes of sound may pass.
pub fn assert_other_changes_are_refused(now: &mut Split, then: &Split) {
    let sound = now.sound_bytes();
    assert_eq!(sound.len(), 32);
    let near = now.cut - 64..now.cut + 64;
    for at in (1..now.rest.len()).step_by(4099).chain(near) {
        if !sound.contains(&at) {
            now.rest[at] ^= 1;
            assert!(!same_but_for_noise(now, then), "byte {at} of the state");
            now.rest[at] ^= 1;
        }
    }
}

impl Split {
    fn sound_bytes(&self) -> Vec<usize> {
        let after = |at: usize| {
            at + 1
                + self.rest[at..]
                    .iter()
                    .take_while(|&&byte| byte >= 0x80)
                    .count()
        };
        // Sixteen bytes of registers and the last channel's filter bit end at
        // the cut. Each channel takes five bytes while its divider is small
        // and the serial port is idle, as in the recordings.
        let outputs = (0..4).map(|channel| self.cut - 18 - 5 * channel);
        // From the cut: two long noise tables with their lengths, the noise
        // clock, two one-byte delays and the base divider. Then the five sums,
        // two sample clocks and the two filter terms.
        let long_tables = 2 + 511 + 3 + 131_071;
        let sums = after(after(self.cut + long_tables) + 2);
        let filter = after(after(sums + 20));
        outputs
            .chain(sums..sums + 20)
            .chain(filter..filter + 8)
            .collect()
    }
}

/// A recording from before the keyboard scanner, as the releases that had the
/// scanner saved the same machine: with one more byte in the POKEY, for no
/// scanner attached. `current` is a later save of the same machine, which
/// shows where the byte goes.
pub fn with_unattached_scanner(recorded: &[u8], current: &[u8], version: u8) -> Vec<u8> {
    let at = (1..recorded.len())
        .find(|&at| recorded[at] != current[at])
        .expect("the scanner byte");
    assert_eq!(current[at], 0, "no scanner attached");
    let mut save = recorded.to_vec();
    save.insert(at, 0);
    save[0] = version;
    save
}
