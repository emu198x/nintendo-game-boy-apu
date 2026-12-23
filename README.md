# nintendo-game-boy-apu

The Game Boy's audio processing unit: two square channels, a wave channel and
a noise channel, mixed to stereo, as a Rust crate you can use on its own.

| Crate | Registry |
|---|---|
| [`emu198x-nintendo-game-boy-apu`](https://github.com/emu198x/nintendo-game-boy-apu/tree/main/crates/emu198x-nintendo-game-boy-apu) | [crates.io](https://crates.io/crates/emu198x-nintendo-game-boy-apu) |

Part of [Emu198x](https://emu198x.github.io/), a family of cycle-accurate
retro-computing emulators. The Game Boy and Game Boy Color machines use it.

## What it models

The crate models the APU of the original Game Boy (DMG) and the Game Boy
Color (CGB), registers `$FF10` to `$FF26` and wave RAM at
`$FF30` to `$FF3F`.

- **Channel 1:** a square wave with frequency sweep.
- **Channel 2:** a square wave without sweep.
- **Channel 3:** a 32-step wave table played from wave RAM.
- **Channel 4:** noise from a 15-bit or 7-bit shift register, clocked by a
  divider and a 14-bit counter.
- **Start-up and restart delays**, and when a write to a playing channel's
  duty, frequency, sweep or envelope register takes effect.
- **Frame sequencer:** it steps on the falling edge of bit 12 of the timer's
  internal counter. Length counters, sweep and envelopes hang off it.
- **Power-on:** switching the APU on while that bit is already high misses
  the first step.
- **PCM12 and PCM34:** the Game Boy Color's readable output levels. `pcm12()`
  and `pcm34()` give the values; the machine decides whether to map them.
- **Output:** one stereo pair of `f32` samples at 48 kHz, made by a
  fractional accumulator over the 4.194304 MHz master clock.

The crate owns no bus. The caller ticks it once per T-cycle, passes in the
timer's internal counter, and reads and writes its registers. The caller
also drains the samples. Host-side mixer controls, such as per-channel mute
and gain, are not visible to emulated software.

An `Apu` starts as the DMG's. Call `set_color(true)` for the CGB's, which
differs in wave RAM access while channel 3 plays and in what happens to the
length counters when the APU is off. A saved state doesn't hold that choice, so
call it again after loading one. The source also offers a post-boot-ROM start state with
the sweep and envelope values of channel 1 as parameters, so a machine can
give the values its own model leaves.

## Using it

```rust
use emu198x_nintendo_game_boy_apu::{Apu, REG_NR52};

let mut apu = Apu::new();
apu.write(REG_NR52, 0x80); // power the APU on

// The machine ticks the APU once per T-cycle with the timer's counter.
let mut div: u16 = 0;
for _ in 0..4096 {
    div = div.wrapping_add(1);
    apu.tick(div);
}

let mut out = [0.0_f32; 64];
let written = apu.drain_samples(&mut out);
```

The [API documentation](https://docs.rs/emu198x-nintendo-game-boy-apu) is on
docs.rs.

## How it is checked

The tests are unit tests in
[`src/tests.rs`](https://github.com/emu198x/nintendo-game-boy-apu/blob/main/crates/emu198x-nintendo-game-boy-apu/src/tests.rs)
and in the channel modules. They cover power-on state, register reads and
writes with the APU off, the frame sequencer, length counters, sweep,
envelopes, wave RAM access and sample output.

| Area | Checked against |
|---|---|
| Channel start-up and restart delays, writes to a playing channel, and wave RAM on a CGB | [SameSuite](https://github.com/LIJI32/SameSuite) and Blargg's `cgb_sound`. Each test names the program its numbers come from |
| Everything else above | The tests name no source |

The tests here do not run those programs. The
[Game Boy repository](https://github.com/emu198x/nintendo-game-boy#samesuite)
does, and also runs Blargg's `dmg_sound`. No test compares the crate with a
recording from a real Game Boy.

## Known accuracy bugs

Every Emu198x chip shares one issue tracker, in the
[emulator's repository](https://github.com/emu198x/emu198x/issues?q=is%3Aissue%20is%3Aopen%20label%3Achip%3Anintendo-game-boy-apu),
where this chip's issues carry the `chip:nintendo-game-boy-apu` label. This
list was last checked against it on 10 December 2026.

No accuracy bugs are open against this chip.

## Uncertainties

These are places where I don't know that the crate is right.

- **The DMG's timing inside a cycle.** SameSuite's channel tests need a CGB,
  and the crate follows the results it gives for a CPU CGB D or E. It uses the
  same timing for the DMG, including the volume changes that a write to `NR12`
  or `NR22` makes. Pan Docs says those differ between models.
- **Other CGB revisions and the AGB.** SameSuite has a frequency write landing
  one tick earlier on some of them, and extra length clocking on a CPU CGB B
  and older. The crate models neither.
- **A write to `NR42` on a playing channel.** SameSuite covers `NR12` and
  `NR22` only, so channel 4's volume doesn't change until the next envelope
  step.
- **Channel 4 between whole cycles.** The delays with a divisor other than 0
  were measured at normal speed, so half-cycle positions in double speed are an
  assumption. So is the longer delay when such a channel is restarted.
- **Which half of the clock the channels run on.** The channels advance on
  every second T-cycle, locked to the low bit of the timer counter. The
  source says no passing test pins down which parity is right, because the
  test that would constrain it is still on an allow-list.

## Not modelled

Nothing is recorded as deliberately left out.

## Reporting a difference from real hardware

Open an issue on
[emu198x/emu198x](https://github.com/emu198x/emu198x/issues/new/choose),
whether you use this crate on its own or inside the emulator. This
repository takes pull requests but not issues, so that every report is in
one place and nobody has to know which chip is at fault before filing.

The most useful reports name the Game Boy model and revision, include the
program or register sequence, and say what real hardware does and how you
know: a manual page, a recording, or a test from a suite such as Blargg's.

## Contributing

See the [contributing guide](https://github.com/emu198x/.github/blob/main/CONTRIBUTING.md).
A fix should cite the hardware source it follows and come with a test that
fails without it.

## Releases and licence

The crate is versioned on its own and bumps only when it changes; see the
[changelog](https://github.com/emu198x/nintendo-game-boy-apu/blob/main/crates/emu198x-nintendo-game-boy-apu/CHANGELOG.md).
Releases go through release-plz: merging its release pull request tags the
crate and publishes it.

Licensed GPL-2.0-or-later.
