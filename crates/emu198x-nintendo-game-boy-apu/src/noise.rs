//! Noise channel — CH4. 15- or 7-bit LFSR clocked from a divisor /
//! shift period. Output is the inverted bit 0 of the LFSR.

use serde::{Deserialize, Serialize};

/// The counter is 14 bits long.
const COUNTER_MASK: u16 = 0x3FFF;

/// 2 MHz ticks from a trigger until the divider starts, for the APU's clock
/// `phase` at the trigger. Measured from SameSuite's `channel_4_delay`,
/// `channel_4_align` and `channel_4_frequency_alignment`.
const fn start_delay(divisor_code: u8, phase: u8, restart: bool) -> u8 {
    let restart = if restart { 2 } else { 0 };
    match divisor_code {
        0 => 4 + (phase & 1) + restart,
        1 => 3 + restart + ticks_to_grid(phase + 3 + restart),
        _ => 2 + restart + ticks_to_grid(phase + 2 + restart),
    }
}

/// With a divisor other than 0, the divider ticks only on every fourth 2 MHz
/// tick, counted from when the APU was switched on. This is how many ticks
/// remain from `phase` until the next of those.
const fn ticks_to_grid(phase: u8) -> u8 {
    2u8.wrapping_sub(phase) & 3
}

/// The divider and the counter it clocks.
///
/// Saved states hold both in the number that was once the LFSR's countdown.
/// Any countdown from an older state is a valid pair, so at worst the first
/// shift after loading one comes at the wrong moment.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(from = "u32", into = "u32")]
struct NoiseClock {
    /// 2 MHz ticks until the divider next clocks `counter`.
    countdown: u8,
    /// Counts the divider's output. The LFSR shifts when the bit that
    /// `clock_shift` selects goes from 0 to 1.
    counter: u16,
}

impl NoiseClock {
    const fn new() -> Self {
        Self {
            countdown: 0,
            counter: 0,
        }
    }
}

impl From<NoiseClock> for u32 {
    fn from(clock: NoiseClock) -> Self {
        Self::from(clock.countdown) | (Self::from(clock.counter) << 8)
    }
}

impl From<u32> for NoiseClock {
    fn from(bits: u32) -> Self {
        Self {
            countdown: (bits & 0xFF) as u8,
            counter: (bits >> 8) as u16 & COUNTER_MASK,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Noise {
    pub enabled: bool,
    pub dac_enabled: bool,
    pub length_timer: u8,
    pub length_enable: bool,

    pub envelope_initial: u8,
    pub envelope_add: bool,
    pub envelope_period: u8,
    envelope_timer: u8,
    current_volume: u8,

    pub clock_shift: u8,
    pub width_mode: bool, // false = 15-bit, true = 7-bit
    pub divisor_code: u8,
    lfsr: u16,

    clock: NoiseClock,
}

impl Default for Noise {
    fn default() -> Self {
        Self::new()
    }
}

impl Noise {
    pub(crate) const fn new() -> Self {
        Self {
            enabled: false,
            dac_enabled: false,
            length_timer: 0,
            length_enable: false,
            envelope_initial: 0,
            envelope_add: false,
            envelope_period: 0,
            envelope_timer: 0,
            current_volume: 0,
            clock_shift: 0,
            width_mode: false,
            divisor_code: 0,
            lfsr: 0x7FFF,
            clock: NoiseClock::new(),
        }
    }

    pub(crate) fn reset_preserve_length(&mut self) {
        let length = self.length_timer;
        *self = Self::new();
        self.length_timer = length;
    }

    pub(crate) fn tick(&mut self) {
        if !self.enabled {
            return;
        }
        self.clock.countdown = self.clock.countdown.saturating_sub(1);
        if self.clock.countdown == 0 {
            self.clock.countdown = self.divider();
            let was_high = self.selected_bit();
            self.clock.counter = self.clock.counter.wrapping_add(1) & COUNTER_MASK;
            if !was_high && self.selected_bit() {
                self.shift_lfsr();
            }
        }
    }

    /// Advance `ticks`, exactly as that many calls to [`Self::tick`] would.
    pub(crate) fn run(&mut self, mut ticks: u32) {
        while self.enabled && ticks > 0 {
            let idle = ticks.min(u32::from(self.clock.countdown.saturating_sub(1)));
            if idle > 0 {
                self.clock.countdown -= idle as u8;
                ticks -= idle;
            } else {
                self.tick();
                ticks -= 1;
            }
        }
    }

    fn shift_lfsr(&mut self) {
        // XOR bits 0 and 1, shift right, put result in bit 14.
        let new_bit = (self.lfsr ^ (self.lfsr >> 1)) & 1;
        self.lfsr = (self.lfsr >> 1) | (new_bit << 14);
        if self.width_mode {
            self.lfsr = (self.lfsr & !0x40) | (new_bit << 6);
        }
    }

    /// The divider's period in 2 MHz ticks.
    const fn divider(&self) -> u8 {
        match self.divisor_code & 0x07 {
            0 => 2,
            code => code * 4,
        }
    }

    /// The counter bit that clocks the LFSR. Shifts 14 and 15 select none.
    const fn selected_bit(&self) -> bool {
        (self.clock.counter >> self.clock_shift) & 1 != 0
    }

    pub(crate) fn sample(&self) -> f32 {
        if !self.enabled || !self.dac_enabled {
            return 0.0;
        }
        let amp = f32::from(self.current_volume) / 15.0;
        if (self.lfsr & 1) == 0 { amp } else { -amp }
    }

    /// The channel's 4-bit level before its DAC, as PCM34 reports it.
    pub(crate) fn digital(&self) -> u8 {
        if self.enabled && self.lfsr & 1 == 0 {
            self.current_volume
        } else {
            0
        }
    }

    pub(crate) fn step_length(&mut self) {
        if self.length_enable && self.length_timer > 0 {
            self.length_timer -= 1;
            if self.length_timer == 0 {
                self.enabled = false;
            }
        }
    }

    pub(crate) fn step_envelope(&mut self) {
        if self.envelope_period == 0 {
            return;
        }
        if self.envelope_timer > 0 {
            self.envelope_timer -= 1;
        }
        if self.envelope_timer == 0 {
            self.envelope_timer = self.envelope_period;
            if self.envelope_add && self.current_volume < 15 {
                self.current_volume += 1;
            } else if !self.envelope_add && self.current_volume > 0 {
                self.current_volume -= 1;
            }
        }
    }

    fn trigger(&mut self, phase: u8) {
        let restart = self.enabled;
        self.enabled = self.dac_enabled;
        if self.length_timer == 0 {
            self.length_timer = 64;
        }
        self.clock.counter = 0;
        self.clock.countdown = self.divider() + start_delay(self.divisor_code & 7, phase, restart);
        self.envelope_timer = self.envelope_period;
        self.current_volume = self.envelope_initial;
        self.lfsr = 0x7FFF;
    }

    // -- Register access ------------------------------------------------

    pub(crate) fn write_length(&mut self, value: u8) {
        self.length_timer = 64 - (value & 0x3F);
    }

    pub(crate) fn read_envelope(&self) -> u8 {
        ((self.envelope_initial & 0x0F) << 4)
            | (if self.envelope_add { 0x08 } else { 0 })
            | (self.envelope_period & 0x07)
    }

    pub(crate) fn write_envelope(&mut self, value: u8) {
        self.envelope_initial = (value >> 4) & 0x0F;
        self.envelope_add = (value & 0x08) != 0;
        self.envelope_period = value & 0x07;
        self.dac_enabled = (value & 0xF8) != 0;
        if !self.dac_enabled {
            self.enabled = false;
        }
    }

    pub(crate) fn read_poly(&self) -> u8 {
        ((self.clock_shift & 0x0F) << 4)
            | (if self.width_mode { 0x08 } else { 0 })
            | (self.divisor_code & 0x07)
    }

    pub(crate) fn write_poly(&mut self, value: u8, phase: u8) {
        let old_divisor = self.divisor_code;
        self.clock_shift = (value >> 4) & 0x0F;
        self.width_mode = (value & 0x08) != 0;
        self.divisor_code = value & 0x07;
        // A new divisor restarts the divider, unless its next tick is due
        // within a cycle. That exception does not apply to divisor 0. This
        // reproduces every case in SameSuite's `channel_4_freq_change`.
        if self.divisor_code != old_divisor && (old_divisor == 0 || self.clock.countdown > 2) {
            self.clock.countdown = self.divider();
            if self.divisor_code != 0 {
                self.clock.countdown += ticks_to_grid(phase);
            }
        }
    }

    pub(crate) fn read_length_enable(&self) -> u8 {
        0xBF | (if self.length_enable { 0x40 } else { 0 })
    }

    pub(crate) fn write_length_enable(&mut self, value: u8, first_half: bool, phase: u8) {
        let was_enable = self.length_enable;
        let new_enable = (value & 0x40) != 0;

        if !was_enable && new_enable && first_half && self.length_timer > 0 {
            self.length_timer -= 1;
            if self.length_timer == 0 && (value & 0x80) == 0 {
                self.enabled = false;
            }
        }
        self.length_enable = new_enable;

        if (value & 0x80) != 0 {
            let was_zero = self.length_timer == 0;
            self.trigger(phase);
            if was_zero && self.length_enable && first_half {
                self.length_timer -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled_with_dac() -> Noise {
        let mut n = Noise::new();
        n.dac_enabled = true;
        n.enabled = true;
        n.current_volume = 8;
        n
    }

    // -- Construction -------------------------------------------------

    #[test]
    fn default_matches_new() {
        let a = Noise::default();
        let b = Noise::new();
        assert_eq!(a.enabled, b.enabled);
        assert_eq!(a.dac_enabled, b.dac_enabled);
        assert_eq!(a.length_timer, b.length_timer);
        assert_eq!(a.length_enable, b.length_enable);
        assert_eq!(a.envelope_initial, b.envelope_initial);
        assert_eq!(a.clock_shift, b.clock_shift);
        assert_eq!(a.divisor_code, b.divisor_code);
        assert_eq!(a.lfsr, 0x7FFF);
    }

    // -- LFSR / tick --------------------------------------------------

    #[test]
    fn tick_shifts_lfsr_in_15bit_mode() {
        let mut n = enabled_with_dac();
        n.divisor_code = 0;
        n.clock_shift = 0;
        n.width_mode = false;
        n.lfsr = 0x7FFF;

        // bits 0=1, bit 1=1, XOR=0; lfsr >> 1 = 0x3FFF, new bit 14 = 0.
        n.tick();
        assert_eq!(n.lfsr, 0x3FFF, "shifted right with new bit 14 = 0");
        // 7-bit feedback should NOT have touched bit 6 — still 1 from
        // the right-shift carrying old bit 7.
        // (0x3FFF has bit 6 = 1; 7-bit mode would clear it via
        // !0x40 mask, but width_mode is false here.)
    }

    #[test]
    fn tick_writes_bit_6_in_7bit_mode() {
        let mut n = enabled_with_dac();
        n.divisor_code = 0;
        n.clock_shift = 0;
        n.width_mode = true;
        // Bit 0 = 0, bit 1 = 1 → new_bit = 1, expect bit 6 = 1.
        n.lfsr = 0b10;
        n.tick();
        assert_eq!((n.lfsr >> 6) & 1, 1, "bit 6 set in 7-bit mode");
        assert_eq!((n.lfsr >> 14) & 1, 1, "bit 14 also set");
    }

    #[test]
    fn tick_clears_bit_6_in_7bit_mode_when_new_bit_zero() {
        let mut n = enabled_with_dac();
        n.width_mode = true;
        n.divisor_code = 0;
        n.clock_shift = 0;
        // bits 0=1, 1=1 → new_bit=0; pre-load bit 6 = 1 to verify it's
        // forced low.
        n.lfsr = 0x40 | 0b11;
        n.tick();
        assert_eq!((n.lfsr >> 6) & 1, 0);
    }

    // -- divider and counter ------------------------------------------

    /// 2 MHz ticks between two shifts of the LFSR, once it is running.
    fn shift_period(value: u8) -> u32 {
        let mut n = enabled_with_dac();
        n.write_poly(value, 0);
        let mut ticks_to_shift = || {
            let before = n.lfsr;
            (1..).find(|_| {
                n.tick();
                n.lfsr != before
            })
        };
        ticks_to_shift();
        ticks_to_shift().expect("a shift")
    }

    #[test]
    fn divisor_table_covers_every_code() {
        // 262144 / divisor Hz, with code 0 standing for a half.
        for (code, expected) in [4, 8, 16, 24, 32, 40, 48, 56].into_iter().enumerate() {
            assert_eq!(shift_period(code as u8), expected, "divisor code {code}");
        }
    }

    #[test]
    fn clock_shift_left_shifts_divisor() {
        assert_eq!(shift_period(0x31), 64);
    }

    #[test]
    fn shifts_14_and_15_stop_the_lfsr() {
        for shift in [0xE0, 0xF0] {
            let mut n = enabled_with_dac();
            n.write_poly(shift, 0);
            for _ in 0..0x2_0000 {
                n.tick();
            }
            assert_eq!(n.lfsr, 0x7FFF);
        }
    }

    #[test]
    fn saved_clocks_round_trip_whatever_their_age() {
        let clock = NoiseClock {
            countdown: 33,
            counter: COUNTER_MASK,
        };
        let back = NoiseClock::from(u32::from(clock));
        assert_eq!((back.countdown, back.counter), (33, COUNTER_MASK));

        // The longest countdown an older state could hold.
        let old = 56 << 15;
        assert_eq!(u32::from(NoiseClock::from(old)), old);
    }

    // -- sample() -----------------------------------------------------

    #[test]
    fn sample_zero_when_disabled() {
        let n = Noise::new();
        assert_eq!(n.sample(), 0.0);
    }

    #[test]
    fn sample_zero_when_dac_off() {
        let mut n = enabled_with_dac();
        n.dac_enabled = false;
        assert_eq!(n.sample(), 0.0);
    }

    #[test]
    fn sample_positive_when_lfsr_bit0_zero() {
        let mut n = enabled_with_dac();
        n.lfsr = 0xFFFE; // bit 0 == 0 → +amp
        n.current_volume = 15;
        let s = n.sample();
        assert!((s - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn sample_negative_when_lfsr_bit0_one() {
        let mut n = enabled_with_dac();
        n.lfsr = 0x0001; // bit 0 == 1 → -amp
        n.current_volume = 15;
        let s = n.sample();
        assert!((s + 1.0).abs() < f32::EPSILON);
    }

    // -- step_length --------------------------------------------------

    #[test]
    fn step_length_no_op_when_disabled() {
        let mut n = enabled_with_dac();
        n.length_enable = false;
        n.length_timer = 5;
        n.step_length();
        assert_eq!(n.length_timer, 5);
        assert!(n.enabled);
    }

    #[test]
    fn step_length_decrements_and_disables_at_zero() {
        let mut n = enabled_with_dac();
        n.length_enable = true;
        n.length_timer = 1;
        n.step_length();
        assert_eq!(n.length_timer, 0);
        assert!(!n.enabled);
    }

    #[test]
    fn step_length_does_not_underflow_at_zero() {
        let mut n = enabled_with_dac();
        n.length_enable = true;
        n.length_timer = 0;
        n.step_length();
        assert_eq!(n.length_timer, 0);
        assert!(n.enabled, "channel stays enabled when length is already 0");
    }

    // -- step_envelope -----------------------------------------------

    #[test]
    fn step_envelope_period_zero_is_no_op() {
        let mut n = enabled_with_dac();
        n.envelope_period = 0;
        n.envelope_timer = 0;
        n.current_volume = 5;
        n.step_envelope();
        assert_eq!(n.current_volume, 5);
    }

    #[test]
    fn step_envelope_decrements_timer() {
        let mut n = enabled_with_dac();
        n.envelope_period = 4;
        n.envelope_timer = 3;
        n.current_volume = 5;
        n.step_envelope();
        assert_eq!(n.envelope_timer, 2);
        assert_eq!(n.current_volume, 5);
    }

    #[test]
    fn step_envelope_increments_volume_when_add_set() {
        let mut n = enabled_with_dac();
        n.envelope_period = 2;
        n.envelope_timer = 1;
        n.envelope_add = true;
        n.current_volume = 5;
        n.step_envelope();
        assert_eq!(n.envelope_timer, 2);
        assert_eq!(n.current_volume, 6);
    }

    #[test]
    fn step_envelope_clamps_volume_at_15() {
        let mut n = enabled_with_dac();
        n.envelope_period = 1;
        n.envelope_timer = 0; // immediate clock
        n.envelope_add = true;
        n.current_volume = 15;
        n.step_envelope();
        assert_eq!(n.current_volume, 15);
    }

    #[test]
    fn step_envelope_decrements_volume_when_add_clear() {
        let mut n = enabled_with_dac();
        n.envelope_period = 1;
        n.envelope_timer = 0;
        n.envelope_add = false;
        n.current_volume = 5;
        n.step_envelope();
        assert_eq!(n.current_volume, 4);
    }

    #[test]
    fn step_envelope_clamps_volume_at_zero() {
        let mut n = enabled_with_dac();
        n.envelope_period = 1;
        n.envelope_timer = 0;
        n.envelope_add = false;
        n.current_volume = 0;
        n.step_envelope();
        assert_eq!(n.current_volume, 0);
    }

    // -- trigger() and write_length_enable -----------------------------

    #[test]
    fn trigger_sets_length_to_64_when_zero() {
        let mut n = Noise::new();
        n.dac_enabled = true;
        n.envelope_initial = 7;
        n.envelope_period = 3;
        n.length_timer = 0;
        n.write_length_enable(0x80, false, 0); // trigger only
        assert!(n.enabled);
        assert_eq!(n.length_timer, 64);
        assert_eq!(n.current_volume, 7);
        assert_eq!(n.envelope_timer, 3);
        assert_eq!(n.lfsr, 0x7FFF);
    }

    #[test]
    fn trigger_with_dac_off_keeps_channel_disabled() {
        let mut n = Noise::new();
        n.dac_enabled = false;
        n.write_length_enable(0x80, false, 0);
        assert!(!n.enabled);
    }

    #[test]
    fn trigger_preserves_nonzero_length() {
        let mut n = Noise::new();
        n.dac_enabled = true;
        n.length_timer = 30;
        n.write_length_enable(0x80, false, 0);
        assert_eq!(n.length_timer, 30);
    }

    // -- Register I/O -------------------------------------------------

    #[test]
    fn write_length_decodes_64_minus_value() {
        let mut n = Noise::new();
        n.write_length(0x00);
        assert_eq!(n.length_timer, 64);
        n.write_length(0x3F); // mask only low 6 bits
        assert_eq!(n.length_timer, 1);
        n.write_length(0xC0); // top bits ignored
        assert_eq!(n.length_timer, 64);
    }

    #[test]
    fn envelope_round_trip() {
        let mut n = Noise::new();
        n.write_envelope(0xF8 | 0b101); // initial 15, add, period 5
        assert_eq!(n.envelope_initial, 15);
        assert!(n.envelope_add);
        assert_eq!(n.envelope_period, 5);
        assert!(n.dac_enabled);
        assert_eq!(n.read_envelope(), 0xF8 | 0b101);
    }

    #[test]
    fn write_envelope_with_dac_off_disables_channel() {
        let mut n = Noise::new();
        n.dac_enabled = true;
        n.enabled = true;
        n.write_envelope(0x00); // top 5 bits zero → DAC off
        assert!(!n.dac_enabled);
        assert!(!n.enabled);
    }

    #[test]
    fn write_envelope_dac_on_clear_path_keeps_disabled_flag() {
        // initial=0 add=false period=4 → top-5-bits zero → DAC off.
        let mut n = Noise::new();
        n.write_envelope(0b0000_0100);
        assert!(!n.dac_enabled);
    }

    #[test]
    fn poly_round_trip() {
        let mut n = Noise::new();
        n.write_poly(0xA8 | 0b011, 0); // shift 0xA, width=1, divisor 3
        assert_eq!(n.clock_shift, 0xA);
        assert!(n.width_mode);
        assert_eq!(n.divisor_code, 3);
        assert_eq!(n.read_poly(), 0xA8 | 0b011);
    }

    #[test]
    fn poly_width_mode_clear_round_trip() {
        let mut n = Noise::new();
        n.write_poly(0x50, 0); // shift=5, width=0, divisor 0
        assert!(!n.width_mode);
        assert_eq!(n.read_poly(), 0x50);
    }

    #[test]
    fn read_length_enable_reflects_flag() {
        let mut n = Noise::new();
        assert_eq!(n.read_length_enable(), 0xBF);
        n.length_enable = true;
        assert_eq!(n.read_length_enable(), 0xFF);
    }

    // -- write_length_enable quirks -----------------------------------

    #[test]
    fn enable_length_in_first_half_clocks_immediately() {
        let mut n = Noise::new();
        n.length_timer = 4;
        n.length_enable = false;
        n.write_length_enable(0x40, true, 0); // enable, first half, no trigger
        assert_eq!(n.length_timer, 3);
        assert!(n.length_enable);
    }

    #[test]
    fn enable_length_in_first_half_disables_when_reaches_zero() {
        let mut n = Noise::new();
        n.dac_enabled = true;
        n.enabled = true;
        n.length_timer = 1;
        n.length_enable = false;
        n.write_length_enable(0x40, true, 0); // length quirk → 0, no trigger
        assert_eq!(n.length_timer, 0);
        assert!(!n.enabled);
    }

    #[test]
    fn enable_length_in_second_half_does_not_clock() {
        let mut n = Noise::new();
        n.length_timer = 4;
        n.write_length_enable(0x40, false, 0);
        assert_eq!(n.length_timer, 4);
        assert!(n.length_enable);
    }

    #[test]
    fn trigger_with_zero_length_in_first_half_decrements_after_reload() {
        // length=0 + trigger sets length to 64; if length_enable also
        // newly set in first_half, it gets decremented again to 63.
        let mut n = Noise::new();
        n.dac_enabled = true;
        n.length_timer = 0;
        n.write_length_enable(0xC0, true, 0); // enable + trigger, first half
        assert_eq!(n.length_timer, 63);
    }

    #[test]
    fn already_enabled_length_is_not_clocked_on_write() {
        let mut n = Noise::new();
        n.length_timer = 4;
        n.length_enable = true;
        n.write_length_enable(0x40, true, 0); // already enabled — no quirk
        assert_eq!(n.length_timer, 4);
    }
}
