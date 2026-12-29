//! APU integration tests.

use super::*;

fn run_t(apu: &mut Apu, mut div: u16, ticks: u32) -> u16 {
    for _ in 0..ticks {
        div = div.wrapping_add(1);
        apu.tick(div);
    }
    div
}

// -- Power and basic state ---------------------------------------------

#[test]
fn power_on_state_is_disabled_and_silent() {
    let mut apu = Apu::new();
    apu.tick(0);
    assert!(!apu.read(REG_NR52) & 0x80 != 0);
    assert_eq!(apu.samples_buffered(), 0);
}

#[test]
fn nr52_high_bits_always_read_high() {
    let apu = Apu::new();
    assert_eq!(apu.read(REG_NR52) & 0x70, 0x70);
}

#[test]
fn enabling_apu_resets_frame_sequencer() {
    let mut apu = Apu::new();
    // Force frame_step to non-zero by enabling and stepping.
    apu.write(REG_NR52, 0x80);
    // Run enough ticks to roll the div bit 12 over a few times.
    let _ = run_t(&mut apu, 0x0FFF, 8192 * 3);
    assert_ne!(apu.timing.frame_step, 0);
    apu.write(REG_NR52, 0x00);
    apu.write(REG_NR52, 0x80);
    assert_eq!(apu.timing.frame_step, 0);
}

/// SameSuite `div_write_trigger_10`: with length 2 and the divider bit high
/// at power-on, the first falling edge clocks nothing and the second expires
/// the counter, which the length-enable quirk had already taken to 1.
#[test]
fn power_on_with_the_divider_bit_high_misses_one_step() {
    // Without the miss the quirk does not apply, and edges 1 and 3 clock it.
    for (start, expected) in [(0x1000, 2), (0x0000, 3), (0x2000, 3)] {
        let mut apu = Apu::new();
        apu.tick(start);
        apu.write(REG_NR52, 0x80);
        apu.write(0xFF12, 0xF0);
        apu.write(0xFF11, 0x3E); // length 2
        apu.write(0xFF14, 0xC0); // trigger, length enabled
        let (mut div, mut edges) = (start, 0);
        while apu.read(REG_NR52) & 1 != 0 {
            div = run_t(&mut apu, div, 0x2000);
            edges += 1;
            assert!(edges < 8, "the length counter never expired");
        }
        assert_eq!(edges, expected, "divider {start:#06X}");
    }
}

#[test]
fn pcm_registers_report_each_channels_level() {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    apu.write(0xFF17, 0xA0); // channel 2, volume 10
    apu.write(0xFF16, 0xC0); // 75% duty
    apu.write(0xFF18, 0xFF);
    apu.write(0xFF19, 0x87);
    for addr in WAVE_RAM_START..=WAVE_RAM_END {
        apu.write(addr, 0xCC);
    }
    apu.write(0xFF1A, 0x80);
    apu.write(0xFF1C, 0x40); // channel 3 at half volume
    apu.write(0xFF1D, 0xFF);
    apu.write(0xFF1E, 0x87);
    run_t(&mut apu, 0, 12);
    assert_eq!(apu.pcm12(), 0xA0);
    assert_eq!(apu.pcm34(), 0x06);
    apu.write(REG_NR52, 0x00);
    assert_eq!((apu.pcm12(), apu.pcm34()), (0, 0));
}

#[test]
fn disabling_apu_preserves_length_counters() {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    // Set CH1 length via NR11.
    apu.write(0xFF11, 0b00_010101); // length = 64 - 21 = 43
    assert_eq!(apu.ch1.length_timer, 43);
    apu.write(REG_NR52, 0x00);
    assert_eq!(
        apu.ch1.length_timer, 43,
        "length preserved through power off"
    );
}

/// Blargg's `cgb_sound` tests 08 and 11.
#[test]
fn a_color_clears_and_locks_the_length_counters_when_off() {
    let mut apu = Apu::new();
    apu.set_color(true);
    apu.write(REG_NR52, 0x80);
    apu.write(0xFF11, 0x3F);
    apu.write(0xFF1B, 0xFF);
    apu.write(REG_NR52, 0x00);
    assert_eq!((apu.ch1.length_timer, apu.ch3.length_timer), (0, 0));
    apu.write(0xFF11, 0x3F);
    apu.write(0xFF1B, 0xFF);
    assert_eq!((apu.ch1.length_timer, apu.ch3.length_timer), (0, 0));
}

#[test]
fn writes_when_disabled_are_ignored_except_length() {
    let mut apu = Apu::new();
    // APU off; write to NR12 (envelope) — should be ignored.
    apu.write(0xFF12, 0xF0);
    assert_eq!(apu.ch1.envelope_initial, 0);
    // Length writes still go through.
    apu.write(0xFF11, 0b00_001000); // length = 64 - 8 = 56
    assert_eq!(apu.ch1.length_timer, 56);
}

// -- Register read-back ------------------------------------------------

#[test]
fn nr11_read_returns_duty_with_length_bits_high() {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    apu.write(0xFF11, 0b10_000000); // duty 2, length 0
    assert_eq!(apu.read(0xFF11), 0b10_111111);
}

#[test]
fn nr14_read_returns_length_enable_only() {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    apu.write(0xFF12, 0xF0); // DAC on (envelope_initial > 0)
    apu.write(0xFF14, 0x40); // length enable
    assert_eq!(apu.read(0xFF14), 0xFF);
    apu.write(0xFF14, 0x00);
    assert_eq!(apu.read(0xFF14), 0xBF);
}

#[test]
fn nr30_read_reflects_dac_enable() {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    apu.write(0xFF1A, 0x80);
    assert_eq!(apu.read(0xFF1A), 0xFF);
    apu.write(0xFF1A, 0x00);
    assert_eq!(apu.read(0xFF1A), 0x7F);
}

#[test]
fn nr32_volume_round_trips() {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    for code in 0..4 {
        apu.write(0xFF1C, code << 5);
        assert_eq!(apu.read(0xFF1C) & 0x60, code << 5);
    }
}

#[test]
fn host_audio_controls_do_not_change_nr52_channel_state() {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    apu.write(0xFF17, 0xF0);
    apu.write(0xFF19, 0x80);
    assert_ne!(apu.read(REG_NR52) & 0x02, 0);

    apu.set_channel_enabled(ApuChannel::Pulse2, false);

    assert_ne!(apu.read(REG_NR52) & 0x02, 0);
    assert!(!apu.audio_controls().channel(ApuChannel::Pulse2).enabled());
}

#[test]
fn host_audio_controls_mute_channel_output_only() {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    apu.write(0xFF17, 0xF0);
    apu.write(0xFF19, 0x80);
    apu.write(0xFF24, 0x77);
    apu.write(0xFF25, 0x22);

    apu.emit_sample();
    let mut audible = [0.0f32; 2];
    assert_eq!(apu.drain_samples(&mut audible), 2);
    assert_ne!(audible, [0.0, 0.0]);

    apu.set_channel_enabled(ApuChannel::Pulse2, false);
    apu.emit_sample();
    let mut muted = [1.0f32; 2];
    assert_eq!(apu.drain_samples(&mut muted), 2);
    assert_eq!(muted, [0.0, 0.0]);
}

#[test]
fn host_audio_controls_clamp_gain() {
    let mut controls = AudioControls::default();

    controls.set_master_gain(2.0);
    controls.set_channel_gain(ApuChannel::Wave, f32::NAN);
    controls.set_channel_gain(ApuChannel::Noise, -1.0);

    assert_eq!(controls.master_gain(), 1.0);
    assert_eq!(controls.channel(ApuChannel::Wave).gain(), 0.0);
    assert_eq!(controls.channel(ApuChannel::Noise).gain(), 0.0);
}

// -- Wave RAM access ---------------------------------------------------

#[test]
fn wave_ram_writable_when_apu_off() {
    let mut apu = Apu::new();
    apu.write(0xFF30, 0xAB);
    assert_eq!(apu.read(0xFF30), 0xAB);
}

#[test]
fn wave_ram_readable_when_ch3_off_with_apu_on() {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    apu.write(0xFF30, 0x12);
    assert_eq!(apu.read(0xFF30), 0x12);
}

// -- Channel enable bits in NR52 --------------------------------------

#[test]
fn triggering_ch1_with_dac_on_sets_nr52_bit_0() {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    apu.write(0xFF12, 0xF0); // DAC on
    apu.write(0xFF14, 0x80); // trigger
    assert_ne!(apu.read(REG_NR52) & 0x01, 0);
}

#[test]
fn dac_off_disables_channel_immediately() {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    apu.write(0xFF12, 0xF0);
    apu.write(0xFF14, 0x80);
    assert!(apu.ch1.enabled);
    apu.write(0xFF12, 0x00); // DAC off
    assert!(!apu.ch1.enabled);
}

// -- Frame sequencer ---------------------------------------------------

#[test]
fn frame_sequencer_steps_on_div_bit_12_falling_edge() {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    // Set div to just before the bit-12 falling edge — bit 12 high,
    // about to go low when we tick to 0x2000.
    let mut div: u16 = 0x1FFF;
    apu.tick(div); // bit 12 still high → prev_div_bit becomes true
    div = 0x2000;
    apu.tick(div); // bit 12 low → falling edge, frame_step advances
    assert_eq!(apu.timing.frame_step, 1);
}

#[test]
fn frame_sequencer_clocks_length_on_step_zero() {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    apu.write(0xFF12, 0xF0); // CH1 DAC on
    apu.write(0xFF11, 0b00_111111); // length = 64 - 63 = 1
    apu.write(0xFF14, 0xC0); // length enable + trigger (no length-quirk because frame_step=0)
    assert_eq!(apu.ch1.length_timer, 1);
    assert!(apu.ch1.enabled);

    // Step the frame sequencer once: from frame_step=0 to 1, which
    // clocks length counters.
    let mut div: u16 = 0x1FFF;
    apu.tick(div);
    div = 0x2000;
    apu.tick(div);
    assert_eq!(apu.ch1.length_timer, 0);
    assert!(!apu.ch1.enabled, "length expired → channel off");
}

// -- Square channel basics --------------------------------------------

#[test]
fn square_duty_50_percent_pattern_is_half_high() {
    // CH2 at frequency = 2047 → period = (2048-2047)*2 = 2. The channel
    // frequency timer steps once per two T-cycles (2 MHz), so the duty
    // position advances every 4 T-cycles.
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    apu.write(0xFF16, 0b10_000000); // duty 2 (50%), no length
    apu.write(0xFF17, 0xF0); // envelope: initial 15, DAC on
    apu.write(0xFF18, 0xFF); // freq lo = 0xFF
    apu.write(0xFF19, 0x87); // freq hi (high 3 bits = 7 → freq = 0x7FF = 2047) + trigger

    let mut highs = 0;
    let mut lows = 0;
    // Past the silent first step, to the second.
    let mut div = run_t(&mut apu, 0, 12);
    for _ in 0..8 {
        for _ in 0..4 {
            div = div.wrapping_add(1);
            apu.tick(div);
        }
        let sample = apu.ch2.sample();
        if sample > 0.0 {
            highs += 1;
        } else if sample < 0.0 {
            lows += 1;
        }
    }
    assert_eq!(highs, 4, "50% duty produces 4 high steps per 8");
    assert_eq!(lows, 4, "50% duty produces 4 low steps per 8");
}

// -- Sample emission --------------------------------------------------

#[test]
fn samples_emitted_at_approximately_48_khz() {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    // Run for one second of Game Boy time.
    let _ = run_t(&mut apu, 0, MASTER_HZ);
    // Buffer is bounded; just confirm we emitted a healthy stream.
    // The cap (~8192 floats = ~4096 stereo pairs) caps long runs.
    assert!(
        apu.samples_buffered() >= 1024,
        "got {} samples in 1s",
        apu.samples_buffered()
    );
}

#[test]
fn drain_samples_returns_buffered_floats_in_order() {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    let _ = run_t(&mut apu, 0, 1000);
    let mut dest = [0.0f32; 16];
    let written = apu.drain_samples(&mut dest);
    assert!(written > 0, "drain produced {written} samples");
    // After drain, the same slots aren't re-read.
    let again = apu.drain_samples(&mut dest);
    assert!(again < written + 16);
}

#[test]
fn channel_frequency_timers_run_at_2mhz() {
    // The channel frequency timers advance once per *two* T-cycles, not
    // once per T-cycle — the reload values are calibrated for that
    // 2 MHz cadence. Ticking every T-cycle ran every channel an octave
    // too high. CH3 at frequency 0x7FE (2046) steps every
    // (2048 - 2046) * 2 = 4 T-cycles, so eight steps take 32 T-cycles —
    // not the 16 a per-T-cycle (4 MHz) tick would give.
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80); // power on
    apu.write(0xFF1A, 0x80); // NR30: DAC on
    apu.write(0xFF1D, 0xFE); // NR33: frequency low byte
    apu.write(0xFF1E, 0x87); // NR34: trigger + frequency high bits → 0x7FE

    let mut div: u16 = 0;
    // Skip the one-time wave-trigger delay: run to the first step.
    let mut pos = apu.ch3.sample_position;
    while apu.ch3.sample_position == pos {
        div = div.wrapping_add(1);
        apu.tick(div);
    }
    pos = apu.ch3.sample_position;
    // Measure the T-cycles the next eight steady-state steps take.
    let mut steps = 0;
    let mut t = 0;
    while steps < 8 {
        div = div.wrapping_add(1);
        apu.tick(div);
        t += 1;
        if apu.ch3.sample_position != pos {
            steps += 1;
            pos = apu.ch3.sample_position;
        }
    }
    assert_eq!(
        t, 32,
        "8 wave steps should take 32 T-cycles at 2 MHz, got {t}"
    );
}

// -- Channel timing, from SameSuite ------------------------------------

/// Powers the APU on, lets `write` set it up, and returns the T-cycles from
/// there until `level` is no longer 0.
fn delay_to_first_output(write: impl Fn(&mut Apu), level: impl Fn(&Apu) -> u8) -> u32 {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    write(&mut apu);
    let mut div = 0u16;
    (1..0x1_0000)
        .find(|_| {
            div = div.wrapping_add(1);
            apu.tick(div);
            level(&apu) != 0
        })
        .expect("the channel made no sound")
}

/// `channel_1_delay` and `channel_1_duty`: the first duty step ends after a
/// sample and two cycles more, and only then is there any output.
#[test]
fn a_square_channel_starts_two_cycles_late() {
    let delay = delay_to_first_output(
        |apu| {
            apu.write(0xFF16, 0xC0); // 75%, high from the second step on
            apu.write(0xFF17, 0xF0);
            apu.write(0xFF18, 0xF0); // 16 cycles a step
            apu.write(0xFF19, 0x87);
        },
        |apu| apu.pcm12() >> 4,
    );
    assert_eq!(delay, (16 + 2) * 4);
}

/// `channel_1_duty_delay`: a new duty shows at the next step, not at once.
#[test]
fn a_duty_write_waits_for_the_next_step() {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    apu.write(0xFF16, 0xC0);
    apu.write(0xFF17, 0xF0);
    apu.write(0xFF18, 0xF0);
    apu.write(0xFF19, 0x87);
    let div = run_t(&mut apu, 0, (16 + 2) * 4);
    assert_eq!(apu.pcm12(), 0xF0);
    apu.write(0xFF16, 0x00); // 12.5%, low at the second and third steps
    let div = run_t(&mut apu, div, 16 * 4 - 1);
    assert_eq!(apu.pcm12(), 0xF0);
    run_t(&mut apu, div, 1);
    assert_eq!(apu.pcm12(), 0x00);
}

/// `channel_1_sweep_restart`: a sweep that overflows stops the channel only
/// once the check has run, and turning the sweep off first prevents it.
#[test]
fn turning_the_sweep_off_cancels_its_overflow_check() {
    for (cancel, playing) in [(false, 0), (true, 1)] {
        let mut apu = Apu::new();
        apu.write(REG_NR52, 0x80);
        apu.write(0xFF10, 0x11);
        apu.write(0xFF12, 0xF0);
        apu.write(0xFF13, 0xFF);
        apu.write(0xFF14, 0x87); // 2047 + 1023 overflows
        assert_eq!(apu.read(REG_NR52) & 1, 1, "the check takes time");
        if cancel {
            apu.write(0xFF10, 0x00);
        }
        run_t(&mut apu, 0, 64);
        assert_eq!(apu.read(REG_NR52) & 1, playing, "cancel {cancel}");
    }
}

/// `channel_3_first_sample` and `channel_3_restart_stop_delay`: nothing plays
/// before the first fetch, even if the channel had played before.
#[test]
fn channel_3_is_silent_until_its_first_fetch() {
    let mut apu = Apu::new();
    apu.write(REG_NR52, 0x80);
    for addr in 0xFF30..=0xFF3F {
        apu.write(addr, 0xFF);
    }
    apu.write(0xFF1C, 0x20);
    let mut div = 0;
    for _ in 0..2 {
        apu.write(0xFF1A, 0x80);
        apu.write(0xFF1D, 0x00);
        apu.write(0xFF1E, 0x87); // 256 ticks at 2 MHz a sample
        div = run_t(&mut apu, div, (256 + 2) * 2);
        assert_eq!(apu.pcm34(), 0x00);
        div = run_t(&mut apu, div, 2);
        assert_eq!(apu.pcm34(), 0x0F);
        apu.write(0xFF1A, 0x00);
    }
}

/// `channel_3_wave_ram_sync`: on a Color, wave RAM reads as the byte being
/// played. The original Game Boy only answers as the channel fetches.
#[test]
fn wave_ram_reads_the_playing_byte_on_a_color() {
    for (color, expected) in [(false, 0xFF), (true, 0x12)] {
        let mut apu = Apu::new();
        apu.set_color(color);
        apu.write(REG_NR52, 0x80);
        apu.write(0xFF30, 0x12);
        apu.write(0xFF35, 0x34);
        apu.write(0xFF1A, 0x80);
        apu.write(0xFF1E, 0x87);
        run_t(&mut apu, 0, 16);
        assert_eq!(apu.read(0xFF35), expected, "color {color}");
    }
}

/// `channel_4_delay` and `channel_4_frequency_alignment`: the cycle at which
/// the 7-bit LFSR's seventh shift is heard, for a trigger on an even cycle.
#[test]
fn channel_4_starts_with_half_a_period_and_its_alignment() {
    let cases = [
        (0x08, 2, 2),
        (0x18, 4, 2),
        (0x28, 8, 2),
        (0x38, 16, 2),
        (0x09, 4, 3),
        (0x0A, 8, 1),
        (0x0B, 12, 1),
        (0x1A, 16, 1),
        (0x29, 16, 3),
    ];
    for (poly, period, start) in cases {
        let delay = delay_to_first_output(
            |apu| {
                apu.write(0xFF21, 0xF0);
                apu.write(0xFF22, poly);
                apu.write(0xFF23, 0x80);
            },
            |apu| apu.pcm34() >> 4,
        );
        assert_eq!(delay, (6 * period + period / 2 + start) * 4, "${poly:02X}");
    }
}

/// `channel_4_freq_change`, whose cases change a 4-cycle period to a 16-cycle
/// one. A new divisor restarts the divider, on its own grid.
#[test]
fn a_new_noise_divisor_restarts_the_divider() {
    // Old and new register, cycles from trigger to write, and cycles from the
    // write until the output falls.
    let cases = [
        (0x18, 0x38, 117, 21),
        (0x18, 0x1A, 117, 28),
        (0x18, 0x38, 118, 20),
        (0x18, 0x1A, 118, 25),
        (0x09, 0x38, 117, 31),
        (0x09, 0x1A, 117, 20),
        (0x09, 0x38, 118, 31),
        (0x09, 0x1A, 118, 17),
    ];
    for (old, new, at, falls) in cases {
        let mut apu = Apu::new();
        apu.write(REG_NR52, 0x80);
        apu.write(0xFF21, 0xF0);
        apu.write(0xFF22, old);
        apu.write(0xFF23, 0x80);
        let div = run_t(&mut apu, 0, at * 4);
        apu.write(0xFF22, new);
        let div = run_t(&mut apu, div, (falls - 1) * 4);
        assert_eq!(apu.pcm34(), 0xF0, "${old:02X} to ${new:02X} at {at}");
        run_t(&mut apu, div, 4);
        assert_eq!(apu.pcm34(), 0x00, "${old:02X} to ${new:02X} at {at}");
    }
}

#[test]
fn timing_round_trips_in_one_byte_and_reads_older_states() {
    for frame_step in [0, 7, MISSED_STEP] {
        for phase in 0..4 {
            let back = Timing::from(u8::from(Timing { frame_step, phase }));
            assert_eq!((back.frame_step, back.phase), (frame_step, phase));
        }
        let old = Timing::from(frame_step);
        assert_eq!((old.frame_step, old.phase), (frame_step, 0));
    }
}

// -- Running a stretch at once -------------------------------------------

fn random(state: &mut u32) -> u32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state >> 3
}

/// `run` against `tick`, with register writes at random moments, a counter
/// that is reset now and then, and the samples compared too.
#[test]
fn running_a_stretch_matches_ticking_through_it() {
    for seed in 1..=16_u32 {
        let mut state = seed.wrapping_mul(0x9E37_79B9);
        let mut run = Apu::new();
        run.set_color(seed % 2 == 0);
        run.write(REG_NR52, 0x80);
        let mut ticked = run.clone();
        let mut div = 0_u16;
        let mut heard = 0;
        for _ in 0..6_000 {
            let most = if random(&mut state) % 8 == 0 {
                9_000
            } else {
                60
            };
            let cycles = random(&mut state) % most;
            run.run(div, cycles);
            div = run_t(&mut ticked, div, cycles);
            assert!(
                postcard::to_allocvec(&run) == postcard::to_allocvec(&ticked),
                "seed {seed}"
            );
            assert!(run.samples == ticked.samples, "seed {seed}: samples");
            heard += run.samples.iter().filter(|sample| **sample != 0.0).count();
            run.samples.clear();
            ticked.samples.clear();
            if random(&mut state) % 16 == 0 {
                div = 0;
                continue;
            }
            let value = random(&mut state) as u8;
            let (register, value) = match random(&mut state) % 12 {
                0..=3 => (0xFF10 + random(&mut state) as u16 % 0x17, value),
                // Triggers, and loud enough to hear.
                4 => (0xFF14 + 5 * (u16::from(value) % 3), value | 0x80),
                5 => (0xFF12 + 5 * (u16::from(value) % 2), value | 0xF0),
                6 => (0xFF1A, 0x80),
                7 => (0xFF21, value | 0xF0),
                8 => (0xFF23, value | 0x80),
                9 => (WAVE_RAM_START + u16::from(value & 15), value),
                // Mostly on.
                _ => (REG_NR52, if value < 8 { 0 } else { 0x80 }),
            };
            run.write(register, value);
            ticked.write(register, value);
        }
        assert!(heard > 10_000, "seed {seed}: only {heard} samples");
    }
}
