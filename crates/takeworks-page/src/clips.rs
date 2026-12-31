//! Which of the user's files a page shows, and when.

use scraper::{ElementRef, Html, Node};

/// Seconds at which a clip appears. `None`: the page does not show it. Empty: it does, but the page does not say when.
///
/// `clip` is the name of the copy, without its extension.
pub fn moments_of_clip(page: &Html, clip: &str) -> Option<Vec<f64>> {
    let file = format!("clips/{clip}.");
    let mut moments = Vec::new();
    let mut is_shown = false;
    for node in page.root_element().descendants() {
        if let Node::Text(text) = node.value() {
            // a style sheet or a script can use it too
            is_shown |= text.contains(&file);
            continue;
        }
        let Some(element) = ElementRef::wrap(node) else { continue };
        let number = |name: &str| element.attr(name).and_then(|value| value.trim().parse::<f64>().ok());
        if element.attr("data-clip") == Some(clip) {
            is_shown = true;
            moments.extend(number("data-at"));
        } else if element.value().attrs().any(|(_, value)| value.contains(&file)) {
            is_shown = true;
            let around = std::iter::once(element).chain(element.ancestors().filter_map(ElementRef::wrap));
            let start = around.filter_map(|e| e.attr("data-start")).find_map(|start| start.trim().parse::<f64>().ok());
            moments.extend(start);
        }
    }
    moments.retain(|moment| moment.is_finite() && *moment >= 0.0);
    moments.sort_by(f64::total_cmp);
    moments.dedup();
    is_shown.then_some(moments)
}

/// Reads a page for [`moments_of_clip`].
pub fn parse_page(page: &str) -> Html {
    Html::parse_document(page)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_are_found_with_their_time() {
        let page = parse_page(
            r#"<style>.sky{background:url("clips/sky.jpg")}</style>
            <div class="clip" data-start="4.5"><p><img src="clips/hill.jpg"></p></div>
            <div class="clip" data-start="9"><img src="clips/hill.jpg"><div style="background:url(clips/hill-2.jpg)"></div></div>
            <canvas class="footage" data-clip="walk-1" data-at="2.25" data-for="3"></canvas>"#,
        );
        assert_eq!(moments_of_clip(&page, "hill"), Some(vec![4.5, 9.0]));
        assert_eq!(moments_of_clip(&page, "hill-2"), Some(vec![9.0]));
        assert_eq!(moments_of_clip(&page, "walk-1"), Some(vec![2.25]));
        assert_eq!(moments_of_clip(&page, "sky"), Some(vec![]));
        assert_eq!(moments_of_clip(&page, "walk"), None);
    }
}
