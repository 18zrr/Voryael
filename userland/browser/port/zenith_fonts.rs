/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! The system font set of a single Zenith painter process. The embedder
//! supplies the faces in fallback order before starting the system font service.
use std::sync::{Arc, OnceLock};

use malloc_size_of_derive::MallocSizeOf;
use serde::{Deserialize, Serialize};
use skrifa::{MetadataProvider, font::Blob, string::StringId};

use crate::{FontData, FontDataAndIndex, FontTemplateDescriptor, SkrifaFont};

static FONTS: OnceLock<Vec<GrantedFont>> = OnceLock::new();

/// A face in the immutable launch font set. Only sanitized bytes are retained.
pub struct GrantedFont {
    pub family: String,
    pub descriptor: FontTemplateDescriptor,
    data: FontData,
}

/// Register single-face fonts atomically. Reject the entire set if any face
/// cannot be sanitized, named and shaped; a failed registration can be retried.
pub fn register_fonts(faces: &[&[u8]]) -> Result<(), &'static str> {
    if faces.is_empty() || faces.len() > 32 { return Err("expected 1 to 32 system font faces"); }
    let mut fonts = Vec::with_capacity(faces.len());
    for bytes in faces {
        let clean = fontsan::process(bytes).map_err(|_| "invalid system font")?;
        let face = skrifa::FontRef::new(&clean).map_err(|_| "expected a single font face")?;
        let family = [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME].into_iter()
            .find_map(|id| face.localized_strings(id).english_or_first())
            .map(|name| name.to_string()).filter(|name| !name.trim().is_empty())
            .ok_or("font has no family name")?;
        let data = FontData::from_vec(clean);
        let font = SkrifaFont::new(Blob::Shared(Arc::new(data.clone())), 0).ok_or("invalid face")?;
        fonts.push(GrantedFont { family, descriptor: FontTemplateDescriptor::from_skrifa_font(&font), data });
    }
    FONTS.set(fonts).map_err(|_| "system fonts already registered")
}

/// Enumerate faces in the same order used for font fallback.
pub fn faces() -> impl Iterator<Item = (LocalFontIdentifier, &'static GrantedFont)> {
    FONTS.get().into_iter().flatten().enumerate()
        .map(|(slot, font)| (LocalFontIdentifier(slot as u8), font))
}

/// Identifies a face within this process's launch grant; never a filesystem path.
#[derive(Clone, Debug, Deserialize, Eq, Hash, MallocSizeOf, PartialEq, Serialize)]
pub struct LocalFontIdentifier(u8);

impl LocalFontIdentifier {
    pub fn index(&self) -> u32 { 0 }

    pub fn font_data_and_index(&self) -> Option<FontDataAndIndex> {
        let font = FONTS.get()?.get(usize::from(self.0))?;
        Some(FontDataAndIndex { data: font.data.clone(), index: 0 })
    }
}
