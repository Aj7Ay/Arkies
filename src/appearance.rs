//! Small, version-stable appearance choices. Only these integer IDs are saved.
#[repr(isize)]
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Nook,
    Ellipsis,
    Chevron,
    Text,
    Sunglasses,
    Arrow,
    Door,
    Dot,
    IceCube,
    Infinity,
    #[default]
    Bat,
}

#[repr(isize)]
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    #[default]
    Adaptive,
    Mint,
    Amber,
}

#[repr(isize)]
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    #[default]
    Everyday,
    Compact,
    Recording,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Appearance {
    pub icon: Icon,
    pub tint: Tint,
    pub profile: Profile,
}

impl Icon {
    pub fn decode(id: isize) -> Self {
        match id {
            0 => Self::Nook,
            1 => Self::Ellipsis,
            2 => Self::Chevron,
            3 => Self::Text,
            4 => Self::Sunglasses,
            5 => Self::Arrow,
            6 => Self::Door,
            7 => Self::Dot,
            8 => Self::IceCube,
            9 => Self::Infinity,
            _ => Self::Bat,
        }
    }

    /// Size of the native image, allowing wide art without distortion.
    pub fn image_size(self, profile: Profile) -> (f64, f64) {
        if self == Self::Bat {
            let height = match profile {
                Profile::Compact => 18.,
                Profile::Everyday => 22.,
                Profile::Recording => 24.,
            };
            (height * 1.5, height)
        } else {
            let points = profile.icon_points();
            (points, points)
        }
    }

    pub fn status_width(self, profile: Profile, has_graphic: bool) -> f64 {
        let normal = profile.control_width(!has_graphic);
        if self == Self::Bat && has_graphic {
            normal.max(self.image_size(profile).0)
        } else {
            normal
        }
    }

    pub fn resource_stem(self) -> Option<&'static str> {
        match self {
            Self::Nook => Some("nook"),
            Self::Ellipsis => Some("ellipsis"),
            Self::Chevron => Some("chevron"),
            Self::Text => None,
            Self::Sunglasses => Some("sunglasses"),
            Self::Arrow => Some("arrow"),
            Self::Door => Some("door"),
            Self::Dot => Some("dot"),
            Self::IceCube => Some("cube"),
            Self::Infinity => Some("infinity"),
            Self::Bat => Some("bat"),
        }
    }
}

impl Tint {
    pub fn decode(id: isize) -> Self {
        match id {
            1 => Self::Mint,
            2 => Self::Amber,
            _ => Self::Adaptive,
        }
    }

    pub fn resource_stem(self) -> &'static str {
        match self {
            Self::Adaptive => "adaptive",
            Self::Mint => "mint",
            Self::Amber => "amber",
        }
    }
}

impl Profile {
    pub fn decode(id: isize) -> Self {
        match id {
            1 => Self::Compact,
            2 => Self::Recording,
            _ => Self::Everyday,
        }
    }

    pub fn icon_points(self) -> f64 {
        match self {
            Self::Everyday => 16.,
            Self::Compact => 13.,
            Self::Recording => 18.,
        }
    }

    pub fn control_width(self, text: bool) -> f64 {
        match (self, text) {
            (Self::Compact, false) => 24.,
            (Self::Everyday, false) => 29.,
            (Self::Recording, false) => 34.,
            (Self::Compact, true) => 73.,
            (Self::Everyday, true) => 77.,
            (Self::Recording, true) => 81.,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_setting_ids_use_defaults() {
        for n in [-1, 11, isize::MIN, isize::MAX] {
            assert_eq!(Icon::decode(n), Icon::Bat);
            assert_eq!(Tint::decode(n), Tint::Adaptive);
            assert_eq!(Profile::decode(n), Profile::Everyday);
        }
    }

    #[test]
    fn ids_round_trip_for_persistence() {
        for icon in [
            Icon::Nook,
            Icon::Ellipsis,
            Icon::Chevron,
            Icon::Text,
            Icon::Sunglasses,
            Icon::Arrow,
            Icon::Door,
            Icon::Dot,
            Icon::IceCube,
            Icon::Infinity,
            Icon::Bat,
        ] {
            assert_eq!(Icon::decode(icon as isize), icon);
        }
        for tint in [Tint::Adaptive, Tint::Mint, Tint::Amber] {
            assert_eq!(Tint::decode(tint as isize), tint);
        }
        for profile in [Profile::Everyday, Profile::Compact, Profile::Recording] {
            assert_eq!(Profile::decode(profile as isize), profile);
        }
    }

    #[test]
    fn profiles_use_expected_labels_and_sizes() {
        assert_eq!(Icon::Text.resource_stem(), None);
        assert!(Profile::Compact.control_width(false) < Profile::Everyday.control_width(false));
    }

    #[test]
    fn old_dots_choice_migrates_to_ellipsis_without_resetting_preferences() {
        assert_eq!(Icon::decode(1), Icon::Ellipsis);
        assert_eq!(Icon::decode(1).resource_stem(), Some("ellipsis"));
    }

    #[test]
    fn all_seven_reference_choices_have_bundled_resource_names() {
        let choices = [
            Icon::Arrow,
            Icon::Chevron,
            Icon::Door,
            Icon::Dot,
            Icon::Ellipsis,
            Icon::IceCube,
            Icon::Sunglasses,
        ];
        assert_eq!(
            choices.map(Icon::resource_stem),
            [
                Some("arrow"),
                Some("chevron"),
                Some("door"),
                Some("dot"),
                Some("ellipsis"),
                Some("cube"),
                Some("sunglasses")
            ]
        );
    }

    #[test]
    fn infinity_is_append_only_and_does_not_change_saved_sunglasses() {
        assert_eq!(Icon::decode(4), Icon::Sunglasses);
        assert_eq!(Icon::decode(9), Icon::Infinity);
        assert_eq!(Icon::Infinity.resource_stem(), Some("infinity"));
    }

    #[test]
    fn bat_is_wider_without_clipping_or_changing_other_sizes() {
        for profile in [Profile::Compact, Profile::Everyday, Profile::Recording] {
            let (w, h) = Icon::Bat.image_size(profile);
            assert_eq!(w / h, 1.5);
            assert!(w >= 2. * profile.icon_points());
            assert!(Icon::Bat.status_width(profile, true) >= w);
            assert_eq!(
                Icon::Bat.status_width(profile, false),
                profile.control_width(true)
            );
            assert_eq!(
                Icon::Infinity.status_width(profile, true),
                profile.control_width(false)
            );
        }
    }

    #[test]
    fn bat_preserves_existing_icon_ids() {
        assert_eq!(Icon::decode(9), Icon::Infinity);
        assert_eq!(Icon::decode(10), Icon::Bat);
        assert_eq!(Icon::Bat.resource_stem(), Some("bat"));
    }
}
