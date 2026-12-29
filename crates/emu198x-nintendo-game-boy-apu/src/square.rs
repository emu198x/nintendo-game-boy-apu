//! Square-wave channel — used for both CH1 and CH2. CH1 also owns
//! the frequency-sweep unit; CH2 doesn't (its `has_sweep` flag is
//! `false` and `step_sweep` short-circuits).

use serde::{Deserialize, Serialize};

const DUTY_TABLE: [[u8; 8]; 4] = [
    [0, 0, 0, 0, 0, 0, 0, 1], // 12.5%
    [1, 0, 0, 0, 0, 0, 0, 1], // 25%
    [1, 0, 0, 0, 0, 1, 1, 1], // 50%
    [0, 1, 1, 1, 1, 1, 1, 0], // 75%
];

/// The highest frequency value; a sweep past it stops the channel.
const MAX_FREQUENCY: u16 = 2047;

/// See [`DutyStep::reload_window`]. SameSuite's `channel_1_freq_change_timing`
/// has it one tick shorter on an AGB and on a CPU CGB C and older.
const RELOAD_WINDOW: u8 = 2;

/// See [`SweepTimer::hold`].
const SWEEP_HOLD: u8 = 4;

// The structures below join a newer value to an older one in a single number,
// so that saved states keep the layout they had before it. A state from then
// holds 0 in the added bits, which stands for "nothing in progress".

/// The waveform generator's place in the duty cycle.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(from = "u8", into = "u8")]
struct DutyStep {
    /// The duty step playing, 0 to 7.
    position: u8,
    /// The waveform's level, taken when the step began. A write to the duty
    /// bits shows at the next step, and there is no output before the first
    /// step after power-on.
    high: bool,
    /// 2 MHz ticks left in which a frequency write still reaches the step
    /// that has just begun.
    reload_window: u8,
}

impl DutyStep {
    const fn new() -> Self {
        Self {
            position: 0,
            high: false,
            reload_window: 0,
        }
    }
}

impl From<DutyStep> for u8 {
    fn from(step: DutyStep) -> Self {
        step.position | (Self::from(step.high) << 3) | (step.reload_window << 4)
    }
}

impl From<u8> for DutyStep {
    fn from(bits: u8) -> Self {
        Self {
            position: bits & 0x07,
            high: bits & 0x08 != 0,
            reload_window: (bits >> 4) & 0x03,
        }
    }
}

/// The sweep's clock divider.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(from = "u8", into = "u8")]
struct SweepTimer {
    /// Sweep clocks until the next frequency change, up to 8.
    remaining: u8,
    /// 2 MHz ticks left in which a sweep clock is lost after a trigger.
    hold: u8,
}

impl SweepTimer {
    const fn new() -> Self {
        Self {
            remaining: 0,
            hold: 0,
        }
    }
}

impl From<SweepTimer> for u8 {
    fn from(timer: SweepTimer) -> Self {
        timer.remaining | (timer.hold << 4)
    }
}

impl From<u8> for SweepTimer {
    fn from(bits: u8) -> Self {
        Self {
            remaining: bits & 0x0F,
            hold: bits >> 4,
        }
    }
}

/// The sweep's own copy of the frequency, and the overflow check on it.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(from = "u16", into = "u16")]
struct SweepShadow {
    /// The 11-bit frequency the next change starts from.
    frequency: u16,
    /// 2 MHz ticks until the running check finishes, up to 18; 0 if none is.
    check: u8,
}

impl SweepShadow {
    const fn new() -> Self {
        Self {
            frequency: 0,
            check: 0,
        }
    }
}

impl From<SweepShadow> for u16 {
    fn from(shadow: SweepShadow) -> Self {
        shadow.frequency | (Self::from(shadow.check) << 11)
    }
}

impl From<u16> for SweepShadow {
    fn from(bits: u16) -> Self {
        Self {
            frequency: bits & MAX_FREQUENCY,
            check: (bits >> 11) as u8,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Square {
    pub enabled: bool,
    pub has_sweep: bool,

    pub duty: u8,
    pub length_timer: u8,
    pub length_enable: bool,

    pub envelope_initial: u8,
    pub envelope_add: bool,
    pub envelope_period: u8,
    envelope_timer: u8,

    pub frequency: u16,
    period_timer: u16,
    step: DutyStep,
    current_volume: u8,

    sweep_period: u8,
    sweep_negate: bool,
    sweep_shift: u8,
    sweep_timer: SweepTimer,
    sweep_enabled: bool,
    shadow: SweepShadow,
    /// Set when a negate calculation has been performed since the
    /// last trigger; clearing the negate bit afterwards disables
    /// the channel (DMG-only quirk).
    sweep_negate_used: bool,

    pub dac_enabled: bool,
}

impl Square {
    pub(crate) const fn new(has_sweep: bool) -> Self {
        Self {
            enabled: false,
            has_sweep,
            duty: 0,
            length_timer: 0,
            length_enable: false,
            envelope_initial: 0,
            envelope_add: false,
            envelope_period: 0,
            envelope_timer: 0,
            frequency: 0,
            period_timer: 0,
            step: DutyStep::new(),
            current_volume: 0,
            sweep_period: 0,
            sweep_negate: false,
            sweep_shift: 0,
            sweep_timer: SweepTimer::new(),
            sweep_enabled: false,
            shadow: SweepShadow::new(),
            sweep_negate_used: false,
            dac_enabled: false,
        }
    }

    pub(crate) const fn new_post_bootrom_ch1(sweep: u8, envelope: u8, enabled: bool) -> Self {
        Self {
            enabled,
            has_sweep: true,
            duty: 0b10,
            length_timer: 0,
            length_enable: false,
            envelope_initial: (envelope >> 4) & 0x0F,
            envelope_add: (envelope & 0x08) != 0,
            envelope_period: envelope & 0x07,
            envelope_timer: 0,
            frequency: 0,
            period_timer: 0,
            step: DutyStep::new(),
            current_volume: 0,
            sweep_period: (sweep >> 4) & 0x07,
            sweep_negate: (sweep & 0x08) != 0,
            sweep_shift: sweep & 0x07,
            sweep_timer: SweepTimer::new(),
            sweep_enabled: false,
            shadow: SweepShadow::new(),
            sweep_negate_used: false,
            dac_enabled: (envelope & 0xF8) != 0,
        }
    }

    /// Reset to power-on state but preserve the length counter (DMG
    /// behaviour when NR52 disables the APU).
    pub(crate) fn reset_preserve_length(&mut self) {
        let length = self.length_timer;
        let has_sweep = self.has_sweep;
        *self = Self::new(has_sweep);
        self.length_timer = length;
    }

    /// One duty step, in 2 MHz ticks.
    const fn period(&self) -> u16 {
        (2048 - self.frequency) * 2
    }

    pub(crate) fn tick(&mut self) {
        self.sweep_timer.hold = self.sweep_timer.hold.saturating_sub(1);
        if self.shadow.check > 0 {
            self.shadow.check -= 1;
            if self.shadow.check == 0 && self.calc_sweep_freq() > MAX_FREQUENCY {
                self.enabled = false;
            }
        }
        if !self.enabled {
            return;
        }
        self.step.reload_window = self.step.reload_window.saturating_sub(1);
        self.period_timer = self.period_timer.saturating_sub(1);
        if self.period_timer == 0 {
            self.next_step();
        }
    }

    /// Advance `ticks`, exactly as that many calls to [`Self::tick`] would.
    pub(crate) fn run(&mut self, mut ticks: u32) {
        while self.shadow.check > 0 && ticks > 0 {
            self.tick();
            ticks -= 1;
        }
        let elapsed = |left: u8, ticks: u32| left.saturating_sub(ticks.min(255) as u8);
        self.sweep_timer.hold = elapsed(self.sweep_timer.hold, ticks);
        if !self.enabled {
            return;
        }
        while ticks > 0 {
            let to_step = u32::from(self.period_timer.max(1));
            if to_step > ticks {
                self.period_timer -= ticks as u16;
                self.step.reload_window = elapsed(self.step.reload_window, ticks);
                return;
            }
            ticks -= to_step;
            self.next_step();
        }
    }

    fn next_step(&mut self) {
        self.period_timer = self.period();
        self.step.reload_window = RELOAD_WINDOW;
        self.step.position = (self.step.position + 1) & 0x07;
        self.step.high =
            DUTY_TABLE[usize::from(self.duty & 0b11)][usize::from(self.step.position)] == 1;
    }

    pub(crate) fn sample(&self) -> f32 {
        if !self.enabled || !self.dac_enabled {
            return 0.0;
        }
        let amp = f32::from(self.current_volume) / 15.0;
        if self.step.high { amp } else { -amp }
    }

    /// The channel's 4-bit level before its DAC, as PCM12 reports it.
    pub(crate) fn digital(&self) -> u8 {
        if self.enabled && self.step.high {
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

    /// The envelope's extra clock. Switching the envelope on leaves its timer
    /// expired, and it then steps on the next odd frame-sequencer step instead
    /// of waiting for step 7.
    pub(crate) fn step_expired_envelope(&mut self) {
        if self.envelope_timer == 0 {
            self.step_envelope();
        }
    }

    pub(crate) fn step_sweep(&mut self) {
        if !self.has_sweep || self.sweep_timer.hold > 0 {
            return;
        }
        if self.sweep_timer.remaining > 0 {
            self.sweep_timer.remaining -= 1;
        }
        if self.sweep_timer.remaining == 0 {
            self.sweep_timer.remaining = if self.sweep_period == 0 {
                8
            } else {
                self.sweep_period
            };
            if self.sweep_enabled && self.sweep_period > 0 {
                if self.sweep_negate {
                    self.sweep_negate_used = true;
                }
                let new_freq = self.calc_sweep_freq();
                if self.sweep_shift != 0 && new_freq <= MAX_FREQUENCY {
                    self.frequency = new_freq;
                    self.shadow.frequency = new_freq;
                }
                self.start_sweep_check(1);
            }
        }
    }

    /// Starts the overflow check, which takes one 1 MHz cycle for each place
    /// the frequency is shifted, and `extra` more.
    fn start_sweep_check(&mut self, extra: u8) {
        self.shadow.check = (self.sweep_shift + extra) * 2;
    }

    fn calc_sweep_freq(&self) -> u16 {
        let delta = self.shadow.frequency >> self.sweep_shift;
        if self.sweep_negate {
            self.shadow.frequency.wrapping_sub(delta)
        } else {
            self.shadow.frequency + delta
        }
    }

    fn trigger(&mut self, odd_tick: bool) {
        let start_delay = if self.enabled { 2 } else { 4 };
        self.enabled = self.dac_enabled;
        if self.length_timer == 0 {
            self.length_timer = 64;
        }
        self.period_timer = self.period() + start_delay + u16::from(odd_tick);
        self.step.reload_window = 0;
        self.envelope_timer = self.envelope_period;
        self.current_volume = self.envelope_initial;

        if self.has_sweep {
            self.sweep_timer.hold = SWEEP_HOLD;
            self.shadow.check = 0;
            self.sweep_negate_used = false;
            self.shadow.frequency = self.frequency;
            self.sweep_timer.remaining = if self.sweep_period == 0 {
                8
            } else {
                self.sweep_period
            };
            self.sweep_enabled = self.sweep_period != 0 || self.sweep_shift != 0;
            if self.sweep_shift != 0 {
                if self.sweep_negate {
                    self.sweep_negate_used = true;
                }
                self.start_sweep_check(2);
            }
        }
    }

    // -- Register access ------------------------------------------------

    pub(crate) fn read_sweep(&self) -> u8 {
        0x80 | ((self.sweep_period & 0x07) << 4)
            | (if self.sweep_negate { 0x08 } else { 0 })
            | (self.sweep_shift & 0x07)
    }

    pub(crate) fn write_sweep(&mut self, value: u8) {
        self.sweep_period = (value >> 4) & 0x07;
        let new_negate = (value & 0x08) != 0;
        // Clearing negate after a negate calculation disables the channel.
        if self.sweep_negate_used && !new_negate {
            self.enabled = false;
        }
        self.sweep_negate = new_negate;
        self.sweep_shift = value & 0x07;
        // A period of 0 stops the sweep at once, a check in progress too.
        if self.sweep_period == 0 {
            self.shadow.check = 0;
        }
    }

    pub(crate) fn read_duty_length(&self) -> u8 {
        ((self.duty & 0b11) << 6) | 0x3F
    }

    pub(crate) fn write_duty_length(&mut self, value: u8) {
        self.duty = (value >> 6) & 0b11;
        self.length_timer = 64 - (value & 0x3F);
    }

    pub(crate) fn write_length_only(&mut self, value: u8) {
        self.length_timer = 64 - (value & 0x3F);
    }

    pub(crate) fn read_envelope(&self) -> u8 {
        ((self.envelope_initial & 0x0F) << 4)
            | (if self.envelope_add { 0x08 } else { 0 })
            | (self.envelope_period & 0x07)
    }

    pub(crate) fn write_envelope(&mut self, value: u8) {
        let add = (value & 0x08) != 0;
        let period = value & 0x07;
        self.current_volume = self.volume_after_write(add, period);
        if self.envelope_period == 0 && period != 0 {
            self.envelope_timer = 0;
        }
        self.envelope_initial = (value >> 4) & 0x0F;
        self.envelope_add = add;
        self.envelope_period = period;
        self.dac_enabled = (value & 0xF8) != 0;
        if !self.dac_enabled {
            self.enabled = false;
        }
    }

    /// The volume after a write to the envelope register, which changes it
    /// without a trigger ("zombie mode"). Every case is one SameSuite's
    /// `channel_1_volume` records on a CGB; other models differ.
    fn volume_after_write(&self, add: bool, period: u8) -> u8 {
        let was_running = self.envelope_period != 0;
        let running = period != 0;
        let volume = self.current_volume;
        let new = match (self.envelope_add, add) {
            (true, true) if !was_running => volume.wrapping_add(1),
            (false, false) if !was_running && running => volume.wrapping_sub(1),
            (true, true) | (false, false) => volume,
            (false, true) => 15u8
                .wrapping_sub(volume)
                .wrapping_sub(u8::from(was_running)),
            (true, false) => 16u8
                .wrapping_sub(volume)
                .wrapping_sub(u8::from(!was_running && running)),
        };
        new & 0x0F
    }

    pub(crate) fn write_freq_lo(&mut self, value: u8) {
        self.set_frequency((self.frequency & 0x0700) | u16::from(value));
    }

    fn set_frequency(&mut self, frequency: u16) {
        self.frequency = frequency;
        if self.step.reload_window > 0 {
            self.period_timer = self.period() - u16::from(RELOAD_WINDOW - self.step.reload_window);
        }
    }

    pub(crate) fn read_freq_hi(&self) -> u8 {
        0xBF | (if self.length_enable { 0x40 } else { 0 })
    }

    pub(crate) fn write_freq_hi(&mut self, value: u8, first_half: bool, odd_tick: bool) {
        let was_enable = self.length_enable;
        let new_enable = (value & 0x40) != 0;

        self.set_frequency((self.frequency & 0x00FF) | (u16::from(value & 0x07) << 8));

        // Length-enable quirk: enabling length in the first half of a
        // length period clocks the length counter immediately.
        if !was_enable && new_enable && first_half && self.length_timer > 0 {
            self.length_timer -= 1;
            if self.length_timer == 0 && (value & 0x80) == 0 {
                self.enabled = false;
            }
        }
        self.length_enable = new_enable;

        if (value & 0x80) != 0 {
            let was_zero = self.length_timer == 0;
            self.trigger(odd_tick);
            if was_zero && self.length_enable && first_half {
                self.length_timer -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_fields_round_trip() {
        let step = DutyStep {
            position: 7,
            high: true,
            reload_window: RELOAD_WINDOW,
        };
        let back = DutyStep::from(u8::from(step));
        assert_eq!(
            (back.position, back.high, back.reload_window),
            (7, true, RELOAD_WINDOW)
        );

        let timer = SweepTimer {
            remaining: 8,
            hold: SWEEP_HOLD,
        };
        let back = SweepTimer::from(u8::from(timer));
        assert_eq!((back.remaining, back.hold), (8, SWEEP_HOLD));

        let shadow = SweepShadow {
            frequency: MAX_FREQUENCY,
            check: 18,
        };
        let back = SweepShadow::from(u16::from(shadow));
        assert_eq!((back.frequency, back.check), (MAX_FREQUENCY, 18));
    }

    #[test]
    fn fields_from_an_older_state_keep_their_value() {
        assert_eq!(DutyStep::from(7).position, 7);
        assert_eq!(SweepTimer::from(8).remaining, 8);
        assert_eq!(SweepShadow::from(MAX_FREQUENCY).frequency, MAX_FREQUENCY);
    }

    /// SameSuite `channel_1_volume`: the volume is 7 when the register goes
    /// from each value in `$00 $01 $08 $09` to each in the same list.
    #[test]
    fn an_envelope_write_changes_the_volume_of_a_playing_channel() {
        let expected = [[7, 6, 8, 8], [7, 7, 7, 7], [9, 8, 8, 8], [9, 9, 7, 7]];
        let registers = [0x00u8, 0x01, 0x08, 0x09];
        for (from, row) in registers.into_iter().zip(expected) {
            for (to, volume) in registers.into_iter().zip(row) {
                let mut ch = Square::new(false);
                ch.envelope_add = from & 0x08 != 0;
                ch.envelope_period = from & 0x07;
                ch.current_volume = 7;
                let got = ch.volume_after_write(to & 0x08 != 0, to & 0x07);
                assert_eq!(got, volume, "${from:02X} to ${to:02X}");
            }
        }
    }
}
