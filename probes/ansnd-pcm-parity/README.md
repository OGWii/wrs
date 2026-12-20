# ANSND PCM parity

Run [the native C control](oracle.c) and [the Rust probe](src/main.rs)
separately in private headless Dolphin profiles. The single-voice
fixture plays 1,536 frames of signed mono PCM16 at unity pitch, with left gain
0.5 and right gain 0.25. Output is nominally 48 kHz. Input defaults
to 48 kHz; select 24 kHz, 32 kHz or 96 kHz to exercise resampling. Both start at frame zero without
a loop or delay. The targets use flushed main memory on Wii and
confirmed ARAM DMA on GameCube.

Each guest counts leading silent callbacks, then retains exactly
three consecutive 960-byte completed banks, including any later
silence. A guest reports success only after it captures all three.
The verifier checks alternate bank pointers, matches each DOL
with its ELF, and requires LLE DSP activity in the emulator capture.
The [comparison](compare.py) checks every byte and independently
checks signed right/left values at fixed interior frames. Both guests
report the actual compiled input rate. The verifier rejects a run
if that rate does not match the requested rate.

## Result

For the unity fixture, Dolphin NoGUI 2609b-dirty ran all four normal builds with the LLE
interpreter and no host audio output. Each console matched all
2,880 retained bytes between C and Rust. The complete PCM SHA-256
was `e8d45958ca7e24c92f38ca94a9f47c4f3b412e1b2ee47b9e46da9300af939edf`
on both consoles. C exposed three leading silent callbacks before
the first retained bank. Rust exposed none. The verifier records
the difference separately; it does not remove silence after the
first retained bank or qualify callback startup timing.

## 24 kHz input

The half-rate runs matched all 2,880 retained bytes separately on
Wii and GameCube. The pinned C frequency calculation
(`src/ansndlib.c:348–374`) produces relative Q16.16 `0x00008000`
on Wii and `0x00007FE3` on GameCube. The GameCube clock for this
mode is 54 MHz divided by 1,124. Both relative rates select the
DSP's sinc resampler rather than the unity bypass
(`src/dspmixer.s:394–456,509–527`). The captures on the two
consoles are not interchangeable.

| Console | Complete PCM SHA-256 |
| --- | --- |
| Wii | `9f245d5686730a7ad236bbdf453cbc16465b7f01e9395486acde8166dd7221c7` |
| GameCube | `f56c5e645d8ee66e0a98f3e65b4367959f41d6acdc3f3d6026994e2cfc0203f0` |

The check compares every retained byte with the C fixture on the
same console. It separately checks the ideal signed right/left
gains at output frames 120, 360 and 600. Each 120-input-frame
plateau spans about 240 output frames at this input rate, so
these positions distinguish the half-rate fixture from unity.
The gain check allows at most 16 signed PCM units of error.
All six values on each console matched the ideal values exactly.

This resampling fixture uses one waveform, gain pair and voice.
Other resampling ratios remain open.

## 32 kHz PCM input

The `pcm-32k` profile uses the same mono PCM16 waveform and
gains as the single-voice fixture, with a 32 kHz input and
nominal 48 kHz output. Pinned C and Rust matched all 720
stereo frames within each console in Dolphin DSP LLE. The
independent right/left checks at output frames 90, 270, 450
and 630 matched (-2560, -5120), (-2048, -4096), (-1536, -3072)
and (-1024, -2048) exactly.

| Console | Complete PCM SHA-256 for both drivers |
| --- | --- |
| Wii | `d837923a4570a0250cf07c009b37ae08f6b9f5b754bbfb5d8bbb8b251406b405` |
| GameCube | `8f55d537cf97d5012512abf7756ac89c1feef07628484a05b6fb4f64933aba89` |

No exception is needed. The check does not cover natural
termination, callback timing or physical playback.

## 96 kHz PCM input

The `pcm-96k` profile uses the same mono PCM16 waveform and
gains with a 96 kHz input and nominal 48 kHz output. Pinned C
and Rust matched all 720 stereo frames within each console
in Dolphin DSP LLE. The four independent right/left gain
checks at output frames 30, 90, 150 and 210 were within one
signed sample unit of the ideal gain.

Wii uses a 2:1 rate step (0x20000) and GameCube uses 0x1ff8b.
Both take the sinc filter path. Within the three captured
banks, both drivers read 480/960/1440 source samples on Wii
and 479/959/1438 on GameCube.

| Console | Complete PCM SHA-256 for both drivers |
| --- | --- |
| Wii | `594c5bebe2740cd6d97a6bb878c15e39a41be359282639e53aa420b3498ffa8b` |
| GameCube | `9f3224732ea5cc22802985dd46ad84ac943408e8e5a81dc4eb7799572f2b3efc` |

No exception is needed. The check does not cover natural
termination, callback timing or physical playback.

## Stereo PCM channel routing

The `pcm-stereo` profile plays one signed 16-bit stereo voice
at nominal 48 kHz with independently varied left and right
plateaus. It supplies big-endian left/right input pairs with
left gain 0.5 and right gain 0.25. The output DMA banks
store right/left pairs.

On both Wii and GameCube Dolphin LLE, pinned C and Rust
matched all 720 stereo frames. All six independent channel
and gain checks matched exactly. At four of those checks,
one channel carried a nonzero signal while the other was
exactly zero. The complete PCM SHA-256 was
`9dd885a722f3e06f6b89b3e72e8e3e080bbe531d73544d2f6e1a97905d7b30ba`
in all four captures. This verifies the channel mapping for
this fixture, not callback timing, termination or physical
playback.

## Signed 8-bit mono PCM

The `pcm-mono8` profile plays 1,536 one-byte signed mono
samples at nominal 48 kHz, with left gain 0.5 and right gain
0.25. The source repeats signed plateaus -100, 70, -31, 19,
100 and -80. The DSP uses byte-addressed input and scales
each signed value by 256 before applying the mix gains.

Pinned C and Rust matched all 720 stereo frames in Wii and
GameCube Dolphin LLE. All six independent gain checkpoints
matched exactly, including right/left (-6400, -12800) at
frame 60 and (-1984, -3968) at frame 300. All four captures
had complete PCM SHA-256
`8774e0f6bce196332c50ba3a1d2450cc6365330af42549c0bb4aa302aa002b6a`.
The trace verified 240/480/720 decoded byte samples at the
three bank boundaries. No exception is needed. The check
does not cover natural termination, callback timing or
physical playback.

## Two-voice clipping

The clip fixture starts two full-gain voices in one DSP cycle.
Both use the same signed mono 48 kHz input. Successive 120-frame
plateaus are +30000, −30000, +4096, −4096, +24000 and −24000.
The pinned C driver sets full gain to Q15 `0x7FFF`
(`src/ansndlib.c:445–446`). The DSP mixes and stores signed
high words (`src/dspmixer.s:357–366`). Independently of the
complete C/Rust byte comparison, each channel must give
+32767, −32768, +8190, −8192, +32767 and −32768 at the six
plateau centers. The middle pair is the non-clipping control.

Wii and GameCube matched 2,880 bytes per console against native C,
including transitions, and matched all six stereo oracle frames.
The clip PCM SHA-256 on both consoles was
`33990503af638b8cdfbfe64e922d9bb22e5ef13dfbee7c62212fcb25a7371869`.
The repeated rails can make the first and third banks identical.
The verifier still requires three captured banks, alternating
bank addresses and different data in at least two banks.

No production Rust code changed and no physical console ran.
This test does not establish mixer parity for looping, ADPCM
or physical output.

## Three-voice mix order

Both fixtures start three full-gain mono voices at 48 kHz in
one DSP cycle. The guests require allocator IDs 0, 1 and 2,
which map directly to the corresponding DSP parameter blocks.
Inputs are the clip waveform and its exact inverse. The table
gives source polarity in ascending DSP slot order and the signed
values at six plateau centers on **each** output channel.

| Profile | Slots 0, 1, 2 | Signed PCM values |
| --- | --- | --- |
| `order-a` | original, original, inverse | 2767, −2769, 4094, −4097, 8767, −8769 |
| `order-b` | original, inverse, original | 29998, −30001, 4094, −4097, 23998, −24001 |

The pinned DSP walks slots in ascending order and reloads the
stored PCM after each voice (`src/dspmixer.s:319–366`). The
oracle floors each voice's Q15 product with gain `0x7FFF` and
saturates the sum after every add. At input +30000, for example,
`order-a` clamps the sum of the first two voices to 32767
before subtracting 30000. `order-b` cancels before reaching
the rail and instead produces 29998. The small plateaus are
non-saturating controls and give the same values for both orders.

On Wii and GameCube, both profiles independently matched native C
byte for byte across three consecutive 960-byte banks, with no
error at any of the twelve signed samples per comparison.

| Profile | Complete PCM SHA-256 on both consoles |
| --- | --- |
| `order-a` | `ae0276e5f61ebb296c5681a579b4d846b5d067e6744f7bd2b1d64e079bec0e50` |
| `order-b` | `3ff94e98647e115185992b6c139e3935fb8ce1414332339205532c838e0eb4d7` |

This qualifies three particular full-gain voices, not arbitrary
slot subsets or physical hardware.

## Unequal voice and channel gains

The `gains` profile starts two signed mono PCM16 voices at 48 kHz
in the same DSP cycle. Both waveforms use 120-frame plateaus.
Slot 0 uses the clip waveform and left/right gains 0.75/0.25.
Slot 1 uses +28000, −28000, −2048, +2048, +15000 and −15000
with left/right gains 0.875/0.5.

The pinned C driver rounds each gain multiplied by `0x7FFF`
(`src/ansndlib.c:445–446,554–555`). The checker floors each
signed Q15 product and saturates each addition independently
for each channel. Both consoles gave these exact values at
the six plateau centers:

| Right | Left |
| ---: | ---: |
| 21500 | 32767 |
| −21500 | −32768 |
| 0 | 1279 |
| 0 | −1281 |
| 13500 | 31123 |
| −13500 | −31125 |

The left channel alone clips on the first two plateaus. The right
channel alone cancels on the middle two. The last two are
non-clipping controls for both channels. A channel swap or a gain
pair applied to the wrong waveform changes the expected PCM.
Reordering both waveform-and-gain pairs together does not change
this two-voice mix; the three-voice profiles test ordering.

Rust and pinned C matched every byte of three completed banks on
Wii and GameCube Dolphin LLE. The 2,880-byte PCM SHA-256 was
`ff60a7b168cfd28323003172d599c7789d7c985fbeed1bfe79e6367f326871cd`
on both. No physical hardware ran.

## Looped mono PCM

The `loop` fixture plays a signed mono 48 kHz ramp
(`16 * (frame - 300)`) at unity pitch with left/right gains
0.5/0.25. Playback starts at source frame 17, then wraps
from frame 225 to frame 53. The configured loop is half-open
`[53, 226)`: the pinned C driver writes the inclusive DSP end
address at frame 225 (`src/ansndlib.c:1020–1029`). The DSP
reloads the loop address on overflow (`src/dspmixer.s:631–676`).

The comparator checks all 720 stereo frames, in addition
to comparing the 2,880 captured bytes with native C. The wraps
occur at output frames 209, 382 and 555, in three different banks.
At each wrap the DMA right/left values change from
(−300, −600) to (−988, −1976), then (−984, −1968).
There is no output phase adjustment. Both console runs
matched this complete PCM SHA-256:

`baf0510d610d77b36044e3c6e3e316130f04b1f9d4f53fb5ebea45ca47d04ba5`

This fixture verifies loop boundaries and continued playback, not
when an explicit stop-looping request reaches the DSP, ADPCM
looping, or physical output.

## Stop looping and play the tail

The `loop-exit` fixture uses the same ramp, start frame 17 and
loop `[53, 226)`, with a logical length of 458 source frames.
Both guests capture five consecutive 240-frame banks after the
first nonzero bank, including a full silent bank after playback.
Each guest requires one successful stop-looping command and one
finished event before reporting success.

The native C guest queues the command from the first retained
postmix callback (ordinal 0). The Rust guest submits it before
preparing the live DSP image, after retaining two banks (ordinal
2), and asserts that the DSP cursor is at source frame 218.
The native DSP trace places its published update at the same
cursor, changing the inclusive end from 225 to 457 without
resetting playback. The initial Rust prototype triggered at
ordinal 1 and exited one 173-frame loop earlier: its first
tail sample was output frame 555 instead of 728 on both
consoles. Matching the DSP cursor tests command behavior at
the same playback phase; it does not establish parity for when
each public callback can submit the command.

With that phase held constant, Wii and GameCube Dolphin LLE
matched all 1,200 stereo frames byte for byte, with no trimming
or shifting. The oracle checks every frame, including:

| Output frame | Source frame | Signed right/left |
| ---: | ---: | --- |
| 720 | 218 | (−328, −656) |
| 727 | 225 | (−300, −600) |
| 728 | 226 | (−296, −592) |
| 959 | 457 | (628, 1256) |
| 960–1199 | after completion | (0, 0) |

The complete 4,800-byte PCM SHA-256 was
`0f25947fbbd642b2a464892535d7912bf0fafb8808450b8cd277da07f243fefb`
on both consoles. ADPCM, concurrent commands, and physical output
remain outside this fixture.

## Decoded mono ADPCM

The `adpcm` profile plays a synthetic mono DSP ADPCM stream
at 48 kHz and unity pitch, starting at decoded frame zero.
It uses predictor 0, zero coefficients and history, initial
predictor/scale `0x04`, and left/right gains 0.5/0.25.
Each 8-byte codec block has 14 samples. Block `b` has scale
`4 + (b % 4)`, and sample `j` in the block has nibble
`(5*j + 3*b + 1) & 15`, with the high nibble first.
The integer oracle sign-extends each nibble, multiplies by
two to the block scale, and applies the two gains.

The logical input is 96 blocks (1,344 decoded frames);
four extra initialized blocks guard the physical input span.
The test captures three consecutive banks and compares all
720 decoded stereo frames exactly, including codec-block and
240-frame output-bank boundaries. Both Wii and GameCube Dolphin
LLE matched pinned C across all 2,880 bytes. The PCM SHA-256 was
`9c1eacd33c4809f5a065b8666a933011bb01ff7476752262251903dfc8db5f44`
on both consoles.

Native C programs the nibble at `sample_count` as the end
(`src/ansndlib.c:1088–1146`), whereas WRS uses the last sample
at `sample_count - 1`. The guard and early capture keep that
difference outside this playback comparison. This test does
not qualify nonzero predictor/history, natural end, streaming,
ADPCM looping or physical output.

## ADPCM natural end: approved boundary difference

The `adpcm-end` profile uses the first 36 codec blocks of
the ADPCM waveform (504 declared frames), followed by four
initialized guard blocks in the aligned allocation. The guard
uses predictor 0, scale 12, and payload bytes `0x78`. Its first
two decoded values are deliberately distinct and nonzero.
Each guest keeps four consecutive 240-frame banks and reports
one actual finished event; it does not discard terminal silence.

Both Wii and GameCube Dolphin LLE runs matched the independent
oracle for every frame in the declared range. At output frame
504, native C played one sample from the guard, (7168, 14336)
in signed DMA right/left order, while Rust was silent. Both
remained silent from frame 505 through 959. The traces showed
programmed inclusive end offsets of +578 nibbles in C and +575
in Rust. C reported FINISHED with one retained bank; Rust did so
with two. These are raw callback positions, not timing parity.

| Driver | First permanent silence | Complete 3,840-byte PCM SHA-256 |
| --- | ---: | --- |
| Pinned C | 505 | `819a5614ca338cfdf6baab2261fec7d3596b3b56952b55f50b9b03756a981c1c` |
| Rust | 504 | `8b3d90f23a1f32dc850e6d480c55f2c90191b7dda42f042a2754d30b155656f9` |

The approved difference is to retain Rust's declared sample
boundary, not to play the guard sample. Ordinary byte comparison
still reports a mismatch. For this fixture only, the explicit
`--adpcm-end-approved-difference` option verifies the exact C
guard sample, Rust silence, and the rest of both waveforms.
This option does not change playback or shift captures.

The Rust Dolphin trace still shows a predictor/scale update
from the mapped guard header, even though it renders no guard
sample. The test owns and maps all guard bytes. General caller
backing validation and physical hardware behavior remain open.

## ADPCM stream refill: approved boundary difference

The `adpcm-stream` profile plays a 504-frame chunk A and offers
one 560-frame chunk B. Both are independently backed and guarded
before playback. They use mono DSP ADPCM at 48 kHz, unity pitch and
left/right gains 0.5/0.25. A uses the decoded ADPCM waveform above.
B uses predictor 1, taps (0, 2048), zero codes, and declared
most-recent/previous samples (+1024, −2048). Its signed DMA
right/left samples alternate (−512, −1024) and (256, 512).
This verifies both history words rather than merely observing
that the refill emits sound.

Wii and GameCube Dolphin LLE matched every declared frame of A.
Both drivers published one refill with the same predictor/scale
and histories. The native driver programs an inclusive end at
the first sample past the declared count; Rust programs the
last declared sample. C emits a guard sample (7168, 14336) at raw
frame 504 and starts B at frame 505. Rust starts B at frame 504.
Both produce the independently predicted B sequence at their
observed positions, with no silence or duplicate frame in that
window. The 720 captured frames stop before B's end.

| Driver | First B frame | Complete 2,880-byte PCM SHA-256 |
| --- | ---: | --- |
| Pinned C | 505 | `a7c59d3dca6bfd9001bb87e81f0a5b0999ce1011b7ec1ad202a600e1d6a4f226` |
| Rust | 504 | `1c628313bc726323b9b8650e11d3a02b268474760da1dd0bf0bdd7ff9a7722c0` |

The approved difference is to switch to B without decoding A's
guard. The ordinary comparator still rejects the raw mismatch.
Use `--adpcm-stream-approved-difference` only for this profile
to verify both complete distinct captures without shifting them.
Callback timing, exhausted refills, B's natural end and physical
output remain open.

## ADPCM stream starvation: late data does not restart playback

The `adpcm-starve` profile uses the same guarded 504-frame A and
audible 560-frame B as the stream-refill fixture. It returns an
empty response to every refill request until the production DSP
reports FINISHED. B becomes available at that event; the guest
would offer B if asked and does not issue a restart or reconfigure.
The guests keep five consecutive 240-frame banks. This includes
two complete silent banks after completion.

Both Wii and GameCube Dolphin LLE received three empty refill
requests, reported FINISHED once, and made B available once.
The decoder never asked for B after FINISHED and no B data was
offered. The corresponding successful `adpcm-stream` control
plays B with the same input and declared history when offered
early. The raw FINISHED ordinals in this test were C=1, Rust=2
(number of retained banks at the event), not callback timing parity.

Both drivers matched the independent oracle through the 504
declared A frames. The same native inclusive-end error produced
exactly one guard sample at frame 504, (7168, 14336) in signed
right/left order; Rust kept the declared boundary and was silent
there. Both remained silent from frame 505 through 1199.
The approved difference does not cover any late B request or
extra output beyond this known native guard sample.

| Driver | First permanent silence | Complete 4,800-byte PCM SHA-256 |
| --- | ---: | --- |
| Pinned C | 505 | `6897ba67d11bb7fe040113f2f383aa143d0b26411544e501b2eba0e249f9987c` |
| Rust | 504 | `98a5185360e18ab8abc7ffc6ed6acbb09ebab9f3399eea50a51da3eec1548dbb` |

Strict comparison still rejects the guard difference. For this
profile only, use `--adpcm-starve-approved-difference` to check
the exact approved behavior without shifting or trimming either
capture. Explicit restart and physical playback are not qualified.

## ADPCM explicit restart with fresh history

The `adpcm-restart` profile plays the guarded 504-frame resident
voice A and waits for it to finish. After a quiet interval it
explicitly configures and starts fresh resident voice data in the
same allocated slot, without reattaching or queueing a stream
refill. B has 336 declared samples, predictor 1 with taps (0, 2048),
history (+1536, −2048), and zero initial queue state. The integer
oracle independently decodes the two histories and the signed
residuals, checks the declared sample ranges and all ten banks
without shifting either capture.

An initial run requesting restart after five retained banks on
both backends produced different audible starts: C at frame 1680
and Rust at 1440, on both consoles. The matched-phase test
requests after five banks in C and six in Rust, giving a raw B
start of 1680 in both. That is a test setup choice, not a claim
that public callback timing matches. Both runs report two
FINISHED events, one allocation and one explicit restart; the
raw completion counts are recorded separately.

| PCM evidence | Signed right/left |
| --- | --- |
| Last A frame, 503 | (−160, −320) |
| First B frame, 1680 | (−508, −1016) |
| Second B frame, 1681 | (400, 800) |
| Last B frame, 2015 | (384, 768) |

Native C emits guard audio only at frames 504 and 2016. Rust is
silent at both frames. This is the already approved difference
for output past each declared sample count, not a restart timing
exception. At the matched phase, every other byte of the
9,600-byte output matches on Wii and GameCube Dolphin LLE. The
raw comparison continues to reject the difference. The option
`--adpcm-restart-approved-difference` verifies this fixture's
two exact guard positions and complete captures without shifting.

| Driver | Complete PCM SHA-256 |
| --- | --- |
| Pinned C | `775e560845eac55d30a7a2b58a2a2ef2495cfe91e0181dd15db64e6f5aa5d3e0` |
| Rust | `a98ff17fd498e2041350c2bc79bb4f304a470629f15640628ea6613ffcc78190` |

This exercise does not qualify reinstalling a live stream,
callback timing, or physical console output.

## ADPCM looping restores decoder history

The `adpcm-loop` profile uses 112 declared mono ADPCM samples
with 96 initialized backing bytes at 48 kHz and unity pitch.
Its decoder uses predictor 1, taps (0, 2048), and gains
0.5/0.25 left/right. The initial previous samples are
(+1536, −2048); each loop instead uses (−3072, +4096).
The nonzero residuals at source frames 14 and 82 make a stale
reload detectable on later repeats, not just the first wrap.

Native C takes an inclusive last decoded sample (83); WRS
takes an exclusive end (84). The same start (14) and end
program identical relative nibble addresses: loop start +18,
end +95, initial current +2. The first wrap is output frame 84
and the next nine follow every 70 frames, through output 714.
Each wrap produces (1028, 2056) then (−768, −1536) in signed
right/left order. The oracle checks the complete independent
recurrence, not just these transitions.

All 720 stereo frames matched pinned C byte for byte on both
Wii and GameCube Dolphin LLE. Neither guest reported FINISHED.
The untrimmed 2,880-byte PCM SHA-256 was
`64407185581744a8b3fa1593ce559d6a91534a432d8fc7c158540e12aa7b56e7`.
This qualifies the chosen loop history and endpoints, not
ADPCM stop-looping, arbitrary predictor coefficients, or physical
output.

## ADPCM exit preserves live decoder history

The `adpcm-loop-exit` fixture starts with the same guarded
112-frame source and loop [14, 84) as the ADPCM loop test.
The logical tail in blocks 6 and 7 now uses predictor 1 at scale
5, with marker nibble pairs (+2, −3) and (−1, +2).
C queues stop-looping from retained postmix ordinal 0; Rust
does it before preparing the live image after two retained
banks. Both affect the DSP at output frame 720, when it is
about to decode source frame 20. The command preserves the live
sample cursor and both decoder histories. The different guest
trigger points are recorded separately, not treated as callback
timing parity.

The decoder continues to source frame 84 instead of jumping
back to 14 again. The independent oracle checks all five raw
banks, including these signed DMA right/left values:

| Output frame | Observation | Right/left |
| ---: | --- | --- |
| 783 | Last sample of the former loop region | (−768, −1536) |
| 784, 785 | First two tail samples | (1036, 2072), (−792, −1584) |
| 798, 799 | Start of second tail block | (1028, 2056), (−776, −1552) |
| 811 | Last declared sample | (−776, −1552) |
| 812 | C-only guard; Rust is silent | C (2560, 5120) |
| 813–1199 | Both silent | (0, 0) |

Both Wii and GameCube Dolphin LLE captured one stop-looping
command and one FINISHED. The strict comparison rejects the
single native guard sample at frame 812. With the scoped
`--adpcm-loop-exit-approved-difference` option, the checker
requires that known count overrun on C and silence on Rust,
with no other raw differences. The full PCM SHA-256 digests are:

| Driver | SHA-256 |
| --- | --- |
| Pinned C | `3d317c23d0bff374b05e24d3190c1f1f0b29f1e0a772f5b518736bc8985ef559` |
| Rust | `1b4619653e73f19bdf4b0fa546ee0b595eb1a7aa8b2993e9bbd71d86df5355a8` |

The test does not claim callback-timing parity or physical output.

## ADPCM half-rate resampling

The `adpcm-half-rate` profile feeds a 24 kHz mono ADPCM source
to the nominal 48 kHz output at unity pitch. It uses predictor
zero, zero initial history, alternating signed plateaus and left
and right gains of 0.5 and 0.25. The capture covers three active
banks, or 720 stereo frames, before the voice reaches its end.

Pinned C and Rust match all 2,880 PCM bytes on each platform in
Dolphin LLE. Output frames 112, 336 and 560 contain right/left
pairs (383, 767), (-320, -640) and (191, 383) on both platforms.
The DSP uses rate steps 0x8000 on Wii and 0x7fe3 on GameCube;
each backend reads 120/240/360 source samples by the three Wii
bank boundaries and 119/239/359 on GameCube. The strict comparisons
are within each console, not across consoles:

| Platform | PCM SHA-256 for both drivers |
| --- | --- |
| Wii | `55d8439dc183bf3d701b5d6a3d510548bf458647a3bfa8280ee44cd1d91623c8` |
| GameCube | `f64bf35e5e3032e9123a6e4db77dfb1ed86deabc06d7532a33b51e0c60e715f4` |

No exception is needed. Natural termination at this rate,
other pitch ratios, and physical playback are outside this check.

## ADPCM half-rate natural end

The `adpcm-half-rate-end` profile declares 252 decoded mono
samples at 24 kHz. It uses predictor zero and zero initial
history. The 192-byte backing contains 18 logical blocks, four
guard blocks and two initialized DMA padding blocks. The
guard repeats code 7, distinct from the final logical code 3.

In Wii and GameCube Dolphin LLE, the DSP read the same first
252 decoded values in both drivers. At the next read, pinned C
returned a single guard value (+1792); Rust returned zero.
All later reads were zero. The resampling filter spread the
extra C input across eight output frames, not eight additional
source reads. Both drivers published one FINISHED and a quiet
fourth bank. The raw retained FINISHED ordinal was 1 for C
and 2 for Rust; it is not a timing parity claim.

| Console | Differing output frames (zero-based) | Last nonzero, C / Rust |
| --- | --- | --- |
| Wii | 505–512 | 512 / 510 |
| GameCube | 506–513 | 513 / 511 |

Rust keeps the declared source boundary. Strict comparison
still rejects the mismatch. The scoped
`--adpcm-half-rate-end-approved-difference` check validates both
complete untrimmed captures for each console. No physical
hardware was tested.

## Reproduce the native C fixtures

Use [libansnd 2143d0bc](https://github.com/ExtremsCorner/libansnd/tree/2143d0bc8b6c4d2f67fdb2ebad8246ed97f3afd7)
and [libogc2 17ad8523](https://github.com/extremscorner/libogc2/tree/17ad8523181bc71258c4eb4ac4aacdd5169298ac).
Keep the first checkout read-only. Build libogc2's base archive
for both targets in a disposable checkout with
`make wii cube 'LIBRARIES=$(OGCLIB).a'` and the devkitPPC tools
on PATH. Set `DEVKITPRO` and `DEVKITPPC` to the installed toolchain
paths. No system installation is required.

The C checkout does not contain a generated mixer header. The
local gcdsptool rejects the pinned syntax (`subp'lsn`). Assemble
the unchanged C checkout's `src/dspmixer.s` with WRS's
[assembler](../../crates/media/ansnd/dsp/assembler.rs). The helper
derives the C header only after the 1,184-byte result matches the
independently recorded upstream export digest. This is an
independent C CPU driver with identical DSP instructions, not a
second independent assembler implementation.

Run [build-reference.sh](build-reference.sh) with the WRS,
libansnd, libogc2 and scratch paths to build the two native fixtures.
It uses GCC and elf2dol from the installed devkitPro toolchain.
Pass the optional rate `24000` for the half-rate fixture, or
`48000 clip` for clipping. Use `48000 order-a` and
`48000 order-b` for the two slot orders. Use a different
scratch parent for each rate and profile. Use
`48000 gains` for unequal gains, `48000 loop` for looping, or
`48000 loop-exit` to stop looping. Use `48000 adpcm` for ADPCM, or `48000 adpcm-end` for natural
completion, `48000 adpcm-stream` for stream refill, or
`48000 adpcm-starve` for late data after FINISHED. Use `48000 adpcm-restart` for the
explicit restart, `48000 adpcm-loop` for a repeating ADPCM voice,
or `48000 adpcm-loop-exit` to stop that loop. Use
`24000 adpcm-half-rate` for the resampled ADPCM run and
`24000 adpcm-half-rate-end` for its natural termination. Use
`32000 pcm-32k` for 32 kHz PCM or `96000 pcm-96k` for 96 kHz PCM. Use `48000 pcm-stereo` for stereo PCM or `48000 pcm-mono8`
for signed 8-bit mono PCM.

## Reproduce the Rust fixtures

Build the Wii probe as a normal DOL:

```sh
cargo xtask build-dol ansnd-pcm-parity --bin ansnd-pcm-parity \
  --manifest-path probes/ansnd-pcm-parity/Cargo.toml --no-dev \
  --output "$WORK/rust-wii.dol"
```

Use `--probe-features half-rate` for 24 kHz input or
`--probe-features clip` for the two-voice Wii build. Select
`--probe-features order-a` or `--probe-features order-b` for order,
`--probe-features gains` for unequal gains, `--probe-features loop`
for looping, `--probe-features loop-exit` to stop looping, or
`--probe-features adpcm` for ADPCM, or
`--probe-features adpcm-end` for natural completion, or
`--probe-features adpcm-stream` for stream refill, or
`--probe-features adpcm-starve` for late data after FINISHED, or
`--probe-features adpcm-restart` for explicit restart, or
`--probe-features adpcm-loop` for ADPCM looping, or
`--probe-features adpcm-loop-exit` to stop that loop. Use
`--probe-features adpcm-half-rate` for 24 kHz ADPCM and
`--probe-features adpcm-half-rate-end` for its natural termination.
Use `--probe-features pcm-32k` for 32 kHz PCM or
`--probe-features pcm-96k` for 96 kHz PCM. Use
`--probe-features pcm-stereo` for stereo PCM or
`--probe-features pcm-mono8` for signed 8-bit mono PCM.

For GameCube, use the same manifest and source with the
[GameCube build flags](../../docs/review/evidence/2026-12-19-aesnd-metrics/README.md#gamecube-dolphin).
Pass the same feature name with `--features` in the GameCube Cargo build.
Convert the matching ELF with `cargo xtask elf-to-dol`.

Use [verify.py](verify.py) with the matching ELF and DOL, a new
run path, and the debugger support at HBC
`79223e6dc9f9de996d68ba7981c7cd737e11db23`. Select `--backend c`
with elf2dol, or `--backend rust` with the built xtask executable.
Pass `--source-rate 24000` for the half-rate run or
`--profile clip` for the two-voice run. Pass `--profile order-a` or
`--profile order-b` for the three-voice runs, or `--profile gains`
for unequal gains. For looping, use `--profile loop`; to stop
looping, use `--profile loop-exit`. Use `--profile adpcm`
for ADPCM, `--profile adpcm-end` for natural completion, or
`--profile adpcm-stream` for stream refill, or
`--profile adpcm-starve` for late data after FINISHED, or
`--profile adpcm-restart` for explicit restart, or
`--profile adpcm-loop` for ADPCM looping, or
`--profile adpcm-loop-exit` to stop that loop. For 24 kHz ADPCM
use `--source-rate 24000 --profile adpcm-half-rate` or
`--source-rate 24000 --profile adpcm-half-rate-end`. For 32 kHz PCM,
use `--source-rate 32000 --profile pcm-32k`; for 96 kHz PCM,
use `--source-rate 96000 --profile pcm-96k`. For stereo, use
`--profile pcm-stereo` at the default 48 kHz. For signed 8-bit mono,
use `--profile pcm-mono8` at the same rate. Use
`compare.py C_RUN RUST_RUN` separately for each console and rate
with the same `--profile` used for capture. For the documented
ADPCM end difference, pass `--adpcm-end-approved-difference` to
`compare.py` (not to the capture verifier).
The unity runs must also match the retained unity SHA-256.

## Signed 8-bit stereo PCM

The `pcm-stereo8` profile exercises a single signed, interleaved
left/right 8-bit voice at 48 kHz. Each source channel varies
independently; the mix gains are 0.5 left and 0.25 right.
Build the native fixture with `48000 pcm-stereo8`, select
`--probe-features pcm-stereo8` for Rust, and use
`--profile pcm-stereo8` for capture and comparison.

All 720 right/left output frames match pinned C in both Wii and
GameCube Dolphin LLE. Six independent level checks matched exactly,
including four silent-channel checks and the right channel's final
signed -1 input, which produced -64. The complete PCM SHA-256 is
`69596d8f8844f1c88b417cd50a2da0f709309e8ef752add29c0cef5c4ef270bb`.
The DSP trace confirms 480, 960, and 1440 byte-addressed channel
samples through the three captured banks. This is not a timing,
termination, or physical hardware test.

## Delayed PCM onset within one output bank

The `pcm-delay` profile starts an undelayed left-only marker
and a right-only PCM voice with a requested delay of 2,500 µs.
At nominal 48 kHz, both drivers leave the right channel silent
through frame 119 and begin its unadvanced source at frame 120.
Frame zero is the start of the first retained left-marker bank,
not a startup callback.

All 720 stereo frames matched pinned C in Wii and GameCube
Dolphin LLE. The complete PCM SHA-256 is
`7f73ee16783a4760907fd7a256c1e61deaecd71d3c0673a30de2bc81c2748933`.
The DSP trace confirmed the two voices were prepared together,
the active delay field was 120, and the right input was not
advanced during the silent portion. This does not qualify
multi-bank delays, callback timing, termination, or physical
playback.

Build the native fixture with `48000 pcm-delay`, select
`--probe-features pcm-delay` for Rust, and use
`--profile pcm-delay` for capture and comparison.

## Delayed PCM onset across output banks

The `pcm-delay-long` profile requests 12,500 µs for the right
voice and keeps the same undelayed left marker and source
waveforms as `pcm-delay`. It retains four banks, including the
silent right channel before onset. Pinned C starts at frame
360, or 7.5 ms after the marker, because its first prepare
advances the full-cycle delay twice. Previously, Rust started
at frame 600. WRS now matches the observed C startup timing for
this scenario. Strict comparison requires all 960 raw frames
and rejects two captures with matching but late onset.

The measured complete PCM SHA-256 on Wii and GameCube Dolphin LLE
is `bb8ff052a1682a11c6bdaed267fd055f8a1d316932d8f622c2a78eb0ae7d184e`.
This does not qualify every delay rounding boundary, restarts
of an already-running voice, callback timing, or physical output.

Build the native fixture with `48000 pcm-delay-long`, select
`--probe-features pcm-delay-long` for Rust, and use
`--profile pcm-delay-long` for capture and comparison.

## PCM pause and resume holds the playback position

The `pcm-pause` profile plays a constant left marker and a
right-only ramp, then pauses only the right voice. The right
channel is silent from output frames 720 through 1199, while
the left marker continues. At output frame 1200, the right
voice resumes at source sample 720. DSP traces confirm no
right-channel reads during the two paused banks.

All 1,440 raw stereo frames matched pinned C on Wii and
GameCube Dolphin LLE. The PCM SHA-256 is
`a766780eb4efe675b2f9468a726c41ac3cf2a7360795aad1f001570dbd53c589`.
The commands reached the same live playback position using
different observed callback ordinals (C 0/2; Rust 2/4).
The result does not establish callback timing or physical output.

Build the native fixture with `48000 pcm-pause`, select
`--probe-features pcm-pause` for Rust, and use
`--profile pcm-pause` for capture and comparison.

## Live PCM gain changes without resetting the cursor

The `pcm-live-gain` profile keeps a constant left marker active
while a right-only ramp plays at gain 0.25. The right voice
changes to gain 0.5 at the same live source cursor in both
drivers. At frame 720, the DSP gain word changes from 8192 to
16384; the cursor remains at source sample 720 and the sample
reads continue in order. The right output goes from -1562 at
frame 719 to -3120 at frame 720; the left output stays at 4096.

The two drivers match all 1,200 output frames on Wii and
GameCube Dolphin LLE. The complete PCM SHA-256 is
`fd769c7124a9b6e26de52328337a3eb07e2dd52cb6f4f467da5964468c01ff2a`.
The raw command callback ordinals differ (C 0, Rust 2).
This check covers the tested gain step, not callback timing,
other gains or physical output.

Build the native fixture with `48000 pcm-live-gain`, select
`--probe-features pcm-live-gain` for Rust, and use
`--profile pcm-live-gain` for capture and comparison.
