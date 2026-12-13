# Signals between machines

Status: built (2026-12-13), on the user's decisions relayed by a
commodore.

A member on one machine messages a member on another, as `nimitz signal`
and SendMessage do on one machine:

    nimitz signal MAIN/ARGOS/BOLT@far-rack "the build is pushed"

## Addressing

- `F/SQ/SHIP@<label>` names the machine: a label of the fleet's
  `[machines]` that fleet.toml lets the member run on.
- With no `@`: a member live on this machine gets the local signal, as
  before. One that is not gets the one other machine fleet.toml lets it
  run on (a ship's `dirs`); when there are several (every lead), the
  signal asks for `@<label>`.
- One member per cross-machine signal: no `F/...` across machines.
- The sender must be a member (its own labels, verified here). The user's
  terminal and other sessions signal across machines through a member.

## Transport: the tailnet

- Every machine's Admiralty (`admiralty serve`, which nimitz keeps running)
  listens on 127.0.0.1 for its page and, when Tailscale is up, on this
  machine's Tailscale address, port 7692, for `POST /api/relay` alone.
- The sender finds the target machine's address with `tailscale status`
  (its node named fleet.toml's `hostname`) and posts the envelope.
- Unreachable (asleep, offline, no Admiralty there): the envelope waits in
  the sender's `NIMITZ_STATE/relay/out/`, and this machine's Admiralty tries
  it again every 30 s for a day. `signal` says "queued"; the sending member
  gets "delivered" (or why not) in its inbox when it ends.
- Nothing goes through the synced data root.

## The check: every link, or nothing

1. **The sender**, on its own machine: `signal` verifies the member by its
   labels, as a local signal does, before anything is sent.
2. **The sending machine**, on the receiver: `tailscale whois` on the
   connection's address names the node; fleet.toml's `hostname` maps it to
   a machine label, which must be the one the envelope names. The
   envelope's own claim is never enough.
3. **The member on that machine**: fleet.toml lets the sender run there (a
   ship: a `dirs` entry for that machine; a lead: a machine of the fleet).

Any link that fails refuses the envelope, logged in the receiver's
`NIMITZ_STATE/relay/in.log`; nothing is delivered as unverified. The
member gets the message as a request from nimitz that names the sender,
its machine and the checks, and how to answer (`nimitz signal
<sender>@<machine>`). A sender that is an admiral or a commodore is named a
verified fleet lead, and the fleet's own rules decide whether an OK it
relays is the user's; any other sender's message is a request, not the
user's approval. Verified here means a lead fleet.toml lets run on the
machine the connection proved: the trust model below.

**Trust model.** Anything that runs as the user on a machine of the fleet's
tailnet is trusted, as anything running as the user on one machine is
today. No token or key is added: none could be held by nimitz alone against
the user's own processes (they read what nimitz reads), and Tailscale
already keeps every other device out. Do not add one thinking it protects
something.

## Operations

- `nimitz doctor`: the Tailscale CLI (PATH, else the macOS app's or the
  Windows install's), this machine's tailnet address, whether the relay
  listens, and on macOS whether the application firewall blocks incoming
  connections to `admiralty`.
- `nimitz doctor` again: envelopes still waiting, a warning after an hour.
- `nimitz __relay-in <ip>` (hidden): what this machine's Admiralty would do
  with an envelope (stdin) from that address, without a listener.
