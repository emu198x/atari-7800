//! Atari 7800 cartridge handling.
//!
//! A78 images are configured from their header. Headerless dumps retain a
//! size-based fallback for flat ROM and the original SuperGame mapper.
//!
//! I found no published hardware document for the Absolute and Activision
//! boards. Their banks are where independent implementations agree; the
//! README's Uncertainties say where those differ.

use serde::{Deserialize, Serialize};

const HEADER_LEN: usize = 128;
const MAGIC: &[u8; 9] = b"ATARI7800";

const BANK_LEN: usize = 0x4000;
const ABSOLUTE_LEN: usize = 4 * BANK_LEN;
const ACTIVISION_LEN: usize = 8 * BANK_LEN;
const SUPERGAME_LEN: usize = 8 * BANK_LEN;
/// A SuperGame with a ninth bank, fixed at `$4000` and first in the image:
/// *Alien Brigade* and *Crossbow*.
const NINE_BANK_LEN: usize = 9 * BANK_LEN;

/// Saved states hold a variant's position, so new variants go at the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum BankingScheme {
    Flat {
        base: u16,
    },
    SuperGame {
        option: SuperGameOption,
    },
    /// *F-18 Hornet*: 64 KB. One of the first two 16 KB banks at `$4000`,
    /// chosen by writing 1 or 2 to `$8000`; the other 32 KB is fixed above it.
    Absolute,
    /// *Double Dragon* and *Rampage*: 128 KB. One of eight 16 KB banks at
    /// `$A000-$DFFF`, chosen by address lines A0-A2 of a write to
    /// `$FF80-$FF8F`. Bank 6 is fixed at `$4000`, and bank 7 fills
    /// `$8000-$9FFF` and `$E000-$FFFF`.
    Activision {
        halves: HalfOrder,
    },
}

/// How a 128 KB Activision image orders the two 8 KB halves of each bank.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum HalfOrder {
    /// The usual A78 file: the half seen where A13 is high comes first.
    HighFirst,
    /// The order in the cartridge's own ROM chip, as A13 selects it.
    AsInChip,
}

/// What a SuperGame cartridge has at `$4000`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum SuperGameOption {
    /// The header names nothing. The last bank but one answers, unless the
    /// cartridge's POKEY is there. With nothing in this window *Scrapyard Dog*
    /// and *Meltdown* show a black screen, and *Sentinel* has white blocks for
    /// its lettering.
    None,
    Ram16K,
    /// The first bank, which is a ninth one in a [`NINE_BANK_LEN`] image.
    ExRom,
    /// The last bank but one.
    ExFix,
}

/// Address at which the A78 header says the cartridge's POKEY is decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PokeyLocation {
    Addr0440,
    Addr0450,
    Addr0800,
    Addr4000,
}

impl PokeyLocation {
    #[must_use]
    pub const fn base(self) -> u16 {
        match self {
            Self::Addr0440 => 0x0440,
            Self::Addr0450 => 0x0450,
            Self::Addr0800 => 0x0800,
            Self::Addr4000 => 0x4000,
        }
    }
}

#[derive(Clone, Copy)]
struct Header {
    rom_size: usize,
    mapper: u8,
    options: u8,
    pokey: Option<PokeyLocation>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Cartridge {
    rom: Vec<u8>,
    banking: BankingScheme,
    bank: usize,
    ram: Vec<u8>,
    pokey: Option<PokeyLocation>,
}

impl Cartridge {
    pub(crate) fn cold_boot(&self) -> Self {
        Self {
            rom: self.rom.clone(),
            banking: self.banking,
            bank: 0,
            ram: vec![0; self.ram.len()],
            pokey: self.pokey,
        }
    }

    pub fn from_rom(data: &[u8]) -> Result<Self, String> {
        let (body, header) = match parse_header(data)? {
            Some((header, body)) => (body, Some(header)),
            None => (data, None),
        };
        let (banking, ram_size, pokey) = if let Some(header) = header {
            if header.rom_size != body.len() {
                return Err(format!(
                    "A78 header declares {} ROM bytes, file contains {}",
                    header.rom_size,
                    body.len()
                ));
            }
            let (banking, ram_size) = layout_from_header(header)?;
            (banking, ram_size, header.pokey)
        } else {
            (layout_from_size(body.len())?, 0, None)
        };

        let capacity = match banking {
            BankingScheme::Flat { base } => 0x1_0000 - usize::from(base),
            BankingScheme::SuperGame {
                option: SuperGameOption::ExRom,
            } if body.len() == NINE_BANK_LEN => NINE_BANK_LEN,
            BankingScheme::SuperGame { .. } => SUPERGAME_LEN,
            BankingScheme::Absolute => ABSOLUTE_LEN,
            BankingScheme::Activision { .. } => ACTIVISION_LEN,
        };
        if body.len() > capacity {
            return Err(format!(
                "SuperGame cartridges over {capacity} ROM bytes are not yet supported, got {}",
                body.len()
            ));
        }
        let banking = match banking {
            BankingScheme::Activision { .. } => BankingScheme::Activision {
                halves: activision_half_order(body),
            },
            other => other,
        };
        let mut rom = vec![0xFF; capacity];
        let start = if matches!(banking, BankingScheme::Flat { .. }) {
            capacity - body.len()
        } else {
            0
        };
        rom[start..start + body.len()].copy_from_slice(body);
        if matches!(banking, BankingScheme::SuperGame { .. })
            && body.len() >= BANK_LEN
            && body.len().is_power_of_two()
        {
            // A smaller ROM leaves the upper bank lines unconnected, so it
            // repeats and its last bank is still the fixed one.
            for copy in rom.chunks_exact_mut(body.len()) {
                copy.copy_from_slice(body);
            }
        }
        Ok(Self {
            rom,
            banking,
            bank: 0,
            ram: vec![0; ram_size],
            pokey,
        })
    }

    /// Whether this reads the same as an empty slot.
    pub(crate) fn is_blank(&self) -> bool {
        matches!(self.banking, BankingScheme::Flat { .. })
            && self.pokey.is_none()
            && self.rom.iter().all(|&byte| byte == 0xFF)
    }

    #[must_use]
    pub const fn pokey_location(&self) -> Option<PokeyLocation> {
        self.pokey
    }

    /// The eight switched banks follow the one fixed at `$4000`, if there is a
    /// ninth.
    fn first_switched_bank(&self) -> usize {
        usize::from(self.rom.len() == NINE_BANK_LEN)
    }

    pub fn read(&self, addr: u16) -> u8 {
        match self.banking {
            BankingScheme::Flat { base } => {
                if addr < base {
                    0xFF
                } else {
                    self.rom
                        .get((addr - base) as usize)
                        .copied()
                        .unwrap_or(0xFF)
                }
            }
            BankingScheme::SuperGame { option } => {
                let bank = match addr {
                    0xC000.. => self.first_switched_bank() + 7,
                    0x8000.. => self.first_switched_bank() + self.bank,
                    0x4000.. => match option {
                        SuperGameOption::Ram16K => return self.ram[usize::from(addr) - 0x4000],
                        SuperGameOption::None if self.pokey == Some(PokeyLocation::Addr4000) => {
                            return 0xFF;
                        }
                        SuperGameOption::None | SuperGameOption::ExFix => 6,
                        SuperGameOption::ExRom => 0,
                    },
                    _ => return 0xFF,
                };
                let offset = bank * BANK_LEN + usize::from(addr & 0x3FFF);
                self.rom.get(offset).copied().unwrap_or(0xFF)
            }
            BankingScheme::Absolute => {
                let offset = match addr {
                    0x4000..=0x7FFF => self.bank * BANK_LEN + usize::from(addr & 0x3FFF),
                    0x8000..=0xFFFF => usize::from(addr),
                    _ => return 0xFF,
                };
                self.rom.get(offset).copied().unwrap_or(0xFF)
            }
            BankingScheme::Activision { halves } => {
                if addr < 0x4000 {
                    return 0xFF;
                }
                self.rom
                    .get(activision_offset(addr, self.bank, halves))
                    .copied()
                    .unwrap_or(0xFF)
            }
        }
    }

    pub fn write(&mut self, addr: u16, value: u8) {
        match self.banking {
            BankingScheme::Flat { .. } => {}
            BankingScheme::SuperGame { option } => {
                if (0x8000..0xC000).contains(&addr) {
                    self.bank = (value as usize) & 7;
                } else if option == SuperGameOption::Ram16K && (0x4000..0x8000).contains(&addr) {
                    self.ram[addr as usize - 0x4000] = value;
                }
            }
            BankingScheme::Absolute => {
                if addr == 0x8000 && matches!(value, 1 | 2) {
                    self.bank = usize::from(value - 1);
                }
            }
            BankingScheme::Activision { .. } => {
                if (0xFF80..=0xFF8F).contains(&addr) {
                    self.bank = usize::from(addr & 7);
                }
            }
        }
    }
}

/// Where an Activision cartridge's ROM image holds the byte seen at `addr`.
fn activision_offset(addr: u16, bank: usize, halves: HalfOrder) -> usize {
    let bank = match addr {
        0x4000..=0x7FFF => 6,
        0xA000..=0xDFFF => bank,
        _ => 7,
    };
    let in_chip = bank * BANK_LEN + usize::from(addr & 0x3FFF);
    match halves {
        HalfOrder::AsInChip => in_chip,
        HalfOrder::HighFirst => in_chip ^ 0x2000,
    }
}

/// Tell the two orders apart by the cartridge's own signature, which only the
/// right one puts at the top of memory. An image with no signature, or two,
/// gets the usual file order.
fn activision_half_order(rom: &[u8]) -> HalfOrder {
    let signed = |halves| {
        let byte = |addr| {
            rom.get(activision_offset(addr, 0, halves))
                .copied()
                .unwrap_or(0xFF)
        };
        has_cartridge_signature(byte(0xFFF8), byte(0xFFF9), byte(0xFFFD))
    };
    if signed(HalfOrder::AsInChip) && !signed(HalfOrder::HighFirst) {
        HalfOrder::AsInChip
    } else {
        HalfOrder::HighFirst
    }
}

/// The test the console's NTSC BIOS (Atari, 1984) makes at `$F42D` before it
/// starts a 7800 cartridge: `$FFF8` has its top four bits set, and `$FFF9`
/// holds 3 or 7 below the page number where the ROM starts, which is at least
/// `$40` and not above the reset vector. The BIOS also tests a region bit in
/// `$FFF8`, left out here because either console may be given the image.
fn has_cartridge_signature(fff8: u8, fff9: u8, reset_page: u8) -> bool {
    let first_page = fff9 & 0xF0;
    fff8 & 0xF0 == 0xF0 && fff9 & 0x0B == 0x03 && first_page >= 0x40 && first_page <= reset_page
}

fn parse_header(data: &[u8]) -> Result<Option<(Header, &[u8])>, String> {
    if data.len() < HEADER_LEN || data.get(1..10) != Some(MAGIC.as_slice()) {
        return Ok(None);
    }
    let version = data[0];
    if !(1..=4).contains(&version) {
        return Err(format!("Unsupported A78 header version: {version}"));
    }
    let rom_size = u32::from_be_bytes([data[49], data[50], data[51], data[52]]) as usize;
    let legacy = u16::from_be_bytes([data[53], data[54]]);
    let (mapper, options, pokey) = if version >= 4 {
        let audio = u16::from_be_bytes([data[66], data[67]]);
        let pokey = decode_pokey(audio & 7, true)?;
        if audio & !7 != 0 {
            let named = named_bits(
                audio,
                &[
                    (0x0008, "a YM2151"),
                    (0x0010, "COVOX audio"),
                    (0x0020, "ADPCM audio"),
                ],
            );
            return Err(format!(
                "A78 cartridges with {named} are not yet supported (audio ${audio:04X})"
            ));
        }
        (data[64], data[65], pokey)
    } else {
        let mapper = legacy_mapper(legacy, rom_size)?;
        let options = legacy_options(if matches!(mapper, 2 | 3) {
            // Neither board has a SuperGame's choice of what to put at $4000.
            legacy & !(0x0004 | 0x0008 | 0x0010)
        } else {
            legacy
        })?;
        let selector = match legacy & (0x0001 | 0x0040 | 0x0400 | 0x8000) {
            0 => 0,
            0x0400 => 1,
            0x0040 => 2,
            0x8000 => 4,
            0x0001 => 5,
            _ => 3,
        };
        (mapper, options, decode_pokey(selector, false)?)
    };
    Ok(Some((
        Header {
            rom_size,
            mapper,
            options,
            pokey,
        },
        &data[HEADER_LEN..],
    )))
}

fn decode_pokey(selector: u16, v4: bool) -> Result<Option<PokeyLocation>, String> {
    match selector {
        0 => Ok(None),
        1 => Ok(Some(PokeyLocation::Addr0440)),
        2 => Ok(Some(PokeyLocation::Addr0450)),
        4 => Ok(Some(PokeyLocation::Addr0800)),
        5 => Ok(Some(PokeyLocation::Addr4000)),
        3 if v4 => Err("Dual-POKEY A78 cartridges are not yet supported".into()),
        3 => Err("Multiple POKEY locations in A78 header are not supported".into()),
        value => Err(format!("Unknown A78 POKEY selector: {value}")),
    }
}

/// The names of the header bits that are set, for an error message.
fn named_bits(bits: u16, names: &[(u16, &str)]) -> String {
    let named: Vec<&str> = names
        .iter()
        .filter_map(|&(bit, name)| (bits & bit != 0).then_some(name))
        .collect();
    if named.is_empty() {
        "unknown features".into()
    } else {
        named.join(" and ")
    }
}

/// What a version 4 header's mapper options ask for at `$4000`.
const fn option_name(options: u8) -> &'static str {
    if options & 0x80 != 0 {
        return "bankset ROM";
    }
    match options {
        1 => "16 KB RAM at $4000",
        2 => "8 KB EXRAM/A8 at $4000",
        3 => "32 KB EXRAM/M2 at $4000",
        4 => "extra ROM at $4000",
        5 => "a fixed bank at $4000",
        6 => "32 KB EXRAM/X2 at $4000",
        _ => "unknown mapper options",
    }
}

/// The version 4 mapper number for an older header's cartridge type.
///
/// Bit 8 is Activision and bit 9 Absolute in the A78 header specification
/// (8BitDev.org Atari 7800 Development Wiki, revision of 20 January 2024).
/// Some software has read them the other way round. The boards differ in size,
/// so the size settles it for an image labelled the old way.
fn legacy_mapper(flags: u16, rom_size: usize) -> Result<u8, String> {
    match (flags & 0x0300, rom_size) {
        (0x0300, _) => Err("A78 header asks for both Activision and Absolute banking".into()),
        (0x0100, ABSOLUTE_LEN) => Ok(3),
        (0x0200, ACTIVISION_LEN) => Ok(2),
        (0x0100, _) => Ok(2),
        (0x0200, _) => Ok(3),
        _ if flags & 0x0002 != 0 => Ok(1),
        _ if flags & 0x1000 != 0 => Ok(4),
        _ => Ok(0),
    }
}

fn legacy_options(flags: u16) -> Result<u8, String> {
    if flags & (0x0020 | 0x0080 | 0x2000 | 0x4000) != 0 {
        let named = named_bits(
            flags,
            &[
                (0x0020, "banked RAM"),
                (0x0080, "mirror RAM at $4000"),
                (0x2000, "bankset ROM"),
                (0x4000, "HALT-banked RAM"),
            ],
        );
        return Err(format!("A78 cartridges with {named} are not yet supported"));
    }
    match flags & (0x0004 | 0x0008 | 0x0010) {
        0 => Ok(0),
        0x0004 => Ok(1),
        0x0008 => Ok(4),
        0x0010 => Ok(5),
        _ => Err(format!("Conflicting A78 mapper options: ${flags:04X}")),
    }
}

fn layout_from_header(header: Header) -> Result<(BankingScheme, usize), String> {
    match header.mapper {
        0 if header.options == 0 => Ok((layout_from_size(header.rom_size)?, 0)),
        0 => Err(format!(
            "Unbanked A78 cartridges with {} are not yet supported",
            option_name(header.options)
        )),
        1 => {
            let (option, ram_size) = match header.options {
                0 => (SuperGameOption::None, 0),
                1 => (SuperGameOption::Ram16K, 0x4000),
                4 => (SuperGameOption::ExRom, 0),
                5 => (SuperGameOption::ExFix, 0),
                options => {
                    return Err(format!(
                        "SuperGame cartridges with {} are not yet supported",
                        option_name(options)
                    ));
                }
            };
            Ok((BankingScheme::SuperGame { option }, ram_size))
        }
        2 => fixed_size_layout(
            header,
            "Activision",
            ACTIVISION_LEN,
            BankingScheme::Activision {
                halves: HalfOrder::HighFirst,
            },
        ),
        3 => fixed_size_layout(header, "Absolute", ABSOLUTE_LEN, BankingScheme::Absolute),
        4 => Err("A78 Souper cartridges are not yet supported".into()),
        mapper => Err(format!("Unknown A78 mapper: {mapper}")),
    }
}

/// A board that comes in one size, with no choice of what sits at `$4000`.
fn fixed_size_layout(
    header: Header,
    name: &str,
    size: usize,
    banking: BankingScheme,
) -> Result<(BankingScheme, usize), String> {
    if header.options != 0 {
        return Err(format!(
            "Unsupported A78 {name} mapper options: ${:02X}",
            header.options
        ));
    }
    if header.rom_size != size {
        return Err(format!(
            "{name} cartridges hold {size} ROM bytes, got {}",
            header.rom_size
        ));
    }
    Ok((banking, 0))
}

fn layout_from_size(size: usize) -> Result<BankingScheme, String> {
    match size {
        0..=16_384 => Ok(BankingScheme::Flat { base: 0xC000 }),
        16_385..=32_768 => Ok(BankingScheme::Flat { base: 0x8000 }),
        32_769..=49_152 => Ok(BankingScheme::Flat { base: 0x4000 }),
        49_153..=131_072 => Ok(BankingScheme::SuperGame {
            option: SuperGameOption::ExFix,
        }),
        NINE_BANK_LEN => Ok(BankingScheme::SuperGame {
            option: SuperGameOption::ExRom,
        }),
        other => Err(format!("Unsupported cartridge size: {other} bytes")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a78(version: u8, rom: &[u8], legacy: u16, mapper: u8, options: u8, audio: u16) -> Vec<u8> {
        let mut image = vec![0; HEADER_LEN];
        image[0] = version;
        image[1..10].copy_from_slice(MAGIC);
        image[49..53].copy_from_slice(&(rom.len() as u32).to_be_bytes());
        image[53..55].copy_from_slice(&legacy.to_be_bytes());
        image[64] = mapper;
        image[65] = options;
        image[66..68].copy_from_slice(&audio.to_be_bytes());
        image.extend_from_slice(rom);
        image
    }

    #[test]
    fn headerless_sizes_select_legacy_layouts() {
        assert_eq!(
            Cartridge::from_rom(&vec![0; 16_384])
                .expect("16K cart")
                .banking,
            BankingScheme::Flat { base: 0xC000 }
        );
        assert_eq!(
            Cartridge::from_rom(&vec![0; 32_768])
                .expect("32K cart")
                .banking,
            BankingScheme::Flat { base: 0x8000 }
        );
        assert!(matches!(
            Cartridge::from_rom(&vec![0; 131_072])
                .expect("128K cart")
                .banking,
            BankingScheme::SuperGame { .. }
        ));
    }

    #[test]
    fn canonical_a78_magic_is_stripped() {
        let mut rom = vec![0; 32_768];
        rom[0] = 0x42;
        let cart = Cartridge::from_rom(&a78(3, &rom, 0, 0, 0, 0)).expect("A78 cart");
        assert_eq!(cart.read(0x8000), 0x42);
    }

    #[test]
    fn v3_supergame_ram_is_selected_and_writable() {
        let image = a78(3, &vec![0; 131_072], 0x0006, 0, 0, 0);
        let mut cart = Cartridge::from_rom(&image).expect("SuperGame RAM cart");
        cart.write(0x4000, 0xA5);
        assert_eq!(cart.read(0x4000), 0xA5);
    }

    #[test]
    fn v4_fields_override_v3_fields() {
        let cart = Cartridge::from_rom(&a78(4, &vec![0; 131_072], 0, 1, 5, 1)).expect("v4 cart");
        assert_eq!(
            cart.banking,
            BankingScheme::SuperGame {
                option: SuperGameOption::ExFix
            }
        );
        assert_eq!(cart.pokey_location(), Some(PokeyLocation::Addr0440));
    }

    #[test]
    fn declared_size_must_match_payload() {
        let mut image = a78(3, &vec![0; 32_768], 0, 0, 0, 0);
        image[51] -= 1;
        assert!(
            Cartridge::from_rom(&image)
                .expect_err("size mismatch should fail")
                .contains("declares")
        );
    }

    /// A ROM whose every 8 KB block holds its own number.
    fn numbered(len: usize) -> Vec<u8> {
        (0..len).map(|offset| (offset >> 13) as u8).collect()
    }

    /// The block number at both ends of each 8 KB window from `$4000`.
    fn windows(cart: &Cartridge) -> [u8; 6] {
        std::array::from_fn(|window| {
            let base = 0x4000 + 0x2000 * window as u16;
            let first = cart.read(base);
            assert_eq!(first, cart.read(base + 0x1FFF), "window ${base:04X}");
            first
        })
    }

    #[test]
    fn unsupported_boards_are_refused_by_name() {
        for (version, legacy, mapper, options, name) in [
            (3, 0x1000, 0, 0, "Souper"),
            (4, 0, 4, 0, "Souper"),
            (3, 0x0022, 0, 0, "banked RAM"),
            (3, 0x0080, 0, 0, "mirror RAM"),
            (3, 0x2000, 0, 0, "bankset ROM"),
            (3, 0x4000, 0, 0, "HALT-banked RAM"),
            (4, 0, 1, 0x80, "bankset ROM"),
            (4, 0, 1, 2, "SuperGame cartridges with 8 KB EXRAM"),
            (4, 0, 0, 1, "Unbanked A78 cartridges with 16 KB RAM"),
            (4, 0, 9, 0, "Unknown A78 mapper: 9"),
            (4, 0, 2, 1, "Activision mapper options"),
            (4, 0, 3, 1, "Absolute mapper options"),
            (3, 0x0300, 0, 0, "both Activision and Absolute"),
        ] {
            let image = a78(version, &vec![0; 131_072], legacy, mapper, options, 0);
            let error = Cartridge::from_rom(&image).expect_err("unsupported board");
            assert!(error.contains(name), "{error:?} does not name {name:?}");
        }
    }

    #[test]
    fn unsupported_version_4_audio_is_refused_by_name() {
        for (audio, name) in [
            (3, "Dual-POKEY"),
            (0x08, "YM2151"),
            (0x30, "COVOX audio and ADPCM"),
        ] {
            let error = Cartridge::from_rom(&a78(4, &vec![0; 131_072], 0, 1, 0, audio))
                .expect_err("unsupported audio");
            assert!(error.contains(name), "{error:?} does not name {name:?}");
        }
    }

    #[test]
    fn a_large_supergame_is_refused_by_name() {
        for (legacy, len) in [
            (0x000A, 163_840),
            (0x0002, NINE_BANK_LEN),
            (0x0002, 524_288),
        ] {
            let error = Cartridge::from_rom(&a78(3, &vec![0; len], legacy, 0, 0, 0))
                .expect_err("too large");
            assert!(error.starts_with("SuperGame cartridges over"), "{error}");
        }
    }

    /// `numbered` blocks are 8 KB, so bank n reads as 2n and 2n + 1.
    #[test]
    fn nine_banks_put_the_first_at_4000_and_switch_the_rest() {
        let rom = numbered(NINE_BANK_LEN);
        for image in [a78(3, &rom, 0x000A, 0, 0, 0), a78(4, &rom, 0, 1, 4, 0), rom] {
            let mut cart = Cartridge::from_rom(&image).expect("nine banks");
            for bank in 0..8 {
                cart.write(0x8000, bank);
                let first = 2 * (bank + 1);
                assert_eq!(windows(&cart), [0, 1, first, first + 1, 16, 17]);
            }
            assert_eq!(windows(&cart.cold_boot()), [0, 1, 2, 3, 16, 17]);
        }
    }

    #[test]
    fn a_small_supergame_rom_repeats_through_the_banks() {
        for banks in [2, 4, 8] {
            let rom = numbered(usize::from(banks) * BANK_LEN);
            let mut cart = Cartridge::from_rom(&a78(3, &rom, 0x0002, 0, 0, 0)).expect("cart");
            let pair = |bank: u8| [2 * (bank % banks), 2 * (bank % banks) + 1];
            for bank in 0..8 {
                cart.write(0x8000, bank);
                let expected = [pair(banks - 2), pair(bank), pair(banks - 1)];
                assert_eq!(windows(&cart), expected.as_flattened(), "{banks} banks");
            }
        }
    }

    #[test]
    fn a_plain_supergame_has_its_last_bank_but_one_at_4000() {
        let rom = numbered(SUPERGAME_LEN);
        let cart = Cartridge::from_rom(&a78(3, &rom, 0x0002, 0, 0, 0)).expect("cart");
        assert_eq!(windows(&cart)[..2], [12, 13]);
        // A POKEY there has the whole window.
        let cart = Cartridge::from_rom(&a78(3, &rom, 0x0003, 0, 0, 0)).expect("cart");
        assert_eq!(windows(&cart)[..2], [0xFF, 0xFF]);
    }

    #[test]
    fn absolute_and_activision_refuse_other_sizes() {
        for (mapper, len) in [(2, 65_536), (2, 32_768), (3, 131_072), (3, 49_152)] {
            let error = Cartridge::from_rom(&a78(4, &vec![0; len], 0, mapper, 0, 0))
                .expect_err("wrong size");
            assert!(error.contains("cartridges hold"), "{error}");
        }
    }

    #[test]
    fn absolute_maps_every_window_through_both_banks() {
        for image in [
            a78(3, &numbered(65_536), 0x0200, 0, 0, 0),
            a78(4, &numbered(65_536), 0, 3, 0, 0),
        ] {
            let mut cart = Cartridge::from_rom(&image).expect("Absolute cart");
            assert_eq!(windows(&cart), [0, 1, 4, 5, 6, 7], "cold start");
            cart.write(0x8000, 2);
            assert_eq!(windows(&cart), [2, 3, 4, 5, 6, 7]);
            cart.write(0x8000, 1);
            assert_eq!(windows(&cart), [0, 1, 4, 5, 6, 7]);
            cart.write(0x8000, 2);
            assert_eq!(windows(&cart.cold_boot()), [0, 1, 4, 5, 6, 7]);
        }
    }

    #[test]
    fn absolute_switches_only_on_one_or_two_at_8000() {
        let image = a78(3, &numbered(65_536), 0x0200, 0, 0, 0);
        let mut cart = Cartridge::from_rom(&image).expect("Absolute cart");
        for selected in [1, 2] {
            cart.write(0x8000, selected);
            let before = windows(&cart);
            for addr in (0x4000..=0xFFFF).filter(|&addr| addr != 0x8000) {
                cart.write(addr, 3 - selected);
            }
            for value in (0..=255).filter(|value| !matches!(value, 1 | 2)) {
                cart.write(0x8000, value);
            }
            assert_eq!(windows(&cart), before);
        }
    }

    #[test]
    fn activision_maps_every_window_through_every_bank() {
        for image in [
            a78(3, &numbered(131_072), 0x0100, 0, 0, 0),
            a78(4, &numbered(131_072), 0, 2, 0, 0),
        ] {
            let mut cart = Cartridge::from_rom(&image).expect("Activision cart");
            assert_eq!(windows(&cart), [13, 12, 15, 0, 1, 14], "cold start");
            for select in 0..16_u8 {
                // The address picks the bank; the value written does not matter.
                cart.write(0xFF80 + u16::from(select), !select);
                let bank = select & 7;
                assert_eq!(
                    windows(&cart),
                    [13, 12, 15, 2 * bank, 2 * bank + 1, 14],
                    "write to ${:04X}",
                    0xFF80 + u16::from(select)
                );
            }
            assert_eq!(windows(&cart.cold_boot()), [13, 12, 15, 0, 1, 14]);
        }
    }

    #[test]
    fn activision_switches_only_at_ff80_to_ff8f() {
        let image = a78(3, &numbered(131_072), 0x0100, 0, 0, 0);
        let mut cart = Cartridge::from_rom(&image).expect("Activision cart");
        cart.write(0xFF85, 0);
        let before = windows(&cart);
        for addr in (0x4000..=0xFFFF).filter(|addr| !(0xFF80..=0xFF8F).contains(addr)) {
            cart.write(addr, 2);
        }
        assert_eq!(windows(&cart), before);
    }

    #[test]
    fn activision_image_in_chip_order_is_recognised_by_its_signature() {
        // $FFF8-$FFFD of a cartridge that starts at $4000 and resets to $E000.
        let top = [0xFF, 0x47, 0x00, 0xE0, 0x00, 0xE0];
        let mut in_file = numbered(131_072);
        in_file[0x1_DFF8..0x1_DFFE].copy_from_slice(&top);
        let cart = Cartridge::from_rom(&a78(3, &in_file, 0x0100, 0, 0, 0)).expect("file order");
        assert_eq!((cart.read(0xFFF9), cart.read(0xE000)), (0x47, 14));

        let mut in_chip = numbered(131_072);
        in_chip[0x1_FFF8..0x1_FFFE].copy_from_slice(&top);
        let mut cart = Cartridge::from_rom(&a78(3, &in_chip, 0x0100, 0, 0, 0)).expect("chip order");
        cart.write(0xFF83, 0);
        assert_eq!((cart.read(0xFFF9), cart.read(0xFFFD)), (0x47, 0xE0));
        let blocks = [0x4000, 0x6000, 0x8000, 0xA000, 0xC000, 0xE000].map(|addr| cart.read(addr));
        assert_eq!(blocks, [12, 13, 14, 7, 6, 15]);

        // A signature in both places says nothing, so the usual order stands.
        let mut both = in_file;
        both[0x1_FFF8..0x1_FFFE].copy_from_slice(&top);
        let cart = Cartridge::from_rom(&a78(3, &both, 0x0100, 0, 0, 0)).expect("ambiguous");
        assert_eq!(cart.read(0xE000), 14);
    }

    #[test]
    fn swapped_v3_mapper_bits_are_settled_by_size() {
        let absolute = Cartridge::from_rom(&a78(1, &numbered(65_536), 0x0100, 0, 0, 0));
        assert_eq!(absolute.expect("64 KB").banking, BankingScheme::Absolute);
        let activision = Cartridge::from_rom(&a78(1, &numbered(131_072), 0x0200, 0, 0, 0));
        assert!(matches!(
            activision.expect("128 KB").banking,
            BankingScheme::Activision { .. }
        ));
    }

    #[test]
    fn supergame_bits_do_not_override_a_v3_activision_or_absolute_bit() {
        for low in [0x02, 0x04, 0x12, 0x1E] {
            let cart = Cartridge::from_rom(&a78(3, &numbered(131_072), 0x0100 | low, 0, 0, 0));
            assert!(matches!(
                cart.expect("Activision").banking,
                BankingScheme::Activision { .. }
            ));
            let cart = Cartridge::from_rom(&a78(3, &numbered(65_536), 0x0200 | low, 0, 0, 0));
            assert_eq!(cart.expect("Absolute").banking, BankingScheme::Absolute);
        }
    }

    /// Emu198x v0.79.0 wrote the first two of these into its saves.
    #[test]
    fn saved_mapper_numbers_stay_put() {
        for (banking, bytes) in [
            (BankingScheme::Flat { base: 0x4000 }, vec![0, 0x80, 0x80, 1]),
            (
                BankingScheme::SuperGame {
                    option: SuperGameOption::ExFix,
                },
                vec![1, 3],
            ),
            (BankingScheme::Absolute, vec![2]),
            (
                BankingScheme::Activision {
                    halves: HalfOrder::AsInChip,
                },
                vec![3, 1],
            ),
        ] {
            assert_eq!(postcard::to_allocvec(&banking).expect("encode"), bytes);
        }
    }

    #[test]
    fn supergame_bank_switching() {
        let mut rom = vec![0; 131_072];
        rom[0] = 0xAA;
        rom[0xC000] = 0xBB;
        rom[7 * 0x4000] = 0xCC;
        let mut cart = Cartridge::from_rom(&rom).expect("SuperGame cart");
        assert_eq!(cart.read(0x8000), 0xAA);
        assert_eq!(cart.read(0xC000), 0xCC);
        cart.write(0x8000, 3);
        assert_eq!(cart.read(0x8000), 0xBB);
    }
}
