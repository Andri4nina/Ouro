//! Playing something on YouTube directly: the first video of a search,
//! found from YouTube's own results page (no key needed).

use anyhow::{anyhow, Result};
use std::time::Duration;

/// The address of the first video for a search, or None if none was found.
pub fn first_video(query: &str) -> Result<String> {
    let url = format!(
        "https://www.youtube.com/results?search_query={}",
        crate::url_encode(query)
    );
    let page = ureq::get(&url)
        .timeout(Duration::from_secs(8))
        .set("Accept-Language", "fr-FR,fr;q=0.9")
        .set(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130 Safari/537.36",
        )
        .call()?
        .into_string()?;
    video_id(&page)
        .map(|id| format!("https://www.youtube.com/watch?v={id}"))
        .ok_or_else(|| anyhow!("aucune vidéo trouvée"))
}

/// The first `"videoId":"…"` of a results page.
fn video_id(page: &str) -> Option<String> {
    let key = "\"videoId\":\"";
    let start = page.find(key)? + key.len();
    let id: String = page[start..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    (id.len() == 11).then_some(id)
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_the_first_video() {
        let page = r#"..."videoId":"dQw4w9WgXcQ","thumbnail"..."videoId":"aaaaaaaaaaa""#;
        assert_eq!(super::video_id(page).as_deref(), Some("dQw4w9WgXcQ"));
        assert_eq!(super::video_id("rien"), None);
    }
}
