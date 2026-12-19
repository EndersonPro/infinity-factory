# X Syndication Resolver v2 Host Contract

This repository publishes the contract; the **native host** (the Infinity app's `rust/` crate) implements and enforces it. The policy id stays `x-syndication-v1` so already-published plugins keep binding; the grant now covers the guest-token GraphQL path as well, as two host-owned operations, with the syndication GET kept as a fallback.

## Identity

- Package: `component:media-url-resolver@2.0.0`
- World/export: `media-url-resolver` / `resolver`
- Sole import: `https-client`
- Operations: `get` (syndication fallback, one call), `x-guest-activate` (one call), `x-tweet-result` (one call). `post-public-graphql` and `post-tahoe` remain refused for this policy.
- Policy: `compatibility/media-url-resolver-v2-x-policy.json`
- Network policy id: `x-syndication-v1`

The v2 ABI major is unchanged, but the WIT gained two functions (`x-guest-activate`, `x-tweet-result`) and three records (`flag`, `x-guest-request`, `x-tweet-request`), the same additive step `post-tahoe` took; `wit/media-url-resolver-v2/REVISION` carries the new digest. A component built against the new WIT imports the new functions, so a host that predates them cannot instantiate it.

`post-public-graphql` stays out of `operations`: it is pinned to Meta's endpoint and must not be widened. X gets its own fixed operations instead, following the Instagram `post-public-graphql` / Facebook `post-tahoe` precedent: the host builds the request, the guest supplies bounded values.

## Host-owned X operations

The host owns hosts (`api.x.com`, `x.com`), paths (`/1.1/guest/activate.json`, `/i/api/graphql/{queryId}/TweetResultByRestId`), the method, every header (`Authorization`, `x-guest-token`, `User-Agent`, `Accept`, `Accept-Language`), cookies, redirects (none are followed), time and size caps, the `variables` object (`tweetId` plus three fixed `false` flags), and the guest token, which never leaves the host. Budget per resolve: one activation, one query, one syndication GET.

The guest supplies, each validated by the host and, identically, by the SDK:

| Value | Rule |
|---|---|
| `bearer` | `[A-Za-z0-9%]{1,160}` |
| `query-id` | `[A-Za-z0-9_-]{10,40}` |
| `tweet-id` | 1-19 digits, no leading zero |
| `features`, `field-toggles` | at most 64 entries each, unique names `[A-Za-z0-9_]{1,96}`, boolean values only |

Names allow upper case and 96 bytes because X's own `withArticleRichContentState` toggle and its 71-byte `tweet_with_visibility_results_prefer_gql_limited_actions_policy_enabled` feature need both. `x-tweet-result` is refused unless `x-guest-activate` succeeded in the same resolve. Responses report only the fixed final URL.

Because every rotating value is guest-supplied, a rotation of the bearer, the query id or the feature set is fixed by publishing a new plugin; a change to the hosts, paths, headers or variables needs a host release.

## Network authority

`get` accepts exactly one URL shape: `https://cdn.syndication.twimg.com/tweet-result?id={id}&token={token}`.

The authority is compared as an exact literal. No suffix form, no wildcard, no parent domain: `syndication.twimg.com`, `twimg.com`, `cdn-syndication.twimg.com`, `evil.cdn.syndication.twimg.com`, and `cdn.syndication.twimg.com.evil.tld` are all different hosts and all refused. `compatibility/v2/abi-identity-vectors.json` already names `wildcard-host` and `deceptive-host` as invalid ABI shapes and this policy does not become the first exception.

The path is exactly `/tweet-result` — two segments, the first empty. The URL parser resolves `..` before the authority branch inspects the path, so `/../tweet-result` normalises to the canonical path and is admitted; what would go on the wire is byte-identical to a canonical request. `/tweet-result/../../evil` normalises to `/evil` and is refused.

The query is a closed vocabulary in fixed order: `id` then `token`, exactly two pairs. `id` is 1-19 ASCII digits with no leading zero, bounded so every admitted value parses into a `u64`. `token` is 1-16 characters from `1-9a-z`; `0` is excluded because the derivation strips it, so a token carrying one is a string the guest cannot produce. A missing, extra, repeated, reordered, empty, or out-of-class value is refused.

Userinfo, explicit ports, fragments, non-HTTPS schemes, and case or normalisation drift in the authority are refused by the shared parser for every authority alike.

The GET carries no headers. The guest may supply only `accept` and `accept-language` under the v2 contract and this policy adds no exception: the `User-Agent` remains host-owned. The endpoint was measured to answer identically under `Googlebot`, a desktop browser agent, and no override, so the reference implementation's `User-Agent: Googlebot` is vestigial.

Media URLs are validated separately through the constrained v2 safe-HTTPS check and are expected under `video.twimg.com`.

## Sensitive state

Cookies, authorization headers, guest tokens, response bodies, and raw transport diagnostics are never logged or surfaced. The guest never receives the guest token and never sets an `Authorization` header. The bearer is X's public web-client constant, not a credential of the user's.

## Excluded workflows

Any GraphQL operation other than `TweetResultByRestId`, guest-supplied hosts, paths, headers or cookies, a guest-visible guest token, login, protected accounts, threads, Spaces, broadcasts, image extraction, embeds, private content, browser automation, HLS, DASH, DRM, media downloading, and any download or redistribution rights are out of scope and rejected without additional host operations. A quoted post's video is read from the same response; no second request is made.

## Service terms

Source provenance and service permission are separate questions. The reference implementation is public-domain licensed, which says nothing about the operator's terms of service, and X's prohibit automated collection. The guest-token API is the path the reference extractor uses by default. The syndication endpoint answered 403 to every anonymous request when this was written, so it is only a fallback now. This exposure is recorded here for the integrating product to decide on, and is not resolved by this contract.

## Integration boundary

Conformance requires the vectors in `sdk/bex-media-url-resolver-v2/tests/x_syndication_admission.rs` and `x_guest_graphql_validation.rs` plus exact component import/export validation. The host's mirrored checks live in the app repository (`rust/tests/x_guest_graphql.rs`). Publish order: ship the host first; a plugin that imports the new operations cannot load on an older host.
