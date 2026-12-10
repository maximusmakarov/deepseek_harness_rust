//! Plugin market endpoints: npm search, featured catalog, ratings and reviews.
//!
//! Extracted from the server root (W2); the HTTP routes stay unchanged and the
//! handlers keep using the root's `authorize`/package-name helpers.

use std::collections::BTreeMap;
use std::path::PathBuf;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{AppState, authorize, percent_encode, valid_package_name};

#[derive(Debug, Deserialize)]
pub(crate) struct PluginSearch {
    q: String,
}

pub(crate) async fn search_plugins(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PluginSearch>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let text = percent_encode(query.q.trim());
    if text.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let url = format!("https://registry.npmjs.org/-/v1/search?text={text}&size=20");
    let response = reqwest::Client::new()
        .get(url)
        .header("User-Agent", "dshr-server")
        .send()
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    if !response.status().is_success() {
        return Err(StatusCode::BAD_GATEWAY);
    }
    let value: Value = response.json().await.map_err(|_| StatusCode::BAD_GATEWAY)?;
    let objects: Vec<Value> = value["objects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|object| {
            let package = &object["package"];
            Some(json!({
                "name": package["name"].as_str()?,
                "version": package["version"].as_str().unwrap_or(""),
                "description": package["description"].as_str().unwrap_or("")
            }))
        })
        .collect();
    Ok(Json(json!({"packages": objects})))
}

const PLUGIN_CATALOG: &str = include_str!("catalog.json");

pub(crate) async fn plugin_ratings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let ratings = load_ratings(&state.config.home);
    Ok(Json(json!({"ratings": ratings})))
}

#[derive(Debug, Deserialize)]
pub(crate) struct RatePlugin {
    name: String,
    rating: u8,
}

pub(crate) async fn rate_plugin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RatePlugin>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    if !valid_package_name(&body.name) || !(1..=5).contains(&body.rating) {
        return Err(StatusCode::BAD_REQUEST);
    }
    save_rating(&state.config.home, &body.name, body.rating)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Review {
    rating: u8,
    text: String,
    at: u64,
}

fn reviews_path(home: &std::path::Path) -> PathBuf {
    home.join("plugin-reviews.json")
}

fn load_reviews(home: &std::path::Path) -> BTreeMap<String, Vec<Review>> {
    std::fs::read_to_string(reviews_path(home))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_review(
    home: &std::path::Path,
    name: &str,
    rating: u8,
    text: &str,
) -> std::io::Result<(f64, usize)> {
    let mut reviews = load_reviews(home);
    reviews.entry(name.to_owned()).or_default().push(Review {
        rating,
        text: text.chars().take(2000).collect(),
        at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0),
    });
    let json = serde_json::to_string_pretty(&reviews)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    std::fs::write(reviews_path(home), json)?;
    Ok(summarize(
        reviews.get(name).map(Vec::as_slice).unwrap_or_default(),
    ))
}

fn summarize(reviews: &[Review]) -> (f64, usize) {
    let count = reviews.len();
    if count == 0 {
        return (0.0, 0);
    }
    let total: u32 = reviews.iter().map(|review| u32::from(review.rating)).sum();
    (f64::from(total) / count as f64, count)
}

#[derive(Debug, Deserialize)]
pub(crate) struct ReviewsQuery {
    name: Option<String>,
}

pub(crate) async fn plugin_reviews(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ReviewsQuery>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let reviews = load_reviews(&state.config.home);
    if let Some(name) = query.name {
        if !valid_package_name(&name) {
            return Err(StatusCode::BAD_REQUEST);
        }
        let list = reviews.get(&name).cloned().unwrap_or_default();
        let (average, count) = summarize(&list);
        return Ok(Json(json!({
            "average": average,
            "count": count,
            "reviews": list
        })));
    }
    let mut plugins = serde_json::Map::new();
    for (name, list) in reviews {
        let (average, count) = summarize(&list);
        plugins.insert(
            name,
            json!({"average": average, "count": count, "reviews": list}),
        );
    }
    Ok(Json(json!({"plugins": plugins})))
}

#[derive(Debug, Deserialize)]
pub(crate) struct AddReview {
    name: String,
    rating: u8,
    #[serde(default)]
    text: String,
}

pub(crate) async fn add_review(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<AddReview>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    if !valid_package_name(&body.name)
        || !(1..=5).contains(&body.rating)
        || body.text.chars().count() > 2000
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let (average, count) = save_review(&state.config.home, &body.name, body.rating, &body.text)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(
        json!({"ok": true, "average": average, "count": count}),
    ))
}

fn ratings_path(home: &std::path::Path) -> PathBuf {
    home.join("plugin-ratings.json")
}

fn load_ratings(home: &std::path::Path) -> BTreeMap<String, u8> {
    std::fs::read_to_string(ratings_path(home))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_rating(home: &std::path::Path, name: &str, rating: u8) -> std::io::Result<()> {
    let mut ratings = load_ratings(home);
    ratings.insert(name.to_owned(), rating);
    let text = serde_json::to_string_pretty(&ratings)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    std::fs::write(ratings_path(home), text)
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct CatalogEntry {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    homepage: String,
    #[serde(default)]
    verified: bool,
}

impl CatalogEntry {
    fn matches(&self, query: &str) -> bool {
        let query = query.to_ascii_lowercase();
        self.name.to_ascii_lowercase().contains(&query)
            || self.description.to_ascii_lowercase().contains(&query)
            || self.tags.iter().any(|tag| tag.contains(&query))
    }
}

fn catalog_entries() -> Vec<CatalogEntry> {
    serde_json::from_str(PLUGIN_CATALOG).unwrap_or_default()
}

fn catalog_categories(entries: &[CatalogEntry]) -> Vec<Value> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for entry in entries {
        if !entry.category.is_empty() {
            *counts.entry(entry.category.as_str()).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .map(|(category, count)| json!({"name": category, "count": count}))
        .collect()
}

#[derive(Debug, Deserialize)]
pub(crate) struct CatalogQuery {
    q: Option<String>,
    category: Option<String>,
    limit: Option<usize>,
}

pub(crate) async fn plugin_catalog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<CatalogQuery>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let entries = catalog_entries();
    let categories = catalog_categories(&entries);
    let needle = query.q.unwrap_or_default();
    let category = query.category.unwrap_or_default();
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let mut packages: Vec<CatalogEntry> = entries
        .into_iter()
        .filter(|entry| needle.is_empty() || entry.matches(needle.trim()))
        .filter(|entry| category.is_empty() || entry.category == category)
        .collect();
    packages.truncate(limit);
    let total = packages.len();
    Ok(Json(json!({
        "packages": packages,
        "total": total,
        "categories": categories,
    })))
}

pub(crate) async fn plugin_catalog_entry(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    if !valid_package_name(&name) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let Some(entry) = catalog_entries()
        .into_iter()
        .find(|entry| entry.name == name)
    else {
        return Err(StatusCode::NOT_FOUND);
    };
    let reviews = load_reviews(&state.config.home);
    let list = reviews.get(&name).cloned().unwrap_or_default();
    let (average, count) = summarize(&list);
    let ratings = load_ratings(&state.config.home);
    let installed = state
        .config
        .cordis_plugins
        .iter()
        .any(|(plugin, enabled)| plugin == &name && *enabled);
    Ok(Json(json!({
        "package": entry,
        "rating": ratings.get(&name).copied().unwrap_or(0),
        "reviews": {"average": average, "count": count},
        "installed": installed,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_loads_plugin_ratings() {
        let dir = tempfile::tempdir().expect("tempdir");
        save_rating(dir.path(), "cordis", 4).expect("save");
        assert_eq!(load_ratings(dir.path()).get("cordis"), Some(&4));
    }
}
