//! Original 64-unit SVGs for the SolidCraft icon renderer.
use solidcraft_ui_kit::icons::{IconData, IconSet};

macro_rules! icon {
    ($id:literal, $face:literal, $edge:literal) => {
        ($id,"large",concat!(
            r##"<svg viewBox="0 0 64 64"><path fill="#50aaff" d=""##,
            $face,
            r##""/><path fill="none" stroke="#bccadb" stroke-width="4" stroke-linecap="round" stroke-linejoin="round" d=""##,
            $edge, r#""/></svg>"#
        ))
    }
}
const COLORS: &[[u8; 3]] = &[[80, 170, 255], [188, 202, 219]];
pub static ICONS: IconSet = IconSet::new(IconData {
    role_names: &["blue", "metal"],
    role_source_hex: &["#50aaff", "#bccadb"],
    palette: [COLORS, COLORS],
    masters: &[
        icon!(
            "layers",
            "M3 19L32 4L61 19L32 34Z",
            "M6 32L32 46L58 32M6 44L32 58L58 44"
        ),
        icon!(
            "model",
            "M6 17L32 4L58 17L32 31ZM34 35L58 22L58 46L34 60Z",
            "M8 24L28 35L28 56L8 45Z"
        ),
        icon!(
            "open",
            "M15 28L62 28L51 54L4 54Z",
            "M5 45L5 12L23 12L30 19L54 19L54 23"
        ),
        icon!(
            "save",
            "M14 37L50 37L50 56L14 56Z",
            "M8 55L8 8L44 8L56 20L56 55M21 10L21 25L40 25L40 10"
        ),
        icon!("flat", "M4 28L32 14L60 28L32 42Z", "M6 40L32 53L58 40"),
        icon!(
            "curve",
            "M3 26Q19 2 32 17Q45 32 61 10L61 26Q45 48 32 33Q19 18 3 42Z",
            "M5 52Q18 32 32 47Q45 62 59 40"
        ),
        icon!(
            "simulate",
            "M26 16L51 32L26 48Z",
            "M42 8A26 26 0 1 0 56 44M51 13L55 18"
        ),
        icon!(
            "head",
            "M19 33L45 33L36 48L28 48Z",
            "M12 12L52 12L52 26L12 26ZM23 4L23 10M41 4L41 10M13 55L51 55"
        ),
        icon!(
            "travel",
            "M38 5L61 18L38 31Z",
            "M45 18L20 18Q6 18 6 32Q6 45 21 45L47 45M52 39L58 45L52 51L46 45Z"
        ),
        icon!(
            "home",
            "M13 29L32 11L51 29L51 55L38 55L38 38L26 38L26 55L13 55Z",
            "M5 30L32 5L59 30"
        ),
        icon!(
            "fit",
            "M18 32L32 18L46 32L32 46Z",
            "M7 23L7 7L23 7M41 7L57 7L57 23M57 41L57 57L41 57M23 57L7 57L7 41"
        ),
        icon!(
            "top",
            "M11 45L32 35L53 45L32 55Z",
            "M32 6L32 30M23 21L32 30L41 21M9 34L9 54M55 34L55 54"
        ),
        icon!(
            "grid",
            "M12 12L29 12L29 29L12 29ZM35 35L52 35L52 52L35 52Z",
            "M7 7L57 7L57 57L7 57ZM32 9L32 55M9 32L55 32"
        ),
        icon!(
            "plus",
            "M25 14L31 14L31 42L25 42Z",
            "M15 28L41 28M43 43L58 58M49 28A21 21 0 1 0 7 28A21 21 0 1 0 49 28"
        ),
        icon!(
            "minus",
            "M14 25L42 25L42 31L14 31Z",
            "M43 43L58 58M49 28A21 21 0 1 0 7 28A21 21 0 1 0 49 28"
        ),
        icon!(
            "panel",
            "M12 12L26 12L26 52L12 52Z",
            "M6 6L58 6L58 58L6 58ZM32 8L32 56"
        ),
        icon!(
            "search",
            "M40 46L46 40L61 55L55 61Z",
            "M48 27A21 21 0 1 0 6 27A21 21 0 1 0 48 27"
        ),
    ],
    ..IconData::EMPTY
});
