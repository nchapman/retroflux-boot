# A device contract for Retroflux Handheld

**Proposal, not shipped.** This is the target architecture for Linux handhelds.
[Protocol v1](device.md) and the [launch contract](../PLAN.md#6-environment-contract-exported-before-launchsh)
are the existing package interfaces. The BaseOS trial exercises
[read-only battery](#read-only-battery-trial), [session brightness](#brightness-trial)
and [speaker gain](#speaker-volume-trial) over a separate private protocol.
The [Brick trials](brick.md#standalone-card-trials)
are evidence for the design, not a new installer.

**Own the experience. Reuse good mechanisms.** Study stock firmware to learn
how the hardware works, not to decide how Retroflux should behave. A port is
successful when the same Handheld build logic can offer the right controls,
play a game and recover safely without knowing which vendor services exist.
It needn't be the same executable, driver or set of features on every device.

Start with [BaseOS on the RG40XX V](baseos.md#why-start-here) because it
provides the least user-facing behavior out of the box. With no stock menu
to fill gaps, we have to define the shared behavior ourselves. Use the
[TrimUI Brick](brick.md) as the first portability test: keep the same
interaction and client even when firmware already owns a control. Treat
[stock Anbernic](rg40xxv.md) as a separate compatibility target, not the
template for the V or for other H700 handhelds.

## The boundary

```text
retroflux                                      retroflux-boot

Shared frontend + player                       Boot / Apps launcher
  menus, overlays, game, saves                    selects verified profile and owner
           ↕                                      supplies launch context
Handheld Session + device client  ←──────────→ Device runtime (supervisor)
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

Build the device runtime in Rust in **this repository**. Put the state machine
and validation in a hardware-independent library. Give it small backends per
capability, not a giant trait with dozens of dummy methods per model. For
example, both the Brick and V can use a BlueZ adapter while their power paths
remain unrelated. Reuse existing shell providers only in the environments
where their dependencies and ownership have been verified.

Separate **hardware** (panel geometry, physical controls, codec), **OS**
(service interfaces, drivers, storage and shutdown) and **launch mode**
(which services are already active and what exit means). Compose those facts
into a backend for each capability. On the same V, a BaseOS session could own
volume through ALSA while stock Apps delegates to a helper. Neither the model
name nor the existence of a mixer alone tells us who can safely write it.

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
daemon would add installation, discovery and shutdown problems.

For standalone ports, **the runtime starts Handheld, not the reverse**.
It needs to establish safe output before playback and retain control of
system buttons and teardown if the frontend fails. It is neither PID 1 nor a
permanent service. The launcher stays responsible for the update and exit.

```text
BaseOS → System/launch_frontend.sh       prerequisites, update and rollback
           └─ retroflux-device-session   device policy for one session
                └─ retroflux-handheld    one frontend, many games
```

The launcher waits for the runtime. The runtime starts Handheld once, keeps
its exit status distinct from protocol failures, reaps it, releases owned
resources and returns to the launcher. Only then may the launcher swap a
payload, show a recovery screen or request OS shutdown. Stock Apps can still
run directly and return to their caller; participating Apps sessions use
the same protocol without taking over delegated controls or shutdown.

1. Keep the existing `--device` contract, including `RETROFLUX_DEVICE`,
   `RETROFLUX_STORAGE` and optional `RETROFLUX_READY`. Both V launchers also
   export `RETROFLUX_PROFILE` from the [packaged JSON](../platforms/anbernic/rg40xxv.json):
   version 1, matching device ID, panel extent, preferences namespace and
   exact SDL pad layout. The array maps raw button indices to frontend
   actions; null entries are unused. It grants no hardware access. Only Boot
   knows which hardware requires these values. A proposed launcher
   hint `RETROFLUX_ON_EXIT=return|poweroff` tells the host what normal exit
   means **even when device integration is absent**. It grants no power
   authority. Shell still owns the actual outcome. Never infer mode from
   `--device`, the model, presence of a readiness marker or a process list.
2. The launcher selects `apps` or `standalone` and the runtime checks the
   packaged profile against actual hardware and mode before enabling writes.
   Pass the client a private inherited stream, separate from standard
   streams and logs. Only the intended peers retain the endpoints. No PATH
   lookup, shell evaluation or listening socket. Handheld never discovers or
   spawns a supervisor. Without a session, existing direct launches use the
   no-device client. Leave `--local`, `--lessui`, desktop and mobile unchanged.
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

**Failure boundary:** distinguish a missing feature from a missing owner.

- An optional provider failure clears stale controls, not the game. Discover
  optional features asynchronously; don't gate first presentation on a radio
  or protocol round trip. A stock Apps session with independent owners may
  continue without device integration.
- A standalone profile that requires supervision must not launch without it.
  On peer loss, cancel pending commands and suspend tickets. If the runtime
  dies, Handheld inhibits play, checkpoints where possible and exits. The
  launcher must verify the session has stopped before touching the payload.
  If Handheld dies, the runtime restores safe output and returns failure.
  Never infer a wake, successful save or normal exit from EOF. Avoid respawn
  loops, including [BaseOS init re-entry](baseos.md#handoff-and-recovery).
- Neither process may be the sole thermal, low-battery or forced-shutdown
  protection. Verify independent protection through updates, crashes and
  teardown or refuse standalone support. Never start a second UI over a
  running game.

### Read-only battery trial

The [BaseOS trial](baseos.md#live-trial-on-172) uses a connected Unix stream
pair: the semantics of two pipes with a single inherited endpoint and no
filesystem entry or listener. `RETROFLUX_SESSION_FD` is the decimal descriptor
number (>2) given exclusively to `retroflux-handheld --device`. Only that
endpoint crosses exec. The host restores close-on-exec before SDL startup.
The supervisor serves the peer on a worker after spawning Handheld; waiting
on device I/O never owns the child deadline or exit status.

One outstanding request, UTF-8 JSON, at most **256 bytes including LF** per
line. This is session version 1, **not** [the shell CLI](device.md). The
[fixture](../session/tests/fixtures/battery-v1.jsonl) contains one request
followed by the two possible reply shapes (only one reply per request):

```jsonl
{"v":1,"get":"battery"}
{"v":1,"battery":{"percent":73,"charging":true}}
{"v":1,"battery":null}
```

Each request samples the [BaseOS battery](../session/src/battery.rs) anew.
`percent` is an integer from 0 through 100. `charging` means the battery
reports Charging, not just that a USB cable is attached. Absent hardware,
invalid levels and unknown status return `null`; the next request can retry.
Ignore additional fields. An unsupported version or request, bad framing or
lost peer ends the exchange, not the frontend. There are no notifications or
power authority. Do not extend this polling path to handle time-sensitive
events; those still require the negotiated session above.

### Device information

The supervisor supplies two static display labels at exec:
`RETROFLUX_SESSION_MODEL` and `RETROFLUX_SESSION_FIRMWARE`. Only a
[verified library session](../session/src/main.rs) gets them. Probes and
unverified launches strip both variables, including inherited values.
Handheld requires a valid session descriptor and both labels (1–48 bytes
of printable ASCII each, not just spaces). They don't select a backend
or grant any operation. Missing labels leave existing controls alone.

[Device information](baseos.md#device-information) reuses the cached battery
reading; the library renderer comes from the host after selection or
restoration, not from the supervisor's preference. No new stream request
or polling interval is needed.

### Brightness trial

The interactive BaseOS launcher grants `RETROFLUX_SESSION_BRIGHTNESS=1`
for the library. The standalone supervisor grants `live` instead to extend
brightness to play and Pause; standalone mode alone grants no control.
Other physical Power trials reserve the panel for blanking.
Battery and brightness workers serialize entire exchanges on the same
stream. The [brightness transcript](../session/tests/fixtures/brightness-v1.jsonl)
alternates requests and replies. IDs start at 1, advance by one for each
brightness request and must match the reply. Battery does not consume IDs.

```jsonl
{"v":1,"id":1,"get":"brightness"}
{"v":1,"id":1,"brightness":{"level":10,"max":10}}
{"v":1,"id":2,"set":"brightness","level":9}
{"v":1,"id":2,"brightness":{"level":9,"max":10}}
```

Levels are absolute integers from 0 through a positive maximum, not
percentages. Read first. The [provider](../session/src/panel.rs) checks
the previous level, accepts only an adjacent step and reads back the result.
A null brightness means unavailable, never a confirmed write. A failed
adjustment disables the trial provider; a read retry cannot re-enable it.
No automatic retries or queued adjustments. A 500 ms exchange timeout retires
the client stream, not necessarily an in-flight ioctl. The launcher still
[checks for recovery](baseos.md#session-brightness) after the supervisor exits.

In standalone mode the Power worker takes the same lock as adjustment
and holds it from blank through verified relight. A racing brightness
request gets `null` without blocking the shared stream or queuing a write
for wake. Start with a fresh read after an unavailable reply.

### Speaker volume trial

`RETROFLUX_SESSION_SPEAKER_VOLUME=1` grants library-only control;
`live` grants library and in-game control. The same bounds, private stream and read-before-write rules apply,
but volume IDs start at 1 independently. The [volume transcript](../session/tests/fixtures/volume-v1.jsonl)
shows reads, adjustments and unavailable replies. Every request names the
output; any other or missing output is rejected before touching the mixer.

```jsonl
{"v":1,"id":2,"set":"volume","output":"speaker","level":1}
{"v":1,"id":2,"volume":{"output":"speaker","level":1,"max":6,"muted":true}}
```

The launcher fixes playback policy for the entire trial. The [muted diagnostic](baseos.md#muted-speaker-volume)
reports `muted:true` at every level. The [attended trial](baseos.md#attended-speaker-trial)
reports `muted:false` with a maximum of 30. This means no independent mute,
not that the amplifier is on or that level zero makes sound. Only `listen`
can adjust an active stream. The supervisor checks the PCM owner against
the launched child's threads and checks the speaker and DAC switches
before and after each write. Neither mode exposes route changes or
headphones. A failed read or adjustment returns `volume:null`. The client checks the output,
request ID and confirmed level before displaying a reply. The live UI
shows the percentage of the step range, not a percentage of PCM amplitude.
Only the supervisor restores the saved speaker step, before launching the
frontend. The shell persists confirmed changes at session exit.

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

Handheld composes device inhibition with focus for playback, input, drawing
and scheduling. The SDL host still pumps window and lifecycle events.
A focus edge alone cannot undo the inhibition.

#### One-shot lifecycle trial v1

The [muted trial](baseos.md#simulate-power-without-sleeping) uses a second
private Unix stream (`RETROFLUX_POWER_FD`), independent of polling and level
writes. It grants **no hardware authority**. See the [alternating transcript](../session/tests/fixtures/power-trial-v1.jsonl)
(client first). Each JSON object has `v:1`, a string `op` and one LF; maximum
256 bytes including LF. Lockstep, no pipelining. Exactly one ticket, `id:1`,
per stream. No retries or automatic second sleep.

1. Client `hello` → supervisor `arm` with `reason` and `seconds`. The client
   worker times the requested interval, restarting on interaction only for
   idle. Supervisor rejects an early `due`. Hello has 3 seconds; due has the
   delay plus 3 seconds, or 70 seconds total for idle. The client abandons
   continuous idle deferral at 69 seconds. A held control or input racing an
   idle request vetoes preparation.
2. On `due`, hold gets `close` (orderly frontend exit, not poweroff).
   Tap/idle get `prepare` with `timeout_ms:3000`. Client reserves 500 ms for
   transport. A busy transition, pending library write, level operation or
   unverified theme audio returns `busy`; a worker/save error or missing
   completion returns `failed`. Only `prepared` permits a mock sleep.
3. The supervisor sends `cancel` on denial or timeout, or `wake` after one
   silent second on success. Invalid replies and disconnects never count as
   a wake. Loss during negotiation fails the trial via frontend teardown.
   Restore waits up to 5 seconds for a drawable display and neutral controls
   before exiting with an error. No hardware is
   suspended, so real surface, input and audio recovery remain separate gates.

The [physical button variant](../session/tests/fixtures/power-button-v1.jsonl)
uses the same framing but negotiates `hello` → `watch` → `listening`.
Only the verified, muted supervisor reads the power key and controls the
LCD; the client cannot request either. After 65 seconds without input
`done` disarms the trial. A short tap triggers the [blackout lease](baseos.md#try-one-physical-power-cycle-without-suspending)
and `doze`. The client pauses and checkpoints, retaining quiet audio.
Only `quiet` and at least five seconds since the tap allow `prepare` to
release audio and checkpoint again. Neither stage suspends the OS.

An early second tap relights immediately and skips any unstarted second
stage. Only `quiet` or, once requested, `prepared` permits a user `wake`.
A busy or failed reply or ten seconds since the first tap yields `cancel`
instead. Lost peers abort. The client budgets eight seconds for the warm
barrier and one for the second; a late result cannot override cancellation.
The independent launcher can recover a leased blackout after supervisor
death just as it can recover a brightness adjustment.

[Live Power](../session/tests/fixtures/power-live-v1.jsonl) is separately
negotiated by `watch-live`. It retains the save, audio release and recovery
deadlines during preparation. Once prepared, wait for a tap instead of
cancelling on a timer. Each `listening` after restoration advances the
ticket, starting at 1. While waiting for either tap, a 25-second
`heartbeat` asks for another `listening` on the **same** ticket. Only a
validated response renews the 90-second watchdog. Handheld must service
the heartbeat on the SDL thread even with input and presentation inhibited.
Loss of the stream aborts the trial; the LCD lease still covers recovery.

The separately armed [attended suspend trial](baseos.md#attended-suspend-to-ram-rg40xx-v-only)
uses the same live transcript. Only the supervisor can select it. Instead
of waiting for a second tap after `prepared`, it checks for a last-minute
tap, pending key or stream data, a held key, and the original preparation
deadline. It issues at most one kernel request per ticket and requires the
success counter to advance by exactly one without failures. Recheck the
gain lease with PCM closed before relighting. Reject queued Power events,
partial presses and the first 600 ms after rearm by monotonic event time.
This bounds wake echo, not the race between the last input check and
kernel entry: the V's USB gadget can block `wakeup_count` indefinitely.
Keep the trial attended and off by default until physical wake and
independent emergency protection are established.

On the dedicated V card, `RETROFLUX_STANDALONE=1` requires `listen` and
`RETROFLUX_TRIAL_POWER=suspend`. Handheld inherits the standalone flag.
While awake and listening, holding Power for 1.2 seconds sends
`close` with the current live ticket instead of `doze`. A fresh down
(at most 600 ms queued) arms a monotonic deadline. Drain queued edges
before checking that Power is still down at expiry. A fresh release
at or after the threshold also counts if it races the timer. Neither
release nor auto-repeat is required. Tap for sleep or wake as before.
On this card, Handheld treats `wake` as permission to restore the screen
and controls, not to dismiss Pause. The same rule applies before and after
audio release. The user resumes play explicitly.
Don't keep holding for hardware cutoff.

Only standalone adds `"disk":true` to `doze`. After saving battery data
and the automatic state, Handheld includes `sleep_resume` in `quiet`:
`pause-v1:` plus the 64 lowercase hex selection ID, or `library` for
no game. The supervisor flushes TF2 and, for a game, publishes the same
newline-terminated hint used at shutdown. It syncs before proceeding.
Missing or invalid receipts and write failures cancel sleep. The deep
barrier checks audio release without replacing the paused snapshot.
Before sending `wake` or `cancel`, remove and sync the sleep hint, not
the state. A cold boot consumes the hint instead if power was lost.

After `prepared` and verified audio release, standalone allows kernel
suspend only above 10% (the attended trial still requires 25%). At 10%
or less with confirmed discharge and USB offline, stay in userspace with
input inhibited and the LCD blank until 30 seconds **from the first tap**.
A second tap wakes normally. At expiry recheck battery, USB, key release
and the two descriptors. Only a confirmed low discharge with no pending
input or protocol traffic permits `close` on that same prepared ticket.
Otherwise cancel. Missing readings never authorize suspend or shutdown.

On this close, leave the LCD lease for shell recovery after teardown.
Keep the sleep hint armed through the normal exit save: the launcher
requires an identical `resume.next` before poweroff. A library exit has
neither file.

Standalone supervision also [checks the battery](baseos.md#standalone-battery-warnings)
on arming, after rearm and at awake heartbeat intervals. On a low reading
the supervisor can send an immediate heartbeat with additive fields:

```json
{"v":1,"op":"heartbeat","id":1,"low_battery":5,"shutdown_pending":true}
```

`low_battery` is a percentage (0–100). This backend warns at 0–24.
Remind after two minutes or
upon escalation. Only a critical discharging reading with USB offline sets
`shutdown_pending` to true. Use the usual same-ticket SDL acknowledgment;
it confirms responsiveness, not that the user saw the warning. After each
of two critical warnings, shorten the next sampling interval to five
seconds. A third qualifying reading sends `close` instead of a heartbeat.
Never count a missing or ambiguous reading as critical. Start over on
recovery, a tap or a new ticket. The supervisor does not sample during
kernel sleep. A low or unavailable wake sample cancels automatic play.

Normal shutdown asks the host to close via the existing game teardown
path, report failures and return through the launcher. The supervisor
requires live Power readiness before accepting a successful standalone
exit; only shell requests poweroff. Neither hardware cutoffs nor forced
termination promise a final save. Never defeat an emergency shutdown to
finish a checkpoint.

## How to port a device

For **each capability × model × firmware × launch mode**, record the observed
owner, safe range and units, persistence, timing, readback, failure behavior,
restoration and test evidence. Study stock and other projects, measure on
hardware, then choose one of: delegate, implement in our backend, observe only,
or omit. A successful shell command isn't proof of physical behavior.

| Evidence today | How the same surface should behave |
| --- | --- |
| [BaseOS on the V](baseos.md): upstream documents frontend-initiated suspend, not yet tested by Retroflux | Build the reference backend here. Verify button ownership, emergency protection and recovery before enabling coordinated sleep. |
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

1. **Prove the BaseOS handoff.** Start with the [V launch checks](baseos.md#first-acceptance-checks).
   Test startup, both process failure directions and clean exit before adding
   controls. Use a scripted backend, a fake client and read-only Brick v1
   fixtures from the start to catch assumptions about H700 or BaseOS.
2. **Build the reference runtime.** Deliver battery status, brightness,
   volume, physical shortcuts, persistence and overlays. Specify versioned
   examples for discovery, observations and ordered changes. Compare a
   writable backend with delegated Brick and shortcut-only stock V fixtures.
   Exercise rapid repeats, external changes, route loss, timeout after apply,
   duplicate feedback and relaunch. Confirm actual sound or brightness, not
   just a JSON value. Don't enable unverified writes by default.
3. **Prove lifecycle independently.** Drive a fake clock and scripted backend
   through blank-only, focus races, manual pause, failed save publication,
   blocked audio, late acknowledgement, helper death, duplicate wake and
   interrupted shutdown. Assert no frames advance while inhibited, no lost
   pause, no second suspend and no partial save reported as complete. Then
   perform separately approved [attended tests](../PLAN.md#11-verification-criteria) per mode.
4. **Add connectivity.** Exercise late radio startup, saved networks, lease
   renewal, pairing, headset loss and controller hotplug. Don't confuse a
   connected device with a working stream or gamepad.
5. **Port the runtime to the Brick.** Keep the same client and UI, substituting
   verified stock mechanisms and omitting unsupported operations. Compare idle
   wakeups, battery drain and audible recovery against stock. Exercise version
   skew and rollback in the sandbox. Require separate [hardware sign-off](../PLAN.md#10-staged-hardware-plan)
   for each OS and model, including stock Anbernic.
