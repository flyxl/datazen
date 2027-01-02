use datazen_domain_contracts::editor_preferences::SqlSyntaxTheme;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Palette {
    pub entries: &'static [(&'static str, &'static str)],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SqlSyntaxPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub dark: Palette,
    pub light: Palette,
}

impl Palette {
    pub fn get(&self, key: &str) -> Option<&'static str> {
        self.entries
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| *value)
    }
}

impl SqlSyntaxPreset {
    pub fn resolve(id: &str) -> &'static Self {
        SQL_SYNTAX_PRESETS
            .iter()
            .find(|preset| preset.id == id)
            .unwrap_or(&SQL_SYNTAX_PRESETS[0])
    }

    pub fn palette(&self, dark: bool) -> &Palette {
        if dark {
            &self.dark
        } else {
            &self.light
        }
    }
}

const SOLARIZED: SqlSyntaxPreset = SqlSyntaxPreset {
    id: SqlSyntaxTheme::SOLARIZED_DARK.id(),
    label: "Solarized Dark",
    dark: Palette {
        entries: &[
            ("keyword", "#859900"),
            ("string", "#2aa198"),
            ("number", "#d33682"),
            ("comment", "#586e75"),
            ("operator", "#839496"),
            ("punctuation", "#839496"),
            ("typeName", "#b58900"),
            ("propertyName", "#268bd2"),
            ("variableName", "#839496"),
            ("name", "#839496"),
            ("foreground", "#839496"),
            ("background", "#002b36"),
            ("selection", "rgba(147, 161, 161, 0.3)"),
        ],
    },
    light: Palette {
        entries: &[
            ("keyword", "#859900"),
            ("string", "#2aa198"),
            ("number", "#d33682"),
            ("comment", "#93a1a1"),
            ("operator", "#657b83"),
            ("punctuation", "#657b83"),
            ("typeName", "#b58900"),
            ("propertyName", "#268bd2"),
            ("variableName", "#657b83"),
            ("name", "#657b83"),
            ("foreground", "#657b83"),
            ("background", "#fdf6e3"),
            ("selection", "rgba(147, 161, 161, 0.2)"),
        ],
    },
};

pub const SQL_SYNTAX_PRESETS: [SqlSyntaxPreset; 7] = [
    SqlSyntaxPreset {
        id: SqlSyntaxTheme::DEFAULT.id(),
        label: "Default (DataZen)",
        dark: Palette {
            entries: &[
                ("keyword", "#93c5fd"),
                ("string", "#6ee7b7"),
                ("number", "#fbbf24"),
                ("comment", "#9ca3af"),
                ("operator", "#67e8f9"),
                ("punctuation", "#d1d5db"),
                ("typeName", "#e5c07b"),
                ("propertyName", "#61afef"),
                ("variableName", "#e06c75"),
                ("name", "#abb2bf"),
            ],
        },
        light: Palette {
            entries: &[
                ("keyword", "#2563eb"),
                ("string", "#16a34a"),
                ("number", "#d97706"),
                ("comment", "#6b7280"),
                ("operator", "#0891b2"),
                ("punctuation", "#374151"),
                ("typeName", "#b45309"),
                ("propertyName", "#2563eb"),
                ("variableName", "#dc2626"),
                ("name", "#111827"),
            ],
        },
    },
    SqlSyntaxPreset {
        id: SqlSyntaxTheme::VSCODE_DARK.id(),
        label: "Visual Studio Dark+",
        dark: Palette {
            entries: &[
                ("keyword", "#569cd6"),
                ("string", "#ce9178"),
                ("number", "#b5cea8"),
                ("comment", "#6A9955"),
                ("operator", "#d4d4d4"),
                ("punctuation", "#808080"),
                ("typeName", "#4EC9B0"),
                ("propertyName", "#9cdcfe"),
                ("variableName", "#9cdcfe"),
                ("name", "#d4d4d4"),
                ("foreground", "#d4d4d4"),
                ("selection", "rgba(38, 79, 120, 0.5)"),
            ],
        },
        light: Palette {
            entries: &[
                ("keyword", "#0000ff"),
                ("string", "#a31515"),
                ("number", "#098658"),
                ("comment", "#008000"),
                ("operator", "#000000"),
                ("punctuation", "#000000"),
                ("typeName", "#267f99"),
                ("propertyName", "#001080"),
                ("variableName", "#001080"),
                ("name", "#000000"),
                ("foreground", "#000000"),
                ("selection", "rgba(0, 0, 0, 0.14)"),
            ],
        },
    },
    SqlSyntaxPreset {
        id: SqlSyntaxTheme::MONOKAI.id(),
        label: "Monokai",
        dark: Palette {
            entries: &[
                ("keyword", "#f92672"),
                ("string", "#e6db74"),
                ("number", "#ae81ff"),
                ("comment", "#75715e"),
                ("operator", "#f92672"),
                ("punctuation", "#f8f8f2"),
                ("typeName", "#66d9ef"),
                ("propertyName", "#a6e22e"),
                ("variableName", "#f8f8f2"),
                ("name", "#f8f8f2"),
                ("foreground", "#f8f8f2"),
                ("background", "#272822"),
                ("selection", "rgba(102, 102, 102, 0.5)"),
            ],
        },
        light: Palette {
            entries: &[
                ("keyword", "#e3116c"),
                ("string", "#e6db74"),
                ("number", "#ae81ff"),
                ("comment", "#75715e"),
                ("operator", "#e3116c"),
                ("punctuation", "#333333"),
                ("typeName", "#2b908f"),
                ("propertyName", "#a6e22e"),
                ("variableName", "#333333"),
                ("name", "#333333"),
                ("foreground", "#333333"),
                ("background", "#fff"),
                ("selection", "rgba(181, 137, 0, 0.2)"),
            ],
        },
    },
    SOLARIZED,
    SqlSyntaxPreset {
        id: SqlSyntaxTheme::SOLARIZED_LIGHT.id(),
        label: "Solarized Light",
        ..SOLARIZED
    },
    SqlSyntaxPreset {
        id: SqlSyntaxTheme::DRACULA.id(),
        label: "Dracula",
        dark: Palette {
            entries: &[
                ("keyword", "#ff79c6"),
                ("string", "#f1fa8c"),
                ("number", "#bd93f9"),
                ("comment", "#6272a4"),
                ("operator", "#ff79c6"),
                ("punctuation", "#f8f8f2"),
                ("typeName", "#8be9fd"),
                ("propertyName", "#50fa7b"),
                ("variableName", "#f8f8f2"),
                ("name", "#f8f8f2"),
                ("foreground", "#f8f8f2"),
                ("background", "#282a36"),
                ("selection", "rgba(68, 71, 90, 0.6)"),
            ],
        },
        light: Palette {
            entries: &[
                ("keyword", "#e3116c"),
                ("string", "#c18e27"),
                ("number", "#7c3aed"),
                ("comment", "#6272a4"),
                ("operator", "#e3116c"),
                ("punctuation", "#343746"),
                ("typeName", "#0d93b3"),
                ("propertyName", "#067d17"),
                ("variableName", "#343746"),
                ("name", "#343746"),
                ("foreground", "#343746"),
                ("background", "#f8f8f2"),
                ("selection", "rgba(68, 71, 90, 0.2)"),
            ],
        },
    },
    SqlSyntaxPreset {
        id: SqlSyntaxTheme::GITHUB_DARK.id(),
        label: "GitHub Dark",
        dark: Palette {
            entries: &[
                ("keyword", "#ff7b72"),
                ("string", "#a5d6ff"),
                ("number", "#79c0ff"),
                ("comment", "#8b949e"),
                ("operator", "#ff7b72"),
                ("punctuation", "#c9d1d9"),
                ("typeName", "#ffa657"),
                ("propertyName", "#d2a8ff"),
                ("variableName", "#c9d1d9"),
                ("name", "#c9d1d9"),
                ("foreground", "#c9d1d9"),
                ("background", "#0d1117"),
                ("selection", "rgba(56, 139, 253, 0.4)"),
            ],
        },
        light: Palette {
            entries: &[
                ("keyword", "#cf222e"),
                ("string", "#0a3069"),
                ("number", "#0550ae"),
                ("comment", "#6e7781"),
                ("operator", "#cf222e"),
                ("punctuation", "#24292f"),
                ("typeName", "#953800"),
                ("propertyName", "#8250df"),
                ("variableName", "#24292f"),
                ("name", "#24292f"),
                ("foreground", "#24292f"),
                ("background", "#ffffff"),
                ("selection", "rgba(56, 139, 253, 0.2)"),
            ],
        },
    },
];

pub fn is_sql_syntax_theme_id(value: Option<&str>) -> bool {
    match value {
        Some(value) => SQL_SYNTAX_PRESETS.iter().any(|preset| preset.id == value),
        None => false,
    }
}
