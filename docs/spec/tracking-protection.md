# Tracking protection

What keeps a site from following the user from one website to the next. Ad
blocking (`ad-blocking.md`) stops known trackers from loading at all; this
spec is about what a site that does load can keep and share.

## Kept apart by Chromium

Always on, in every profile, without a setting. Chromium keys these by the
website the user visits (its scheme and registrable domain), so a site
embedded in two websites sees two strangers:

- the storage of an embedded site: local and session storage, IndexedDB,
  Cache Storage, the origin private file system, service workers,
  BroadcastChannel, shared workers and Web Locks;
- the HTTP cache;
- network connections (HTTP/2 and QUIC sessions too), TLS session
  resumption, what a server said about its other protocols (`Alt-Svc`),
  network error reports and the DNS cache.

Cookies are not on this list: Chromium keeps a third-party cookie apart only
when its site asks for that (a `Partitioned` cookie).

## Third-party cookies

A third-party cookie belongs to a site whose frame or file is part of
another site's page: an ad, a share button, an embedded video or sign-in.

| Setting | Values |
|---|---|
| Settings → Data and privacy → "Block third-party cookies" | on (the default), off |

- On, a page's embedded parts from other sites get no cookies they could
  share between websites; the page's own site keeps its cookies as before.
  A cookie an embedded site sets as `Partitioned` is still allowed: it
  stays with the one website it was set on. It counts for every profile,
  private ones too, and for open pages at once; not for pages shown in the
  system's own web engine (`protected-video.md`).
- The same choice on Chromium's own settings page, or one an extension
  makes, is taken over by Settings and set for every profile. Where an
  extension or a policy decides it, a change in Settings is refused: the
  switch stays as it was and says so.
- An embedded site may ask for its cookies (the Storage Access API): a
  permission prompt, "Use its cookies on this site", asks the user.
- While cookies are blocked, Chromium's bounce tracking mitigation runs: a
  site that passes the user on to another site (a bounce) and has not been
  used itself in the last 45 days loses what it stored, an hour later at
  the earliest.
- Off, Chromium's own default counts again: third-party cookies are allowed.
- Not synced: each device has its own choice.

## Not built yet

- An exception for one site, as the site panel has for permissions.
- Clearing the storage an embedded site keeps for a website when its last
  tab closes.
- Protection against fingerprinting (canvas, fonts, hardware details).

Code: `crates/engine/src/cookies.rs`; the partitioning is Chromium's own
(`ThirdPartyStoragePartitioning`, the split HTTP cache and network state
partitioning, which Chrome's start-up turns on and CEF keeps).
