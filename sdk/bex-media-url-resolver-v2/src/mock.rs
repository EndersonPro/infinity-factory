use super::{
    Flag, GetRequest, Header, HttpsClient, HttpsError, HttpsResponse, PublicGraphqlCall, TahoeCall,
    XGuestRequest, XTweetRequest,
};
use std::collections::VecDeque;

pub struct PublicGraphqlExpectation {
    url: String,
    friendly_name: String,
    doc_id: String,
    variables: String,
    lsd_len: usize,
    result: Result<HttpsResponse, HttpsError>,
}
impl PublicGraphqlExpectation {
    pub fn new(
        url: &str,
        friendly_name: &str,
        doc_id: &str,
        variables: &str,
        lsd_len: usize,
        result: Result<HttpsResponse, HttpsError>,
    ) -> Self {
        Self {
            url: url.into(),
            friendly_name: friendly_name.into(),
            doc_id: doc_id.into(),
            variables: variables.into(),
            lsd_len,
            result,
        }
    }
}
pub enum ExpectedCall {
    Get(GetRequest, Result<HttpsResponse, HttpsError>),
    Graphql(PublicGraphqlExpectation),
    Tahoe(TahoeExpectation),
    XGuest(XGuestExpectation),
    XTweet(XTweetExpectation),
}
pub struct XGuestExpectation {
    bearer: String,
    result: Result<HttpsResponse, HttpsError>,
}
impl XGuestExpectation {
    pub fn new(bearer: &str, result: Result<HttpsResponse, HttpsError>) -> Self {
        Self {
            bearer: bearer.into(),
            result,
        }
    }
}
pub struct XTweetExpectation {
    bearer: String,
    query_id: String,
    tweet_id: String,
    features: Vec<(String, bool)>,
    field_toggles: Vec<(String, bool)>,
    result: Result<HttpsResponse, HttpsError>,
}
impl XTweetExpectation {
    pub fn new(
        bearer: &str,
        query_id: &str,
        tweet_id: &str,
        features: &[(&str, bool)],
        field_toggles: &[(&str, bool)],
        result: Result<HttpsResponse, HttpsError>,
    ) -> Self {
        let own = |items: &[(&str, bool)]| {
            items
                .iter()
                .map(|(name, enabled)| ((*name).to_owned(), *enabled))
                .collect()
        };
        Self {
            bearer: bearer.into(),
            query_id: query_id.into(),
            tweet_id: tweet_id.into(),
            features: own(features),
            field_toggles: own(field_toggles),
            result,
        }
    }
}
fn same_flags(expected: &[(String, bool)], actual: &[Flag]) -> bool {
    expected.len() == actual.len()
        && expected
            .iter()
            .zip(actual)
            .all(|((name, enabled), flag)| *name == flag.name && *enabled == flag.enabled)
}
pub struct TahoeExpectation {
    url: String,
    fb_dtsg_len: usize,
    pkg_cohort: String,
    client_rev: String,
    result: Result<HttpsResponse, HttpsError>,
}
impl TahoeExpectation {
    pub fn new(
        url: &str,
        fb_dtsg_len: usize,
        pkg_cohort: &str,
        client_rev: &str,
        result: Result<HttpsResponse, HttpsError>,
    ) -> Self {
        Self {
            url: url.into(),
            fb_dtsg_len,
            pkg_cohort: pkg_cohort.into(),
            client_rev: client_rev.into(),
            result,
        }
    }
}
#[derive(Debug, Eq, PartialEq)]
pub struct Observation {
    pub operation: &'static str,
}
pub struct MockHttpsClient {
    expected: VecDeque<ExpectedCall>,
    observations: Vec<Observation>,
    mismatch: bool,
}
impl MockHttpsClient {
    pub fn new(expected: Vec<ExpectedCall>) -> Self {
        Self {
            expected: expected.into(),
            observations: vec![],
            mismatch: false,
        }
    }
    pub fn observations(&self) -> &[Observation] {
        &self.observations
    }
    pub fn verify(&self) -> Result<(), &'static str> {
        if self.mismatch {
            Err("HTTPS call did not match expectation")
        } else if self.expected.is_empty() {
            Ok(())
        } else {
            Err("expected HTTPS calls remain unconsumed")
        }
    }
    fn reject<T>(&mut self) -> Result<T, HttpsError> {
        self.mismatch = true;
        Err(HttpsError::InvalidRequest)
    }
}
fn same_headers(left: &[Header], right: &[Header]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(left, right)| left.name == right.name && left.value == right.value)
}
impl HttpsClient for MockHttpsClient {
    fn get(&mut self, request: GetRequest) -> Result<HttpsResponse, HttpsError> {
        self.observations.push(Observation { operation: "get" });
        match self.expected.pop_front() {
            Some(ExpectedCall::Get(expected, result))
                if expected.url == request.url
                    && same_headers(&expected.headers, &request.headers) =>
            {
                result
            }
            _ => self.reject(),
        }
    }
    fn post_public_graphql(
        &mut self,
        request: PublicGraphqlCall,
    ) -> Result<HttpsResponse, HttpsError> {
        self.observations.push(Observation {
            operation: "post-public-graphql",
        });
        match self.expected.pop_front() {
            Some(ExpectedCall::Graphql(expected))
                if expected.url == request.0.url
                    && expected.friendly_name == request.0.friendly_name
                    && expected.doc_id == request.0.doc_id
                    && expected.variables == request.0.variables
                    && expected.lsd_len == request.0.lsd.len() =>
            {
                expected.result
            }
            _ => self.reject(),
        }
    }
    fn post_tahoe(&mut self, request: TahoeCall) -> Result<HttpsResponse, HttpsError> {
        self.observations.push(Observation {
            operation: "post-tahoe",
        });
        match self.expected.pop_front() {
            Some(ExpectedCall::Tahoe(expected))
                if expected.url == request.0.url
                    && expected.fb_dtsg_len == request.0.fb_dtsg.len()
                    && expected.pkg_cohort == request.0.pkg_cohort
                    && expected.client_rev == request.0.client_rev =>
            {
                expected.result
            }
            _ => self.reject(),
        }
    }
    fn x_guest_activate(&mut self, request: XGuestRequest) -> Result<HttpsResponse, HttpsError> {
        self.observations.push(Observation {
            operation: "x-guest-activate",
        });
        match self.expected.pop_front() {
            Some(ExpectedCall::XGuest(expected)) if expected.bearer == request.bearer => {
                expected.result
            }
            _ => self.reject(),
        }
    }
    fn x_tweet_result(&mut self, request: XTweetRequest) -> Result<HttpsResponse, HttpsError> {
        self.observations.push(Observation {
            operation: "x-tweet-result",
        });
        match self.expected.pop_front() {
            Some(ExpectedCall::XTweet(expected))
                if expected.bearer == request.bearer
                    && expected.query_id == request.query_id
                    && expected.tweet_id == request.tweet_id
                    && same_flags(&expected.features, &request.features)
                    && same_flags(&expected.field_toggles, &request.field_toggles) =>
            {
                expected.result
            }
            _ => self.reject(),
        }
    }
}
