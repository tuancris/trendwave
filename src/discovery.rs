use crate::language::tr;

use scraper::{Html, Selector};

use crate::catalog::{Chart, Entry, Result};

const CHART: &str = "https://tokconnect.com/trends/songs/";

pub fn fetch() -> Result<Chart> {
    let response = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .and_then(|client| client.get(CHART).send())
        .map_err(|_| {
            tr!(
                "Could not load trending sounds.",
                "Không tải được danh sách Trending."
            )
        })?;
    let html =
        String::from_utf8(crate::catalog::read(response, 2 * 1024 * 1024)?).map_err(|_| {
            tr!(
                "The chart has an invalid text encoding.",
                "Mã hóa danh sách không hợp lệ."
            )
        })?;
    parse(&html)
}

fn parse(html: &str) -> Result<Chart> {
    let document = Html::parse_document(html);
    let rows = Selector::parse("table.songs tbody tr").unwrap();
    let link = Selector::parse("a.tt-link").unwrap();
    let artist = Selector::parse(".bs-meta").unwrap();
    let cells = Selector::parse("td").unwrap();
    let timestamp = Selector::parse("meta[property='article:modified_time']").unwrap();
    let article_json = Selector::parse("script[type='application/ld+json']").unwrap();
    let date = document
        .select(&timestamp)
        .find_map(|node| {
            node.value()
                .attr("content")
                .and_then(|value| value.get(..10))
                .map(str::to_owned)
        })
        .or_else(|| {
            document.select(&article_json).find_map(|node| {
                let data: serde_json::Value = serde_json::from_str(&node.inner_html()).ok()?;
                data.get("dateModified")
                    .or_else(|| data.get("datePublished"))?
                    .as_str()?
                    .get(..10)
                    .map(str::to_owned)
            })
        })
        .unwrap_or_else(|| tr!("date unavailable", "không rõ ngày").into());
    let mut entries = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for row in document.select(&rows).take(100) {
        let Some(anchor) = row.select(&link).next() else {
            continue;
        };
        let Some(url) = anchor.value().attr("href") else {
            continue;
        };
        let Some(id) = crate::catalog::sound_id(url) else {
            continue;
        };
        let Some(rank) = row
            .select(&cells)
            .next()
            .and_then(|cell| cell.text().collect::<String>().trim().parse::<u8>().ok())
        else {
            continue;
        };
        if !(1..=100).contains(&rank) || !seen.insert(id) {
            continue;
        }
        let title = anchor.text().collect::<String>();
        let title = title.trim();
        if title.is_empty() {
            continue;
        }
        let artist = row
            .select(&artist)
            .next()
            .map(|node| node.text().collect::<String>());
        let title = match artist
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            Some(artist) => format!("{title}  ·  {artist}"),
            None => title.to_owned(),
        };
        entries.push(Entry {
            rank,
            title,
            url: url.to_owned(),
        });
    }
    if entries.is_empty() {
        return Err(tr!(
            "No tracks were found in the chart.",
            "Nguồn Trending không trả danh sách bài."
        )
        .into());
    }
    entries.sort_by_key(|entry| entry.rank);
    Ok(Chart {
        source: "TokConnect Hot Sounds".into(),
        region: "Global".into(),
        date,
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ranked_sounds_and_ignores_non_tiktok_links() {
        let data = r#"<script type="application/ld+json">{"datePublished":"2026-12-02"}</script>
            <table class="songs"><tbody>
            <tr><td>1</td><td><a class="tt-link" href="https://www.tiktok.com/music/sample-7462757141536884753">Example &amp; Test</a><span class="bs-meta">Artist</span></td></tr>
            <tr><td>2</td><td><a class="tt-link" href="https://example.org/music/sample-7462757141536884753">Invalid</a></td></tr>
            </tbody></table>"#;
        let chart = parse(data).unwrap();
        assert_eq!(chart.date, "2026-12-02");
        assert_eq!(chart.entries.len(), 1);
        assert_eq!(chart.entries[0].title, "Example & Test  ·  Artist");
    }

    #[test]
    #[ignore = "requires internet access"]
    fn fetches_the_public_chart() {
        let chart = fetch().unwrap();
        assert!(!chart.entries.is_empty());
        eprintln!("{} sounds · {}", chart.entries.len(), chart.date);
    }
}
