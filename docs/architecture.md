# A device contract for Retroflux Handheld

**Proposal, not shipped.** This is the target architecture for Linux handhelds.
[Protocol v1](device.md) and the [launch contract](../PLAN.md#6-environment-contract-exported-before-launchsh)
are what exist today. The [Brick trials](brick.md#standalone-card-trials)
are evidence for the design, not a new installer.

**Own the experience. Reuse good mechanisms.** Study stock firmware to learn
how the hardware works, not to decide how Retroflux should behave. A port is
successful when the same Handheld build logic can offer the right controls,
play a game and recover safely without knowing which vendor services exist.
It needn't be the same executable, driver or set of features on every device.

## The boundary

```text
retroflux                                      retroflux-boot

Shared frontend + player                       Boot / Apps launcher
  menus, overlays, game, saves                    selects verified profile and owner
           ↕                                      supplies launch context
Handheld Session + device client  ←──────────→ Device session
  app intent, activity, audio       commands     shared policy and state
  input and presentation            + events             ↕
                                               Model + firmware + launch-mode backend
                                                  kernel interfaces, native tools,
                                                  vendor services or our own drivers
```

**Handheld knows what the player is doing. Boot knows what the device can
safely do.** Neither can implement a safe sleep transition or audio handoff
alone. Keep the contract at that boundary, not at the level of shell commands.

| Concern | Retroflux app provides | Boot project provides |
| --- | --- | --- |
| Launch and exit | Present a frame, report readiness, confirm a destructive exit, run normal game teardown and return status | Select mode and payload, validate prerequisites, own update/rollback, return to caller or request shutdown |
| Settings | One Device screen, navigation, localized text, keyboard, confirmations, pending/error feedback | Supported operations, ranges/choices, applied values, persistence and change notifications |
| Input | Read the gamepad, map player controls, handle MENU and game START, report activity, clear held inputs | Decide ownership of system buttons and chords, interpret device shortcuts, suppress duplicate actions |
| Volume and output | Draw feedback, stop/reopen the app's audio stream and report success | Apply safe output-specific levels, mute, routing and hotplug policy; arbitrate between physical buttons and UI |
| Power | Know when play, saves, transitions and UI work can stop; pause and acknowledge; restore presentation | Classify power capabilities, own idle policy, coordinate sleep and wake, enforce safety constraints |
| Network and accessories | Render actions and results, collect credentials, map connected controllers | Wi-Fi/BlueZ operations, connection state, credential transport, reconnect policy and endpoint selection |
| Battery and display | Present battery, alerts and brightness feedback | Sample and interpret hardware, calibrate levels, protect safe startup and preserve independent emergency handling |

Keep **gameplay** in the app: cores, frame pacing, renderers, game input,
state slots, Save RAM/RTC, library, themes and UI size. Keep **device policy**
in this repo: one behavior for repeat, mute, idle, warning and restoration,
with platform-specific limits. A backend reports facts and performs operations;
it doesn't supply UI code, game paths or its own version of the settings menu.

## One surface, several implementations

Build the device session in Rust in **this repository**. Put the state machine
and validation in a hardware-independent library. Give it small backends per
capability, not a giant trait with dozens of dummy methods per model. For
example, both the Brick and V can use a BlueZ adapter while their power paths
remain unrelated. Use existing shell providers as adapters initially; replace
individual operations where timing, reliability or ownership warrants it.

Handheld sees a **snapshot, commands and events**. These are proposed semantics,
not new v1 verbs. The client maintains a local cache. Rendering reads memory;
it never runs `shmvar`, calls D-Bus, opens sysfs or waits for a command.

| Surface | Examples | Meaning |
| --- | --- | --- |
| Describe | display name, `volume`, `brightness`, `wifi.scan`, `power.sleep` | Stable IDs and typed capabilities, not vendor names or arbitrary commands |
| Snapshot | battery, current output, levels, association, active operations | Current confirmed state, availability and revision; unknown is not zero or off |
| Command | set level, adjust one step, scan, connect, request sleep | Intent with request ID; acceptance isn't completion |
| Result | applied, unavailable, busy, rejected, failed, outcome unknown | Correlated completion with confirmed state where applicable; no silent success |
| Event | level changed, output lost, battery warning, prepare for sleep, resumed | Unsolicited changes and time-sensitive requests, including while a game owns the screen |
| Host report | activity, prepare result, stream reopened, session closing | Facts only the app can know, not hardware instructions |

Keep the client interface small. For example, `snapshot()` borrows cached
state, `submit(intent)` returns a request ID or a local refusal without
blocking, `drain()` yields ordered updates and `report(fact)` sends host
observations. Device discovery, parsing, retries and subprocesses stay behind
that interface. The shared frontend sees only the resulting model and typed
intents; tests can drive it with no client process at all.

A control can be **absent**, **read-only**, **shortcut-only** or **adjustable**.
Availability is separate: a supported radio can be temporarily unavailable.
Show a hint for a verified shortcut, not an inert slider. Advertise dedicated
operations separately: Wi-Fi status doesn't imply join, and Bluetooth pairing
doesn't imply usable game audio. Keep power modes explicit: display blanking,
external sleep and coordinated suspend aren't interchangeable.

### Example: the same volume interaction on two devices

On a verified adjustable output, advertise a logical step range and current
index. The UI converts that range to a bar; the backend maps steps to safe
hardware values. Don't promise equal loudness per percent or expose raw gain.
Mute is distinct from an unknown level. An illustrative exchange:

```text
Device → Host   snapshot rev=18  volume=2/20  output=speaker  feedback=host
Host → Device   set #7 volume=3 output=speaker
Device → Host   applied #7 rev=19 volume=3 output=speaker
Device → Host   changed rev=20 volume=4 output=speaker source=button
```

The button and slider go through **one writer**. Render the latest revision
in the settings screen and in a transient overlay over the library, pause menu
or game. No polling loop on the frame path. If stock owns the overlay, advertise
`feedback=external` and don't draw a second one. If the V exposes only a
vendor shortcut, the same view shows the shortcut and never submits `set`.

Coalesce pending absolute slider targets, not lifecycle edges. Serialize writes
per control and route. Reject a speaker command if headphones have since
connected. On a timeout, refresh before retrying: the operation may have
succeeded. A late reply resolves its request but can't overwrite newer state.
Keep the last **confirmed** per-output value, not the last button press.

When moving from a vendor helper to our own implementation, change the
backend and ownership record, not this exchange. First establish where the
other writer stops, including across wake. If that can't be established,
keep delegating or expose only observations.

## How the projects connect

**Keep the process boundary; don't link the two workspaces together at
runtime.** Handheld should not need a checkout of `retroflux-boot` to build,
or a new build to change a firmware workaround. A library linked into the app
would put vendor dependencies and process lifetime in the emulator. A global
daemon would add installation, discovery and shutdown problems. Instead:

1. Keep the existing `--device` contract, including `RETROFLUX_DEVICE`,
   `RETROFLUX_STORAGE` and optional `RETROFLUX_READY`. A proposed launcher
   hint `RETROFLUX_ON_EXIT=return|poweroff` tells the host what normal exit
   means **even when device integration is absent**. It grants no power
   authority. Shell still owns the actual outcome. Never infer mode from
   `--device`, the model, presence of a readiness marker or a process list.
2. For participating packages, the launcher explicitly selects `apps` or
   `standalone` via a new `RETROFLUX_DEVICE_SESSION` hint. Handheld starts
   one adjacent `retroflux-device-session` child with private stdin/stdout
   pipes once per frontend lifetime, not per game. No PATH lookup, shell
   evaluation, listening socket or persistent installation. The child checks
   the packaged profile against actual hardware and mode; a hint alone
   never authorizes a write. Missing opt-in means no child. Leave `--local`,
   `--lessui`, desktop and mobile unchanged.
3. Use bounded newline-delimited JSON for the proposed **session protocol**.
   Negotiate a version and initial snapshot before commands. Define the wire
   schema and public example transcripts here; consume versioned fixtures
   in both repos. Keep the Rust host interface typed; JSON ends at the client.
   Treat unknown optional fields as additive, unknown operations as unsupported
   and incompatible versions as unavailable. Don't reinterpret v1 stdout as
   a stream. A boot-side adapter may invoke v1 tools off-thread with deadlines.
4. Service I/O on a worker. Wake the host event loop for pending events, even
   when inactive. Bound queues and messages; coalesce replaceable samples,
   reserve capacity for lifecycle and loss events. A scan or pairing operation
   must not delay a Power response. Scope revisions and IDs to a session;
   on gaps discard stale deltas and request a fresh snapshot. No automatic
   replay of writes or destructive actions after disconnect.
5. Close pipes, cancel outstanding work and reap owned children on shutdown.
   EOF in either direction must release resources. Apply bounded deadlines
   to helper process groups, never kill by name or stop an inherited service.
   Send diagnostics to stderr; never log secrets, pass them in argv, store
   them in fixtures or echo them in results. Don't pass private pipes to
   unrelated children. Treat the card payload as trusted code, not a sandbox.

**Why a session at all?** The existing one-shot `retroflux-device` v1 is
adequate for occasional queries and settings experiments. Keep it usable for
that. A button changing the current level, a disappearing audio endpoint and
a request to pause *before* suspend need notifications and an acknowledgement
path. They should not require a process per frame or an indefinitely running
shell loop. `shui` stays a one-shot boot UI, never the event broker.

**Failure boundary:** the companion is optional for play, never the only
thermal, battery or forced-shutdown protection. No handshake may delay the
first presentation. On loss, drop pending authority, clear stale controls,
keep the last safe output or stay muted and continue where safe. If already
preparing for sleep, remain paused and surface a recovery action, not an
assumed wake. Never place safety-critical boot work in an optional child.
Where safety depends on a verified independent owner, establish it before
launch and keep it through updates, crashes and teardown. If that's impossible,
refuse standalone support. Don't fall through to a second UI mid-session.

## What changes in Retroflux

Integration points below refer to the sibling `retroflux` checkout at `efa1540`.
They describe work to do, not dependencies to add to the boot build.

1. **One host adapter.** In `apps/retroflux-handheld`, attach a device client
   to the shared `Session` in `src/lib.rs`. Supply a no-device implementation
   and a scripted fake. Today's `set_battery_reader` takes a plain function
   pointer. Let the frontend accept a pushed battery value or a stateful
   reader instead of adding a global for the device cache. Retain the Linux
   fallback without a provider. Both SDL2 `src/host.rs` and the Miyoo loop
   should drain the same semantic events; only wake transport, presentation
   and low-level I/O differ.
2. **One optional UI model.** Extend the shared frontend's `Application`
   request/event boundary with device intents and state updates. Inject the
   model only on participating hosts. Expose Settings → Device from the
   library and pause UI; retain selection by ID through refreshes. The host
   must handle more than `Request::Launch`. The frontend owns drawing and
   focus, including overlay expiry/redraw over a retained game frame. No
   firmware strings, JSON, process handling or device-specific menus there.
3. **Separate system and game input.** Keep SDL/evdev decoding, device build
   profiles, joypad mappings and rendering quirks in thin host adapters where
   necessary. Forward semantic system key edges only for host-delivered
   shortcuts the device session explicitly owns. A backend that reads the
   same key directly must not also receive forwarded edges. Preserve START
   for the game. Resolve MENU chords before Back; cancel pending MENU on a
   consumed chord. At the library root, confirm a power-off exit, not an
   ordinary return to a launcher. Never issue `poweroff` from the frontend.
4. **Expose lifecycle completion.** Add a way for the host to inhibit play
   independently of SDL focus, request a worker checkpoint, observe pending
   writes and errors, and quiesce/reopen its playback stream. The existing
   `Activity`, input reset, save machinery and `Application::shutdown` are
   building blocks, not a suspend acknowledgement. Keep core access on the
   owning worker. Don't make the boot project parse or write a save.
5. **Report only what policy needs.** Supply interaction/activity and busy
   transitions, not raw gameplay or a per-frame heartbeat. Report route
   readiness or failure after the actual audio owner switches streams. For
   example, on Bluetooth loss the backend establishes a safe fallback level
   before the app enables speakers. If live switching isn't supported, offer
   next-launch selection only; changing a child's environment can't reroute
   an already open stream.

A new handheld may still need a build target, storage profile, controller
mapping or graphics/audio driver. It should **not** need a new library screen,
volume state machine, network menu, sleep UX or emulator save policy.

## Power is a negotiated transition

There are three independent facts: who receives the physical button, who may
request kernel suspend, and whether the app can prepare **before** it happens.
A working `mem` interface proves none of the button or coordination behavior.

**Externally managed:** retain the vendor handler. A reliable screen-off or
wake notification may inhibit play and trigger recovery, but it is an
observation, not a veto. Never claim save-before-sleep, start a second idle
timer or send another suspend request. A short blank/unblank with no kernel
sleep must also recover. With no reliable notification, report that limit.

**Coordinated:** enable only after proving exclusive control and independent
emergency protection. One shared state machine handles a tap or idle timeout:

```text
Active → Preparing(ticket) → Quiescent → Sleeping → Restoring → Active
               └─ denied / timeout / failure → Cancelled → safe return
```

1. The device session checks ownership and inhibitors, stops accepting
   conflicting changes and sends `prepare(ticket, reason, deadline)`. An
   update is outside this session; never run an app sleep timer during one.
2. Handheld blocks new launches and input, preserves any manual pause,
   freezes emulation at a safe boundary and clears held controls. Drain
   outstanding writes and publish supported Save RAM/RTC checkpoints. A
   queued save or a logged publication warning is **not** success. A full
   save state isn't universally available or required for suspend-to-RAM.
   Quiesce audio and acknowledge `prepared(ticket)` only after completion.
   Return `busy` or `failed` for an unsafe transition, including a core or
   stream that cannot quiesce. Keep pumping lifecycle events while paused.
3. Only the matching, unexpired acknowledgement permits the backend to
   prepare hardware and request suspend once. No response, cancellation or
   a lost peer means no new suspend. Ignore duplicate/stale tickets. If
   preparation or suspend fails, unwind completed steps, notify the host and
   stay paused if restoration is uncertain. Never automatically retry sleep.
4. On wake, restore device prerequisites and safe levels, refresh state and
   notify the host. Handheld revalidates the surface and audio, clears stale
   button edges and repeat timers, and redraws. Wait for neutral input; don't
   turn the wake key into a new action. Resume only when all activity gates
   allow it. Preserve an existing pause; default to a paused game on wake.
   Networking recovers independently. A failed restore must offer a safe
   retry or exit instead of silently resuming.

In particular, `Session::sync_activity` and `Session::timeout` currently
construct `Activity::window(focused, true)`. Compose device inhibition with
focus, visibility and surface readiness for **both** scheduling and playback;
a focus event must not restart a sleeping game. Continue to process each edge.

Normal shutdown is different: ask the host to close via the existing game
teardown path, report failures and return through the launcher. Neither
hardware cutoffs nor forced termination promise a final save. Never defeat
an emergency shutdown to finish a checkpoint.

## How to port a device

For **each capability × model × firmware × launch mode**, record the observed
owner, safe range and units, persistence, timing, readback, failure behavior,
restoration and test evidence. Study stock and other projects, measure on
hardware, then choose one of: delegate, implement in our backend, observe only,
or omit. A successful shell command isn't proof of physical behavior.

| Evidence today | How the same surface should behave |
| --- | --- |
| [Brick Apps](brick.md#what-a-stock-apps-launch-inherits): stock helpers and overlay; `mem` observed in an earlier Apps run | Delegate existing controls; no second overlay or Power listener. Confirm the effect before advertising writes. |
| [Brick standalone](brick.md#standalone-card-trials): early hook skips setup; matching stock mixer state took two initialization steps and a volume request | Establish safe prerequisites before playback. Owner reports sleep/wake worked; verify the actual sleep stage and recovery before claiming coordination. |
| [RG40XX V Apps](rg40xxv.md#open-power-during-an-apps-session): vendor shortcuts, short Power tap ineffective, direct `mem` possible | Expose verified shortcuts or read-only state. Do not advertise coordinated sleep while hold/low-battery ownership is unresolved. This isn't evidence for the Plus. |
| [Mini Plus investigation](miyoo.md#power-button-and-sleep): no kernel suspend state advertised on the inspected system | Omit suspend. A verified display-off mode would be a different capability, not simulated deep sleep. |

Use one writer per control, including physical shortcuts. Where a vendor
service is the only safe writer, translate through it. Where Retroflux owns
persistence, store versioned, validated, atomically replaced device settings
under the model's `.userdata` outside the update swap. Never apply corrupt or
stale values, overwrite a newer schema on rollback, mirror private vendor
files or mix credentials with ordinary settings. Let the network stack hold
profiles and bonds. Neither a simulated backend nor a newer firmware inherits
hardware sign-off.

## Delivery and acceptance

1. **Prove the seam without changing hardware.** Specify versioned examples
   for discovery, one observation and one ordered update. Build a fake and a
   v1 read-only adapter here; use a fake client in Handheld. Deliver the same
   battery and connection view on Brick and V, including absent, old, slow,
   malformed and disconnected helpers. No startup wait or frame-loop I/O.
2. **One end-to-end write.** Test a reversible level change with the same UI
   under a simulated full backend, Brick delegation and V shortcut-only mode.
   Exercise rapid repeats, external changes, route loss, timeout after apply,
   duplicate feedback and relaunch. Confirm actual sound or brightness, not
   just a JSON value. Don't enable unverified writes by default.
3. **Prove lifecycle independently.** Drive a fake clock and scripted backend
   through blank-only, focus races, manual pause, failed save publication,
   blocked audio, late acknowledgement, helper death, duplicate wake and
   interrupted shutdown. Assert no frames advance while inhibited, no lost
   pause, no second suspend and no partial save reported as complete. Then
   perform [attended tests](brick.md#next-attended-power-checks) per mode.
4. **Grow by capability, not by firmware fork.** Add network and accessory
   workflows as operations become verifiable. Exercise packaging, optional
   helper loss, version skew and rollback in the existing sandbox. Compare
   launch time, idle wakeups, battery drain and audible recovery against
   stock. Promote a port only after the [hardware gates](../PLAN.md#10-staged-hardware-plan).

The first deliverable is a read-only screen and a tested contract, **not** a
replacement power daemon. The test of the design is whether the second device
uses the same client and UI while honestly offering fewer capabilities.
