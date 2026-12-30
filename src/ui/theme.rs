//! Terminal colours and the syntax scheme used for each built-in theme.
use ratatui::style::Color;
use serde::{Deserialize, Serialize};
use two_face::theme::EmbeddedThemeName;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Theme {
    #[default]
    #[serde(rename = "forkrock-dark")]
    ForkRockDark,
    #[serde(rename = "forkrock-light")]
    ForkRockLight,
    DeepTide,
    AmberGraphite,
    PlumRose,
    WarmPaper,
    Glacier,
    Sage,
    CatppuccinMocha,
    CatppuccinMacchiato,
    CatppuccinFrappe,
    CatppuccinLatte,
    TokyoNight,
    Nord,
    GruvboxDark,
    GruvboxLight,
    Dracula,
    SolarizedDark,
    SolarizedLight,
    DarkNeon,
    Zenburn,
    ColdarkCold,
    OneHalfLight,
    GithubDark,
    GithubLight,
    MonokaiExtended,
}

impl Theme {
    pub(super) const ALL: [Self; 26] = [
        Self::ForkRockDark,
        Self::ForkRockLight,
        Self::DeepTide,
        Self::AmberGraphite,
        Self::PlumRose,
        Self::WarmPaper,
        Self::Glacier,
        Self::Sage,
        Self::CatppuccinMocha,
        Self::CatppuccinMacchiato,
        Self::CatppuccinFrappe,
        Self::CatppuccinLatte,
        Self::TokyoNight,
        Self::Nord,
        Self::GruvboxDark,
        Self::GruvboxLight,
        Self::Dracula,
        Self::SolarizedDark,
        Self::SolarizedLight,
        Self::DarkNeon,
        Self::Zenburn,
        Self::ColdarkCold,
        Self::OneHalfLight,
        Self::GithubDark,
        Self::GithubLight,
        Self::MonokaiExtended,
    ];

    pub(super) fn legacy(light: bool) -> Self {
        if light {
            Self::ForkRockLight
        } else {
            Self::ForkRockDark
        }
    }

    pub(super) fn is_light(self) -> bool {
        matches!(
            self,
            Self::ForkRockLight
                | Self::WarmPaper
                | Self::Glacier
                | Self::Sage
                | Self::CatppuccinLatte
                | Self::GruvboxLight
                | Self::SolarizedLight
                | Self::ColdarkCold
                | Self::OneHalfLight
                | Self::GithubLight
        )
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::ForkRockDark => "ForkRock Dark",
            Self::ForkRockLight => "ForkRock Light",
            Self::DeepTide => "Deep Tide",
            Self::AmberGraphite => "Amber Graphite",
            Self::PlumRose => "Plum Rose",
            Self::WarmPaper => "Warm Paper",
            Self::Glacier => "Glacier",
            Self::Sage => "Sage",
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::CatppuccinMacchiato => "Catppuccin Macchiato",
            Self::CatppuccinFrappe => "Catppuccin Frappé",
            Self::CatppuccinLatte => "Catppuccin Latte",
            Self::TokyoNight => "Tokyo Night",
            Self::Nord => "Nord",
            Self::GruvboxDark => "Gruvbox Dark",
            Self::GruvboxLight => "Gruvbox Light",
            Self::Dracula => "Dracula",
            Self::SolarizedDark => "Solarized Dark",
            Self::SolarizedLight => "Solarized Light",
            Self::DarkNeon => "Dark Neon",
            Self::Zenburn => "Zenburn",
            Self::ColdarkCold => "Coldark Cold",
            Self::OneHalfLight => "OneHalf Light",
            Self::GithubDark => "GitHub Dark",
            Self::GithubLight => "GitHub Light",
            Self::MonokaiExtended => "Monokai Extended",
        }
    }

    pub(super) fn syntax(self) -> EmbeddedThemeName {
        use EmbeddedThemeName as Syntax;
        match self {
            Self::ForkRockDark | Self::CatppuccinMocha => Syntax::CatppuccinMocha,
            Self::ForkRockLight | Self::CatppuccinLatte => Syntax::CatppuccinLatte,
            Self::DeepTide => Syntax::ColdarkDark,
            Self::AmberGraphite => Syntax::Base16MochaDark,
            Self::PlumRose => Syntax::SublimeSnazzy,
            Self::WarmPaper => Syntax::MonokaiExtendedLight,
            Self::Glacier => Syntax::Base16OceanLight,
            Self::Sage => Syntax::InspiredGithub,
            Self::CatppuccinMacchiato => Syntax::CatppuccinMacchiato,
            Self::CatppuccinFrappe => Syntax::CatppuccinFrappe,
            Self::Nord => Syntax::Nord,
            Self::GruvboxDark => Syntax::GruvboxDark,
            Self::GruvboxLight => Syntax::GruvboxLight,
            Self::Dracula => Syntax::Dracula,
            Self::SolarizedDark => Syntax::SolarizedDark,
            Self::SolarizedLight => Syntax::SolarizedLight,
            Self::DarkNeon => Syntax::DarkNeon,
            Self::Zenburn => Syntax::Zenburn,
            Self::ColdarkCold => Syntax::ColdarkCold,
            Self::OneHalfLight => Syntax::OneHalfLight,
            Self::GithubLight => Syntax::Github,
            Self::MonokaiExtended => Syntax::MonokaiExtended,
            // The bundled GitHub schemes both have white backgrounds.
            // Use matching dark syntax colours for these two UI palettes.
            Self::TokyoNight => Syntax::TwoDark,
            Self::GithubDark => Syntax::OneHalfDark,
        }
    }
}

pub(super) struct Palette {
    pub theme: Theme,
    pub bg: Color,
    pub panel: Color,
    pub fg: Color,
    pub muted: Color,
    pub accent: Color,
    pub select: Color,
    pub good: Color,
    pub bad: Color,
    pub added: Color,
    pub removed: Color,
    lanes: [Color; 8],
}

fn rgb(value: u32) -> Color {
    Color::Rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

fn luminance(color: Color) -> f64 {
    let Color::Rgb(r, g, b) = color else {
        unreachable!("all palette colours are RGB")
    };
    let linear = |channel: u8| {
        let c = f64::from(channel) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

fn contrast(a: Color, b: Color) -> f64 {
    let x = luminance(a);
    let y = luminance(b);
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

impl Palette {
    pub(super) fn new(theme: Theme) -> Self {
        // UI: canvas, panel, text, muted, accent, selection, success, error,
        // added and removed line fills. The second array holds graph lanes.
        let (ui, lanes) = match theme {
            Theme::ForkRockDark => (
                [
                    0x0d131e, 0x141d2b, 0xdde7f5, 0x92a6c1, 0x5ce1c4, 0x213c4a, 0x85e2a2, 0xff8e95,
                    0x15352e, 0x3a202e,
                ],
                [
                    0x55d6e8, 0xc499ff, 0xff9f70, 0x64dfaa, 0x7fabff, 0xff86af, 0xf3ce68, 0xa8abff,
                ],
            ),
            Theme::ForkRockLight => (
                [
                    0xf5f6fa, 0xffffff, 0x1e2c47, 0x526483, 0x005f70, 0xd3e8ec, 0x006e43, 0xb72542,
                    0xd9f3e2, 0xffe1e6,
                ],
                [
                    0x006f80, 0x8246be, 0xb54b18, 0x087552, 0x285bc8, 0xb72d66, 0x926500, 0x5c52ae,
                ],
            ),
            Theme::DeepTide => (
                [
                    0x061633, 0x0c2347, 0xe6f6ff, 0x9bbde2, 0x35eeea, 0x124064, 0x72efbd, 0xff929e,
                    0x0b3e40, 0x432440,
                ],
                [
                    0x39ebe9, 0xff95ce, 0xffb976, 0x73e6b2, 0x82b6ff, 0xff858e, 0xf5dd71, 0xbf9cff,
                ],
            ),
            Theme::AmberGraphite => (
                [
                    0x18191c, 0x22242a, 0xf6eee1, 0xbbb5a7, 0xffb63d, 0x4d3822, 0xa5e69c, 0xff8d75,
                    0x253d2e, 0x48272d,
                ],
                [
                    0xfbb448, 0x88c7fa, 0xe99eff, 0x83d7bc, 0xff8b7b, 0xc3dc73, 0xf590b6, 0xb0a5fc,
                ],
            ),
            Theme::PlumRose => (
                [
                    0x261328, 0x361d3b, 0xffeafa, 0xd1acca, 0xff97c9, 0x57284d, 0x8de4c8, 0xffa29b,
                    0x203b3d, 0x522239,
                ],
                [
                    0xff93c4, 0x93d3ff, 0xffd185, 0x7ee3bf, 0xc4a0ff, 0xff9b87, 0xc7e58d, 0x90afed,
                ],
            ),
            Theme::WarmPaper => (
                [
                    0xfbf2df, 0xfffaf1, 0x392b20, 0x675745, 0x8b3c18, 0xeed9b7, 0x245c39, 0xa32735,
                    0xe0edcc, 0xf9d6c6,
                ],
                [
                    0x95430f, 0x17636d, 0x843967, 0x2f6434, 0x805711, 0x9f363e, 0x375493, 0x6a4c8f,
                ],
            ),
            Theme::Glacier => (
                [
                    0xeaf2ff, 0xf7faff, 0x112744, 0x3e526d, 0x2149a1, 0xc7dbf7, 0x075836, 0x9f2148,
                    0xc9ebe2, 0xf5d6e5,
                ],
                [
                    0x174da9, 0x6750a3, 0x994124, 0x136249, 0x006578, 0x9b376c, 0x855700, 0x574eb0,
                ],
            ),
            Theme::Sage => (
                [
                    0xedf3e6, 0xf9fbf3, 0x203328, 0x485b4d, 0x095445, 0xcddfca, 0x255919, 0x9a293b,
                    0xd7ebce, 0xf5dcce,
                ],
                [
                    0x0b6350, 0x914f16, 0x7b396d, 0x416022, 0x34578d, 0xa33838, 0x55459a, 0x805c0a,
                ],
            ),
            Theme::CatppuccinMocha => (
                [
                    0x1e1e2e, 0x181825, 0xcdd6f4, 0xa6adc8, 0xcba6f7, 0x393650, 0xa6e3a1, 0xf38ba8,
                    0x243831, 0x42283b,
                ],
                [
                    0x89dceb, 0xcba6f7, 0xfab387, 0xa6e3a1, 0x89b4fa, 0xf38ba8, 0xf9e2af, 0xb4befe,
                ],
            ),
            Theme::CatppuccinMacchiato => (
                [
                    0x24273a, 0x1e2030, 0xcad3f5, 0xa5adcb, 0x8aadf4, 0x343f57, 0xa6da95, 0xf78fa0,
                    0x233b39, 0x44293c,
                ],
                [
                    0x8bd5ca, 0xc6a0f6, 0xf5a97f, 0xa6da95, 0x8aadf4, 0xf5bde6, 0xeed49f, 0xb7bdf8,
                ],
            ),
            Theme::CatppuccinFrappe => (
                [
                    0x303446, 0x292c3c, 0xc6d0f5, 0xafb8d5, 0xf4b8e4, 0x483e59, 0xa6d189, 0xf09ca3,
                    0x30453f, 0x4d3344,
                ],
                [
                    0x81c8be, 0xca9ee6, 0xef9f76, 0xa6d189, 0x99c1f1, 0xf4b8e4, 0xe5c890, 0xb6bdf8,
                ],
            ),
            Theme::CatppuccinLatte => (
                [
                    0xeff1f5, 0xe6e9ef, 0x4c4f69, 0x595c73, 0x7921bc, 0xddd9ef, 0x22691a, 0xbc103e,
                    0xdaebd9, 0xf6dbe2,
                ],
                [
                    0x046e83, 0x8839cd, 0xb14a09, 0x23732a, 0x1e55b5, 0xaa2462, 0x966207, 0x4a55b8,
                ],
            ),
            Theme::TokyoNight => (
                [
                    0x1a1b26, 0x16161e, 0xc0caf5, 0x96a1ca, 0x7aa2f7, 0x273656, 0x9ece6a, 0xfa798f,
                    0x253532, 0x402333,
                ],
                [
                    0x7dcfff, 0xbb9af7, 0xff9e64, 0x9ece6a, 0x7aa2f7, 0xf7768e, 0xe0af68, 0x9d7cd8,
                ],
            ),
            Theme::Nord => (
                [
                    0x2e3440, 0x242933, 0xeceff4, 0xadbbce, 0x88c0d0, 0x3b475c, 0xa3d49a, 0xf09ea7,
                    0x30473f, 0x49303b,
                ],
                [
                    0x8fbcbb, 0xc6a1bf, 0xd98f79, 0xa3be8c, 0x81a1c1, 0xe69299, 0xebcb8b, 0xb0bbee,
                ],
            ),
            Theme::GruvboxDark => (
                [
                    0x282828, 0x1d2021, 0xebdbb2, 0xbdae93, 0xfabd2f, 0x493d2a, 0xb8bb26, 0xff8978,
                    0x343d27, 0x462c29,
                ],
                [
                    0x8ec07c, 0xd3869b, 0xfe8019, 0xb8bb26, 0x83a598, 0xfb7160, 0xfabd2f, 0xd5c4a1,
                ],
            ),
            Theme::GruvboxLight => (
                [
                    0xfbf1c7, 0xf2e5bc, 0x3c3836, 0x665c54, 0x9b390b, 0xebd9ae, 0x596500, 0x9d0006,
                    0xe4edbc, 0xf9d6ba,
                ],
                [
                    0x27665d, 0x8f3f71, 0xaf4510, 0x596500, 0x076678, 0x9d0006, 0x8d5600, 0x6a546c,
                ],
            ),
            Theme::Dracula => (
                [
                    0x282a36, 0x20222d, 0xf8f8f2, 0xa3aed3, 0xff79c6, 0x49344e, 0x50fa7b, 0xff7e7e,
                    0x203c36, 0x442735,
                ],
                [
                    0x8be9fd, 0xbd93f9, 0xffb86c, 0x50fa7b, 0xff79c6, 0xff7878, 0xf1fa8c, 0xafa3ff,
                ],
            ),
            Theme::SolarizedDark => (
                [
                    0x002b36, 0x073642, 0xadc4c6, 0x99b2b7, 0x46c7bb, 0x124651, 0xa3bf36, 0xff8a7b,
                    0x133e38, 0x392c31,
                ],
                [
                    0x4ac7bb, 0xa3a6ef, 0xf58954, 0xa3bf36, 0x5fb5ef, 0xef81b9, 0xe0b34a, 0x9baebb,
                ],
            ),
            Theme::SolarizedLight => (
                [
                    0xfdf6e3, 0xeee8d5, 0x324f58, 0x4d656c, 0x096595, 0xd4e8e5, 0x4c6804, 0xb22826,
                    0xe4efcc, 0xf8dacf,
                ],
                [
                    0x09756e, 0x5555aa, 0xad440b, 0x567000, 0x006a9b, 0xab286d, 0x926300, 0x49699a,
                ],
            ),
            Theme::DarkNeon => (
                [
                    0x050509, 0x13131d, 0xfcfbff, 0xaaaac9, 0xff87f9, 0x341b48, 0xc4ff63, 0xff767d,
                    0x14341f, 0x3b1529,
                ],
                [
                    0x66ccff, 0xc69aff, 0xffa25b, 0xccff66, 0x72a4ff, 0xff73fd, 0xffe34d, 0x5ff7ee,
                ],
            ),
            Theme::Zenburn => (
                [
                    0x383836, 0x30302f, 0xe9e9d4, 0xbdbfb1, 0xfed6af, 0x454e4a, 0xa5dea4, 0xffa7a3,
                    0x364c3d, 0x523938,
                ],
                [
                    0x87d6d5, 0xdfafdf, 0xdfaf8f, 0xa3c89d, 0x94bff3, 0xec9090, 0xf0dfaf, 0xdcdccc,
                ],
            ),
            Theme::ColdarkCold => (
                [
                    0xe3eaf2, 0xf4f8fc, 0x111b27, 0x3c526d, 0x004d96, 0xc4d9ed, 0x145d12, 0xa11d39,
                    0xc8e4d7, 0xf5d6da,
                ],
                [
                    0x005f72, 0x623fb7, 0xa04900, 0x116b00, 0x004d96, 0xaa235b, 0x795600, 0x414fa0,
                ],
            ),
            Theme::OneHalfLight => (
                [
                    0xfafafa, 0xf1f0f3, 0x383a42, 0x535562, 0x8e258f, 0xe5d8ed, 0x2e662e, 0xaa2336,
                    0xdaeedb, 0xf7dcdd,
                ],
                [
                    0x007087, 0x8e258f, 0xa84812, 0x337931, 0x305bb5, 0xa82b4b, 0x835900, 0x6550b8,
                ],
            ),
            Theme::GithubDark => (
                [
                    0x0d1117, 0x161b22, 0xe6edf3, 0x96a0a9, 0x58a6ff, 0x163358, 0x56d364, 0xff7b72,
                    0x143126, 0x391d24,
                ],
                [
                    0x79c0ff, 0xd2a8ff, 0xffa657, 0x56d364, 0x58a6ff, 0xff7b72, 0xe3b341, 0xa5d6ff,
                ],
            ),
            Theme::GithubLight => (
                [
                    0xffffff, 0xf6f8fa, 0x1f2328, 0x59636e, 0x055fc6, 0xddf0ff, 0x116329, 0xcf222e,
                    0xdaffde, 0xffebe9,
                ],
                [
                    0x0969da, 0x8250df, 0xb34b00, 0x116329, 0x0550ae, 0xbf3989, 0x8a5e00, 0x6639ba,
                ],
            ),
            Theme::MonokaiExtended => (
                [
                    0x272822, 0x1e1f1c, 0xf8f8f2, 0xb8b9a2, 0xe6db74, 0x45412a, 0xa6e22e, 0xff8aa2,
                    0x324024, 0x482534,
                ],
                [
                    0x66d9ef, 0xae81ff, 0xfd971f, 0xa6e22e, 0x79c6f7, 0xff668c, 0xe6db74, 0xcfabff,
                ],
            ),
        };
        let [
            bg,
            panel,
            fg,
            muted,
            accent,
            select,
            good,
            bad,
            added,
            removed,
        ] = ui.map(rgb);
        Self {
            theme,
            bg,
            panel,
            fg,
            muted,
            accent,
            select,
            good,
            bad,
            added,
            removed,
            lanes: lanes.map(rgb),
        }
    }

    // Some syntax schemes assume a plain background. Keep their colours when
    // possible, adjusting faint tokens once for all line fills in this preview.
    pub(super) fn code_color(&self, channels: [u8; 3]) -> Color {
        let toward = if self.theme.is_light() { 0 } else { 255 };
        let backgrounds = [self.bg, self.panel, self.select, self.added, self.removed];
        for step in 0..=16 {
            let [r, g, b] =
                channels.map(|v| ((u16::from(v) * (16 - step) + toward * step) / 16) as u8);
            let fg = Color::Rgb(r, g, b);
            if backgrounds.iter().all(|&bg| contrast(fg, bg) >= 4.5) {
                return fg;
            }
        }
        self.fg
    }

    pub(super) fn lane(&self, index: usize) -> Color {
        self.lanes[index % self.lanes.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_theme_ids_round_trip() {
        assert_eq!(Theme::legacy(false), Theme::default());
        assert_eq!(Theme::legacy(true), Theme::ForkRockLight);
        assert_eq!(
            serde_json::to_string(&Theme::default()).unwrap(),
            r#""forkrock-dark""#
        );
        let mut names = std::collections::BTreeSet::new();
        for theme in Theme::ALL {
            assert!(names.insert(theme.name()));
            let json = serde_json::to_string(&theme).unwrap();
            assert_eq!(serde_json::from_str::<Theme>(&json).unwrap(), theme);
        }
    }

    #[test]
    fn readable_text_and_graph_on_each_surface() {
        for theme in Theme::ALL {
            let p = Palette::new(theme);
            assert_eq!(theme.is_light(), luminance(p.bg) > luminance(p.fg));
            for bg in [p.bg, p.panel, p.select, p.added, p.removed] {
                for fg in [p.fg, p.muted, p.accent, p.good, p.bad] {
                    assert!(contrast(fg, bg) >= 4.5, "{theme:?}: {fg:?} on {bg:?}");
                }
            }
            for token in [[97, 110, 136], [223, 142, 29], [147, 161, 161]] {
                let fg = p.code_color(token);
                for bg in [p.bg, p.panel, p.select, p.added, p.removed] {
                    assert!(contrast(fg, bg) >= 4.5, "{theme:?}: {token:?} on {bg:?}");
                }
            }
            let Color::Rgb(r, g, b) = p.accent else {
                unreachable!()
            };
            assert_eq!(p.code_color([r, g, b]), p.accent);
            for color in p.lanes {
                for bg in [p.bg, p.select] {
                    assert!(contrast(color, bg) >= 3.0, "{theme:?}: {color:?} on {bg:?}");
                }
            }
        }
    }
}
