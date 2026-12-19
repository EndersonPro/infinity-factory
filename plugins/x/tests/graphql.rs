//! The guest-token GraphQL path.
//!
//! `graphql_video.json`, `graphql_missing.json` and `graphql_text_only.json`
//! are bodies recorded verbatim (re-indented) from the live endpoint on
//! 2026-12-19, anonymously, with a generic `User-Agent`. The tombstone,
//! unavailable, quoted, retweet and card shapes could not be recorded
//! (no anonymous example was findable), so they are built in these tests from
//! the shapes the reference extractor handles, and are synthetic.

use bex_media_url_resolver_v2::{
    ExpectedCall, Flag, HttpsError, HttpsResponse, MockHttpsClient, Resolution, ResolverErrorKind,
    XGuestExpectation, XGuestRequest, XTweetExpectation, XTweetRequest, validate_resolver_response,
    validate_x_guest_request, validate_x_tweet_request,
};
use serde_json::{Value, json};
use x::graphql::{BEARER, FEATURES, FIELD_TOGGLES, QUERY_ID};
use x::{parse_graphql, resolve_public};

const VIDEO: &[u8] = include_bytes!("fixtures/graphql_video.json");
const MISSING: &[u8] = include_bytes!("fixtures/graphql_missing.json");
const TEXT_ONLY: &[u8] = include_bytes!("fixtures/graphql_text_only.json");

const SOURCE: &str = "https://x.com/sandbrv/status/2133893565281624239/video/1";
const ID: &str = "2133893565281624239";
const ACTIVATE_URL: &str = "https://api.x.com/1.1/guest/activate.json";

fn graphql_url() -> String {
    format!("https://x.com/i/api/graphql/{QUERY_ID}/TweetResultByRestId")
}

fn reply(url: &str, status: u16, body: &[u8]) -> Result<HttpsResponse, HttpsError> {
    Ok(HttpsResponse {
        status,
        final_url: url.into(),
        headers: vec![],
        body: body.to_vec(),
    })
}

fn expect_activate(status: u16) -> ExpectedCall {
    ExpectedCall::XGuest(XGuestExpectation::new(
        BEARER,
        reply(ACTIVATE_URL, status, b""),
    ))
}

fn expect_tweet(status: u16, body: &[u8]) -> ExpectedCall {
    ExpectedCall::XTweet(XTweetExpectation::new(
        BEARER,
        QUERY_ID,
        ID,
        FEATURES,
        FIELD_TOGGLES,
        reply(&graphql_url(), status, body),
    ))
}

fn result_of(body: &[u8]) -> Value {
    let root: Value = serde_json::from_slice(body).unwrap();
    root.pointer("/data/tweetResult/result").unwrap().clone()
}

fn wrap(result: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"data": {"tweetResult": {"result": result}}})).unwrap()
}

fn urls(body: &[u8]) -> Vec<String> {
    let response = parse_and_map_graphql(body);
    match response.resolution {
        Resolution::Candidates(items) => items.into_iter().map(|c| c.stream.url).collect(),
        Resolution::Direct(stream) => vec![stream.url],
        other => panic!("expected streams, got {other:?}"),
    }
}

fn parse_and_map_graphql(body: &[u8]) -> bex_media_url_resolver_v2::ResolveResponse {
    // The same two steps `resolve_public` performs after the host calls.
    let mut client = MockHttpsClient::new(vec![expect_activate(200), expect_tweet(200, body)]);
    resolve_public(&mut client, SOURCE).expect("resolves")
}

#[test]
fn resolves_the_recorded_video_end_to_end_with_two_host_calls_and_no_get() {
    let mut client = MockHttpsClient::new(vec![expect_activate(200), expect_tweet(200, VIDEO)]);

    let response = resolve_public(&mut client, SOURCE).expect("resolves");

    client.verify().expect("activate then query, as expected");
    let operations: Vec<_> = client.observations().iter().map(|o| o.operation).collect();
    assert_eq!(operations, ["x-guest-activate", "x-tweet-result"]);
    validate_resolver_response(&response).expect("within compatibility limits");

    let metadata = response.metadata.as_ref().expect("metadata");
    assert_eq!(metadata.title.as_deref(), Some("Épico !"));
    assert_eq!(metadata.author.as_deref(), Some("Sand 🇨🇱"));
    assert_eq!(metadata.duration_milliseconds, Some(54_300));
    assert!(
        metadata
            .thumbnail_url
            .as_deref()
            .is_some_and(|url| url.starts_with("https://pbs.twimg.com/"))
    );

    let Resolution::Candidates(items) = response.resolution else {
        panic!("expected candidates")
    };
    let found: Vec<_> = items
        .iter()
        .map(|c| (c.stream.url.as_str(), c.stream.quality_label.as_deref()))
        .collect();
    assert_eq!(found.len(), 3, "the HLS variant is dropped");
    // Highest bitrate first, so the head is the best.
    assert_eq!(
        found[0],
        (
            "https://video.twimg.com/amplify_video/2133893545052311552/vid/avc1/576x1024/UdKOiIGfCV1zogCZ.mp4?tag=29",
            Some("576x1024")
        )
    );
    assert_eq!(found[1].1, Some("480x852"));
    assert_eq!(found[2].1, Some("320x568"));
    assert!(found.iter().all(|(url, _)| !url.contains(".m3u8")));
}

#[test]
fn the_values_the_plugin_sends_pass_the_sdk_bounds() {
    assert!(
        validate_x_guest_request(&XGuestRequest {
            bearer: BEARER.into()
        })
        .is_ok()
    );
    let flags = |items: &[(&str, bool)]| -> Vec<Flag> {
        items
            .iter()
            .map(|(name, enabled)| Flag {
                name: (*name).into(),
                enabled: *enabled,
            })
            .collect()
    };
    assert!(
        validate_x_tweet_request(&XTweetRequest {
            bearer: BEARER.into(),
            query_id: QUERY_ID.into(),
            tweet_id: ID.into(),
            features: flags(FEATURES),
            field_toggles: flags(FIELD_TOGGLES),
        })
        .is_ok()
    );
}

#[test]
fn a_deleted_or_unknown_post_is_unavailable() {
    let mut client = MockHttpsClient::new(vec![expect_activate(200), expect_tweet(200, MISSING)]);
    let error = resolve_public(&mut client, SOURCE).expect_err("no result");
    assert_eq!(error.kind, ResolverErrorKind::Unavailable);
    assert!(!error.retryable);
}

#[test]
fn a_post_without_video_has_nothing_to_resolve() {
    let response = parse_and_map_graphql(TEXT_ONLY);
    assert!(matches!(response.resolution, Resolution::Unsupported(_)));
}

#[test]
fn tombstone_and_unavailable_reasons_map_to_distinct_errors() {
    let cases = [
        (
            json!({"__typename": "Tweet", "tombstone": {"text": {"text": "This Post is from an account that no longer exists. Learn more"}}}),
            ResolverErrorKind::Unavailable,
            "removed",
        ),
        (
            json!({"__typename": "TweetUnavailable", "reason": "NsfwLoggedOut"}),
            ResolverErrorKind::PrivateOrUnavailable,
            "age-restricted",
        ),
        (
            json!({"__typename": "TweetUnavailable", "reason": "NsfwViewerHasNoStatedAge"}),
            ResolverErrorKind::PrivateOrUnavailable,
            "age-restricted",
        ),
        (
            json!({"__typename": "TweetUnavailable", "reason": "Protected"}),
            ResolverErrorKind::PrivateOrUnavailable,
            "protected",
        ),
        (
            json!({"__typename": "TweetUnavailable", "reason": "Whatever"}),
            ResolverErrorKind::Unavailable,
            "removed",
        ),
        (
            json!({"__typename": "TweetUnavailable"}),
            ResolverErrorKind::Unavailable,
            "removed",
        ),
    ];
    for (result, kind, word) in cases {
        let error = parse_graphql(&wrap(result.clone())).expect_err("refused");
        assert_eq!(error.kind, kind, "{result}");
        assert!(error.safe_message.contains(word), "{}", error.safe_message);
    }
}

#[test]
fn unwraps_tweet_with_visibility_results() {
    let wrapped = wrap(json!({
        "__typename": "TweetWithVisibilityResults",
        "tweet": result_of(VIDEO),
    }));
    assert_eq!(urls(&wrapped).len(), 3);
}

#[test]
fn takes_the_video_from_a_quoted_post() {
    let mut outer = result_of(TEXT_ONLY);
    outer["quoted_status_result"] = json!({"result": result_of(VIDEO)});
    let found = urls(&wrap(outer));
    assert_eq!(found.len(), 3);
    assert!(found[0].starts_with("https://video.twimg.com/"));
}

#[test]
fn takes_the_video_from_a_quoted_post_behind_a_visibility_wrapper() {
    let mut outer = result_of(TEXT_ONLY);
    outer["quoted_status_result"] = json!({"result": {
        "__typename": "TweetWithVisibilityResults",
        "tweet": result_of(VIDEO),
    }});
    assert_eq!(urls(&wrap(outer)).len(), 3);
}

#[test]
fn takes_the_video_from_the_original_of_a_retweet() {
    let mut outer = result_of(TEXT_ONLY);
    outer["legacy"]["retweeted_status_result"] = json!({"result": result_of(VIDEO)});
    assert_eq!(urls(&wrap(outer)).len(), 3);
}

#[test]
fn the_posts_own_video_wins_over_a_quoted_one() {
    let mut own = result_of(VIDEO);
    let mut other = result_of(VIDEO);
    for variant in other["legacy"]["extended_entities"]["media"][0]["video_info"]["variants"]
        .as_array_mut()
        .unwrap()
    {
        if let Some(url) = variant["url"].as_str() {
            variant["url"] = json!(url.replace("2133893545052311552", "999"));
        }
    }
    own["quoted_status_result"] = json!({"result": other});
    assert!(
        urls(&wrap(own))
            .iter()
            .all(|url| url.contains("2133893545052311552"))
    );
}

#[test]
fn takes_video_from_a_unified_card() {
    let media = result_of(VIDEO)["legacy"]["extended_entities"]["media"][0].clone();
    let card = json!({"media_entities": {"1": media}}).to_string();
    let mut outer = result_of(TEXT_ONLY);
    outer["card"] = json!({"legacy": {"binding_values": [
        {"key": "other", "value": {"string_value": "x", "type": "STRING"}},
        {"key": "unified_card", "value": {"string_value": card, "type": "STRING"}},
    ]}});
    assert_eq!(urls(&wrap(outer)).len(), 3);
}

#[test]
fn drops_non_progressive_and_off_host_renditions() {
    // Nothing left that is both MP4 and on the media host: no video.
    assert!(
        parse_graphql(&wrap(result_with_mp4s_off_host()))
            .expect("parses")
            .is_none()
    );
}

fn result_with_mp4s_off_host() -> Value {
    let mut result = result_of(VIDEO);
    for variant in result["legacy"]["extended_entities"]["media"][0]["video_info"]["variants"]
        .as_array_mut()
        .unwrap()
    {
        let url = variant["url"]
            .as_str()
            .unwrap()
            .replace("video.twimg.com", "evil.test");
        variant["url"] = json!(url);
    }
    result
}

#[test]
fn ignores_the_dependency_unspecified_false_positive_and_nothing_else() {
    let mut root: Value = serde_json::from_slice(VIDEO).unwrap();
    root["errors"] = json!([{"message": "Dependency: Unspecified"}]);
    let body = serde_json::to_vec(&root).unwrap();
    assert!(parse_graphql(&body).expect("parses").is_some());

    root["errors"] = json!([{"message": "Dependency: Unspecified"}, {"message": "Something else"}]);
    let error = parse_graphql(&serde_json::to_vec(&root).unwrap()).expect_err("refused");
    assert_eq!(error.kind, ResolverErrorKind::UpstreamFailure);

    root["errors"] = json!([{"message": "Not authorized to view this tweet."}]);
    let error = parse_graphql(&serde_json::to_vec(&root).unwrap()).expect_err("refused");
    assert_eq!(error.kind, ResolverErrorKind::PrivateOrUnavailable);
}

#[test]
fn malformed_bodies_are_refused_without_echoing_them() {
    for body in [&b"not json"[..], b"[]", b"{}", br#"{"data":{}}"#] {
        let error = parse_graphql(body).expect_err("refused");
        assert_eq!(error.kind, ResolverErrorKind::MalformedResponse);
    }
}

#[test]
fn error_bodies_on_4xx_are_read_rather_than_discarded() {
    let body = br#"{"errors":[{"message":"Not authorized to view this tweet."}]}"#;
    let mut client = MockHttpsClient::new(vec![expect_activate(200), expect_tweet(403, body)]);
    let error = resolve_public(&mut client, SOURCE).expect_err("refused");
    assert_eq!(error.kind, ResolverErrorKind::PrivateOrUnavailable);
}

#[test]
fn a_refused_activation_is_fatal_not_a_fallback() {
    for status in [401u16, 403] {
        let mut client = MockHttpsClient::new(vec![expect_activate(status)]);
        let error = resolve_public(&mut client, SOURCE).expect_err("refused");
        assert_eq!(error.kind, ResolverErrorKind::UpstreamFailure, "{status}");
        assert_eq!(client.observations().len(), 1, "no query after a refusal");
    }
}

#[test]
fn a_rate_limited_activation_falls_back_to_syndication() {
    let token = x::syndication_token(ID.parse().unwrap());
    let get = ExpectedCall::Get(
        bex_media_url_resolver_v2::GetRequest {
            url: format!("https://cdn.syndication.twimg.com/tweet-result?id={ID}&token={token}"),
            headers: vec![],
        },
        reply(
            &format!("https://cdn.syndication.twimg.com/tweet-result?id={ID}&token={token}"),
            200,
            include_bytes!("fixtures/video_single_ish.json"),
        ),
    );
    let mut client = MockHttpsClient::new(vec![expect_activate(429), get]);
    let response = resolve_public(&mut client, SOURCE).expect("fallback resolves");
    client.verify().expect("activate then one GET");
    assert!(matches!(
        response.resolution,
        Resolution::Candidates(_) | Resolution::Direct(_)
    ));
}

#[test]
fn a_host_that_fails_the_query_does_not_fall_back() {
    let mut client = MockHttpsClient::new(vec![
        expect_activate(200),
        ExpectedCall::XTweet(XTweetExpectation::new(
            BEARER,
            QUERY_ID,
            ID,
            FEATURES,
            FIELD_TOGGLES,
            Err(HttpsError::Timeout),
        )),
    ]);
    let error = resolve_public(&mut client, SOURCE).expect_err("timeout");
    assert_eq!(error.kind, ResolverErrorKind::Timeout);
    assert_eq!(client.observations().len(), 2, "no syndication GET");
}
