//! What the drawing prompt says about a project's brand, and what the request names that the brand does not have.

use std::fs;

use takeworks_library::{Brand, BrandFile, Library};
use takeworks_video::Video;

use crate::Studio;

/// The largest logo that is written out in the prompt itself.
const MOST_INLINE: u64 = 12 * 1024;

/// The brand of the video's project. Empty for a video without a project.
fn brand(studio: &Studio, video: &Video) -> Brand {
    let Some(project) = video.project.as_deref().filter(|project| !project.is_empty()) else {
        return Brand::default();
    };
    studio.library.brand(project).unwrap_or_default()
}

fn file_line(library: &Library, project: &str, file: &BrandFile) -> Option<String> {
    if file.name.to_lowercase().ends_with(".svg") && file.size <= MOST_INLINE {
        let text = fs::read_to_string(library.brand_file(project, &file.file)).ok()?;
        return Some(text.trim().to_owned());
    }
    None
}

/// The brand section of the drawing prompt. Empty when the project has no brand.
pub fn note(studio: &Studio, video: &Video) -> String {
    let brand = brand(studio, video);
    if brand.is_empty() {
        return String::new();
    }
    let missing = missing(studio, video);
    let project = video.project.as_deref().unwrap_or_default();
    let mut text = String::from(
        "\n\nBrand — this project's brand. Follow it in every scene; where it differs from the rules above, it wins.\n- The real files are in brand/. Use them as they are. Never redraw, trace, recolour, stretch or mirror a logo or a mascot.",
    );
    for (label, file) in
        [("logo on a light background", &brand.logo_light), ("logo on a dark background", &brand.logo_dark)]
    {
        let Some(file) = file else { continue };
        text += &format!("\n- The {label}: brand/{}", file.name);
        if let Some(svg) = file_line(studio.library, project, file) {
            text += &format!(" — inline this exact SVG markup, with its paths unchanged:\n{svg}");
        } else {
            text += " — copy its markup or place it as an image, unchanged";
        }
    }
    if !brand.fonts.is_empty() {
        text += "\n- Fonts: copy these @font-face rules into index.html and use only these families for the roles they have:";
        for font in &brand.fonts {
            text += &format!(
                "\n  @font-face {{ font-family: \"{}\"; src: url(\"brand/{}\"); }} — {}",
                font.family, font.file.name, font.role
            );
        }
    }
    if !brand.colors.is_empty() {
        text += "\n- Colours:";
        for color in &brand.colors {
            let role = if color.role.is_empty() { String::new() } else { format!(" ({})", color.role) };
            text += &format!("\n  {} {}{role}", color.name, color.value);
        }
    }
    if !brand.rules.is_empty() {
        text += "\n- Rules, always obeyed:";
        for rule in &brand.rules {
            text += &format!("\n  · {rule}");
        }
    }
    if !brand.references.is_empty() {
        text += "\n- Reference pictures, for how the brand looks (never copy them whole into a scene):";
        for picture in &brand.references {
            let about = if picture.about.is_empty() { String::new() } else { format!(" — {}", picture.about) };
            text += &format!("\n  brand/{}{about}", picture.file.name);
        }
    }
    if !missing.is_empty() {
        text += &format!(
            "\n- The request mentions {}, which this brand does not have: never invent, trace or redraw it. Use a clear substitute and tell the person at the end what stood in for it.",
            missing.join(", ")
        );
    }
    text
}

/// What the request names that the project's brand does not have yet: "a logo", "the font X", "the mascot artwork".
/// Empty when the request asks for nothing the brand is missing, or when the project has no brand at all.
pub fn missing(studio: &Studio, video: &Video) -> Vec<String> {
    let Some(project) = video.project.as_deref().filter(|project| !project.is_empty()) else {
        return Vec::new();
    };
    let brand = studio.library.brand(project).unwrap_or_default();
    let request = studio.full_request(video).to_lowercase();
    let has_word = |words: &[&str]| words.iter().any(|word| contains_word(&request, word));
    let mut missing = Vec::new();
    if has_word(&["logo", "biểu trưng"]) && brand.logo_light.is_none() && brand.logo_dark.is_none() {
        missing.push("a logo".to_owned());
    }
    if has_word(&["mascot", "linh vật"]) && brand.references.is_empty() {
        missing.push("the mascot artwork".to_owned());
    }
    if has_word(&["font", "fonts", "typeface", "phông chữ", "font chữ"]) {
        let named = font_name(&request).filter(|name| {
            !brand
                .fonts
                .iter()
                .any(|font| font.family.to_lowercase().contains(name) || font.file.name.to_lowercase().contains(name))
        });
        match named {
            Some(name) => missing.push(format!("the font {name}")),
            None if brand.fonts.is_empty() => missing.push("the font".to_owned()),
            None => {}
        }
    }
    missing
}

/// A font named after the word "font": `font Be Vietnam Pro`, `typeface "Acme Sans"`. A common word is not a name.
fn font_name(request: &str) -> Option<String> {
    for marker in ["typeface ", "font chữ ", "phông chữ ", "font "] {
        let Some(at) = request.find(marker) else { continue };
        let rest = request[at + marker.len()..].trim_start();
        let (quoted, rest) = match rest.strip_prefix('"').or_else(|| rest.strip_prefix('“')) {
            Some(rest) => {
                let end = rest.find(['"', '”']).unwrap_or(rest.len());
                (Some(&rest[..end]), &rest[end..])
            }
            None => (None, rest),
        };
        let name = match quoted {
            Some(name) => name.trim().to_owned(),
            None => rest
                .split(|c: char| !(c.is_alphanumeric() || c == ' ' || c == '-' || c == '_'))
                .next()
                .unwrap_or_default()
                .split_whitespace()
                .take(3)
                .collect::<Vec<_>>()
                .join(" "),
        };
        let name = name.trim_matches([' ', '-', '_']).to_lowercase();
        if name.is_empty() || STOP_WORDS.contains(&name.as_str()) {
            continue;
        }
        return Some(name);
    }
    None
}

/// Words that follow "font" in an ordinary sentence, not the name of a font.
const STOP_WORDS: &[&str] = &[
    "in", "on", "of", "to", "for", "that", "this", "the", "a", "an", "and", "or", "is", "are", "with", "from", "at",
    "as", "it", "its", "used", "size", "family", "style", "bold", "italic", "weight", "name", "named", "called", "cho",
    "của", "và", "là", "mà", "với", "này", "đó", "có", "dùng", "để",
];

fn contains_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        let is_edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        is_edge(before) && is_edge(after)
    })
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use takeworks_library::{Brand, BrandColor, BrandFile, BrandFont, Library};
    use takeworks_video::{Language, Video, Videos};

    use super::*;

    fn write_json(path: &Path, brand: &Brand) {
        fs::write(path, serde_json::to_string(brand).unwrap()).unwrap();
    }

    fn home(name: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("takeworks-prompts-brand-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(&home).unwrap();
        home
    }

    fn studio_of<'a>(library: &'a Library, videos: &'a Videos) -> Studio<'a> {
        Studio {
            library,
            templates: Vec::new(),
            videos,
            language: Language::English,
            photo_program: Path::new("./tw").to_owned(),
        }
    }

    #[test]
    fn a_brand_is_described_with_its_fonts_colours_rules_and_inline_logo() {
        let home = home("described");
        let (library, videos) =
            (Library::new(home.join("skills"), home.join("user")), Videos::new(home.join("videos")));
        let folder = home.join("user/brand/p1");
        fs::create_dir_all(folder.join("files")).unwrap();
        let svg = "<svg viewBox=\"0 0 10 10\"><path d=\"M0 0h10v10H0z\"/></svg>";
        fs::write(folder.join("files/abc.svg"), svg).unwrap();
        let brand = Brand {
            logo_light: Some(BrandFile {
                name: "logo-light.svg".into(),
                file: "abc.svg".into(),
                size: svg.len() as u64,
            }),
            fonts: vec![BrandFont {
                file: BrandFile { name: "Acme Sans.ttf".into(), file: "def.ttf".into(), size: 100 },
                role: "headline".into(),
                family: "Acme Sans".into(),
            }],
            colors: vec![BrandColor { name: "Navy".into(), value: "#0B1F3A".into(), role: "background".into() }],
            rules: vec!["never mirror the logo".into()],
            ..Brand::default()
        };
        write_json(&folder.join("brand.json"), &brand);
        let studio = studio_of(&library, &videos);
        let video = Video { project: Some("p1".into()), ..Video::default() };
        let text = note(&studio, &video);
        assert!(text.contains("brand/logo-light.svg") && text.contains(svg), "{text}");
        assert!(
            text.contains("@font-face { font-family: \"Acme Sans\"; src: url(\"brand/Acme Sans.ttf\"); } — headline"),
            "{text}"
        );
        assert!(text.contains("Navy #0B1F3A (background)") && text.contains("never mirror the logo"), "{text}");
        // a video in another project has no brand
        assert!(note(&studio, &Video { project: Some("p2".into()), ..Video::default() }).is_empty());
    }

    #[test]
    fn a_request_that_names_a_missing_font_or_logo_is_noticed() {
        let dir = home("missing");
        let (library, videos) = (Library::new(dir.join("skills"), dir.join("user")), Videos::new(dir.join("videos")));
        let studio = studio_of(&library, &videos);
        let video = |idea: &str| Video { project: Some("p1".into()), idea: idea.into(), ..Video::default() };
        let missing = |idea: &str| super::missing(&studio, &video(idea));
        assert_eq!(missing("A promo with our logo in the corner"), ["a logo"]);
        assert_eq!(missing("Use the font Be Vietnam Pro for the headline"), ["the font be vietnam pro"]);
        assert!(missing("A promo about coffee").is_empty());
        // a request without a brand to follow is not judged
        let no_project = Video { idea: "A promo with our logo".into(), ..Video::default() };
        assert!(super::missing(&studio, &no_project).is_empty());
        // once the brand has them, nothing is missing
        let brand = Brand {
            logo_dark: Some(BrandFile { name: "logo-dark.png".into(), file: "a.png".into(), size: 10 }),
            fonts: vec![BrandFont {
                file: BrandFile { name: "Be Vietnam Pro.ttf".into(), file: "b.ttf".into(), size: 10 },
                role: "headline".into(),
                family: "Be Vietnam Pro".into(),
            }],
            ..Brand::default()
        };
        let home2 = home("with-brand");
        let library = Library::new(home2.join("skills"), home2.join("user"));
        fs::create_dir_all(home2.join("user/brand/p1")).unwrap();
        write_json(&home2.join("user/brand/p1/brand.json"), &brand);
        let studio = studio_of(&library, &videos);
        assert!(super::missing(&studio, &video("A promo with our logo in the font Be Vietnam Pro")).is_empty());
    }
}
