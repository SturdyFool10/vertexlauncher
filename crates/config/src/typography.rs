use vertex_i18n::src;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const ROLE_FONT_SIZE_MIN: f32 = 8.0;
pub const ROLE_FONT_SIZE_MAX: f32 = 64.0;
pub const ROLE_FONT_SIZE_STEP: f32 = 0.5;

/// The kinds of text the launcher renders. Every label style is built from one of these,
/// so the size of each kind can be changed in one place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TextRole {
    PageHeading,
    SectionHeading,
    ModalTitle,
    Subtitle,
    StatLabel,
    Body,
    BodyStrong,
    Caption,
    Badge,
    Button,
    Input,
    Code,
}

/// Built-in look of a [`TextRole`] before any user override.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoleDefaults {
    pub size: f32,
    pub line_height: f32,
    pub letter_spacing: f32,
    pub monospace: bool,
}

impl TextRole {
    pub const ALL: [TextRole; 12] = [
        TextRole::PageHeading,
        TextRole::SectionHeading,
        TextRole::ModalTitle,
        TextRole::Subtitle,
        TextRole::StatLabel,
        TextRole::Body,
        TextRole::BodyStrong,
        TextRole::Caption,
        TextRole::Badge,
        TextRole::Button,
        TextRole::Input,
        TextRole::Code,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::PageHeading => "page_heading",
            Self::SectionHeading => "section_heading",
            Self::ModalTitle => "modal_title",
            Self::Subtitle => "subtitle",
            Self::StatLabel => "stat_label",
            Self::Body => "body",
            Self::BodyStrong => "body_strong",
            Self::Caption => "caption",
            Self::Badge => "badge",
            Self::Button => "button",
            Self::Input => "input",
            Self::Code => "code",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::PageHeading => src!("Page headings"),
            Self::SectionHeading => src!("Section headings"),
            Self::ModalTitle => src!("Dialog titles"),
            Self::Subtitle => src!("Subtitles"),
            Self::StatLabel => src!("Small headings and stats"),
            Self::Body => src!("Body text"),
            Self::BodyStrong => src!("Emphasized body text"),
            Self::Caption => src!("Captions"),
            Self::Badge => src!("Badges and tags"),
            Self::Button => src!("Button labels"),
            Self::Input => src!("Text fields"),
            Self::Code => src!("Console and code"),
        }
    }

    pub const fn defaults(self) -> RoleDefaults {
        const fn role(size: f32, line_height: f32, letter_spacing: f32, monospace: bool) -> RoleDefaults {
            RoleDefaults {
                size,
                line_height,
                letter_spacing,
                monospace,
            }
        }
        match self {
            Self::PageHeading => role(34.0, 42.0, 0.5, false),
            Self::SectionHeading => role(25.0, 33.0, 0.3, false),
            Self::ModalTitle => role(26.0, 34.0, 0.3, false),
            Self::Subtitle => role(22.0, 28.0, 0.2, false),
            Self::StatLabel => role(16.0, 22.0, 0.0, false),
            Self::Body => role(18.0, 27.0, 0.0, false),
            Self::BodyStrong => role(18.0, 27.0, 0.0, false),
            Self::Caption => role(13.0, 18.0, -0.15, false),
            Self::Badge => role(11.0, 14.0, 0.6, false),
            Self::Button => role(18.0, 24.0, 0.0, false),
            Self::Input => role(17.0, 22.0, 0.0, false),
            Self::Code => role(16.0, 22.0, 0.0, true),
        }
    }
}

/// User overrides for one role. `None` fields keep the built-in value.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RoleOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
}

impl RoleOverride {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Fully resolved typography for a role.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedTypography {
    pub size: f32,
    pub line_height: f32,
    pub letter_spacing: f32,
    pub monospace: bool,
}

/// Per-role typography overrides, stored by role slug.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TypographySettings {
    overrides: BTreeMap<String, RoleOverride>,
}

impl TypographySettings {
    pub fn override_for(&self, role: TextRole) -> RoleOverride {
        self.overrides.get(role.slug()).cloned().unwrap_or_default()
    }

    /// Replaces the override for `role`; an empty override removes the entry.
    pub fn set_override(&mut self, role: TextRole, value: RoleOverride) {
        if value.is_empty() {
            self.overrides.remove(role.slug());
        } else {
            self.overrides.insert(role.slug().to_owned(), value);
        }
    }

    pub fn reset(&mut self, role: TextRole) {
        self.overrides.remove(role.slug());
    }

    pub fn resolve(&self, role: TextRole) -> ResolvedTypography {
        let defaults = role.defaults();
        let size = self
            .override_for(role)
            .size
            .unwrap_or(defaults.size)
            .clamp(ROLE_FONT_SIZE_MIN, ROLE_FONT_SIZE_MAX);
        ResolvedTypography {
            size,
            // Keep the built-in line-height ratio when the size changes.
            line_height: (defaults.line_height * size / defaults.size).round(),
            letter_spacing: defaults.letter_spacing,
            monospace: defaults.monospace,
        }
    }

    pub(crate) fn normalize(&mut self) {
        let known: Vec<&str> = TextRole::ALL.iter().map(|role| role.slug()).collect();
        self.overrides.retain(|slug, value| {
            if !known.contains(&slug.as_str()) {
                return false;
            }
            value.size = value
                .size
                .map(|size| size.clamp(ROLE_FONT_SIZE_MIN, ROLE_FONT_SIZE_MAX));
            !value.is_empty()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_builtin_styles_and_scale_line_height() {
        let mut settings = TypographySettings::default();
        let body = settings.resolve(TextRole::Body);
        assert_eq!((body.size, body.line_height), (18.0, 27.0));

        settings.set_override(
            TextRole::Body,
            RoleOverride {
                size: Some(36.0),
            },
        );
        assert_eq!(settings.resolve(TextRole::Body).line_height, 54.0);
    }

    #[test]
    fn only_the_code_role_is_monospace() {
        let settings = TypographySettings::default();
        assert!(settings.resolve(TextRole::Code).monospace);
        assert!(!settings.resolve(TextRole::Body).monospace);
    }

    #[test]
    fn overrides_round_trip_and_old_font_keys_are_ignored() {
        let mut settings = TypographySettings::default();
        settings.set_override(TextRole::Button, RoleOverride { size: Some(20.0) });
        let json = serde_json::to_string(&settings).unwrap();
        let back: TypographySettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back, settings);

        // A config written when roles could also name fonts and weights still loads; those keys are dropped.
        let old: TypographySettings =
            serde_json::from_str(r#"{"button":{"size":20.0,"weight":700,"font_family":"Fira Code"}}"#).unwrap();
        assert_eq!(old, settings);
    }
}
