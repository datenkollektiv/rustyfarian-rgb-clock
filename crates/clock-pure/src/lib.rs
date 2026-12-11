#![cfg_attr(not(test), no_std)]

//! Pure Rust clock utilities for 12-LED clock face.
//!
//! This crate provides hardware-independent time-to-LED-index mapping
//! and color manipulation utilities. It has no ESP or embedded dependencies,
//! making it fully testable on any platform.

pub mod portal_psk;

/// RGB color representation as (r, g, b) tuple.
pub type Rgb = (u8, u8, u8);

/// Maps an hour value (0-23) to the corresponding LED index (0-11).
///
/// The clock has 12 LEDs arranged in a circle. LED 0 is at the 1 o'clock
/// position, LED 11 is at the 12 o'clock position.
///
/// # Mapping
/// - 12 or 0 (midnight/noon) -> LED 11 (12 o'clock position)
/// - 1 or 13 -> LED 0 (1 o'clock position)
/// - 2 or 14 -> LED 1 (2 o'clock position)
/// - etc.
///
/// # Example
///
/// ```
/// use clock_pure::hour_to_index;
///
/// assert_eq!(hour_to_index(12), 11); // 12 o'clock -> LED 11
/// assert_eq!(hour_to_index(1), 0);   // 1 o'clock -> LED 0
/// assert_eq!(hour_to_index(6), 5);   // 6 o'clock -> LED 5
/// ```
pub fn hour_to_index(hour: u8) -> usize {
    (hour as usize + 11) % 12
}

/// Maps a minute value (0-59) to the corresponding LED index (0-11).
///
/// Each LED represents a 5-minute segment. Minutes 0-4 map to 12 o'clock,
/// minutes 5-9 map to 1 o'clock, etc.
///
/// # Mapping
/// - 0-4 -> LED 11 (12 o'clock position)
/// - 5-9 -> LED 0 (1 o'clock position)
/// - 10-14 -> LED 1 (2 o'clock position)
/// - etc.
///
/// # Example
///
/// ```
/// use clock_pure::minute_to_index;
///
/// assert_eq!(minute_to_index(0), 11);  // :00 -> 12 o'clock
/// assert_eq!(minute_to_index(5), 0);   // :05 -> 1 o'clock
/// assert_eq!(minute_to_index(30), 5);  // :30 -> 6 o'clock
/// ```
pub fn minute_to_index(minute: u8) -> usize {
    (minute as usize + 55) % 60 / 5
}

/// Maps a second value (0-59) to the corresponding LED index (0-11).
///
/// Each LED represents a 5-second segment. Identical mapping to minutes.
///
/// # Mapping
/// - 0-4 -> LED 11 (12 o'clock position)
/// - 5-9 -> LED 0 (1 o'clock position)
/// - 10-14 -> LED 1 (2 o'clock position)
/// - etc.
///
/// # Example
///
/// ```
/// use clock_pure::second_to_index;
///
/// assert_eq!(second_to_index(0), 11);  // :00 -> 12 o'clock
/// assert_eq!(second_to_index(59), 10); // :59 -> 11 o'clock
/// ```
pub fn second_to_index(second: u8) -> usize {
    (second as usize + 55) % 60 / 5
}

/// Multiplies an RGB color by a brightness factor using saturating arithmetic.
///
/// # Example
///
/// ```
/// use clock_pure::scale_color;
///
/// let color = (10, 20, 30);
/// let scaled = scale_color(color, 2);
/// assert_eq!(scaled, (20, 40, 60));
///
/// // Saturates at 255
/// let bright = scale_color((100, 100, 100), 10);
/// assert_eq!(bright, (255, 255, 255));
/// ```
pub fn scale_color(color: Rgb, factor: u8) -> Rgb {
    (
        color.0.saturating_mul(factor),
        color.1.saturating_mul(factor),
        color.2.saturating_mul(factor),
    )
}

/// Adds two RGB colors together using saturating arithmetic.
///
/// # Example
///
/// ```
/// use clock_pure::add_colors;
///
/// let a = (100, 50, 25);
/// let b = (50, 100, 75);
/// assert_eq!(add_colors(a, b), (150, 150, 100));
///
/// // Saturates at 255
/// let c = (200, 200, 200);
/// let d = (100, 100, 100);
/// assert_eq!(add_colors(c, d), (255, 255, 255));
/// ```
pub fn add_colors(a: Rgb, b: Rgb) -> Rgb {
    (
        a.0.saturating_add(b.0),
        a.1.saturating_add(b.1),
        a.2.saturating_add(b.2),
    )
}

/// Number of LEDs on the clock face.
pub const LED_COUNT: usize = 12;

/// Default brightness factor applied to the hand colors.
pub const DEFAULT_BRIGHTNESS: u8 = 10;

/// Base colors of the three clock hands (before brightness scaling).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockColors {
    /// Hour hand color.
    pub hour: Rgb,
    /// Minute hand color.
    pub minute: Rgb,
    /// Second hand color.
    pub second: Rgb,
}

impl Default for ClockColors {
    /// Hours blue (0, 0, 1), minutes green (0, 1, 0), seconds red (1, 0, 0).
    fn default() -> Self {
        Self {
            hour: (0, 0, 1),
            minute: (0, 1, 0),
            second: (1, 0, 0),
        }
    }
}

/// Renders a time onto the 12-LED clock face.
///
/// The hour hand is set first, the minute and second hands are blended on top
/// with saturating addition (so overlapping hands mix their colors), and the
/// result is scaled by `brightness`.
///
/// # Example
///
/// ```
/// use clock_pure::{render_time, ClockColors, DEFAULT_BRIGHTNESS};
///
/// let leds = render_time(12, 0, 0, &ClockColors::default(), DEFAULT_BRIGHTNESS);
/// assert_eq!(leds[11], (10, 10, 10)); // all three hands overlap -> white
/// assert_eq!(leds[0], (0, 0, 0));
/// ```
pub fn render_time(
    hour: u8,
    minute: u8,
    second: u8,
    colors: &ClockColors,
    brightness: u8,
) -> [Rgb; LED_COUNT] {
    let mut state = [(0, 0, 0); LED_COUNT];
    state[hour_to_index(hour)] = colors.hour;
    let minute_idx = minute_to_index(minute);
    state[minute_idx] = add_colors(state[minute_idx], colors.minute);
    let second_idx = second_to_index(second);
    state[second_idx] = add_colors(state[second_idx], colors.second);
    state.map(|c| scale_color(c, brightness))
}

/// Rainbow startup animation speed.
pub const RAINBOW_SPEED: u8 = 3;
/// Rainbow startup animation brightness.
pub const RAINBOW_BRIGHTNESS: u8 = 30;
/// Delay between rainbow animation frames, in milliseconds.
pub const RAINBOW_FRAME_DELAY_MS: u32 = 30;
/// Amber color of the provisioning ("pairing mode") pulse.
pub const PROVISION_COLOR: Rgb = (255, 120, 0);
/// Provisioning pulse speed.
pub const PROVISION_PULSE_SPEED: u8 = 3;
/// Provisioning pulse minimum brightness.
pub const PROVISION_MIN_BRIGHTNESS: u8 = 5;
/// Provisioning pulse maximum brightness.
pub const PROVISION_MAX_BRIGHTNESS: u8 = 60;
/// Delay between provisioning pulse frames, in milliseconds.
pub const PROVISION_FRAME_DELAY_MS: u32 = 30;
/// Red color of the "no portal PSK" fault pulse, the red twin of [`PROVISION_COLOR`].
pub const NO_PSK_COLOR: Rgb = (255, 0, 0);
/// "No portal PSK" pulse speed, slower than [`PROVISION_PULSE_SPEED`].
pub const NO_PSK_PULSE_SPEED: u8 = 1;
/// "No portal PSK" pulse minimum brightness.
pub const NO_PSK_MIN_BRIGHTNESS: u8 = PROVISION_MIN_BRIGHTNESS;
/// "No portal PSK" pulse maximum brightness.
pub const NO_PSK_MAX_BRIGHTNESS: u8 = PROVISION_MAX_BRIGHTNESS;

/// Maximum accepted tick payload length in bytes.
///
/// Longer payloads are rejected with [`TickError::TooLong`] before any
/// scanning, so a hostile publisher cannot make the parser do unbounded work.
pub const MAX_TICK_LEN: usize = 64;

/// A field of the tick payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// The `hour` field (0..=23).
    Hour,
    /// The `minute` field (0..=59).
    Minute,
    /// The `second` field (0..=59).
    Second,
}

impl Field {
    const fn name(self) -> &'static str {
        match self {
            Field::Hour => "hour",
            Field::Minute => "minute",
            Field::Second => "second",
        }
    }

    const fn max(self) -> u32 {
        match self {
            Field::Hour => 23,
            Field::Minute | Field::Second => 59,
        }
    }

    const fn slot(self) -> usize {
        match self {
            Field::Hour => 0,
            Field::Minute => 1,
            Field::Second => 2,
        }
    }
}

impl core::fmt::Display for Field {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.name())
    }
}

/// Reason a tick payload was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickError {
    /// The payload is longer than [`MAX_TICK_LEN`].
    TooLong,
    /// The payload is not a flat JSON object of unsigned decimal integers.
    Syntax,
    /// The object contains a key other than `hour`, `minute` or `second`.
    UnknownField,
    /// A field appears more than once.
    DuplicateField(Field),
    /// A field is absent.
    MissingField(Field),
    /// A field is outside its range (hour 0..=23, minute/second 0..=59).
    OutOfRange(Field),
}

impl core::fmt::Display for TickError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            TickError::TooLong => write!(f, "tick payload longer than {MAX_TICK_LEN} bytes"),
            TickError::Syntax => f.write_str("tick payload is not a flat JSON object of integers"),
            TickError::UnknownField => f.write_str("tick payload has an unknown field"),
            TickError::DuplicateField(x) => write!(f, "tick field {x} appears twice"),
            TickError::MissingField(x) => write!(f, "tick field {x} is missing"),
            TickError::OutOfRange(x) => {
                write!(f, "tick field {x} is out of range (max {})", x.max())
            }
        }
    }
}

/// A validated wall-clock time received on the tick topic.
///
/// Fields are private: the only ways to obtain one are [`parse_tick`] and
/// `TryFrom<&[u8]>`, so an out-of-range value cannot exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TickTime {
    hour: u8,
    minute: u8,
    second: u8,
}

impl TickTime {
    /// Hour of day, 0..=23.
    #[must_use]
    pub const fn hour(&self) -> u8 {
        self.hour
    }

    /// Minute, 0..=59.
    #[must_use]
    pub const fn minute(&self) -> u8 {
        self.minute
    }

    /// Second, 0..=59.
    #[must_use]
    pub const fn second(&self) -> u8 {
        self.second
    }
}

impl TryFrom<&[u8]> for TickTime {
    type Error = TickError;

    fn try_from(payload: &[u8]) -> Result<Self, Self::Error> {
        parse_tick(payload)
    }
}

struct Scanner<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Scanner<'_> {
    fn skip_ws(&mut self) {
        while matches!(self.bytes.get(self.pos), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> Result<(), TickError> {
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(TickError::Syntax)
        }
    }

    fn key(&mut self) -> Result<Field, TickError> {
        self.eat(b'"')?;
        let rest = &self.bytes[self.pos..];
        let end = rest
            .iter()
            .position(|&b| b == b'"')
            .ok_or(TickError::Syntax)?;
        let field = match &rest[..end] {
            b"hour" => Field::Hour,
            b"minute" => Field::Minute,
            b"second" => Field::Second,
            k if k.contains(&b'\\') => return Err(TickError::Syntax),
            _ => return Err(TickError::UnknownField),
        };
        self.pos += end + 1;
        Ok(field)
    }

    /// Unsigned decimal integer without sign or leading zeros; saturates.
    fn number(&mut self) -> Result<u32, TickError> {
        self.skip_ws();
        let start = self.pos;
        let mut value: u32 = 0;
        while let Some(&b) = self.bytes.get(self.pos) {
            if !b.is_ascii_digit() {
                break;
            }
            value = value.saturating_mul(10).saturating_add(u32::from(b - b'0'));
            self.pos += 1;
        }
        let digits = &self.bytes[start..self.pos];
        match digits {
            [] => Err(TickError::Syntax),
            [b'0', _, ..] => Err(TickError::Syntax),
            _ => Ok(value),
        }
    }
}

/// Parses a tick payload of the form `{"hour":14,"minute":23,"second":45}`.
///
/// Accepted: a flat JSON object with exactly the keys `hour`, `minute` and
/// `second` (any order, each once), unsigned decimal integer values without
/// leading zeros, and ASCII whitespace between tokens. Anything else is
/// rejected, including out-of-range values (hour 0..=23, minute and second
/// 0..=59) and trailing bytes.
///
/// # Errors
///
/// Returns a [`TickError`] describing the first problem found.
///
/// # Example
///
/// ```
/// use clock_pure::{parse_tick, TickError, Field};
///
/// let t = parse_tick(br#"{"hour":14,"minute":23,"second":45}"#).unwrap();
/// assert_eq!((t.hour(), t.minute(), t.second()), (14, 23, 45));
/// assert_eq!(
///     parse_tick(br#"{"hour":24,"minute":0,"second":0}"#),
///     Err(TickError::OutOfRange(Field::Hour)),
/// );
/// ```
pub fn parse_tick(payload: &[u8]) -> Result<TickTime, TickError> {
    if payload.len() > MAX_TICK_LEN {
        return Err(TickError::TooLong);
    }
    let mut sc = Scanner {
        bytes: payload,
        pos: 0,
    };
    let mut values: [Option<u32>; 3] = [None; 3];
    sc.eat(b'{')?;
    for n in 0..3 {
        if n > 0 {
            sc.eat(b',')?;
        }
        let field = sc.key()?;
        sc.eat(b':')?;
        let value = sc.number()?;
        let slot = &mut values[field.slot()];
        if slot.is_some() {
            return Err(TickError::DuplicateField(field));
        }
        *slot = Some(value);
    }
    sc.eat(b'}')?;
    sc.skip_ws();
    if sc.pos != payload.len() {
        return Err(TickError::Syntax);
    }
    let mut out = [0u8; 3];
    for field in [Field::Hour, Field::Minute, Field::Second] {
        let v = values[field.slot()].ok_or(TickError::MissingField(field))?;
        if v > field.max() {
            return Err(TickError::OutOfRange(field));
        }
        // Checked above: v <= 59.
        out[field.slot()] = u8::try_from(v).map_err(|_| TickError::OutOfRange(field))?;
    }
    Ok(TickTime {
        hour: out[0],
        minute: out[1],
        second: out[2],
    })
}

/// Renders a validated tick onto the 12-LED face; see [`render_time`].
#[must_use]
pub fn render_tick(tick: &TickTime, colors: &ClockColors, brightness: u8) -> [Rgb; LED_COUNT] {
    render_time(tick.hour, tick.minute, tick.second, colors, brightness)
}

/// Encodes milliseconds since boot as a non-zero `u32` tick timestamp.
///
/// `0` is reserved for "no tick yet", so the result is at least 1; values
/// beyond `u32::MAX` saturate.
#[must_use]
pub fn encode_tick_ms(since_boot_ms: u64) -> u32 {
    u32::try_from(since_boot_ms.max(1)).unwrap_or(u32::MAX)
}

/// How recent the last drawn tick must be for the health policy, in milliseconds.
///
/// Both tiers pass it to [`tick_is_fresh`]. Ticks arrive once a second, so a
/// clock that drew once at boot and then stalled is not healthy.
pub const HEALTH_TICK_WINDOW_MS: u64 = 10_000;

// At least two tick periods, so one late tick does not fail the check.
const _: () = assert!(HEALTH_TICK_WINDOW_MS >= 2_000);

/// Whether the last tick (an [`encode_tick_ms`] value, `0` meaning never) is
/// no older than `window_ms` at `now_ms` milliseconds since boot.
#[must_use]
pub fn tick_is_fresh(now_ms: u64, last_tick_ms: u32, window_ms: u64) -> bool {
    last_tick_ms != 0 && now_ms.saturating_sub(u64::from(last_tick_ms)) <= window_ms
}

/// Whether the wall clock (Unix seconds) has reached the build-time `floor_secs`.
///
/// A clock below the floor is the unset epoch-near default or a stale value, so TLS
/// certificate dates cannot be judged against it.
#[must_use]
pub const fn is_wall_clock_set(now_secs: u64, floor_secs: u64) -> bool {
    now_secs >= floor_secs
}

/// What the fleet image does about starting its DDI client ([`ddi_start_gate`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DdiStartGate {
    /// Keep waiting: the failure deadline has not passed and the clock or the link is missing.
    Wait,
    /// Start the DDI client.
    Start,
    /// The failure deadline has passed and the wall clock is still below the floor: the
    /// client must not start, so a pending image rolls back and a valid one keeps waiting.
    ClockUnsetAtDeadline,
}

/// Decides whether the DDI client may start.
///
/// TLS judges certificate dates against the wall clock, so the client never starts while
/// the clock is below the build-time floor (`clock_set` is [`is_wall_clock_set`]), however
/// long that takes. With a set clock it starts at link-up, or at the failure deadline
/// without a link, where the health policy must still run.
#[must_use]
pub const fn ddi_start_gate(link_up: bool, clock_set: bool, deadline_passed: bool) -> DdiStartGate {
    match (clock_set, link_up || deadline_passed, deadline_passed) {
        (true, true, _) => DdiStartGate::Start,
        (false, _, true) => DdiStartGate::ClockUnsetAtDeadline,
        _ => DdiStartGate::Wait,
    }
}

/// How the running OTA slot relates to the bootloader's app rollback ([`classify_ota_state`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotKind {
    /// The slot is confirmed, or not under rollback control (a USB-flashed image, an
    /// unreadable otadata): a reset boots it again, and nothing needs to roll back.
    NotPending,
    /// The bootloader marked the slot pending verification: unless the app marks itself
    /// valid, the next reset falls back to the previous slot.
    Pending,
    /// The slot reads `New`: a rollback bootloader would have moved it to `Pending`, so
    /// this bootloader has no app rollback and a reset would boot the same image again.
    NoRollbackBootloader,
}

/// Classifies the raw otadata image state (`esp_ota_img_states_t`) of the running slot.
///
/// Raw values: `0` New, `1` PendingVerify, `2` Valid, `3` Invalid, `4` Aborted,
/// `0xFFFF_FFFF` Undefined. Everything but `New` and `PendingVerify` needs no rollback.
#[must_use]
pub const fn classify_ota_state(raw: u32) -> SlotKind {
    match raw {
        0 => SlotKind::NoRollbackBootloader,
        1 => SlotKind::Pending,
        _ => SlotKind::NotPending,
    }
}

/// Whether the BOOT re-entry window is offered.
///
/// It needs a portal PSK (without one the portal stays closed), and never on a pending
/// image: a re-entry opens the portal or erases the stored record, and a pending image
/// must instead reset so the bootloader rolls it back.
#[must_use]
pub const fn reentry_allowed(slot: SlotKind, psk_present: bool) -> bool {
    psk_present && !matches!(slot, SlotKind::Pending)
}

/// Returns the trimmed `value` when it is set and non-blank, else `fallback`.
///
/// Used for build-time portal prefills so a padded env var cannot ship
/// whitespace; the build-script guard must trim the same way.
#[must_use]
pub fn prefill_or<'a>(value: Option<&'a str>, fallback: &'a str) -> &'a str {
    match value.map(str::trim_ascii) {
        Some(v) if !v.is_empty() => v,
        _ => fallback,
    }
}

/// How the three hands are drawn on the ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RenderMode {
    /// Each hand lights the single LED nearest its position (the default).
    #[default]
    Sharp,
    /// Each hand spreads its brightness over the two LEDs that bracket its position.
    Soft,
}

impl RenderMode {
    /// Brightness factor that suits this mode.
    ///
    /// [`DEFAULT_BRIGHTNESS`] for `Sharp`, [`SOFT_BRIGHTNESS`] for `Soft`.
    #[must_use]
    pub const fn default_brightness(self) -> u8 {
        match self {
            Self::Sharp => DEFAULT_BRIGHTNESS,
            Self::Soft => SOFT_BRIGHTNESS,
        }
    }
}

/// Brightness factor for [`RenderMode::Soft`].
///
/// PROVISIONAL: at [`DEFAULT_BRIGHTNESS`] the 5-step hands quantise too coarsely
/// to read as a split, so soft mode starts higher.
/// To be judged by eye on the rings at the hardware gate.
pub const SOFT_BRIGHTNESS: u8 = 24;

/// Full scale of the perceived-brightness domain used for the soft split.
const PERCEIVED_MAX: u32 = 255;

/// Gamma 2.0 curve mapping perceived brightness to a linear factor, both `0..=255`.
const GAMMA: [u8; 256] = build_gamma();

const fn build_gamma() -> [u8; 256] {
    let mut table = [0u8; 256];
    let mut p = 0usize;
    while p < 256 {
        // (p * p + 127) / 255 <= 255 for p <= 255, so the cast cannot truncate.
        table[p] = ((p * p + 127) / 255) as u8;
        p += 1;
    }
    table
}

/// Splits a hand at sub-step `sub` of `steps` into `(lower_p, upper_p)` perceived shares.
///
/// The shares always sum to [`PERCEIVED_MAX`].
fn soft_split(sub: u32, steps: u32) -> (u32, u32) {
    let upper = (sub * PERCEIVED_MAX + steps / 2) / steps;
    (PERCEIVED_MAX - upper, upper)
}

/// Adds one soft hand to `state`, spread over `lower` and the next LED clockwise.
fn add_soft_hand(
    state: &mut [Rgb; LED_COUNT],
    lower: usize,
    sub: u32,
    steps: u32,
    color: Rgb,
    brightness: u8,
) {
    let (lower_p, upper_p) = soft_split(sub, steps);
    let upper = (lower + 1) % LED_COUNT;
    for (idx, p) in [(lower, lower_p), (upper, upper_p)] {
        let gamma = u32::from(GAMMA[p as usize]);
        // (brightness * gamma + 127) / 255 <= brightness, so it fits in u8.
        let factor = (u32::from(brightness) * gamma + 127) / 255;
        let factor = u8::try_from(factor).unwrap_or(u8::MAX);
        state[idx] = add_colors(state[idx], scale_color(color, factor));
    }
}

/// Renders a time onto the 12-LED face in the given [`RenderMode`].
///
/// `Sharp` is exactly [`render_time`].
/// `Soft` spreads each hand over the two LEDs bracketing its true position:
/// the hour hand advances per minute (60 steps per LED), the minute hand per
/// minute and the second hand per second (5 steps per LED each).
/// The split is made in perceived brightness and mapped through a gamma curve,
/// then overlapping hands blend with saturating addition.
/// At sub-step 0 the soft hand lights exactly the sharp LED.
///
/// # Example
///
/// ```
/// use clock_pure::{render_time_mode, ClockColors, RenderMode, SOFT_BRIGHTNESS};
///
/// let leds = render_time_mode(6, 7, 0, &ClockColors::default(), SOFT_BRIGHTNESS, RenderMode::Soft);
/// assert_eq!(leds[0], (0, 9, 0)); // minute hand, 60 %
/// assert_eq!(leds[1], (0, 4, 0)); // minute hand, 40 %
/// ```
#[must_use]
pub fn render_time_mode(
    hour: u8,
    minute: u8,
    second: u8,
    colors: &ClockColors,
    brightness: u8,
    mode: RenderMode,
) -> [Rgb; LED_COUNT] {
    match mode {
        RenderMode::Sharp => render_time(hour, minute, second, colors, brightness),
        RenderMode::Soft => {
            let mut state = [(0, 0, 0); LED_COUNT];
            add_soft_hand(
                &mut state,
                hour_to_index(hour),
                u32::from(minute % 60),
                60,
                colors.hour,
                brightness,
            );
            add_soft_hand(
                &mut state,
                minute_to_index(minute),
                u32::from(minute % 5),
                5,
                colors.minute,
                brightness,
            );
            add_soft_hand(
                &mut state,
                second_to_index(second),
                u32::from(second % 5),
                5,
                colors.second,
                brightness,
            );
            state
        }
    }
}

/// Renders a validated tick in the given [`RenderMode`]; see [`render_time_mode`].
#[must_use]
pub fn render_tick_mode(
    tick: &TickTime,
    colors: &ClockColors,
    brightness: u8,
    mode: RenderMode,
) -> [Rgb; LED_COUNT] {
    render_time_mode(
        tick.hour,
        tick.minute,
        tick.second,
        colors,
        brightness,
        mode,
    )
}

/// A `CLOCK_HANDS` value that is neither `sharp` nor `soft`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandsParseError;

impl core::fmt::Display for HandsParseError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("CLOCK_HANDS must be \"sharp\" or \"soft\"")
    }
}

/// Parses the build-time `CLOCK_HANDS` value into a [`RenderMode`].
///
/// `None`, blank and `"sharp"` give `Sharp`; `"soft"` gives `Soft`.
/// The value is trimmed like [`prefill_or`]; matching is case-sensitive.
///
/// # Errors
///
/// Returns [`HandsParseError`] for any other value.
///
/// # Example
///
/// ```
/// use clock_pure::{parse_hands, RenderMode};
///
/// assert_eq!(parse_hands(None), Ok(RenderMode::Sharp));
/// assert_eq!(parse_hands(Some(" soft ")), Ok(RenderMode::Soft));
/// assert!(parse_hands(Some("Soft")).is_err());
/// ```
pub fn parse_hands(raw: Option<&str>) -> Result<RenderMode, HandsParseError> {
    match raw.map(str::trim_ascii) {
        None | Some("" | "sharp") => Ok(RenderMode::Sharp),
        Some("soft") => Ok(RenderMode::Soft),
        Some(_) => Err(HandsParseError),
    }
}

/// The broker port a fleet image dials when `FLEET_MQTT_PORT` is not set: MQTT over TLS.
pub const DEFAULT_FLEET_MQTT_PORT: u16 = 8883;
/// The plain MQTT port, which a fleet image never dials.
const PLAIN_MQTT_PORT: u16 = 1883;
/// Longest DNS name, which is also the TLS stack's limit for a server name.
const MAX_HOST_LEN: usize = 253;
/// Longest label of a DNS name.
const MAX_LABEL_LEN: usize = 63;

/// The broker a fleet image has compiled in ([`parse_fleet_broker`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FleetBroker<'a> {
    /// A DNS name, the one the broker's certificate must carry.
    pub host: &'a str,
    /// The MQTT over TLS port.
    pub port: u16,
}

/// Why [`parse_fleet_broker`] refused a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FleetBrokerError {
    /// No host: a fleet image has no default broker, so the build must name one.
    MissingHost,
    /// The host is not a plain DNS name: it has a scheme, a port, another character
    /// outside letters, digits, `.` and `-`, an empty label or one that starts or ends
    /// with `-` or is longer than 63 bytes, is longer than 253 bytes, or is an IP address.
    Host,
    /// The port is not a number from 1 to 65535, or it is the plain MQTT port 1883.
    Port,
}

impl core::fmt::Display for FleetBrokerError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::MissingHost => f.write_str(
                "FLEET_MQTT_HOST is not set; the fleet image dials this broker over MQTT with TLS and has no default",
            ),
            Self::Host => f.write_str(
                "FLEET_MQTT_HOST must be a DNS name without scheme or port (letters, digits, `.` and `-`), not an IP address: the broker certificate is checked against it",
            ),
            Self::Port => f.write_str(
                "FLEET_MQTT_PORT must be a port from 1 to 65535 and not 1883: the fleet image talks MQTT over TLS only",
            ),
        }
    }
}

/// Parses the build-time broker of a fleet image, `FLEET_MQTT_HOST` and `FLEET_MQTT_PORT`.
///
/// The host is required: no broker name is built in. An absent or blank port takes
/// [`DEFAULT_FLEET_MQTT_PORT`]. The host must be a DNS name, because TLS checks the broker certificate against it and
/// a fleet certificate names no IP address. `build.rs` and the firmware both call this, so
/// the guard and the use site cannot disagree.
///
/// # Errors
///
/// Returns [`FleetBrokerError`] for an absent or blank host, a host that is not a DNS
/// name, and a port that does not parse, is 0, or is the plain MQTT port.
///
/// # Example
///
/// ```
/// use clock_pure::{parse_fleet_broker, FleetBrokerError};
///
/// let broker = parse_fleet_broker(Some(" broker.example "), None).unwrap();
/// assert_eq!((broker.host, broker.port), ("broker.example", 8883));
/// assert_eq!(parse_fleet_broker(None, None), Err(FleetBrokerError::MissingHost));
/// assert_eq!(parse_fleet_broker(Some("192.0.2.7"), None), Err(FleetBrokerError::Host));
/// assert_eq!(parse_fleet_broker(Some("broker.example"), Some("1883")), Err(FleetBrokerError::Port));
/// ```
pub fn parse_fleet_broker<'a>(
    host: Option<&'a str>,
    port: Option<&str>,
) -> Result<FleetBroker<'a>, FleetBrokerError> {
    let host = match host.map(str::trim_ascii) {
        None | Some("") => return Err(FleetBrokerError::MissingHost),
        Some(h) => h,
    };
    let label_ok = |label: &str| {
        (1..=MAX_LABEL_LEN).contains(&label.len())
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    };
    // A last label that starts with a letter rules out every IPv4 spelling (`1.2.3.4`,
    // `0x7f000001`); the label characters already exclude IPv6, schemes and ports.
    let last_label_is_a_name = host
        .rsplit('.')
        .next()
        .is_some_and(|label| label.starts_with(|c: char| c.is_ascii_alphabetic()));
    if host.len() > MAX_HOST_LEN || !host.split('.').all(label_ok) || !last_label_is_a_name {
        return Err(FleetBrokerError::Host);
    }
    let port = match port.map(str::trim_ascii) {
        None | Some("") => DEFAULT_FLEET_MQTT_PORT,
        Some(p) => p.parse().map_err(|_| FleetBrokerError::Port)?,
    };
    if port == 0 || port == PLAIN_MQTT_PORT {
        return Err(FleetBrokerError::Port);
    }
    Ok(FleetBroker { host, port })
}

#[cfg(test)]
mod tests {
    use super::*;

    // ===== hour_to_index tests =====

    #[test]
    fn test_hour_to_index_12_oclock() {
        // 12 o'clock (noon or midnight) -> LED 11
        assert_eq!(hour_to_index(0), 11);
        assert_eq!(hour_to_index(12), 11);
    }

    #[test]
    fn test_hour_to_index_1_oclock() {
        // 1 o'clock -> LED 0
        assert_eq!(hour_to_index(1), 0);
        assert_eq!(hour_to_index(13), 0);
    }

    #[test]
    fn test_hour_to_index_6_oclock() {
        // 6 o'clock -> LED 5
        assert_eq!(hour_to_index(6), 5);
        assert_eq!(hour_to_index(18), 5);
    }

    #[test]
    fn test_hour_to_index_all_hours() {
        // Verify all 24 hours map correctly
        let expected = [
            11, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10,
        ];
        for (hour, &expected_idx) in expected.iter().enumerate() {
            assert_eq!(
                hour_to_index(hour as u8),
                expected_idx,
                "hour {} should map to index {}",
                hour,
                expected_idx
            );
        }
    }

    // ===== minute_to_index tests =====

    #[test]
    fn test_minute_to_index_12_oclock() {
        // Minutes 0-4 -> LED 11 (12 o'clock)
        for m in 0..5 {
            assert_eq!(minute_to_index(m), 11, "minute {} should be 12 o'clock", m);
        }
    }

    #[test]
    fn test_minute_to_index_1_oclock() {
        // Minutes 5-9 -> LED 0 (1 o'clock)
        for m in 5..10 {
            assert_eq!(minute_to_index(m), 0, "minute {} should be 1 o'clock", m);
        }
    }

    #[test]
    fn test_minute_to_index_6_oclock() {
        // Minutes 30-34 -> LED 5 (6 o'clock)
        for m in 30..35 {
            assert_eq!(minute_to_index(m), 5, "minute {} should be 6 o'clock", m);
        }
    }

    #[test]
    fn test_minute_to_index_boundaries() {
        // Test the boundaries of each 5-minute segment
        assert_eq!(minute_to_index(4), 11); // Last minute of 12 o'clock segment
        assert_eq!(minute_to_index(5), 0); // First minute of 1 o'clock segment
        assert_eq!(minute_to_index(54), 9); // Last minute of 10 o'clock segment
        assert_eq!(minute_to_index(55), 10); // First minute of 11 o'clock segment
        assert_eq!(minute_to_index(59), 10); // Last minute of 11 o'clock segment
    }

    #[test]
    fn test_minute_to_index_all_minutes() {
        // Verify all 60 minutes produce valid indices
        for m in 0..60 {
            let idx = minute_to_index(m);
            assert!(idx < 12, "minute {} produced invalid index {}", m, idx);
        }
    }

    // ===== second_to_index tests =====

    #[test]
    fn test_second_to_index_same_as_minute() {
        // Seconds use the same mapping as minutes
        for s in 0..60 {
            assert_eq!(
                second_to_index(s),
                minute_to_index(s),
                "second {} should map same as minute {}",
                s,
                s
            );
        }
    }

    #[test]
    fn test_second_to_index_boundaries() {
        assert_eq!(second_to_index(0), 11);
        assert_eq!(second_to_index(5), 0);
        assert_eq!(second_to_index(59), 10);
    }

    // ===== scale_color tests =====

    #[test]
    fn test_scale_color_basic() {
        assert_eq!(scale_color((10, 20, 30), 2), (20, 40, 60));
        assert_eq!(scale_color((1, 2, 3), 10), (10, 20, 30));
    }

    #[test]
    fn test_scale_color_zero_factor() {
        assert_eq!(scale_color((255, 255, 255), 0), (0, 0, 0));
    }

    #[test]
    fn test_scale_color_one_factor() {
        assert_eq!(scale_color((100, 150, 200), 1), (100, 150, 200));
    }

    #[test]
    fn test_scale_color_saturates() {
        // Should saturate at 255, not overflow
        assert_eq!(scale_color((100, 100, 100), 10), (255, 255, 255));
        assert_eq!(scale_color((128, 64, 32), 3), (255, 192, 96));
    }

    // ===== add_colors tests =====

    #[test]
    fn test_add_colors_basic() {
        assert_eq!(add_colors((10, 20, 30), (5, 10, 15)), (15, 30, 45));
    }

    #[test]
    fn test_add_colors_with_zero() {
        assert_eq!(add_colors((100, 150, 200), (0, 0, 0)), (100, 150, 200));
        assert_eq!(add_colors((0, 0, 0), (100, 150, 200)), (100, 150, 200));
    }

    #[test]
    fn test_add_colors_saturates() {
        // Should saturate at 255, not overflow
        assert_eq!(
            add_colors((200, 200, 200), (100, 100, 100)),
            (255, 255, 255)
        );
        assert_eq!(add_colors((255, 0, 128), (1, 255, 200)), (255, 255, 255));
    }

    #[test]
    fn test_add_colors_partial_saturation() {
        // Only some channels saturate
        assert_eq!(add_colors((200, 50, 100), (100, 50, 100)), (255, 100, 200));
    }

    #[test]
    fn test_add_colors_commutative() {
        let a = (100, 50, 200);
        let b = (30, 180, 60);
        assert_eq!(add_colors(a, b), add_colors(b, a));
    }

    // ===== hour_to_index edge cases =====

    #[test]
    fn test_hour_to_index_last_hours() {
        assert_eq!(hour_to_index(11), 10); // 11 o'clock -> LED 10
        assert_eq!(hour_to_index(23), 10); // 23:xx -> LED 10
    }

    #[test]
    fn test_hour_to_index_am_pm_symmetry() {
        for h in 0..12 {
            assert_eq!(
                hour_to_index(h),
                hour_to_index(h + 12),
                "hour {} and {} should map to the same LED",
                h,
                h + 12
            );
        }
    }

    // ===== minute_to_index segment transitions =====

    #[test]
    fn test_minute_to_index_all_segment_boundaries() {
        // Verify the last minute of each segment and first minute of the next
        let transitions = [
            (4, 11, 5, 0),   // 12→1
            (9, 0, 10, 1),   // 1→2
            (14, 1, 15, 2),  // 2→3
            (19, 2, 20, 3),  // 3→4
            (24, 3, 25, 4),  // 4→5
            (29, 4, 30, 5),  // 5→6
            (34, 5, 35, 6),  // 6→7
            (39, 6, 40, 7),  // 7→8
            (44, 7, 45, 8),  // 8→9
            (49, 8, 50, 9),  // 9→10
            (54, 9, 55, 10), // 10→11
        ];
        for (last_min, last_idx, first_min, first_idx) in transitions {
            assert_eq!(
                minute_to_index(last_min),
                last_idx,
                "minute {} should be last in segment",
                last_min
            );
            assert_eq!(
                minute_to_index(first_min),
                first_idx,
                "minute {} should be first in next segment",
                first_min
            );
        }
    }

    #[test]
    fn test_minute_to_index_last_segment_wraps() {
        // Minutes 55-59 form the 11 o'clock segment (LED 10)
        // Minute 0 wraps back to 12 o'clock (LED 11)
        assert_eq!(minute_to_index(59), 10);
        assert_eq!(minute_to_index(0), 11);
    }

    // ===== scale_color edge cases =====

    #[test]
    fn test_scale_color_max_values() {
        assert_eq!(scale_color((255, 255, 255), 255), (255, 255, 255));
    }

    #[test]
    fn test_scale_color_asymmetric_channels() {
        assert_eq!(scale_color((1, 128, 255), 2), (2, 255, 255));
    }

    #[test]
    fn test_scale_color_black_input() {
        assert_eq!(scale_color((0, 0, 0), 255), (0, 0, 0));
    }

    // ===== Clock hand overlap scenarios =====
    //
    // These simulate the color blending logic from RGBClock::set_local_time
    // using the actual hand colors: hour=blue(0,0,1), minute=green(0,1,0), second=red(1,0,0).

    const HOUR_COLOR: Rgb = (0, 0, 1);
    const MINUTE_COLOR: Rgb = (0, 1, 0);
    const SECOND_COLOR: Rgb = (1, 0, 0);

    #[test]
    fn test_overlap_hour_and_minute_same_led() {
        // 12:00:15 — hour and minute both at 12 o'clock (LED 11)
        let hour_idx = hour_to_index(12);
        let minute_idx = minute_to_index(0);
        assert_eq!(hour_idx, minute_idx);

        let blended = add_colors(HOUR_COLOR, MINUTE_COLOR);
        assert_eq!(blended, (0, 1, 1)); // cyan
    }

    #[test]
    fn test_overlap_all_three_hands_same_led() {
        // 12:00:00 — all three hands at 12 o'clock (LED 11)
        let hour_idx = hour_to_index(0);
        let minute_idx = minute_to_index(0);
        let second_idx = second_to_index(0);
        assert_eq!(hour_idx, 11);
        assert_eq!(minute_idx, 11);
        assert_eq!(second_idx, 11);

        let blended = add_colors(add_colors(HOUR_COLOR, MINUTE_COLOR), SECOND_COLOR);
        assert_eq!(blended, (1, 1, 1)); // white
    }

    #[test]
    fn test_overlap_minute_and_second_same_led() {
        // 3:30:30 — minute and second both at 6 o'clock (LED 5), hour at 3 (LED 2)
        let hour_idx = hour_to_index(3);
        let minute_idx = minute_to_index(30);
        let second_idx = second_to_index(30);
        assert_eq!(hour_idx, 2);
        assert_eq!(minute_idx, 5);
        assert_eq!(second_idx, 5);
        assert_ne!(hour_idx, minute_idx);

        let blended = add_colors(MINUTE_COLOR, SECOND_COLOR);
        assert_eq!(blended, (1, 1, 0)); // yellow
    }

    #[test]
    fn test_no_overlap_all_hands_different() {
        // 3:30:05 — hour at 3 (LED 2), minute at 6 (LED 5), second at 1 (LED 0)
        let hour_idx = hour_to_index(3);
        let minute_idx = minute_to_index(30);
        let second_idx = second_to_index(5);
        assert_eq!(hour_idx, 2);
        assert_eq!(minute_idx, 5);
        assert_eq!(second_idx, 0);
    }

    #[test]
    fn test_overlap_with_brightness_scaling() {
        // Simulate full pipeline: blend then scale (brightness=10)
        let blended = add_colors(HOUR_COLOR, MINUTE_COLOR);
        let scaled = scale_color(blended, 10);
        assert_eq!(scaled, (0, 10, 10));
    }

    #[test]
    fn test_overlap_scaled_bright_colors_saturate() {
        // Bright base colors that saturate when blended and scaled
        let hour = (0, 0, 30);
        let minute = (0, 30, 0);
        let blended = add_colors(hour, minute);
        let scaled = scale_color(blended, 10);
        assert_eq!(scaled, (0, 255, 255));
    }

    // ===== render_time tests =====

    #[test]
    fn test_render_time_no_overlap() {
        // 3:30:05 -> hour LED 2 blue, minute LED 5 green, second LED 0 red
        let leds = render_time(3, 30, 5, &ClockColors::default(), 10);
        let mut expected = [(0, 0, 0); LED_COUNT];
        expected[2] = (0, 0, 10);
        expected[5] = (0, 10, 0);
        expected[0] = (10, 0, 0);
        assert_eq!(leds, expected);
    }

    #[test]
    fn test_render_time_hour_minute_overlap_is_cyan() {
        // 12:00:30 -> hour and minute on LED 11, second on LED 5
        let leds = render_time(12, 0, 30, &ClockColors::default(), 10);
        assert_eq!(leds[11], (0, 10, 10));
        assert_eq!(leds[5], (10, 0, 0));
    }

    #[test]
    fn test_render_time_all_three_overlap_is_white() {
        let leds = render_time(0, 0, 0, &ClockColors::default(), 10);
        assert_eq!(leds[11], (10, 10, 10));
        assert_eq!(leds.iter().filter(|c| **c != (0, 0, 0)).count(), 1);
    }

    #[test]
    fn test_render_time_boundaries() {
        // (hour, minute, second) -> expected (hour_idx, minute_idx, second_idx)
        let cases = [
            (0, 0, 0, 11, 11, 11),
            (12, 59, 59, 11, 10, 10),
            (23, 0, 59, 10, 11, 10),
            (23, 59, 0, 10, 10, 11),
        ];
        for (h, m, s, hi, mi, si) in cases {
            let colors = ClockColors::default();
            let leds = render_time(h, m, s, &colors, 1);
            let mut expected = [(0, 0, 0); LED_COUNT];
            expected[hi] = colors.hour;
            expected[mi] = add_colors(expected[mi], colors.minute);
            expected[si] = add_colors(expected[si], colors.second);
            assert_eq!(leds, expected, "time {h}:{m}:{s}");
        }
    }

    #[test]
    fn test_render_time_zero_brightness_is_dark() {
        let leds = render_time(12, 34, 56, &ClockColors::default(), 0);
        assert_eq!(leds, [(0, 0, 0); LED_COUNT]);
    }

    // ===== Out-of-range input behavior =====
    //
    // Input types are u8, so values are bounded 0–255. Hours > 23 and
    // minutes/seconds > 59 are not expected from valid MQTT messages but
    // the functions handle them gracefully via modulo — they never panic.

    #[test]
    fn test_hour_to_index_out_of_range_wraps() {
        // hour 24 wraps like hour 0 (midnight)
        assert_eq!(hour_to_index(24), hour_to_index(0));
        // hour 25 wraps like hour 1
        assert_eq!(hour_to_index(25), hour_to_index(1));
    }

    #[test]
    fn test_minute_to_index_out_of_range_wraps() {
        // minute 60 wraps like minute 0
        assert_eq!(minute_to_index(60), minute_to_index(0));
        // minute 65 wraps like minute 5
        assert_eq!(minute_to_index(65), minute_to_index(5));
    }

    #[test]
    fn test_all_index_functions_never_exceed_11() {
        // Exhaustive: no u8 input can produce an index >= 12
        for v in 0..=255u8 {
            assert!(hour_to_index(v) < 12, "hour_to_index({}) >= 12", v);
            assert!(minute_to_index(v) < 12, "minute_to_index({}) >= 12", v);
            assert!(second_to_index(v) < 12, "second_to_index({}) >= 12", v);
        }
    }
}

#[cfg(test)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn add_colors_is_commutative(
            r1 in 0..=255u8, g1 in 0..=255u8, b1 in 0..=255u8,
            r2 in 0..=255u8, g2 in 0..=255u8, b2 in 0..=255u8,
        ) {
            let a = (r1, g1, b1);
            let b = (r2, g2, b2);
            prop_assert_eq!(add_colors(a, b), add_colors(b, a));
        }

        #[test]
        fn scale_color_zero_always_black(r in 0..=255u8, g in 0..=255u8, b in 0..=255u8) {
            prop_assert_eq!(scale_color((r, g, b), 0), (0, 0, 0));
        }

        #[test]
        fn scale_color_one_is_identity(r in 0..=255u8, g in 0..=255u8, b in 0..=255u8) {
            prop_assert_eq!(scale_color((r, g, b), 1), (r, g, b));
        }

        #[test]
        fn scale_color_never_decreases(
            r in 0..=255u8, g in 0..=255u8, b in 0..=255u8,
            factor in 1..=255u8,
        ) {
            let scaled = scale_color((r, g, b), factor);
            prop_assert!(scaled.0 >= r);
            prop_assert!(scaled.1 >= g);
            prop_assert!(scaled.2 >= b);
        }

        #[test]
        fn add_colors_black_is_identity(r in 0..=255u8, g in 0..=255u8, b in 0..=255u8) {
            let color = (r, g, b);
            prop_assert_eq!(add_colors(color, (0, 0, 0)), color);
            prop_assert_eq!(add_colors((0, 0, 0), color), color);
        }

        #[test]
        fn add_colors_never_decreases(
            r1 in 0..=255u8, g1 in 0..=255u8, b1 in 0..=255u8,
            r2 in 0..=255u8, g2 in 0..=255u8, b2 in 0..=255u8,
        ) {
            let a = (r1, g1, b1);
            let b = (r2, g2, b2);
            let result = add_colors(a, b);
            prop_assert!(result.0 >= r1);
            prop_assert!(result.1 >= g1);
            prop_assert!(result.2 >= b1);
        }

        #[test]
        fn hour_to_index_always_valid(hour in 0..=255u8) {
            prop_assert!(hour_to_index(hour) < 12);
        }

        #[test]
        fn minute_to_index_always_valid(minute in 0..=255u8) {
            prop_assert!(minute_to_index(minute) < 12);
        }

        #[test]
        fn hour_to_index_am_pm_equivalent(hour in 0..=11u8) {
            prop_assert_eq!(hour_to_index(hour), hour_to_index(hour + 12));
        }
    }
}

#[cfg(test)]
mod tick_tests {
    use super::*;
    use proptest::prelude::*;

    fn ok(p: &str) -> (u8, u8, u8) {
        let t = parse_tick(p.as_bytes()).unwrap();
        (t.hour(), t.minute(), t.second())
    }

    #[test]
    fn valid_table() {
        let cases = [
            (r#"{"hour":14,"minute":23,"second":45}"#, (14, 23, 45)),
            (r#"{"hour": 14, "minute": 23, "second": 45}"#, (14, 23, 45)),
            (r#"{"second":5,"hour":0,"minute":59}"#, (0, 59, 5)),
            (
                " \t\r\n{ \"hour\" : 23 , \"minute\" : 0 , \"second\" : 59 }\n",
                (23, 0, 59),
            ),
            (r#"{"hour":0,"minute":0,"second":0}"#, (0, 0, 0)),
        ];
        for (p, want) in cases {
            assert_eq!(ok(p), want, "{p}");
        }
    }

    #[test]
    fn boundaries() {
        let e =
            |h, m, s| parse_tick(format!(r#"{{"hour":{h},"minute":{m},"second":{s}}}"#).as_bytes());
        assert!(e(23, 59, 59).is_ok());
        assert_eq!(e(24, 0, 0), Err(TickError::OutOfRange(Field::Hour)));
        assert_eq!(e(0, 60, 0), Err(TickError::OutOfRange(Field::Minute)));
        assert_eq!(e(0, 0, 60), Err(TickError::OutOfRange(Field::Second)));
        assert_eq!(e(0, 0, 256), Err(TickError::OutOfRange(Field::Second)));
        assert_eq!(
            e(0, 0, 99_999_999_999_999u64),
            Err(TickError::OutOfRange(Field::Second))
        );
    }

    #[test]
    fn malformed() {
        let cases: [(&str, TickError); 14] = [
            ("", TickError::Syntax),
            ("garbage", TickError::Syntax),
            ("{}", TickError::Syntax),
            (r#"{"hour":1,"minute":2}"#, TickError::Syntax),
            (r#"{"hour":1,"minute":2,"second":3"#, TickError::Syntax),
            (r#"{"hour":1,"minute":2,"second":3}x"#, TickError::Syntax),
            (r#"{"hour":-1,"minute":2,"second":3}"#, TickError::Syntax),
            (r#"{"hour":1.0,"minute":2,"second":3}"#, TickError::Syntax),
            (r#"{"hour":01,"minute":2,"second":3}"#, TickError::Syntax),
            (r#"{"hour":"1","minute":2,"second":3}"#, TickError::Syntax),
            (r#"{"hour":1,"minute":2,"second":3,}"#, TickError::Syntax),
            (r#"{"hour":1,"minute":2,"day":3}"#, TickError::UnknownField),
            (
                r#"{"hour":1,"hour":2,"second":3}"#,
                TickError::DuplicateField(Field::Hour),
            ),
            (
                r#"{"h\u006fur":1,"minute":2,"second":3}"#,
                TickError::Syntax,
            ),
        ];
        for (p, want) in cases {
            assert_eq!(parse_tick(p.as_bytes()), Err(want), "{p}");
        }
    }

    #[test]
    fn hostile_payloads() {
        assert_eq!(
            parse_tick(&[b' '; MAX_TICK_LEN + 1]),
            Err(TickError::TooLong)
        );
        assert_eq!(parse_tick(&[0xff; 4096]), Err(TickError::TooLong));
        assert_eq!(parse_tick(&[0xff, 0xfe, 0x00]), Err(TickError::Syntax));
        assert_eq!(parse_tick(b"\0"), Err(TickError::Syntax));
        let mut max = [b' '; MAX_TICK_LEN];
        let body = br#"{"hour":1,"minute":2,"second":3}"#;
        max[..body.len()].copy_from_slice(body);
        assert!(parse_tick(&max).is_ok());
    }

    #[test]
    fn try_from_and_render_equivalence() {
        let p: &[u8] = br#"{"hour":12,"minute":34,"second":56}"#;
        let t = TickTime::try_from(p).unwrap();
        let c = ClockColors::default();
        assert_eq!(render_tick(&t, &c, 10), render_time(12, 34, 56, &c, 10));
    }

    #[test]
    fn display_is_nonempty() {
        use core::fmt::Write;
        let mut s = heapless_free::Buf::default();
        write!(s, "{}", TickError::OutOfRange(Field::Hour)).unwrap();
        assert!(s.0.contains("hour"));
    }

    mod heapless_free {
        #[derive(Default)]
        pub struct Buf(pub std::string::String);
        impl core::fmt::Write for Buf {
            fn write_str(&mut self, s: &str) -> core::fmt::Result {
                self.0.push_str(s);
                Ok(())
            }
        }
    }

    #[test]
    fn wall_clock_floor_table() {
        const FLOOR: u64 = 1_704_067_200;
        let cases = [
            (0, false),
            (1, false),
            (FLOOR - 1, false),
            (FLOOR, true),
            (FLOOR + 1, true),
            (u64::MAX, true),
        ];
        for (now, expected) in cases {
            assert_eq!(is_wall_clock_set(now, FLOOR), expected, "now={now}");
        }
        assert!(is_wall_clock_set(0, 0));
    }

    #[test]
    fn ddi_start_gate_never_starts_below_the_floor() {
        use DdiStartGate::{ClockUnsetAtDeadline, Start, Wait};
        // (link_up, clock_set, deadline_passed, expected)
        let cases = [
            (false, false, false, Wait),
            (true, false, false, Wait),
            (false, true, false, Wait),
            (true, true, false, Start),
            (false, false, true, ClockUnsetAtDeadline),
            (true, false, true, ClockUnsetAtDeadline),
            (false, true, true, Start),
            (true, true, true, Start),
        ];
        for (link_up, clock_set, deadline_passed, expected) in cases {
            assert_eq!(
                ddi_start_gate(link_up, clock_set, deadline_passed),
                expected,
                "link_up={link_up} clock_set={clock_set} deadline_passed={deadline_passed}"
            );
        }
    }

    #[test]
    fn classify_ota_state_maps_every_raw_value() {
        use SlotKind::{NoRollbackBootloader, NotPending, Pending};
        let cases = [
            (0, NoRollbackBootloader),
            (1, Pending),
            (2, NotPending),
            (3, NotPending),
            (4, NotPending),
            (5, NotPending),
            (0xFFFF_FFFE, NotPending),
            (0xFFFF_FFFF, NotPending),
        ];
        for (raw, expected) in cases {
            assert_eq!(classify_ota_state(raw), expected, "raw={raw:#x}");
        }
    }

    #[test]
    fn reentry_is_offered_only_with_a_psk_and_never_on_a_pending_image() {
        use SlotKind::{NoRollbackBootloader, NotPending, Pending};
        // (slot, psk_present, expected)
        let cases = [
            (NotPending, true, true),
            (NotPending, false, false),
            (Pending, true, false),
            (Pending, false, false),
            (NoRollbackBootloader, true, true),
            (NoRollbackBootloader, false, false),
        ];
        for (slot, psk_present, expected) in cases {
            assert_eq!(
                reentry_allowed(slot, psk_present),
                expected,
                "slot={slot:?} psk_present={psk_present}"
            );
        }
    }

    #[test]
    fn health_tick_window_bounds() {
        assert!(tick_is_fresh(
            1 + HEALTH_TICK_WINDOW_MS,
            1,
            HEALTH_TICK_WINDOW_MS
        ));
        assert!(!tick_is_fresh(
            2 + HEALTH_TICK_WINDOW_MS,
            1,
            HEALTH_TICK_WINDOW_MS
        ));
    }

    #[test]
    fn freshness_and_encoding() {
        assert_eq!(encode_tick_ms(0), 1);
        assert_eq!(encode_tick_ms(5), 5);
        assert_eq!(encode_tick_ms(u64::MAX), u32::MAX);
        assert!(!tick_is_fresh(100, 0, 10_000));
        assert!(tick_is_fresh(10_001, 1, 10_000));
        assert!(!tick_is_fresh(10_002, 1, 10_000));
        assert!(tick_is_fresh(5, 10, 0));
    }

    #[test]
    fn prefill() {
        assert_eq!(prefill_or(None, "d"), "d");
        assert_eq!(prefill_or(Some(""), "d"), "d");
        assert_eq!(prefill_or(Some("  \t"), "d"), "d");
        assert_eq!(prefill_or(Some(" 1883 "), "d"), "1883");
        assert_eq!(prefill_or(Some("a b"), "d"), "a b");
    }

    fn oracle(bytes: &[u8]) -> Option<(u64, u64, u64)> {
        let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
        let o = v.as_object()?;
        if o.len() != 3 {
            return None;
        }
        Some((
            o.get("hour")?.as_u64()?,
            o.get("minute")?.as_u64()?,
            o.get("second")?.as_u64()?,
        ))
    }

    proptest! {
        #[test]
        fn never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..200)) {
            let _ = parse_tick(&bytes);
        }

        #[test]
        fn accepted_implies_oracle_agrees(
            bytes in proptest::collection::vec(
                prop::sample::select(b" {}\":,0123456789hourminutesecnd\n".to_vec()), 0..64)
        ) {
            if let Ok(t) = parse_tick(&bytes) {
                prop_assert_eq!(
                    oracle(&bytes),
                    Some((u64::from(t.hour()), u64::from(t.minute()), u64::from(t.second())))
                );
            }
        }

        #[test]
        fn structured_matches_oracle(
            h in 0u64..100, m in 0u64..100, s in 0u64..100,
            order in 0usize..6, sp in prop::sample::select(vec!["", " ", "\n"]),
        ) {
            let parts = [("hour", h), ("minute", m), ("second", s)];
            let perm = [[0,1,2],[0,2,1],[1,0,2],[1,2,0],[2,0,1],[2,1,0]][order];
            let mut out = std::string::String::from("{");
            for (n, &i) in perm.iter().enumerate() {
                if n > 0 { out.push(','); }
                out.push_str(&format!("{sp}\"{}\"{sp}:{sp}{}{sp}", parts[i].0, parts[i].1));
            }
            out.push('}');
            let valid = h < 24 && m < 60 && s < 60;
            prop_assert_eq!(oracle(out.as_bytes()), Some((h, m, s)));
            match parse_tick(out.as_bytes()) {
                Ok(t) => {
                    prop_assert!(valid);
                    prop_assert_eq!((u64::from(t.hour()), u64::from(t.minute()), u64::from(t.second())), (h, m, s));
                }
                Err(e) => {
                    prop_assert!(!valid || e == TickError::TooLong);
                }
            }
        }
    }
}

#[cfg(test)]
mod soft_tests {
    use super::*;
    use proptest::prelude::*;

    const B: u8 = SOFT_BRIGHTNESS;

    fn soft(h: u8, m: u8, s: u8, colors: &ClockColors, b: u8) -> [Rgb; LED_COUNT] {
        render_time_mode(h, m, s, colors, b, RenderMode::Soft)
    }

    fn lit(leds: &[Rgb; LED_COUNT]) -> impl Iterator<Item = usize> + '_ {
        leds.iter()
            .enumerate()
            .filter(|(_, c)| **c != (0, 0, 0))
            .map(|(i, _)| i)
    }

    #[test]
    fn sharp_mode_is_render_time() {
        let colors = ClockColors::default();
        for h in 0..24 {
            for m in 0..60 {
                for s in 0..60 {
                    assert_eq!(
                        render_time_mode(h, m, s, &colors, DEFAULT_BRIGHTNESS, RenderMode::Sharp),
                        render_time(h, m, s, &colors, DEFAULT_BRIGHTNESS)
                    );
                }
            }
        }
        let tick = TickTime {
            hour: 3,
            minute: 37,
            second: 30,
        };
        assert_eq!(
            render_tick_mode(&tick, &colors, 10, RenderMode::Sharp),
            render_tick(&tick, &colors, 10)
        );
    }

    #[test]
    fn sub_step_zero_equals_sharp() {
        let colors = ClockColors::default();
        for h in 0..24 {
            for s in (0..60).step_by(5) {
                assert_eq!(soft(h, 0, s, &colors, B), render_time(h, 0, s, &colors, B));
            }
        }
    }

    #[test]
    fn minute_7_split() {
        assert_eq!(soft_split(2, 5), (153, 102));
        let leds = soft(6, 7, 0, &ClockColors::default(), B);
        assert_eq!(leds[0], (0, 9, 0));
        assert_eq!(leds[1], (0, 4, 0));
    }

    #[test]
    fn hour_hand_at_half_past() {
        assert_eq!(soft_split(30, 60), (127, 128));
        let leds = soft(3, 30, 0, &ClockColors::default(), B);
        assert_eq!(leds[2], (0, 0, 6));
        assert_eq!(leds[3], (0, 0, 6));
    }

    #[test]
    fn wraps_eleven_to_zero_per_hand() {
        let colors = ClockColors::default();
        // Hour: 12:30, minute and second hands parked far away at sub-step 0 are
        // checked via the colour channels instead.
        let leds = soft(12, 30, 0, &colors, B);
        assert_ne!(leds[11].2, 0);
        assert_ne!(leds[0].2, 0);
        // Minute 2 -> LEDs 11 and 0 (green).
        let leds = soft(6, 2, 30, &colors, B);
        assert_ne!(leds[11].1, 0);
        assert_ne!(leds[0].1, 0);
        // Second 2 -> LEDs 11 and 0 (red).
        let leds = soft(6, 30, 2, &colors, B);
        assert_ne!(leds[11].0, 0);
        assert_ne!(leds[0].0, 0);
        // Each hand alone lights only adjacent LEDs.
        let only = |c: ClockColors, h, m, s| {
            let leds = soft(h, m, s, &c, B);
            let idx: Vec<usize> = lit(&leds).collect();
            assert_eq!(idx, [0, 11]);
        };
        let dark = (0, 0, 0);
        only(
            ClockColors {
                hour: (0, 0, 1),
                minute: dark,
                second: dark,
            },
            12,
            30,
            0,
        );
        only(
            ClockColors {
                hour: dark,
                minute: (0, 1, 0),
                second: dark,
            },
            6,
            2,
            0,
        );
        only(
            ClockColors {
                hour: dark,
                minute: dark,
                second: (1, 0, 0),
            },
            6,
            0,
            2,
        );
    }

    #[test]
    fn overlap_blends() {
        let leds = soft(6, 7, 7, &ClockColors::default(), B);
        assert_eq!(leds[0], (9, 9, 0));
        assert_eq!(leds[1], (4, 4, 0));
        let colors = ClockColors {
            hour: (0, 0, 0),
            minute: (0, 30, 0),
            second: (30, 0, 0),
        };
        let leds = soft(6, 5, 5, &colors, 255);
        assert_eq!(leds[0], (255, 255, 0));
    }

    #[test]
    fn perceived_total_is_constant() {
        for steps in [5u32, 60] {
            for sub in 0..steps {
                let (l, u) = soft_split(sub, steps);
                assert_eq!(l + u, 255);
            }
        }
    }

    proptest! {
        #[test]
        fn upper_share_is_monotone(sub in 0u32..59, big in any::<bool>()) {
            let steps = if big { 60 } else { 5 };
            let sub = sub % (steps - 1);
            prop_assert!(soft_split(sub, steps).1 <= soft_split(sub + 1, steps).1);
        }
    }

    #[test]
    fn gamma_table_properties() {
        assert_eq!(GAMMA[0], 0);
        assert_eq!(GAMMA[255], 255);
        for p in 0..256usize {
            assert!(usize::from(GAMMA[p]) <= p);
            if p > 0 {
                assert!(GAMMA[p - 1] <= GAMMA[p]);
            }
        }
    }

    #[test]
    fn panic_free_over_all_u8() {
        let colors = ClockColors::default();
        for h in 0..=255u8 {
            for m in (0..=255u8).step_by(7) {
                for s in (0..=255u8).step_by(11) {
                    let _ = soft(h, m, s, &colors, 255);
                }
            }
        }
        for v in 0..=255u8 {
            let _ = soft(v, v, v, &colors, 255);
            let _ = soft(v, 0, 255 - v, &colors, 255);
            let _ = soft(0, v, 255 - v, &colors, 255);
        }
    }

    #[test]
    fn zero_brightness_is_dark() {
        for m in 0..60 {
            assert_eq!(
                soft(5, m, m, &ClockColors::default(), 0),
                [(0, 0, 0); LED_COUNT]
            );
        }
    }

    #[test]
    fn parse_hands_table() {
        let cases: [(Option<&str>, Option<RenderMode>); 11] = [
            (None, Some(RenderMode::Sharp)),
            (Some(""), Some(RenderMode::Sharp)),
            (Some("  \t"), Some(RenderMode::Sharp)),
            (Some("sharp"), Some(RenderMode::Sharp)),
            (Some(" soft "), Some(RenderMode::Soft)),
            (Some("soft\n"), Some(RenderMode::Soft)),
            (Some("Soft"), None),
            (Some("SOFT"), None),
            (Some("softy"), None),
            (Some("hard"), None),
            (Some("sharp soft"), None),
        ];
        for (input, want) in cases {
            assert_eq!(parse_hands(input).ok(), want, "{input:?}");
        }
    }

    #[test]
    fn hands_error_display_names_the_key() {
        let msg = std::format!("{HandsParseError}");
        assert!(msg.contains("CLOCK_HANDS"));
    }

    #[test]
    fn render_mode_defaults() {
        assert_eq!(RenderMode::default(), RenderMode::Sharp);
        assert_eq!(RenderMode::Sharp.default_brightness(), 10);
        assert_eq!(RenderMode::Soft.default_brightness(), 24);
    }

    #[test]
    fn fleet_broker_is_a_dns_name_on_a_tls_port() {
        use FleetBrokerError::{Host, MissingHost, Port};
        const NAME: Option<&str> = Some("broker.example");
        let label = "a".repeat(63);
        let longest_name = format!("{label}.{label}.{label}.{}", "a".repeat(61));
        assert_eq!(longest_name.len(), 253);
        assert_eq!(
            parse_fleet_broker(Some(&longest_name), None).map(|b| b.host),
            Ok(longest_name.as_str())
        );
        let long_name = format!("{longest_name}a");
        let long_label = format!("{}.example", "a".repeat(64));
        for host in [
            "a..b",
            ".a",
            "a.",
            "-a.example",
            "a-.example",
            "0x7f000001",
            "0x7f.1",
            "1.2.3.4a",
            long_label.as_str(),
        ] {
            assert_eq!(
                parse_fleet_broker(Some(host), None),
                Err(FleetBrokerError::Host),
                "{host:?}"
            );
        }
        let cases = [
            (None, None, Err(MissingHost)),
            (Some("  "), Some("8883"), Err(MissingHost)),
            (
                NAME,
                Some(""),
                Ok(FleetBroker {
                    host: "broker.example",
                    port: DEFAULT_FLEET_MQTT_PORT,
                }),
            ),
            (
                Some(" broker.example "),
                Some(" 8884 "),
                Ok(FleetBroker {
                    host: "broker.example",
                    port: 8884,
                }),
            ),
            (
                Some("mqtt-1.lab"),
                Some("65535"),
                Ok(FleetBroker {
                    host: "mqtt-1.lab",
                    port: 65535,
                }),
            ),
            (Some("192.0.2.7"), None, Err(Host)),
            (Some("::1"), None, Err(Host)),
            (Some("mqtts://broker.example"), None, Err(Host)),
            (Some("broker.example:8883"), None, Err(Host)),
            (Some("broker.example/path"), None, Err(Host)),
            (Some("broker example"), None, Err(Host)),
            (Some("br\u{f6}ker.example"), None, Err(Host)),
            (Some(long_name.as_str()), None, Err(Host)),
            (NAME, Some("1883"), Err(Port)),
            (NAME, Some("0"), Err(Port)),
            (NAME, Some("65536"), Err(Port)),
            (NAME, Some("-1"), Err(Port)),
            (NAME, Some("mqtts"), Err(Port)),
        ];
        for (host, port, expected) in cases {
            assert_eq!(
                parse_fleet_broker(host, port),
                expected,
                "{host:?} {port:?}"
            );
        }
    }
}
