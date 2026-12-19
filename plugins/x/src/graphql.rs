//! The guest-token GraphQL path: activate a guest session, then ask
//! `TweetResultByRestId` for the post.
//!
//! The host owns the transport: hosts, paths, headers, cookies, redirects,
//! the guest token itself and the fixed `variables`. This module supplies only
//! the values X rotates, and they live here as plain constants so a rotation
//! is fixed by publishing a new plugin, with no app release:
//!
//! * [`BEARER`] — the public web-client bearer
//! * [`QUERY_ID`] — the persisted-query id of `TweetResultByRestId`
//! * [`FEATURES`] / [`FIELD_TOGGLES`] — the feature flags the query needs
//!
//! Values are reimplemented from observation of the live API; yt-dlp
//! (`5069ada7332af7fa0f9ac3c770f402489621cbd7`, `yt_dlp/extractor/twitter.py`:
//! `_AUTH`, `_GRAPHQL_ENDPOINT`, `_build_graphql_query`, `_graphql_to_legacy`)
//! is behavioural reference and test oracle only.

use crate::{
    error,
    payload::{self, AUTHOR_BYTES, Selection},
    url::PostId,
};
use bex_media_url_resolver_v2::{
    Flag, HttpsClient, HttpsError, ResolverError, XGuestRequest, XTweetRequest,
    validate_https_response,
};
use serde_json::Value;

/// X's public web-client bearer. Not a secret: it ships in X's own JavaScript.
pub const BEARER: &str = "AAAAAAAAAAAAAAAAAAAAANRILgAAAAAAnNwIzUejRCOuH5E6I8xnZz4puTs%3D1Zv7ttfk8LF81IUq16cHjhLTvJu4FA33AGWWjCpTnA";
/// Persisted-query id of `TweetResultByRestId`. Rotates; update here.
pub const QUERY_ID: &str = "2ICDjqPd81tulZcYrtpTuQ";

pub const FEATURES: &[(&str, bool)] = &[
    ("creator_subscriptions_tweet_preview_api_enabled", true),
    ("tweetypie_unmention_optimization_enabled", true),
    ("responsive_web_edit_tweet_api_enabled", true),
    (
        "graphql_is_translatable_rweb_tweet_is_translatable_enabled",
        true,
    ),
    ("view_counts_everywhere_api_enabled", true),
    ("longform_notetweets_consumption_enabled", true),
    (
        "responsive_web_twitter_article_tweet_consumption_enabled",
        false,
    ),
    ("tweet_awards_web_tipping_enabled", false),
    ("freedom_of_speech_not_reach_fetch_enabled", true),
    ("standardized_nudges_misinfo", true),
    (
        "tweet_with_visibility_results_prefer_gql_limited_actions_policy_enabled",
        true,
    ),
    ("longform_notetweets_rich_text_read_enabled", true),
    ("longform_notetweets_inline_media_enabled", true),
    ("responsive_web_graphql_exclude_directive_enabled", true),
    ("verified_phone_label_enabled", false),
    ("responsive_web_media_download_video_enabled", false),
    (
        "responsive_web_graphql_skip_user_profile_image_extensions_enabled",
        false,
    ),
    ("responsive_web_graphql_timeline_navigation_enabled", true),
    ("responsive_web_enhance_cards_enabled", false),
];
pub const FIELD_TOGGLES: &[(&str, bool)] = &[("withArticleRichContentState", false)];

const MEDIA_DETAIL_ENTRIES: usize = 4;
const FALSE_POSITIVE: &str = "dependency: unspecified";

/// Why the GraphQL path produced no answer.
#[derive(Debug)]
pub enum Failure {
    /// Rate limited, or the host does not offer the operation: the caller may
    /// try the syndication endpoint instead. Carries what to report if that
    /// fallback fails too.
    Fallback(ResolverError),
    Fatal(ResolverError),
}

fn flags(items: &[(&str, bool)]) -> Vec<Flag> {
    items
        .iter()
        .map(|(name, enabled)| Flag {
            name: (*name).to_owned(),
            enabled: *enabled,
        })
        .collect()
}

/// A host that refuses an operation outright is an older host that predates
/// it (or one that denies it by policy). Either way the syndication path is
/// the only thing left.
fn host_lacks(error: &HttpsError) -> bool {
    matches!(error, HttpsError::InvalidRequest | HttpsError::BlockedHost)
}

/// Two host calls: activate, then fetch. Returns the raw 200 body.
pub fn fetch(client: &mut impl HttpsClient, post_id: &PostId) -> Result<Vec<u8>, Failure> {
    let activate = client
        .x_guest_activate(XGuestRequest {
            bearer: BEARER.to_owned(),
        })
        .map_err(|e| {
            if host_lacks(&e) {
                Failure::Fallback(error::transport(e))
            } else {
                Failure::Fatal(error::transport(e))
            }
        })?;
    validate_https_response(&activate).map_err(|_| Failure::Fatal(error::malformed()))?;
    match activate.status {
        200 => {}
        429 => return Err(Failure::Fallback(error::rate_limited())),
        401 | 403 => return Err(Failure::Fatal(error::guest_refused())),
        other => return Err(Failure::Fatal(status_error(other))),
    }

    let response = client
        .x_tweet_result(XTweetRequest {
            bearer: BEARER.to_owned(),
            query_id: QUERY_ID.to_owned(),
            tweet_id: post_id.as_str().to_owned(),
            features: flags(FEATURES),
            field_toggles: flags(FIELD_TOGGLES),
        })
        .map_err(|e| {
            if host_lacks(&e) {
                Failure::Fallback(error::transport(e))
            } else {
                Failure::Fatal(error::transport(e))
            }
        })?;
    validate_https_response(&response).map_err(|_| Failure::Fatal(error::malformed()))?;
    match response.status {
        200 => Ok(response.body),
        429 => Err(Failure::Fallback(error::rate_limited())),
        // X reports API errors in the body of 4xx answers as well; let the
        // parser read them, as the reference does for 400/401/403/404.
        400 | 401 | 403 | 404 => Ok(response.body),
        other => Err(Failure::Fatal(status_error(other))),
    }
}

fn status_error(code: u16) -> ResolverError {
    match error::status(code) {
        Err(e) => e,
        Ok(()) => error::malformed(),
    }
}

/// `__typename`-aware unwrap of `TweetWithVisibilityResults`.
fn unwrap_visibility(result: &Value) -> &Value {
    if result.get("__typename").and_then(Value::as_str) == Some("TweetWithVisibilityResults") {
        result.get("tweet").unwrap_or(result)
    } else {
        result
    }
}

fn author_of(tweet: &Value) -> Option<String> {
    payload::bounded(
        tweet
            .pointer("/core/user_results/result/legacy/name")
            .or_else(|| tweet.pointer("/core/user_results/result/core/name"))
            .and_then(Value::as_str),
        AUTHOR_BYTES,
    )
}

/// Post text for a title, minus the `t.co` links X appends for attachments.
fn text_of(tweet: &Value) -> Option<String> {
    let text = tweet.pointer("/legacy/full_text").and_then(Value::as_str)?;
    let cleaned = text
        .split_whitespace()
        .filter(|word| !word.starts_with("https://t.co/"))
        .collect::<Vec<_>>()
        .join(" ");
    payload::title_of(Some(&cleaned))
}

/// Media entities in `tweet`'s own card (`unified_card` only: it is the one
/// card shape that embeds `video_info`; the others point at a vmap or HLS
/// playlist, which the guest cannot follow).
fn card_media(tweet: &Value) -> Vec<Value> {
    let Some(values) = tweet
        .pointer("/card/legacy/binding_values")
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let Some(raw) = values
        .iter()
        .find(|entry| entry.get("key").and_then(Value::as_str) == Some("unified_card"))
        .and_then(|entry| entry.pointer("/value/string_value"))
        .and_then(Value::as_str)
    else {
        return Vec::new();
    };
    let Ok(card) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let entities: Vec<Value> = match card.get("media_entities") {
        Some(Value::Object(map)) => map.values().cloned().collect(),
        Some(Value::Array(list)) => list.clone(),
        _ => Vec::new(),
    };
    entities
        .into_iter()
        .filter(|entity| entity.get("type").and_then(Value::as_str) == Some("video"))
        .collect()
}

fn media_of(tweet: &Value) -> Vec<&Value> {
    tweet
        .pointer("/legacy/extended_entities/media")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter(|media| media.get("type").and_then(Value::as_str) != Some("photo"))
                .collect()
        })
        .unwrap_or_default()
}

/// Map API-level errors the way the reference does. `Ok(())` when there is
/// nothing to act on, including the `Dependency: Unspecified` false positive.
fn check_errors(root: &Value) -> Result<(), ResolverError> {
    let Some(errors) = root.get("errors").and_then(Value::as_array) else {
        return Ok(());
    };
    let messages: Vec<String> = errors
        .iter()
        .filter_map(|entry| entry.get("message").and_then(Value::as_str))
        .map(str::to_lowercase)
        .collect();
    if messages.is_empty() || messages.iter().all(|message| message == FALSE_POSITIVE) {
        return Ok(());
    }
    if messages
        .iter()
        .any(|message| message.contains("not authorized"))
    {
        return Err(error::protected());
    }
    Err(error::guest_refused())
}

/// Parse a `TweetResultByRestId` body.
///
/// `Ok(None)` is a real post with no native video, the common answer.
pub fn parse(body: &[u8]) -> Result<Option<Selection>, ResolverError> {
    let root: Value = serde_json::from_slice(body).map_err(|_| error::malformed())?;
    if !root.is_object() {
        return Err(error::malformed());
    }
    check_errors(&root)?;
    let Some(tweet_result) = root.pointer("/data/tweetResult") else {
        return Err(error::malformed());
    };
    // A deleted (or never-existing) id answers 200 with an empty `tweetResult`.
    let Some(result) = tweet_result.get("result").filter(|value| value.is_object()) else {
        return Err(error::removed());
    };

    if result.get("tombstone").is_some() {
        return Err(error::removed());
    }
    if result.get("__typename").and_then(Value::as_str) == Some("TweetUnavailable") {
        return Err(match result.get("reason").and_then(Value::as_str) {
            Some("NsfwLoggedOut" | "NsfwViewerHasNoStatedAge") => error::age_restricted(),
            Some("Protected") => error::protected(),
            _ => error::removed(),
        });
    }

    let outer = unwrap_visibility(result);
    if !outer.is_object() || outer.get("legacy").is_none() {
        return Err(error::malformed());
    }
    // A retweet carries nothing of its own: the video belongs to the original.
    let tweet = outer
        .pointer("/legacy/retweeted_status_result/result")
        .map(unwrap_visibility)
        .filter(|value| value.get("legacy").is_some())
        .unwrap_or(outer);
    let quoted = tweet
        .pointer("/quoted_status_result/result")
        .map(unwrap_visibility);

    // The tweet's own video first, then a quoted tweet's, then a card's: the
    // order the reference walks them in. The first with progressive MP4 wins.
    let owned: Vec<Value> = card_media(tweet);
    let mut media: Vec<&Value> = media_of(tweet);
    if let Some(quoted) = quoted {
        media.extend(media_of(quoted));
    }
    media.extend(owned.iter());
    media.truncate(MEDIA_DETAIL_ENTRIES * 2);

    let Some((chosen, variants)) = payload::first_video(media.into_iter()) else {
        return Ok(None);
    };
    Ok(Some(payload::selection_of(
        chosen,
        variants,
        text_of(tweet),
        author_of(tweet),
    )))
}
