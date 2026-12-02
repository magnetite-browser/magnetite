# DNS

Where website addresses are looked up.

## The setting

Settings → Network → "Use the system's DNS". Off at first. Not synced:
networks differ from device to device.

While it is off, Magnetite looks up addresses as Chromium does by default:
with Chromium's own DNS client, which asks the system's DNS servers itself,
and with Secure DNS in Chromium's "automatic" mode, which switches to DNS
over HTTPS by itself where the system's DNS server is one that offers it.

While it is on, both are left out and every lookup goes to the system's
resolver, as in other apps. What the system does with names then counts
for Magnetite too: its cache, VPNs, the hosts file, resolvers for single
domains and DNS profiles.

- The switch counts at once: Chromium forgets the addresses it has looked
  up when it changes.
- Chromium keeps an address the system answered for up to a minute, and
  forgets them all whenever the network or the system's DNS settings
  change. It cannot be told not to keep them.
- Encrypted Client Hello is off while it is on: it needs the HTTPS records
  only Chromium's own lookups ask for.
- Both are settings of Chromium's whole program, not of a profile: every
  profile, the private space included, looks up the same way.
- Turning it off sets both back to Chromium's own values. Magnetite touches
  them only when the switch changes, so a Secure DNS mode chosen on
  Chromium's settings page (`chrome://settings/security`) stays while the
  switch is off. While it is on, Magnetite sets them again at every start.
- Should Chromium refuse the change, the switch goes back to where it was,
  what Chromium took of it is undone, and the hint says that Chromium did
  not take the change.

## Clearing the cache

Settings → Network → "Clear DNS cache" → "Clear now", with either choice
above. It forgets every address Chromium has looked up, in every profile
(the private space's too), and closes the HTTP/1 and HTTP/2 connections not
in use, so every site is looked up again when it next connects. The system's
own cache is left as it is.

- A connection in use, such as a download's, keeps the address it was made
  to until it closes: closing it would cancel the download.
- An HTTP/3 connection (QUIC) stays open too, until Chromium closes it after
  half a minute without use.

CEF has no call for this. Magnetite's CEF has one of its own
(`clear-host-caches.patch` in Magnetite's CEF), the same as "Clear host cache"
and "Flush socket pools" on `chrome://net-internals`, for every profile at
once. It works whatever Secure DNS is set to, also where a policy sets it.

With a CEF without that patch, the button changes the Secure DNS mode for a
moment instead and puts back the one that was there: Chromium empties its
caches whenever its DNS configuration changes. Connections stay open then,
and where Chromium keeps Secure DNS off whatever the mode (a Windows
computer joined to a domain, machine-wide browser policies) nothing changes
and the button cannot tell. It says "Not cleared" when Chromium refuses the
change.

## Not built yet

- A DNS over HTTPS server of the user's choice.

Code: `crates/engine/src/dns.rs`.
