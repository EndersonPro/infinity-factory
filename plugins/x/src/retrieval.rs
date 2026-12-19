use crate::{
    classify_url, error,
    graphql::{self, Failure},
    mapping, parse_and_map,
    token::syndication_token,
};
use bex_media_url_resolver_v2::{
    GetRequest, HttpsClient, ResolveResponse, ResolverError, validate_https_response,
};

/// The one endpoint this resolver talks to.
const ENDPOINT: &str = "https://cdn.syndication.twimg.com/tweet-result";

/// The request URL for an accepted post id.
///
/// Built here from the classified id rather than from the input, so nothing a
/// share sheet appended to the pasted link can reach the network.
pub fn request_url(post_id: &crate::url::PostId) -> String {
    format!(
        "{ENDPOINT}?id={}&token={}",
        post_id.as_str(),
        syndication_token(post_id.as_u64())
    )
}

/// Resolve `source` against `client`.
///
/// The guest-token GraphQL path first: host-owned activation plus one query.
/// The syndication endpoint is the fallback, taken only when X rate limits the
/// first path or the host predates the operation. Syndication is one headerless
/// GET; the `User-Agent` is the host's.
pub fn resolve_public(
    client: &mut impl HttpsClient,
    source: &str,
) -> Result<ResolveResponse, ResolverError> {
    let post_id = classify_url(source).map_err(|_| error::invalid_input())?;
    match graphql::fetch(client, &post_id) {
        Ok(body) => match graphql::parse(&body)? {
            Some(selection) => Ok(mapping::map(selection)),
            None => Ok(mapping::nothing_to_resolve()),
        },
        Err(Failure::Fatal(error)) => Err(error),
        Err(Failure::Fallback(reason)) => {
            let rate_limited =
                reason.kind == bex_media_url_resolver_v2::ResolverErrorKind::RateLimited;
            // When the first path was only rate limited, that is the truthful
            // answer if syndication (which X now mostly refuses) fails too.
            syndication(client, &post_id).map_err(
                |fallback| {
                    if rate_limited { reason } else { fallback }
                },
            )
        }
    }
}

fn syndication(
    client: &mut impl HttpsClient,
    post_id: &crate::url::PostId,
) -> Result<ResolveResponse, ResolverError> {
    let response = client
        .get(GetRequest {
            url: request_url(post_id),
            headers: vec![],
        })
        .map_err(error::transport)?;
    validate_https_response(&response).map_err(|_| error::malformed())?;
    error::status(response.status)?;
    parse_and_map(&response.body)
}
