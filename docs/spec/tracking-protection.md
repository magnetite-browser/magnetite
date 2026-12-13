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
- It holds for every request, also for those the ad blocker, the privacy
  signal (`global-privacy-control.md`) or tracker removal change on their
  way.
- Off, Chromium's own default counts again: third-party cookies are allowed.
- Not synced: each device has its own choice.

### Sites allowed them

Some web apps do not work without them: a page of one site signs in or
calls with the cookies of another (Microsoft Teams on
`teams.cloud.microsoft` with those of `microsoft.com`).

| Setting | Values |
|---|---|
| Site panel → "Allow third-party cookies" | off (the default), on |
| Settings → Data and privacy → "Sites allowed third-party cookies" | the allowed sites, each with "Block again" |

- Both show only while third-party cookies are blocked. No site is
  allowed from the start.
- The switch does not show in a private profile (the private space, a
  private favorite, an isolated tab that keeps nothing): an allowed site
  is kept. Sites allowed elsewhere count there too.
- A site is the registrable domain of the page in the tab, with its
  subdomains (an address alone). Its pages get the cookies of every site,
  as if the block were off; on all other sites the same cookies stay
  blocked. Chromium's own list of exceptions holds them, in every profile.
  A page on a public suffix itself (`github.io`) has no site to allow.
- A change counts at once. From the site panel or the bar, the page in
  front loads again; other open pages follow with their next requests.
- Not synced, like the block.

**The bar.** While third-party cookies are blocked, a page's script asks
another site for data, that site refuses (401 or 403), and Magnetite holds
cookies of that site that are meant for other sites' pages
(`SameSite=None`). The block may have kept them back, and the page may not
work; whether the request would have carried them at all, Magnetite cannot
tell. A bar above the tab's pages then says "<site> may not work while
third-party cookies are blocked." with "Allow on this site" (allows the
site, as the switch does) and a close button.

- The bar belongs to its tab and shows while that tab is in front. It goes
  when the tab leaves the site, when the site is allowed, or when the block
  is turned off.
- Closed, it does not come again for that site until Magnetite starts
  again.
- Peeks, mini windows and tabs of a private profile get no bar.

## Trackers in links you open

Tracking parameters tell a site where a click came from: `utm_source`,
`fbclid`, `gclid` and the others of the list Copy Link uses
(`site-controls.md`), less `mkt_tok`, which unsubscribe pages read.

| Setting | Values |
|---|---|
| Settings → Links → "Remove trackers from links you open" | on (the default), off |

- On, a page loads without them unless the user came to it from its own
  site: from another website, from another app, by typing its address or
  from a bookmark. Magnetite changes the address before the navigation
  starts, so neither the site nor a service worker of it sees them, and
  the address row shows the address without them. A site shown in the
  system's own web engine (`protected-video.md`) gets the clean address
  too.
- A redirect from one site to another (a link shortener, a click counter)
  loses them on the way as well. A redirect within one site keeps what it
  adds.
- A site's links to its own pages (the same registrable domain) keep them:
  the site saw the click anyway. That holds for a link opened in a new
  tab, a peek or a window too. Where the user came from is the page's
  referrer; a page that sends none (`Referrer-Policy: no-referrer`,
  `rel="noreferrer"`) counts as another site.
- An address signed over its parameters (`signature`, `sig`,
  `X-Amz-Signature`, `hmac`) stays whole: it would stop working. So do
  pages this computer serves (`localhost`): they are the user's own work.
- A pinned tab or favorite saved with tracking parameters takes the clean
  address as its pinned page the first time it loads.
- Only a page's own address, and only for `GET`: what a page loads is the
  ad blocker's matter, and a form sent with `POST` keeps its data. A form
  sent with `GET` to another site loses fields named like trackers.
- Not synced: each device has its own choice.

## Addresses in direct connections

A page can connect to another browser directly (WebRTC: a call, a file sent
from browser to browser). For that Chromium offers the other side the
computer's addresses on every network it is on. Its local address goes out
under a made-up name (`….local`), which Chromium does by itself; an address
on another network, such as the one a VPN hides, goes out as it is.

| Setting | Values |
|---|---|
| Settings → Data and privacy → "Hide my network addresses in calls" | off (the default), on |

- On, a direct connection takes the route the browser's other traffic takes
  and offers no local address at all, not under a made-up name either
  (Chromium's `default_public_interface_only`).
- The route is the system's default one. A VPN that carries only some of
  the traffic is not on it, so a connection can still go out past such a
  VPN and show the address of the normal connection.
- Two devices on the same network may then reach each other through the
  call's relay only, which can be slower.
- It counts for every profile, for connections started from now on; one
  that is open keeps its addresses. Not for pages shown in the system's own
  web engine (`protected-video.md`).
- Not synced: networks differ from device to device.

## Advertising interfaces

Chromium still shows pages the interfaces of its advertising system although
nothing stands behind them any more: Topics, Protected Audience, Attribution
Reporting, Shared Storage and fenced frames. Magnetite takes them away, so a
page finds none of them. Always, without a setting.

## A site kept apart

An isolated tab (`spaces.md`, "Isolated tabs") has a profile of its own:
whatever a site sets there is seen in that tab only, and forgotten with it
unless its data is kept.

## Fingerprinting

A website can recognise a browser without storing anything, by what it
reads about it: how the computer draws a picture or renders a sound, how
many processor cores it has, which voices are installed. Chromium does
nothing against that. In the private space and in an isolated tab, where
a site is meant not to know the browser again, Magnetite does:

- What a site reads back from a canvas (2D and WebGL) and from rendered
  audio is changed a little, too little to see or hear. The change is
  fixed for one website, one profile and one run of Magnetite and different
  for every other, so the same site gets another picture in another
  isolated tab, after a restart, and from another site's pages. The same
  content reads back the same every time, whole or in parts. Areas of one
  colour stay exact.
- The number of processor cores is told as 2, 4 or 8, the memory as 8 GB at
  most, the graphics chip not at all.
- The battery reads as that of a computer without one, the keyboard layout
  cannot be read, and of the installed voices only the system's default
  ones are listed.

It needs no setting: it follows the profile. The other profiles read
everything as it is. In a protected profile, canvas and audio are changed
for websites only, not for Magnetite's own pages and extensions' pages
(what an extension puts into a website as a frame is changed like the
website); the other points count for every page of the profile. A picture
saved or copied from a canvas with the page's menu is the unchanged one.
A profile's pages in the system's own web engine (`protected-video.md`)
are not changed at all.

What it is good for: a script that takes these values as it reads them,
as the fingerprinting scripts in use do, learns little about the computer
from them. What is listed as not covered below it reads as before. A
script written against this protection can still get behind the change,
for one by enlarging a drawing before it reads it, or by comparing many
drawings; no change that leaves a picture usable prevents that. An
isolated tab that is kept gets a new change with every start of
Magnetite, like the private space.

Not covered: installed fonts, the sizes of text and elements, the screen's
size, what the browser tells a server that asks about it (client hints),
WebGPU, a few rarer ways to read a drawing back (a WebGL 2 pixel buffer, a
video frame of a canvas) or a sound (an analyser's byte data, a script
processor). A worker shared between tabs counts as its own website, so an
embedded site that uses one reads the same change under every website of
the profile. A site that draws exact data into a canvas and reads it back
(a picture editor, a calculation in WebGL) gets it a step off in a
protected profile.

Needs Magnetite's CEF with the change `fingerprint-protection`
(`magnetite-patches.txt`); with another CEF nothing is changed.
`tools/fingerprint/probe.mjs` shows what a site reads in each profile.

## Not built yet

- Clearing the storage an embedded site keeps for a website when its last
  tab closes.
- Fingerprinting protection in the other profiles, with a switch for one
  site, and for what is listed as not covered above.

Code: `crates/engine/src/cookies.rs`, `crates/engine/src/cookie_sites.rs`
(`crates/app/src/app/cookie_sites.rs`, `crates/ui/web/src/CookieBar.tsx`),
`crates/engine/src/trackers.rs`
(the list: `crates/core/src/links.rs`), `crates/engine/src/direct.rs`,
`crates/engine/src/fingerprint.rs`,
`crates/engine/src/cef_app.rs` (`AD_INTERFACES`); the partitioning is Chromium's own
(`ThirdPartyStoragePartitioning`, the split HTTP cache and network state
partitioning, which Chrome's start-up turns on and CEF keeps).
