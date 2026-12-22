//! The look of the window, shared with the website: black and white, light type, one red for what is
//! marked or recording, and square corners. The components come from the kit; this sets what they use.

use gpui_kit::component::{Icon, Theme, ThemeMode};
use alcyo_board::compose::PAPER;
use gpui_kit::{px, rgb, App, AssetSource, Hsla, Result, SharedString, WindowAppearance};
use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};

/// The colors of the window and the board. Dark is the website's black sheet with chalk on it; light is
/// the same sheet in white paper and marker.
pub struct Palette {
    /// The board itself.
    pub paper: u32,
    /// What floats over the board, a touch apart from the paper under it.
    pub surface: u32,
    /// The sidebar: the app around the meeting, a shade away from the meeting itself.
    pub chrome: u32,
    pub line: u32,
    pub hover: u32,
    /// One shade past hover, while pressed.
    pub press: u32,
    /// What floats over the board: white on paper, a lighter grey on black.
    pub raised: u32,
    pub raised_line: u32,
    /// The one solid button: ink in the light, a lifted grey in the dark rather than a white slab.
    pub button: u32,
    pub button_hover: u32,
    pub on_button: u32,
    pub selected: u32,
    pub text: u32,
    pub muted: u32,
    pub faint: u32,
    pub accent: u32,
    pub strong: u32,
    strong_hover: u32,
    pub recording: u32,
    pub danger: u32,
    pub danger_soft: u32,
    pub warning: u32,
    pub track: u32,
    pub on_strong: u32,
    /// A transcript line just jumped to.
    pub jumped: u32,
    /// Marker ink and its chalk: black, red and blue, then the iPad's yellow and pencil grey.
    ink: [u32; 5],
    /// True black on this board, as white paper and black ink writes and a black pen draws: itself on a light board,
    /// light on the dark one, so it is never black on black.
    black: u32,
}

const LIGHT: Palette = Palette {
    paper: PAPER,
    surface: 0xff_ff_ff,
    chrome: 0xf3_f3_f1,
    line: 0xe2_e2_e2,
    hover: 0xeb_eb_e8,
    press: 0xe0_e0_dc,
    raised: 0xff_ff_ff,
    raised_line: 0xe2_e2_e2,
    button: 0x11_11_11,
    button_hover: 0x33_33_33,
    on_button: 0xff_ff_ff,
    selected: 0xec_ec_ec,
    text: 0x11_11_11,
    muted: 0x55_55_55,
    faint: 0x6e_6e_6e,
    accent: 0x3b_5b_db,
    strong: 0x11_11_11,
    strong_hover: 0x33_33_33,
    recording: 0xe8_43_2a,
    danger: 0xc8_32_1e,
    danger_soft: 0xfd_ec_eb,
    warning: 0x8a_5a_00,
    track: 0xe2_e2_e2,
    on_strong: 0xff_ff_ff,
    jumped: 0xff_f3_bf,
    ink: [0x1e_1e_1e, 0xe0_31_31, 0x19_71_c2, 0xf5_9f_00, 0x55_55_55],
    black: 0x00_00_00,
};

const DARK: Palette = Palette {
    paper: 0x07_07_07,
    surface: 0x00_00_00,
    chrome: 0x0e_0e_0e,
    line: 0x26_26_26,
    hover: 0x1a_1a_1a,
    press: 0x22_22_22,
    raised: 0x16_16_16,
    raised_line: 0x2a_2a_2a,
    button: 0x2a_2a_2a,
    button_hover: 0x33_33_33,
    on_button: 0xf2_f2_f2,
    selected: 0x1f_1f_1f,
    text: 0xf2_f2_f2,
    muted: 0xc4_c4_c4,
    faint: 0x8f_8f_8f,
    accent: 0x9f_b4_ff,
    strong: 0xf2_f2_f2,
    strong_hover: 0xc4_c4_c4,
    recording: 0xff_5a_36,
    danger: 0xff_5a_36,
    danger_soft: 0x2a_12_0d,
    warning: 0xe6_b5_5e,
    track: 0x26_26_26,
    on_strong: 0x00_00_00,
    jumped: 0x2a_24_10,
    ink: [0xec_ec_e6, 0xff_5a_36, 0x9f_b4_ff, 0xff_d4_3b, 0xc4_c4_c4],
    black: 0xf2_f2_f2,
};

/// The interface face and the one for labels, numbers and keys, bundled so every platform looks alike.
pub const SANS: &str = "DM Sans";
pub const MONO: &str = "JetBrains Mono";

/// The sizes of type, one scale for the whole window. Mono is for numbers, times, keys and group labels.
pub mod size {
    /// A group's name over its rows, in small capitals.
    pub const LABEL: f32 = 10.5;
    /// Numbers, times and keys.
    pub const META: f32 = 11.;
    /// Hints and secondary lines.
    pub const SMALL: f32 = 12.;
    /// Rows, buttons and tabs.
    pub const UI: f32 = 13.;
    /// What was said and written: transcript, summary.
    pub const BODY: f32 = 14.;
    /// The meeting's name in the title bar.
    pub const TITLE: f32 = 15.;
    /// A section of a page.
    pub const HEADING: f32 = 18.;
    /// A page of its own: Meetings, Settings.
    pub const PAGE: f32 = 26.;
}

/// The steps of space between things, in pixels. Values off these steps in the window are optical nudges
/// (a bullet set on a text's middle, the padding inside a key's label), not spacing.
pub mod space {
    /// A hairline gap, between rows that touch.
    pub const HAIR: f32 = 2.;
    pub const XS: f32 = 4.;
    pub const S: f32 = 8.;
    pub const M: f32 = 12.;
    pub const L: f32 = 16.;
    pub const XL: f32 = 24.;
    pub const XXL: f32 = 32.;
}

/// The type scale on anything styled: `div().text_ui()`.
pub trait Type: gpui_kit::Styled + Sized {
    fn text_label(self) -> Self {
        self.text_size(px(size::LABEL))
    }
    fn text_meta(self) -> Self {
        self.text_size(px(size::META))
    }
    fn text_small(self) -> Self {
        self.text_size(px(size::SMALL))
    }
    fn text_ui(self) -> Self {
        self.text_size(px(size::UI))
    }
    fn text_body(self) -> Self {
        self.text_size(px(size::BODY))
    }
    fn text_title(self) -> Self {
        self.text_size(px(size::TITLE))
    }
    fn text_heading(self) -> Self {
        self.text_size(px(size::HEADING))
    }
    fn text_page(self) -> Self {
        self.text_size(px(size::PAGE))
    }
}

impl<T: gpui_kit::Styled> Type for T {}

/// How far something stands off what is under it.
#[derive(Clone, Copy, PartialEq)]
pub enum Lift {
    /// What floats over the board: tools, the page switcher, the map, menus.
    Float,
    /// A sheet lying on the board, such as an imported page: paper on a desk.
    Sheet,
}

/// The shadow for a lift, `t` of the way in: none at 0, all of it at 1.
pub fn shadow_at(lift: Lift, t: f32) -> Vec<gpui_kit::BoxShadow> {
    shadow(lift)
        .into_iter()
        .map(|mut s| {
            s.color.a *= t.clamp(0., 1.);
            s
        })
        .collect()
}

/// The shadow for a lift. In the dark a shadow hardly shows, so what floats there is also a lighter surface
/// ([`Palette::raised`]); the shadow only deepens the edge.
pub fn shadow(lift: Lift) -> Vec<gpui_kit::BoxShadow> {
    let shade = |alpha: f32, y: f32, blur: f32| gpui_kit::BoxShadow {
        color: gpui_kit::hsla(0., 0., 0., alpha),
        offset: gpui_kit::point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    };
    // A faint light along the top edge of a lifted dark surface, as if it caught the light.
    let rim = gpui_kit::BoxShadow { color: gpui_kit::hsla(0., 0., 1., 0.05), offset: gpui_kit::point(px(0.), px(1.)), blur_radius: px(0.), spread_radius: px(0.), inset: true };
    match (lift, is_dark()) {
        (Lift::Float, false) => vec![shade(0.05, 1., 2.), shade(0.07, 6., 20.)],
        (Lift::Float, true) => vec![rim, shade(0.55, 10., 28.)],
        (Lift::Sheet, false) => vec![shade(0.08, 1., 3.), shade(0.06, 10., 30.)],
        (Lift::Sheet, true) => vec![shade(0.6, 10., 30.)],
    }
}

static DARK_MODE: AtomicBool = AtomicBool::new(false);
/// White paper and black ink, chosen in Settings: in the light theme the board on screen is white paper; in the dark
/// it is the dark sheet with that ink in light, as easy on the eyes as the rest ([`board`]). Exports, pictures and
/// replays made from it are white paper and black ink either way (`Glyphs::paper`).
static WHITE_PAPER: AtomicBool = AtomicBool::new(false);

/// The light palette on white paper.
const LIGHT_WHITE: Palette = Palette { paper: 0xff_ff_ff, ..LIGHT };

pub fn set_mono(on: bool) {
    WHITE_PAPER.store(on, Ordering::Relaxed);
}

/// Whether the board is white paper and black ink.
pub fn mono() -> bool {
    WHITE_PAPER.load(Ordering::Relaxed)
}
/// Whether the system's appearance decides, rather than a choice in Settings.
static FOLLOW_SYSTEM: AtomicBool = AtomicBool::new(true);

/// Take the choice from Settings: "light" or "dark" settle the palette now, before anything is drawn;
/// anything else waits for the system's appearance in `apply`.
pub fn choose(appearance: &str) {
    FOLLOW_SYSTEM.store(!matches!(appearance, "light" | "dark"), Ordering::Relaxed);
    DARK_MODE.store(appearance == "dark", Ordering::Relaxed);
}

pub fn is_dark() -> bool {
    DARK_MODE.load(Ordering::Relaxed)
}

/// The palette in use, chosen once the system's appearance is known.
pub fn pal() -> &'static Palette {
    if DARK_MODE.load(Ordering::Relaxed) { &DARK } else { &LIGHT }
}

/// The palette of the board itself and what is drawn on it (its strokes, selection, handles, welcome, minimap,
/// thumbnails and the presenter): white paper when chosen in the light theme, else the theme's. On screen a dark
/// theme keeps a dark board, white paper chosen or not: a white sheet glares in a dark room.
pub fn board() -> &'static Palette {
    board_of(mono(), pal())
}

fn board_of(white: bool, theme: &'static Palette) -> &'static Palette {
    // By its paper, not its address: a constant's address is not one place.
    if white && theme.paper != DARK.paper { &LIGHT_WHITE } else { theme }
}

impl Palette {
    /// The color a board stroke takes on screen. Exports keep the marker colors whatever the window shows.
    pub fn ink(&self, rgb: u32) -> u32 {
        match LIGHT.ink.iter().position(|&c| c == rgb) {
            Some(i) => self.ink[i],
            None if rgb == alcyo_board::compose::MONO_INK => self.black,
            None => rgb,
        }
    }

    /// The colour as the board keeps it: one of this palette's inks as the light one has it, so it changes
    /// with the theme as the board's own inks do. Any other colour is kept as it is.
    pub fn kept(&self, rgb: u32) -> u32 {
        match self.ink.iter().position(|&c| c == rgb) {
            Some(i) => LIGHT.ink[i],
            None if rgb == self.black => alcyo_board::compose::MONO_INK,
            None => rgb,
        }
    }
}

gpui_kit_assets::icon_assets!(ExtraIcons, [FileDown, FilePlus, Import, Lasso, Pencil, RotateCcw, Sparkles, Trash, Users, WandSparkles, X]);

/// The website's pictograms, built from blocks and lines, in place of the toolkit's icons of the same name.
/// Holes are cut with even-odd fills, since an icon is drawn as one shape in the text's color.
const PICTOGRAMS: [(&str, &str); 50] = [
    ("icons/float.svg", include_str!("../icons/float.svg")),
    ("icons/open.svg", include_str!("../icons/open.svg")),
    ("icons/size.svg", include_str!("../icons/size.svg")),
    ("icons/stop.svg", include_str!("../icons/stop.svg")),
    ("icons/broadcast.svg", include_str!("../icons/broadcast.svg")),
    ("icons/chip.svg", include_str!("../icons/chip.svg")),
    ("icons/info.svg", include_str!("../icons/info.svg")),
    ("icons/keyboard.svg", include_str!("../icons/keyboard.svg")),
    ("icons/mic.svg", include_str!("../icons/mic.svg")),
    ("icons/chevron-down.svg", include_str!("../icons/chevron-down.svg")),
    ("icons/chevron-up.svg", include_str!("../icons/chevron-up.svg")),
    ("icons/chevron-left.svg", include_str!("../icons/chevron-left.svg")),
    ("icons/chevron-right.svg", include_str!("../icons/chevron-right.svg")),
    ("icons/copy.svg", include_str!("../icons/copy.svg")),
    ("icons/crop.svg", include_str!("../icons/crop.svg")),
    ("icons/eraser.svg", include_str!("../icons/eraser.svg")),
    ("icons/file-down.svg", include_str!("../icons/file-down.svg")),
    ("icons/file-plus.svg", include_str!("../icons/file-plus.svg")),
    ("icons/folder.svg", include_str!("../icons/folder.svg")),
    ("icons/folder-open.svg", include_str!("../icons/folder-open.svg")),
    ("icons/fork.svg", include_str!("../icons/fork.svg")),
    ("icons/highlighter.svg", include_str!("../icons/highlighter.svg")),
    ("icons/import.svg", include_str!("../icons/import.svg")),
    ("icons/lasso.svg", include_str!("../icons/lasso.svg")),
    ("icons/map.svg", include_str!("../icons/map.svg")),
    ("icons/minus.svg", include_str!("../icons/minus.svg")),
    ("icons/panel-left-close.svg", include_str!("../icons/panel-left-close.svg")),
    ("icons/panel-left-open.svg", include_str!("../icons/panel-left-open.svg")),
    ("icons/panel-right-close.svg", include_str!("../icons/panel-right-close.svg")),
    ("icons/panel-right-open.svg", include_str!("../icons/panel-right-open.svg")),
    ("icons/pause.svg", include_str!("../icons/pause.svg")),
    ("icons/pencil.svg", include_str!("../icons/pencil.svg")),
    ("icons/pin.svg", include_str!("../icons/pin.svg")),
    ("icons/play.svg", include_str!("../icons/play.svg")),
    ("icons/plus.svg", include_str!("../icons/plus.svg")),
    ("icons/redo-2.svg", include_str!("../icons/redo-2.svg")),
    ("icons/rotate-ccw.svg", include_str!("../icons/rotate-ccw.svg")),
    ("icons/search.svg", include_str!("../icons/search.svg")),
    ("icons/settings.svg", include_str!("../icons/settings.svg")),
    ("icons/sparkles.svg", include_str!("../icons/sparkles.svg")),
    ("icons/star.svg", include_str!("../icons/star.svg")),
    ("icons/summary.svg", include_str!("../icons/summary.svg")),
    ("icons/transcript.svg", include_str!("../icons/transcript.svg")),
    ("icons/trash.svg", include_str!("../icons/trash.svg")),
    ("icons/undo-2.svg", include_str!("../icons/undo-2.svg")),
    ("icons/users.svg", include_str!("../icons/users.svg")),
    ("icons/wand-sparkles.svg", include_str!("../icons/wand-sparkles.svg")),
    ("icons/x.svg", include_str!("../icons/x.svg")),
    ("icons/volume.svg", include_str!("../icons/volume.svg")),
    ("icons/volume-off.svg", include_str!("../icons/volume-off.svg")),
];

/// The iPad's line icons, drawn for touch at 22 pt (crates/ui/src/ipad.rs), under `icons/ipad/`.
const IPAD_ICONS: [(&str, &str); 27] = [
    ("icons/ipad/copy.svg", include_str!("../icons/ipad/copy.svg")),
    ("icons/ipad/pip.svg", include_str!("../icons/ipad/pip.svg")),
    ("icons/ipad/airplay.svg", include_str!("../icons/ipad/airplay.svg")),
    ("icons/ipad/cc.svg", include_str!("../icons/ipad/cc.svg")),
    ("icons/ipad/chevron-down.svg", include_str!("../icons/ipad/chevron-down.svg")),
    ("icons/ipad/chevron-left.svg", include_str!("../icons/ipad/chevron-left.svg")),
    ("icons/ipad/chevron-right.svg", include_str!("../icons/ipad/chevron-right.svg")),
    ("icons/ipad/chevron-up.svg", include_str!("../icons/ipad/chevron-up.svg")),
    ("icons/ipad/circle.svg", include_str!("../icons/ipad/circle.svg")),
    ("icons/ipad/crop.svg", include_str!("../icons/ipad/crop.svg")),
    ("icons/ipad/eraser.svg", include_str!("../icons/ipad/eraser.svg")),
    ("icons/ipad/export.svg", include_str!("../icons/ipad/export.svg")),
    ("icons/ipad/live.svg", include_str!("../icons/ipad/live.svg")),
    ("icons/ipad/mark.svg", include_str!("../icons/ipad/mark.svg")),
    ("icons/ipad/more.svg", include_str!("../icons/ipad/more.svg")),
    ("icons/ipad/map.svg", include_str!("../icons/ipad/map.svg")),
    ("icons/ipad/shrink.svg", include_str!("../icons/ipad/shrink.svg")),
    ("icons/ipad/plus.svg", include_str!("../icons/ipad/plus.svg")),
    ("icons/ipad/redo.svg", include_str!("../icons/ipad/redo.svg")),
    ("icons/ipad/replay.svg", include_str!("../icons/ipad/replay.svg")),
    ("icons/ipad/sidebar.svg", include_str!("../icons/ipad/sidebar.svg")),
    ("icons/ipad/sparkle.svg", include_str!("../icons/ipad/sparkle.svg")),
    ("icons/ipad/tidy.svg", include_str!("../icons/ipad/tidy.svg")),
    ("icons/ipad/transcript.svg", include_str!("../icons/ipad/transcript.svg")),
    ("icons/ipad/undo.svg", include_str!("../icons/ipad/undo.svg")),
    ("icons/ipad/x.svg", include_str!("../icons/ipad/x.svg")),
    ("icons/ipad/zoom.svg", include_str!("../icons/ipad/zoom.svg")),
];

/// The iPad's round 6 panels (summary toolbar, speakers' menus, the diagnostic popover): their line icons.
const ROUND6_ICONS: [(&str, &str); 6] = [
    ("icons/ipad/compose.svg", include_str!("../icons/ipad/compose.svg")),
    ("icons/ipad/person-plus.svg", include_str!("../icons/ipad/person-plus.svg")),
    ("icons/ipad/rewrite.svg", include_str!("../icons/ipad/rewrite.svg")),
    ("icons/ipad/stop.svg", include_str!("../icons/ipad/stop.svg")),
    ("icons/ipad/updown.svg", include_str!("../icons/ipad/updown.svg")),
    ("icons/ipad/zip.svg", include_str!("../icons/ipad/zip.svg")),
];

/// The iPad's meetings page (crates/ui/src/home.rs): its line icons.
/// Editing the transcript (#362): merging lines, giving them to someone, picking several.
const EDIT_ICONS: [(&str, &str); 4] = [
    // What is circled put in one group, beside making it one topic (merge.svg): told apart at a glance.
    ("icons/ipad/group.svg", include_str!("../icons/ipad/group.svg")),
    ("icons/ipad/merge.svg", include_str!("../icons/ipad/merge.svg")),
    ("icons/ipad/people.svg", include_str!("../icons/ipad/people.svg")),
    ("icons/ipad/select.svg", include_str!("../icons/ipad/select.svg")),
];

const HOME_ICONS: [(&str, &str); 7] = [
    ("icons/ipad/import.svg", include_str!("../icons/ipad/import.svg")),
    ("icons/ipad/upload.svg", include_str!("../icons/ipad/upload.svg")),
    ("icons/ipad/pen.svg", include_str!("../icons/ipad/pen.svg")),
    ("icons/ipad/pin.svg", include_str!("../icons/ipad/pin.svg")),
    ("icons/ipad/search.svg", include_str!("../icons/ipad/search.svg")),
    ("icons/ipad/sliders.svg", include_str!("../icons/ipad/sliders.svg")),
    ("icons/ipad/trash.svg", include_str!("../icons/ipad/trash.svg")),
];

/// The iPad's Settings sheet and first run (crates/ui/src/sheet.rs, onboarding.rs), in the same hand.
const IPAD_SHEET_ICONS: [(&str, &str); 21] = [
    ("icons/ipad/airplay.svg", include_str!("../icons/ipad/airplay.svg")),
    ("icons/ipad/check.svg", include_str!("../icons/ipad/check.svg")),
    ("icons/ipad/chip.svg", include_str!("../icons/ipad/chip.svg")),
    ("icons/ipad/cloud.svg", include_str!("../icons/ipad/cloud.svg")),
    ("icons/ipad/download.svg", include_str!("../icons/ipad/download.svg")),
    // The Export button: an arrow down onto a line, as a file is saved (TestFlight 0.36.0, item 6).
    ("icons/ipad/save.svg", include_str!("../icons/ipad/save.svg")),
    ("icons/ipad/info.svg", include_str!("../icons/ipad/info.svg")),
    ("icons/ipad/keyboard.svg", include_str!("../icons/ipad/keyboard.svg")),
    ("icons/ipad/lasso.svg", include_str!("../icons/ipad/lasso.svg")),
    ("icons/ipad/lock.svg", include_str!("../icons/ipad/lock.svg")),
    ("icons/ipad/mic.svg", include_str!("../icons/ipad/mic.svg")),
    ("icons/ipad/sliders.svg", include_str!("../icons/ipad/sliders.svg")),
    ("icons/ipad/waveform.svg", include_str!("../icons/ipad/waveform.svg")),
    ("icons/ipad/audio.svg", include_str!("../icons/ipad/audio.svg")),
    ("icons/ipad/warn.svg", include_str!("../icons/ipad/warn.svg")),
    ("icons/ipad/file.svg", include_str!("../icons/ipad/file.svg")),
    ("icons/ipad/fast.svg", include_str!("../icons/ipad/fast.svg")),
    ("icons/ipad/play.svg", include_str!("../icons/ipad/play.svg")),
    ("icons/ipad/down.svg", include_str!("../icons/ipad/down.svg")),
    ("icons/ipad/speaker.svg", include_str!("../icons/ipad/speaker.svg")),
    ("icons/ipad/speaker-slash.svg", include_str!("../icons/ipad/speaker-slash.svg")),
];

/// The voice packs' icons (voice_packs.rs): downloading, ready, stopped, and Apple's recognizer listening meanwhile.
/// The iPad's pen rail (round 9): its tools and the rows of its menu.
const PEN_ICONS: [(&str, &str); 14] = [
    ("icons/pen/lasso.svg", include_str!("../icons/pen/lasso.svg")),
    ("icons/pen/pen.svg", include_str!("../icons/pen/pen.svg")),
    ("icons/pen/pencil.svg", include_str!("../icons/pen/pencil.svg")),
    ("icons/pen/highlighter.svg", include_str!("../icons/pen/highlighter.svg")),
    ("icons/pen/eraser.svg", include_str!("../icons/pen/eraser.svg")),
    ("icons/pen/eyedropper.svg", include_str!("../icons/pen/eyedropper.svg")),
    ("icons/pen/hand.svg", include_str!("../icons/pen/hand.svg")),
    ("icons/pen/finger.svg", include_str!("../icons/pen/finger.svg")),
    ("icons/pen/shrink.svg", include_str!("../icons/pen/shrink.svg")),
    ("icons/pen/double-tap.svg", include_str!("../icons/pen/double-tap.svg")),
    ("icons/pen/shapes.svg", include_str!("../icons/pen/shapes.svg")),
    ("icons/pen/reset.svg", include_str!("../icons/pen/reset.svg")),
    ("icons/pen/colours.svg", include_str!("../icons/pen/colours.svg")),
    ("icons/pen/more.svg", include_str!("../icons/pen/more.svg")),
];

const PACK_ICONS: [(&str, &str); 10] = [
    ("icons/cloud-off.svg", include_str!("../icons/cloud-off.svg")),
    ("icons/download.svg", include_str!("../icons/download.svg")),
    ("icons/check.svg", include_str!("../icons/check.svg")),
    ("icons/refresh.svg", include_str!("../icons/refresh.svg")),
    ("icons/apple.svg", include_str!("../icons/apple.svg")),
    ("icons/people.svg", include_str!("../icons/people.svg")),
    ("icons/ipad/apple.svg", include_str!("../icons/ipad/apple.svg")),
    ("icons/ipad/cloud-off.svg", include_str!("../icons/ipad/cloud-off.svg")),
    ("icons/ipad/refresh.svg", include_str!("../icons/ipad/refresh.svg")),
    ("icons/ipad/people.svg", include_str!("../icons/ipad/people.svg")),
];

/// Scene packs (#389): the scene's layers, and the person a team board draws.
const SCENE_ICONS: [(&str, &str); 3] = [
    ("icons/scene.svg", include_str!("../icons/scene.svg")),
    ("icons/ipad/scene.svg", include_str!("../icons/ipad/scene.svg")),
    ("icons/person.svg", include_str!("../icons/person.svg")),
];

/// The iPad's export sheet (feedback 1204, item 8): a picture for PNG and a film for video.
const EXPORT_ICONS: [(&str, &str); 2] = [
    ("icons/ipad/image.svg", include_str!("../icons/ipad/image.svg")),
    ("icons/ipad/film.svg", include_str!("../icons/ipad/film.svg")),
];

/// The icons the toolkit carries, the few more this window asks for, and our own pictograms over both.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, svg)) = PICTOGRAMS.iter().chain(&IPAD_ICONS).chain(&HOME_ICONS).chain(&IPAD_SHEET_ICONS).chain(&ROUND6_ICONS).chain(&PACK_ICONS).chain(&EDIT_ICONS).chain(&PEN_ICONS).chain(&SCENE_ICONS).chain(&EXPORT_ICONS).find(|(name, _)| *name == path) {
            return Ok(Some(Cow::Borrowed(svg.as_bytes())));
        }
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

/// An icon by its file name.
pub fn icon(name: &str) -> Icon {
    Icon::empty().path(format!("icons/{name}.svg"))
}

/// The app's icon, as on the home screen (packaging/icons/make.sh): the website's red pen mark on its off-white rounded
/// tile, `size` points square.
pub fn app_icon(size: f32) -> gpui_kit::Img {
    use std::sync::{Arc, OnceLock};
    static PICTURES: [OnceLock<Arc<gpui_kit::Image>>; 2] = [OnceLock::new(), OnceLock::new()];
    sharp_png(&PICTURES, [include_bytes!("../../../packaging/icons/source/alcyo-192.png"), include_bytes!("../../../packaging/icons/source/alcyo-512.png")], size)
}

/// The app's mark alone, the red pen stroke with nothing behind it (the site's favicon.svg, packaging/icons/make.sh),
/// `size` points square: where the app shows itself inside its own screens, rather than its icon.
pub fn app_mark(size: f32) -> gpui_kit::Img {
    use std::sync::{Arc, OnceLock};
    static PICTURES: [OnceLock<Arc<gpui_kit::Image>>; 2] = [OnceLock::new(), OnceLock::new()];
    sharp_png(&PICTURES, [include_bytes!("../../../packaging/icons/source/mark-192.png"), include_bytes!("../../../packaging/icons/source/mark-512.png")], size)
}

/// A square picture `size` points across, from its 192 px copy up to 64 pt and its 512 px one above, so it stays
/// sharp at three pixels to a point; each is decoded once, into `cells`.
fn sharp_png(cells: &'static [std::sync::OnceLock<std::sync::Arc<gpui_kit::Image>>; 2], pngs: [&'static [u8]; 2], size: f32) -> gpui_kit::Img {
    let which = usize::from(size > 64.0);
    let image = cells[which].get_or_init(|| std::sync::Arc::new(gpui_kit::Image::from_bytes(gpui_kit::ImageFormat::Png, pngs[which].to_vec()))).clone();
    use gpui_kit::Styled as _;
    gpui_kit::img(image).flex_none().size(px(size))
}

/// The interface's fonts, built into the program (crates/fonts), registered once at start.
pub fn load_fonts(cx: &mut App) {
    let fonts = alcyo_fonts::ALL.iter().map(|f| Cow::Borrowed(f.bytes)).collect();
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        eprintln!("fonts: {e:#}");
    }
}

/// The interface font, falling back to the built-in Chinese, Japanese and Korean font for what DM Sans cannot
/// draw, before any font the system has: the same text on every computer, and none missing on one without
/// such fonts. Set at the root, so text in the monospace font falls back the same way.
pub fn interface_font() -> gpui_kit::Font {
    let mut font = gpui_kit::font(SANS);
    font.fallbacks = Some(gpui_kit::FontFallbacks::from_fonts(vec![alcyo_fonts::CJK_FAMILY.to_string()]));
    font
}

/// Whether the light or dark choice follows the system.
pub fn follows_system() -> bool {
    FOLLOW_SYSTEM.load(Ordering::Relaxed)
}

/// Settle light or dark, following the system unless Settings chose, and put that palette into the kit's theme.
/// Called at start and again whenever the choice or the system's appearance changes.
pub fn apply(cx: &mut App) {
    let follow = FOLLOW_SYSTEM.load(Ordering::Relaxed);
    // The iPad's status bar and system sheets keep to the theme, light text over dark; following the system,
    // they are let go first, so the appearance read is the system's own.
    if follow {
        crate::platform::follow_theme(None);
        DARK_MODE.store(matches!(cx.window_appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark), Ordering::Relaxed);
    }
    let dark = is_dark();
    if !follow {
        crate::platform::follow_theme(Some(dark));
    }
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    let p = pal();
    let color = |value: u32| -> Hsla { rgb(value).into() };
    Theme::update(cx, |theme| {
        theme.background = color(p.surface);
        theme.foreground = color(p.text);
        theme.border = color(p.line);
        theme.input = color(p.line);
        // Focus in the ink of the text, not a colour of its own.
        theme.ring = color(p.muted);
        theme.muted = color(p.hover);
        theme.muted_foreground = color(p.muted);
        theme.popover = color(p.surface);
        theme.popover_foreground = color(p.text);
        theme.accent = color(p.hover);
        theme.accent_foreground = color(p.text);
        theme.primary = color(p.strong);
        theme.primary_hover = color(p.strong_hover);
        theme.primary_active = color(p.text);
        theme.primary_foreground = color(p.on_strong);
        theme.danger = color(p.recording);
        theme.danger_foreground = color(p.on_strong);
        theme.button_primary = color(p.button);
        theme.button_primary_hover = color(p.button_hover);
        theme.button_primary_active = color(if dark { 0x22_22_22 } else { 0x00_00_00 });
        theme.button_primary_foreground = color(p.on_button);
        theme.button_danger = color(p.recording);
        theme.button_danger_foreground = color(p.on_strong);
        theme.button_success = color(p.accent);
        theme.button_success_foreground = color(p.on_strong);
        theme.progress_bar = color(p.strong);
        theme.font_family = SANS.into();
        theme.font_size = px(size::BODY);
        theme.mono_font_family = MONO.into();
        // Square, as on the website; just enough rounding to keep edges from looking cut.
        theme.radius = px(2.);
        theme.radius_lg = px(3.);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// White paper and black ink on screen: in the light theme the board is white with true black and a hand's
    /// colours as drawn; in the dark it is the dark sheet, true black shown light and every colour as on it. With it
    /// off, the board is the theme's, dark sheet and chalk included. (Exports are white paper either way: the board
    /// crate's `Glyphs::paper`.)
    #[test]
    fn white_paper_is_the_light_board_and_the_dark_one_stays_dark() {
        {
            let theme = &LIGHT;
            let white = board_of(true, theme);
            assert_eq!(white.paper, 0xff_ff_ff);
            // What is drawn over it, as the minimap's frame round the view, is dark, whatever the theme.
            assert!([16, 8, 0].iter().all(|shift| (white.text >> shift) & 0xff < 0x80), "{:06x} on white", white.text);
            // The rail's swatches and pen previews are drawn as this (ipad_pen::shown): each quick colour and the
            // pencil's grey, as the pen lays it down.
            for rgb in [0x00_00_00, 0x1e_1e_1e, 0xe0_31_31, 0x19_71_c2, 0x2f_9e_44, 0xff_e0_66, 0xf5_9f_00, 0x55_55_55] {
                assert_eq!(white.ink(rgb), rgb, "{rgb:06x} as drawn");
            }
            assert!(std::ptr::eq(board_of(false, theme), theme));
        }
        // In the dark, the dark sheet: true black (what white paper writes, a black pen) light on it, clear against
        // the paper, and taken back to true black where a colour is kept.
        assert_eq!((board_of(true, &DARK).paper, board_of(true, &DARK).black, board_of(false, &DARK).paper), (DARK.paper, DARK.black, DARK.paper));
        let light = |c: u32| [16, 8, 0].iter().map(|s| (c >> s) & 0xff).sum::<u32>();
        assert!(light(DARK.ink(0x00_00_00)) > light(DARK.paper) + 600, "{:06x} on {:06x}", DARK.ink(0), DARK.paper);
        assert_eq!(DARK.kept(DARK.ink(0x00_00_00)), 0x00_00_00);
        for rgb in [0x1e_1e_1e, 0xe0_31_31, 0x19_71_c2, 0xf5_9f_00, 0x55_55_55] {
            assert_eq!(DARK.kept(DARK.ink(rgb)), rgb, "{rgb:06x} round trip");
        }
        assert_eq!((LIGHT.ink(0x00_00_00), LIGHT_WHITE.ink(0x00_00_00)), (0x00_00_00, 0x00_00_00), "black on a light board");
        assert_eq!((DARK.paper, DARK.ink(0x1e_1e_1e), DARK.ink(0xe0_31_31)), (DARK.paper, 0xec_ec_e6, 0xff_5a_36), "colour on the dark sheet as before");
        assert_eq!(LIGHT.paper, 0xfb_fb_f9);
    }

    /// The iPad's launch screen is the colour set packaging/ios/package.sh writes: it must be the paper the app's
    /// first frame is drawn on, light and dark, or the two meet at a seam.
    #[test]
    fn the_launch_screen_is_the_paper() {
        let script = include_str!("../../../packaging/ios/package.sh");
        let components = |c: u32| format!(r#""red": "0x{:02X}", "green": "0x{:02X}", "blue": "0x{:02X}""#, c >> 16 & 0xff, c >> 8 & 0xff, c & 0xff);
        assert!(script.contains(&components(LIGHT.paper)), "light paper {:06x}", LIGHT.paper);
        assert!(script.contains(&components(DARK.paper)), "dark paper {:06x}", DARK.paper);
    }
}
