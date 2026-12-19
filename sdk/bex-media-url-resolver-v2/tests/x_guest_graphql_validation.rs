//! Guest-side bounds for the host-owned X guest-token GraphQL operations.
//!
//! The host builds the request (hosts, paths, headers, cookies, variables);
//! the guest supplies bounded values only. These tests pin the bounds the SDK
//! enforces before the host is consulted. The app repository mirrors every
//! one of them, and each side is the other's backstop.

use bex_media_url_resolver_v2::{
    ExpectedCall, Flag, Header, HttpsClient, HttpsError, HttpsResponse, MockHttpsClient,
    XGuestExpectation, XGuestRequest, XTweetExpectation, XTweetRequest, validate_https_response,
    validate_x_guest_request, validate_x_tweet_request,
};

const BEARER: &str = "AAAAAAAAAAAAAAAAAAAAANRILgAAAAAAnNwIzUejRCOuH5E6I8xnZz4puTs%3D1Zv7ttfk8LF81IUq16cHjhLTvJu4FA33AGWWjCpTnA";
const QUERY_ID: &str = "2ICDjqPd81tulZcYrtpTuQ";

fn flag(name: &str, enabled: bool) -> Flag {
    Flag {
        name: name.into(),
        enabled,
    }
}

fn tweet() -> XTweetRequest {
    XTweetRequest {
        bearer: BEARER.into(),
        query_id: QUERY_ID.into(),
        tweet_id: "2133893565281624239".into(),
        features: vec![flag("view_counts_everywhere_api_enabled", true)],
        field_toggles: vec![flag("withArticleRichContentState", false)],
    }
}

fn response(final_url: &str) -> HttpsResponse {
    HttpsResponse {
        status: 200,
        final_url: final_url.into(),
        headers: vec![Header {
            name: "content-type".into(),
            value: "application/json".into(),
        }],
        body: b"{}".to_vec(),
    }
}

#[test]
fn admits_the_real_request_shapes() {
    assert!(
        validate_x_guest_request(&XGuestRequest {
            bearer: BEARER.into()
        })
        .is_ok()
    );
    assert!(validate_x_tweet_request(&tweet()).is_ok());
}

#[test]
fn refuses_a_bearer_outside_the_charset_or_bounds() {
    for bearer in [
        "",
        "has space",
        "a\nb",
        "a;b",
        "a/b",
        "a=b",
        "ä",
        &"A".repeat(161),
    ] {
        assert!(
            validate_x_guest_request(&XGuestRequest {
                bearer: bearer.into()
            })
            .is_err(),
            "{bearer:?}"
        );
        let mut request = tweet();
        request.bearer = bearer.into();
        assert!(validate_x_tweet_request(&request).is_err(), "{bearer:?}");
    }
    let mut at_bound = tweet();
    at_bound.bearer = "A".repeat(160);
    assert!(validate_x_tweet_request(&at_bound).is_ok());
}

#[test]
fn refuses_a_query_id_outside_the_class_or_bounds() {
    for query_id in [
        "",
        "short",
        "abcdefghi",
        "has/slash0000",
        "has.dot000000",
        "has space 000",
        "q?x=1&y=2000",
        "../../evil000",
        &"a".repeat(41),
    ] {
        let mut request = tweet();
        request.query_id = query_id.into();
        assert!(validate_x_tweet_request(&request).is_err(), "{query_id:?}");
    }
    for query_id in ["abcdefghij", "a_b-c_d-e_", &"a".repeat(40)] {
        let mut request = tweet();
        request.query_id = query_id.into();
        assert!(validate_x_tweet_request(&request).is_ok(), "{query_id:?}");
    }
}

#[test]
fn refuses_a_tweet_id_that_is_not_one_to_nineteen_digits() {
    for tweet_id in [
        "",
        "0",
        "012",
        "12a",
        "-1",
        "1 2",
        "12345678901234567890",
        "1e5",
    ] {
        let mut request = tweet();
        request.tweet_id = tweet_id.into();
        assert!(validate_x_tweet_request(&request).is_err(), "{tweet_id:?}");
    }
    let mut request = tweet();
    request.tweet_id = "1234567890123456789".into();
    assert!(validate_x_tweet_request(&request).is_ok());
}

#[test]
fn refuses_malformed_or_oversized_flag_sets() {
    let mut cases: Vec<Vec<Flag>> = vec![
        vec![flag("", true)],
        vec![flag("has-dash", true)],
        vec![flag("has space", true)],
        vec![flag("quote\"", true)],
        vec![flag(&"a".repeat(97), true)],
        vec![flag("dup", true), flag("dup", false)],
    ];
    cases.push(
        (0..65)
            .map(|index| flag(&format!("f{index}"), true))
            .collect(),
    );
    for flags in cases {
        let mut request = tweet();
        request.features = flags.clone();
        assert!(validate_x_tweet_request(&request).is_err());
        let mut request = tweet();
        request.field_toggles = flags;
        assert!(validate_x_tweet_request(&request).is_err());
    }
    let mut request = tweet();
    request.features = (0..64)
        .map(|index| flag(&format!("f{index}"), true))
        .collect();
    request.field_toggles = vec![];
    assert!(validate_x_tweet_request(&request).is_ok());
}

#[test]
fn admits_only_the_fixed_final_urls() {
    for url in [
        "https://api.x.com/1.1/guest/activate.json",
        "https://x.com/i/api/graphql/2ICDjqPd81tulZcYrtpTuQ/TweetResultByRestId",
    ] {
        assert!(validate_https_response(&response(url)).is_ok(), "{url}");
    }
    for url in [
        "https://api.x.com/1.1/guest/activate.json?x=1",
        "https://api.x.com/1.1/guest/other.json",
        "https://evil.api.x.com/1.1/guest/activate.json",
        "https://api.x.com.evil.tld/1.1/guest/activate.json",
        "https://x.com/i/api/graphql/2ICDjqPd81tulZcYrtpTuQ/UserByRestId",
        "https://x.com/i/api/graphql/short/TweetResultByRestId",
        "https://x.com/i/api/graphql/2ICDjqPd81tulZcYrtpTuQ/TweetResultByRestId?variables=1",
        "https://x.com/i/api/graphql/a/b/TweetResultByRestId",
        "https://www.x.com/i/api/graphql/2ICDjqPd81tulZcYrtpTuQ/TweetResultByRestId",
        "http://x.com/i/api/graphql/2ICDjqPd81tulZcYrtpTuQ/TweetResultByRestId",
    ] {
        assert!(validate_https_response(&response(url)).is_err(), "{url}");
    }
}

#[test]
fn the_mock_replays_in_order_and_flags_a_mismatch() {
    let mut mock = MockHttpsClient::new(vec![
        ExpectedCall::XGuest(XGuestExpectation::new(
            BEARER,
            Ok(response("https://api.x.com/1.1/guest/activate.json")),
        )),
        ExpectedCall::XTweet(XTweetExpectation::new(
            BEARER,
            QUERY_ID,
            "2133893565281624239",
            &[("view_counts_everywhere_api_enabled", true)],
            &[("withArticleRichContentState", false)],
            Err(HttpsError::Timeout),
        )),
    ]);
    assert!(
        mock.x_guest_activate(XGuestRequest {
            bearer: BEARER.into()
        })
        .is_ok()
    );
    assert!(matches!(
        mock.x_tweet_result(tweet()),
        Err(HttpsError::Timeout)
    ));
    mock.verify().expect("both calls matched");

    let mut mismatched = MockHttpsClient::new(vec![ExpectedCall::XGuest(XGuestExpectation::new(
        "OTHER",
        Ok(response("https://api.x.com/1.1/guest/activate.json")),
    ))]);
    assert!(
        mismatched
            .x_guest_activate(XGuestRequest {
                bearer: BEARER.into()
            })
            .is_err()
    );
    assert!(mismatched.verify().is_err());
}
