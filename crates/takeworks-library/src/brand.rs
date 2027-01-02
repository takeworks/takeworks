//! A project's brand: its logos, fonts, colours, reference pictures and rules.
//!
//! The files are kept in the user's own library folder, next to their projects, and are never part of a template or
//! shared with one. A font the user added keeps its own licence, which is theirs.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{Error, Library, Result, store, text::limit};

/// The largest logo accepted: 5 MB.
const MAX_LOGO_BYTES: u64 = 5 << 20;
/// The largest font accepted: 20 MB.
const MAX_FONT_BYTES: u64 = 20 << 20;
/// The largest reference picture accepted: 30 MB.
const MAX_PICTURE_BYTES: u64 = 30 << 20;
/// The folder inside the user's library.
const BRAND: &str = "brand";
/// What the brand is stored in.
const FILE: &str = "brand.json";

/// One file of the brand, as it is named next to a page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrandFile {
    /// Shown to the user and the name of the file next to the page, such as `logo-light.svg`.
    pub name: String,
    /// Name of the stored file in the brand's folder.
    pub file: String,
    /// Size in bytes.
    #[serde(default)]
    pub size: u64,
}

/// A font of the brand.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrandFont {
    /// The file itself, named `Headline.ttf` next to the page.
    #[serde(flatten)]
    pub file: BrandFile,
    /// `headline`, `text` or `code`.
    pub role: String,
    /// The family name to use in CSS, made from the file name.
    #[serde(default)]
    pub family: String,
}

/// A colour of the brand.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrandColor {
    /// Shown to the user, such as "Deep navy".
    pub name: String,
    /// `#RRGGBB`.
    pub value: String,
    /// Where it is used, such as "background".
    #[serde(default)]
    pub role: String,
}

/// A picture that shows the brand: a poster, a mascot sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrandPicture {
    /// The picture itself.
    #[serde(flatten)]
    pub file: BrandFile,
    /// What it shows, such as "the mascot".
    #[serde(default)]
    pub about: String,
}

/// The brand of a project. Every video in the project uses it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Brand {
    /// The logo on a light background: SVG or PNG.
    pub logo_light: Option<BrandFile>,
    /// The logo on a dark background: SVG or PNG.
    pub logo_dark: Option<BrandFile>,
    /// Fonts the videos must use, with the role each has.
    pub fonts: Vec<BrandFont>,
    /// Colours with names and roles.
    pub colors: Vec<BrandColor>,
    /// Reference pictures, such as posters or a mascot sheet.
    pub references: Vec<BrandPicture>,
    /// Short rules in plain words, such as "never mirror the logo".
    pub rules: Vec<String>,
}

impl Brand {
    /// Whether there is nothing in the brand yet.
    pub fn is_empty(&self) -> bool {
        self.logo_light.is_none()
            && self.logo_dark.is_none()
            && self.fonts.is_empty()
            && self.colors.is_empty()
            && self.references.is_empty()
            && self.rules.is_empty()
    }

    /// Every file the brand has, with the name it gets next to the page.
    pub fn files(&self) -> Vec<&BrandFile> {
        let logos = [self.logo_light.as_ref(), self.logo_dark.as_ref()].into_iter().flatten();
        let fonts = self.fonts.iter().map(|font| &font.file);
        let references = self.references.iter().map(|picture| &picture.file);
        logos.chain(fonts).chain(references).collect()
    }
}

/// What a brand file is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrandRole {
    /// The logo on a light background.
    LogoLight,
    /// The logo on a dark background.
    LogoDark,
    /// A font for headlines.
    Headline,
    /// A font for running text.
    Text,
    /// A font for code and numbers.
    Code,
    /// A reference picture.
    Reference,
}

impl BrandRole {
    /// Reads a role as it is given: `logo-light`, `logo-dark`, `font-headline`, `font-text`, `font-code`,
    /// `reference`, or the short `headline`, `text`, `code`.
    pub fn parse(role: &str) -> Option<Self> {
        match role.trim().to_lowercase().as_str() {
            "logo-light" | "logo_light" | "logo" => Some(Self::LogoLight),
            "logo-dark" | "logo_dark" => Some(Self::LogoDark),
            "font-headline" | "headline" | "font" => Some(Self::Headline),
            "font-text" | "text" => Some(Self::Text),
            "font-code" | "code" => Some(Self::Code),
            "reference" | "picture" => Some(Self::Reference),
            _ => None,
        }
    }

    /// The role a font has.
    pub fn font(self) -> &'static str {
        match self {
            Self::Headline | Self::LogoLight => "headline",
            Self::Text | Self::LogoDark => "text",
            Self::Code => "code",
            Self::Reference => "reference",
        }
    }

    /// Whether a file with this extension can be used for this role.
    pub fn accepts(self, ext: &str) -> bool {
        self.extensions().contains(&ext.to_lowercase().as_str())
    }

    fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::LogoLight | Self::LogoDark => &["svg", "png"],
            Self::Headline | Self::Text | Self::Code => &["ttf", "otf", "woff2"],
            Self::Reference => &["png", "jpg", "jpeg", "webp", "svg", "gif"],
        }
    }

    /// The largest file that is accepted for this role.
    pub fn most_bytes(self) -> u64 {
        match self {
            Self::LogoLight | Self::LogoDark => MAX_LOGO_BYTES,
            Self::Headline | Self::Text | Self::Code => MAX_FONT_BYTES,
            Self::Reference => MAX_PICTURE_BYTES,
        }
    }

    /// What to tell the user when the file is of the wrong kind.
    pub fn unsupported(self) -> &'static str {
        match self {
            Self::LogoLight | Self::LogoDark => "A logo must be an SVG or PNG file",
            Self::Headline | Self::Text | Self::Code => "A font must be a .ttf, .otf or .woff2 file",
            Self::Reference => "A reference picture must be a PNG, JPG, WebP, GIF or SVG file",
        }
    }
}

/// A family name made from a file name: `Be Vietnam Pro-Bold.ttf` becomes `Be Vietnam Pro Bold`.
pub fn family_name(file: &str) -> String {
    let stem = Path::new(file).file_stem().and_then(|stem| stem.to_str()).unwrap_or("Brand font");
    let cleaned: String = stem
        .chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { ' ' })
        .map(|c| if c == '-' || c == '_' { ' ' } else { c })
        .collect();
    let name = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() { "Brand font".to_owned() } else { name }
}

/// A file name that is safe on every computer and keeps the words a person can read.
fn safe_name(name: &str) -> String {
    let stem = Path::new(name).file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
    let extension = Path::new(name).extension().and_then(|ext| ext.to_str()).unwrap_or_default().to_lowercase();
    let cleaned: String =
        stem.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '-' }).collect();
    let cleaned = cleaned.trim_matches([' ', '-', '_']).chars().take(60).collect::<String>();
    let cleaned = if cleaned.is_empty() { "brand".to_owned() } else { cleaned };
    if extension.is_empty() { cleaned } else { format!("{cleaned}.{extension}") }
}

fn extension(name: &str) -> String {
    Path::new(name).extension().and_then(|ext| ext.to_str()).unwrap_or_default().to_lowercase()
}

fn fingerprint(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))[..24].to_owned()
}

impl Library {
    /// The folder of a project's brand.
    fn brand_folder(&self, project: &str) -> PathBuf {
        self.user.join(BRAND).join(project)
    }

    /// The brand of a project. Empty when it has none yet.
    pub fn brand(&self, project: &str) -> Result<Brand> {
        store::read_or_default(&self.brand_folder(project).join(FILE))
    }

    /// Where a stored file of the brand is.
    pub fn brand_file(&self, project: &str, file: &str) -> PathBuf {
        self.brand_folder(project).join("files").join(file)
    }

    /// Saves the brand of a project as it is given. Files that are not there any more are left out.
    pub fn save_brand(&self, project: &str, brand: &Brand) -> Result<()> {
        let _turn = self.write_turn();
        store::write_json(&self.brand_folder(project).join(FILE), brand)
    }

    /// Sets the colours and rules of a project's brand, keeping its files.
    pub fn set_brand_style(
        &self,
        project: &str,
        colors: Option<Vec<BrandColor>>,
        rules: Option<Vec<String>>,
    ) -> Result<Brand> {
        let _turn = self.write_turn();
        let mut brand = self.brand(project)?;
        if let Some(colors) = colors {
            brand.colors = colors
                .into_iter()
                .filter(|color| is_color(&color.value))
                .map(|color| BrandColor {
                    name: limit(color.name.trim(), 40),
                    value: color.value.trim().to_uppercase(),
                    role: limit(color.role.trim(), 40),
                })
                .filter(|color| !color.name.is_empty())
                .take(24)
                .collect();
        }
        if let Some(rules) = rules {
            brand.rules =
                rules.iter().map(|rule| limit(rule.trim(), 200)).filter(|rule| !rule.is_empty()).take(24).collect();
        }
        store::write_json(&self.brand_folder(project).join(FILE), &brand)?;
        Ok(brand)
    }

    /// Adds a logo, font or reference picture to a project's brand. The file is copied into the user's library and
    /// its name next to the page is chosen for what it is (`logo-light.svg`, `Headline.ttf`, ...).
    pub fn add_brand_file(&self, project: &str, source: &Path, role: BrandRole) -> Result<Brand> {
        let _turn = self.write_turn();
        let original = source.file_name().and_then(|name| name.to_str()).unwrap_or("brand").to_owned();
        let ext = extension(&original);
        if !role.extensions().contains(&ext.as_str()) {
            return Err(Error::UnsupportedFile);
        }
        let meta = fs::metadata(source)?;
        if !(1..=role.most_bytes()).contains(&meta.len()) {
            return Err(Error::BadFileSize);
        }
        let bytes = fs::read(source)?;
        if bytes.is_empty() || bytes.len() as u64 > role.most_bytes() {
            return Err(Error::BadFileSize);
        }
        let file = format!("{}.{ext}", fingerprint(&bytes));
        let folder = self.brand_folder(project);
        fs::create_dir_all(folder.join("files"))?;
        let stored = folder.join("files").join(&file);
        if !stored.is_file() {
            fs::write(&stored, &bytes)?;
        }
        let mut brand = self.brand(project)?;
        let shown = match role {
            BrandRole::LogoLight => format!("logo-light.{ext}"),
            BrandRole::LogoDark => format!("logo-dark.{ext}"),
            _ => {
                let wanted = safe_name(&original);
                let mut shown = wanted.clone();
                let mut n = 2;
                while brand.files().iter().any(|existing| existing.name == shown && existing.file != file) {
                    let stem = Path::new(&wanted).file_stem().and_then(|stem| stem.to_str()).unwrap_or("brand");
                    shown = format!("{stem}-{n}.{ext}");
                    n += 1;
                }
                shown
            }
        };
        let entry = BrandFile { name: shown.clone(), file, size: bytes.len() as u64 };
        match role {
            BrandRole::LogoLight => brand.logo_light = Some(entry),
            BrandRole::LogoDark => brand.logo_dark = Some(entry),
            BrandRole::Headline | BrandRole::Text | BrandRole::Code => {
                let family = family_name(&shown);
                let font = BrandFont { file: entry, role: role.font().to_owned(), family };
                match brand.fonts.iter_mut().find(|existing| existing.role == font.role) {
                    Some(existing) => *existing = font,
                    None => brand.fonts.push(font),
                }
            }
            BrandRole::Reference => {
                brand.references.push(BrandPicture { file: entry, about: String::new() });
            }
        }
        store::write_json(&folder.join(FILE), &brand)?;
        Ok(brand)
    }
}

/// Whether a string is a colour of the form `#RRGGBB` (or `#RGB`).
fn is_color(value: &str) -> bool {
    let value = value.trim().trim_start_matches('#');
    matches!(value.len(), 3 | 6) && value.chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> (tempfile::TempDir, Library) {
        let home = tempfile::tempdir().unwrap();
        let library = Library::new(home.path().join("skills"), home.path().join("user"));
        (home, library)
    }

    #[test]
    fn a_project_keeps_its_logo_fonts_colours_references_and_rules() {
        let (home, library) = library();
        let logo = home.path().join("Acme Logo.svg");
        fs::write(
            &logo,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"><path d=\"M0 0h10v10H0z\"/></svg>",
        )
        .unwrap();
        let font = home.path().join("Acme Sans-Bold.ttf");
        fs::write(&font, b"not a real font but a file of its own").unwrap();
        let brand = library.add_brand_file("p1", &logo, BrandRole::LogoLight).unwrap();
        assert_eq!(brand.logo_light.as_ref().unwrap().name, "logo-light.svg");
        assert!(library.brand_file("p1", &brand.logo_light.as_ref().unwrap().file).is_file());
        let brand = library.add_brand_file("p1", &font, BrandRole::Headline).unwrap();
        assert_eq!(brand.fonts.len(), 1);
        assert_eq!(
            (brand.fonts[0].file.name.as_str(), brand.fonts[0].family.as_str()),
            ("Acme Sans-Bold.ttf", "Acme Sans Bold")
        );
        assert_eq!(brand.fonts[0].role, "headline");
        let brand = library
            .set_brand_style(
                "p1",
                Some(vec![BrandColor { name: "Navy".into(), value: "#0b1f3a".into(), role: "background".into() }]),
                Some(vec!["never mirror the logo".into()]),
            )
            .unwrap();
        assert_eq!(brand.colors[0].value, "#0B1F3A");
        assert_eq!(brand.rules, ["never mirror the logo"]);
        // the brand is kept in the user's own library, and another project has none of it
        assert!(home.path().join("user/brand/p1/brand.json").is_file());
        assert!(library.brand("p2").unwrap().is_empty());
        assert!(!library.brand("p1").unwrap().is_empty());
    }

    #[test]
    fn a_wrong_file_or_one_too_large_is_refused() {
        let (home, library) = library();
        let script = home.path().join("run.sh");
        fs::write(&script, "#!/bin/sh").unwrap();
        assert!(matches!(library.add_brand_file("p1", &script, BrandRole::LogoLight), Err(Error::UnsupportedFile)));
        assert!(matches!(library.add_brand_file("p1", &script, BrandRole::Headline), Err(Error::UnsupportedFile)));
        let big = home.path().join("huge.png");
        fs::write(&big, vec![0u8; (MAX_LOGO_BYTES + 1) as usize]).unwrap();
        assert!(matches!(library.add_brand_file("p1", &big, BrandRole::LogoLight), Err(Error::BadFileSize)));
    }

    #[test]
    fn roles_read_the_way_a_person_writes_them() {
        assert_eq!(BrandRole::parse("logo-light"), Some(BrandRole::LogoLight));
        assert_eq!(BrandRole::parse("font-headline"), Some(BrandRole::Headline));
        assert_eq!(BrandRole::parse("font-text"), Some(BrandRole::Text));
        assert_eq!(BrandRole::parse("font-code"), Some(BrandRole::Code));
        assert_eq!(BrandRole::parse("reference"), Some(BrandRole::Reference));
        assert_eq!(BrandRole::parse("clip"), None);
        assert_eq!(family_name("Be_Vietnam_Pro-ExtraBold.woff2"), "Be Vietnam Pro ExtraBold");
    }
}
