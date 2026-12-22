use super::{client, download, filename, unpack, Build, Page, MAX_FILE};
use crate::game::mods::api_url;
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{Client, Url};
use serde_json::Value;
use std::{collections::HashSet, time::Duration};
use tokio::task::JoinSet;

const LIMIT: u32 = 12;
const INDEX: &str = "https://api.schematicindex.com/index";

fn search_term(input: &str) -> String {
    let lower = input.trim().to_lowercase();
    match lower.as_str() {
        "ферма железа" | "железная ферма" | "железная ферма големов" => {
            "iron farm"
        }
        "ферма опыта" => "xp farm",
        "ферма мобов" => "mob farm",
        "ферма золота" => "gold farm",
        "ферма пороха" | "ферма криперов" => "creeper farm",
        "ферма тростника" => "sugar cane farm",
        "ферма" | "фермы" => "farm",
        "дом" | "дома" | "домик" => "house",
        "база" | "базы" => "base",
        "замок" | "замки" => "castle",
        "редстоун" => "redstone",
        "сортировщик" | "сортировка" | "сортировщик предметов" => {
            "sorter"
        }
        "склад" | "хранилище" => "storage",
        "дерево" => "tree",
        "статуя" => "statue",
        "декор" => "decor",
        "мост" => "bridge",
        "башня" => "tower",
        "фонтан" => "fountain",
        _ => input.trim(),
    }
    .to_owned()
}

fn field<'a>(item: &'a Value, name: &str) -> Option<&'a str> {
    item[name].as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn index_item(post: &Value) -> Option<Build> {
    if post["status"] != "visible"
        || post["audience"] != "public"
        || post["fileSize"].as_u64()? > MAX_FILE
    {
        return None;
    }
    let title = field(post, "title")?;
    let author = field(post, "designer")
        .filter(|s| !s.eq_ignore_ascii_case("unknown") && *s != title)
        .or_else(|| field(post, "poster"))?;
    let url = field(post, "fileUrl")?;
    let preview = field(post, "thumbnailUrl").or_else(|| post["imageUrls"][0].as_str())?;
    let hash = field(post, "fileHash")?.strip_prefix("sha256:")?;
    if !url.starts_with("https://api.schematicindex.com/files/sch/")
        || !preview.starts_with("https://api.schematicindex.com/files/img/")
        || hash.len() != 64
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    let original = filename(url.rsplit('/').next()?).ok()?;
    let ext = original.rsplit_once('.')?.1;
    let stem: String = title
        .chars()
        .take(72)
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = format!("{}-{}.{}", stem.trim_matches([' ', '.']), &hash[..8], ext);
    filename(&name).ok()?;
    Some(Build {
        title: title.into(),
        author: author.into(),
        preview: preview.into(),
        url: url.into(),
        files: vec![name.clone()],
        filename: name,
        hash: hash.into(),
    })
}

async fn index(http: &Client, query: &str, category: &str, offset: u32) -> Result<Page> {
    let mut url = Url::parse(INDEX)?;
    url.query_pairs_mut()
        .append_pair("lite", "1")
        .append_pair("limit", &LIMIT.to_string());
    if !query.is_empty() {
        url.query_pairs_mut().append_pair("search", query);
    }
    if !category.is_empty() {
        url.query_pairs_mut().append_pair("categories", category);
    }
    if offset > 0 {
        let cursor = STANDARD.encode(format!(r#"{{"offset":{offset}}}"#));
        url.query_pairs_mut().append_pair("cursor", &cursor);
    }
    let result = http
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .json::<Value>()
        .await?;
    let posts = result["posts"]
        .as_array()
        .context("Invalid Schematic Index response")?;
    Ok(Page {
        hits: posts.iter().filter_map(index_item).collect(),
        has_more: field(&result, "nextCursor").is_some(),
    })
}

fn modrinth_item(hit: &Value, file: &Value) -> Option<Build> {
    let preview = field(hit, "featured_gallery")
        .or_else(|| hit["gallery"].as_array()?.iter().find_map(Value::as_str))
        .or_else(|| field(hit, "icon_url"))?;
    let url = field(file, "url")?;
    let name = field(file, "filename")?;
    let hash = field(&file["hashes"], "sha512")?;
    if !preview.starts_with("https://cdn.modrinth.com/")
        || !url.starts_with("https://cdn.modrinth.com/data/")
        || file["size"].as_u64()? > MAX_FILE
        || hash.len() != 128
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    let files = if name.to_ascii_lowercase().ends_with(".zip") {
        vec![]
    } else {
        vec![filename(name).ok()?.to_owned()]
    };
    Some(Build {
        title: field(hit, "title")?.into(),
        author: field(hit, "author")?.into(),
        preview: preview.into(),
        url: url.into(),
        filename: name.into(),
        files,
        hash: hash.into(),
    })
}

async fn modrinth(http: &Client, query: &str, category: &str, offset: u32) -> Result<Vec<Build>> {
    let category = if query.to_lowercase().contains(category) {
        ""
    } else {
        category
    };
    let term = format!("litematic {category} {query}")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let result = http
        .get(api_url(
            "search",
            &[
                ("query", term),
                ("limit", LIMIT.to_string()),
                ("offset", offset.to_string()),
            ],
        )?)
        .send()
        .await?
        .error_for_status()?
        .json::<Value>()
        .await?;
    let hits = result["hits"]
        .as_array()
        .context("Invalid Modrinth response")?;
    let ids: Vec<_> = hits
        .iter()
        .filter_map(|h| field(h, "latest_version"))
        .collect();
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let versions = http
        .get(api_url(
            "versions",
            &[("ids", serde_json::to_string(&ids)?)],
        )?)
        .send()
        .await?
        .error_for_status()?
        .json::<Vec<Value>>()
        .await?;
    let mut builds = Vec::new();
    for hit in hits {
        let Some(version) = versions
            .iter()
            .find(|v| v["project_id"] == hit["project_id"] && v["id"] == hit["latest_version"])
        else {
            continue;
        };
        if let Some(files) = version["files"].as_array() {
            builds.extend(files.iter().filter_map(|f| modrinth_item(hit, f)));
        }
    }
    Ok(builds)
}

async fn reachable(http: &Client, url: &str, image: bool) -> Result<()> {
    let reply = http
        .head(url)
        .timeout(Duration::from_secs(6))
        .send()
        .await?;
    ensure!(
        reply.status().is_success()
            && reply
                .headers()
                .get("content-length")
                .is_none_or(|len| len != "0"),
        "Broken link"
    );
    let kind = reply
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    ensure!(
        if image {
            kind.starts_with("image/")
        } else {
            kind.starts_with("application/") && !kind.contains("json")
        },
        "Unexpected file type"
    );
    Ok(())
}

async fn verify(http: Client, mut build: Build) -> Result<Build> {
    reachable(&http, &build.preview, true).await?;
    if build.files.is_empty() {
        let bytes = download(&http, &build).await?;
        build.files = tokio::task::spawn_blocking(move || unpack(&bytes, |_, _| Ok(()))).await??;
    } else {
        reachable(&http, &build.url, false).await?;
    }
    Ok(build)
}

pub(super) async fn search(query: &str, category: &str, page: u32) -> Result<Page> {
    ensure!(
        query.chars().count() <= 100 && page <= 800,
        "Invalid search"
    );
    let (tag, keyword) = match category {
        "all" => ("", ""),
        "farms" => ("FARMS", "farm"),
        "houses" => ("HOUSES,BASES", "house"),
        "redstone" => ("REDSTONE", "redstone"),
        "decor" => ("DECORATION", "decor"),
        _ => anyhow::bail!("Invalid category"),
    };
    let term = search_term(query);
    let http = client()?;
    let offset = page * LIMIT;
    let (primary, extra) = tokio::join!(
        index(&http, &term, tag, offset),
        tokio::time::timeout(
            Duration::from_secs(8),
            modrinth(&http, &term, keyword, offset)
        )
    );
    let extra = extra.ok().and_then(Result::ok).unwrap_or_default();
    let mut page = match primary {
        Ok(p) => p,
        Err(e) if extra.is_empty() => return Err(e),
        Err(_) => Page {
            hits: vec![],
            has_more: false,
        },
    };
    let mut seen = HashSet::new();
    let mut pending = JoinSet::new();
    let mut verified = Vec::new();
    for (i, build) in page
        .hits
        .drain(..)
        .chain(extra)
        .filter(|b| seen.insert(b.url.clone()))
        .take(24)
        .enumerate()
    {
        let http = http.clone();
        pending.spawn(async move { (i, verify(http, build).await) });
        if pending.len() == 6 {
            if let Some(Ok((i, Ok(b)))) = pending.join_next().await {
                verified.push((i, b));
            }
        }
    }
    while let Some(item) = pending.join_next().await {
        if let Ok((i, Ok(b))) = item {
            verified.push((i, b));
        }
    }
    verified.sort_by_key(|(i, _)| *i);
    page.hits = verified.into_iter().map(|(_, b)| b).collect();
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn catalog_requires_modrinth_preview_and_build_file() {
        let mut hit = json!({"title":"House","author":"Builder","gallery":["https://cdn.modrinth.com/data/test/house.png"]});
        let mut file = json!({"filename":"house.schem","url":"https://cdn.modrinth.com/data/test/house.schem","size":8192,"hashes":{"sha512":"1".repeat(128)}});
        let build = modrinth_item(&hit, &file).unwrap();
        assert_eq!(build.files, ["house.schem"]);
        assert_eq!(build.preview, hit["gallery"][0]);
        file["filename"] = json!("mod.jar");
        assert!(modrinth_item(&hit, &file).is_none());
        file["filename"] = json!("bundle.zip");
        assert!(modrinth_item(&hit, &file).unwrap().files.is_empty());
        hit["gallery"] = json!([]);
        assert!(modrinth_item(&hit, &file).is_none());
        hit["icon_url"] = json!("https://cdn.modrinth.com/data/test/icon.png");
        assert!(modrinth_item(&hit, &file).is_some());
        file["url"] = json!("https://example.com/bundle.zip");
        assert!(modrinth_item(&hit, &file).is_none());
    }
}
