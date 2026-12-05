/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use fonts_traits::{FontIdentifier, FontTemplate, LowercaseFontFamilyName, zenith_fonts};
use style::values::computed::font::GenericFontFamily;

use crate::FallbackFontSelectionOptions;

pub(crate) fn for_each_available_family(mut callback: impl FnMut(&str)) {
    for family in fallback_font_names() { callback(family); }
}

pub(crate) fn for_each_variation(family: &str, mut callback: impl FnMut(FontTemplate)) {
    let requested = LowercaseFontFamilyName::from(family);
    for (id, face) in zenith_fonts::faces() {
        if LowercaseFontFamilyName::from(&face.family) == requested {
            callback(FontTemplate::new(FontIdentifier::Local(id), face.descriptor.clone(), None));
        }
    }
}

fn fallback_font_names() -> Vec<&'static str> {
    let mut families = Vec::new();
    for (_, face) in zenith_fonts::faces() {
        let name = face.family.as_str();
        if !families.contains(&name) { families.push(name); }
    }
    families
}

pub fn fallback_font_families(_: FallbackFontSelectionOptions) -> Vec<&'static str> {
    fallback_font_names()
}

pub(crate) fn default_system_generic_font_family(_: GenericFontFamily) -> LowercaseFontFamilyName {
    zenith_fonts::faces().next().map_or("", |(_, font)| font.family.as_str()).into()
}
