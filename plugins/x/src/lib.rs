//! Public X/Twitter post resolver.
//!
//! Primary path: yt-dlp's anonymous guest-token GraphQL flow, through two
//! fixed host-owned operations (`x-guest-activate`, `x-tweet-result`) so the
//! guest never sets an `Authorization` header, a host, a path or a cookie. The
//! rotating values (bearer, query id, feature flags) are constants in
//! [`graphql`]; the host validates every one of them.
//!
//! Fallback: one anonymous GET to `cdn.syndication.twimg.com/tweet-result`,
//! taken when X rate limits the GraphQL path or the host predates it. X now
//! answers that endpoint with 403, so it is a safety net, not the main road.
//! No login, no JavaScript, no manifest.
//!
//! The original design avoided the API path because the v2 contract had no
//! way to express it; the host-owned operations are the Instagram/Facebook
//! precedent for exactly that. See
//! `openspec/changes/add-x-syndication-resolver/explore.md`.
//!
//! Behaviour is reimplemented from observation of the public endpoint and from
//! the ECMAScript specification for the token; yt-dlp
//! (`acf8ab7a6e3024325f62426e35a17f365c4d5d54`,
//! `yt_dlp/extractor/twitter.py:1150-1174`) is behavioural reference and test
//! oracle only.

mod error;
pub mod graphql;
mod mapping;
mod payload;
mod retrieval;
mod token;
pub mod url;

pub use graphql::parse as parse_graphql;
pub use payload::{Selection, Variant};
pub use retrieval::{request_url, resolve_public};
pub use token::syndication_token;
pub use url::{PostId, classify_url};

use bex_media_url_resolver_v2::{ResolveResponse, ResolverError};

/// The pure half: a syndication body in, a typed response out, no host.
///
/// Split from [`resolve_public`] so every parsing and mapping decision is
/// testable against a committed fixture without a mock in the way.
pub fn parse_and_map(body: &[u8]) -> Result<ResolveResponse, ResolverError> {
    match payload::parse(body)? {
        Some(selection) => Ok(mapping::map(selection)),
        None => Ok(mapping::nothing_to_resolve()),
    }
}

#[cfg(target_arch = "wasm32")]
pub struct Component;

#[cfg(target_arch = "wasm32")]
impl bex_media_url_resolver_v2::ResolverGuest for Component {
    fn resolve(
        request: bex_media_url_resolver_v2::ResolveRequest,
    ) -> Result<bex_media_url_resolver_v2::ResolveResponse, bex_media_url_resolver_v2::ResolverError>
    {
        let mut client = bex_media_url_resolver_v2::WasmHttpsClient;
        let response = resolve_public(&mut client, &request.source_url)?;
        bex_media_url_resolver_v2::validate_resolver_response(&response)?;
        Ok(response)
    }
}

#[cfg(target_arch = "wasm32")]
bex_media_url_resolver_v2::export_resolver_v2!(Component);
