# Hand-off between WoofMusic, WoofMusic Desktop and Woof Cloud

What each project needs so the music can be seen, controlled and moved between devices. WoofMusic's `docs/devices.md` is the protocol. It has the rules below, and both apps follow them.

## What people get

1. A device shows what another one plays, with previous, play or pause, next and **Play Here**.
2. **Play Here** goes on from the same song, second and queue. The other device pauses only once the song plays here.
3. The Devices list sends the music from this device to another one.
4. When no other device is connected, the last music played on one can still go on here.
5. History, badges and Recap count the plays of every device.

iOS stops an app that is in the background without playing, and only a push notification can wake it. The app has no push entitlement. So nothing can control an iPhone that has been paused in the background for more than about 30 seconds. Its music goes on elsewhere from the saved session.

## State

| | Plays (`play-sync.md`) | Live control (`devices.md`) | Rules below |
| --- | --- | --- | --- |
| Desktop | Done | Done | Done, not tried with an iPhone |
| iPhone | Written on `feature/plays-and-devices` (`5c82903`), never compiled | The same | The same |
| Woof Cloud | Needs no change | Deployed as version `4905104a`, according to its log. Not tried with the apps | The same |

## Rules

### 1. Every request gets its own answer

- `got` (`to`, `queue`): sent as soon as a device accepts a `queue`, with that message's id. The sender stops its 15 s wait and shows that the music is moving. 30 s after it sent the queue, it stops showing that.
- For a `take`, the `queue` that comes back has `re`: the id of the `take`. A `queue` without `re` is sent by someone from the other device. A `queue` with an unknown `re` is ignored, so a late answer can't start music that nobody waits for.
- `failed` has `re`: the id of the `take`, `queue` or `command` it answers. A `failed` is ignored if its `re` isn't the id of a message that this device sent in the last 90 s.
- `failed` has a new `reason`, `start`: the song couldn't start, or took over 25 s. Its `re` is the `queue`'s id. Both devices say that the music didn't move.

### 2. `playing` is repeated until it's answered

- A song starts when it really plays: it isn't loading, buffering or paused.
- `paused` (`to`, `queue`) answers each `playing`, even for a queue that this device doesn't remember.
- The device that gets a `queue` sends `playing` when its song starts. It sends it again every 3 s, and at once after it connects again, until `paused` comes or 60 s have passed. It doesn't stop if someone pauses or picks another song here: the music moved, so the other device must still pause.
- The sender remembers a queue for 90 s. The first `playing` pauses it if it plays that song, or the one that came right after it in its queue when it sent it: that one may have started by itself. Any other song goes on. Each later one only gets `paused` again: someone may have pressed play since.
- Each repeat is a new message with a new `id`.
- The 25 s limit to start doesn't change. Once the first `playing` is sent, the song goes on even if no `paused` comes.

### 3. The saved session

One blob, `woofmusic.session`, through the API that already exists (`/api/sync/blobs/woofmusic.session`). It's encrypted like `woofmusic.settings`, with its own key as the authenticated data.

```json
{
  "format": 1,
  "at": 1764430000123,
  "device": {"id": "…", "name": "Woof Phone", "kind": "phone"},
  "queue": {"songs": [], "index": 0, "position": 42.5, "shuffle": false, "repeat": false}
}
```

- `queue` is the one of a `queue` message, with the same limits. `at` is when the device was last in that state, in milliseconds since 1970.
- A device saves it when its music pauses or ends, when it goes to the background or closes, and when the song changes. While music plays, it saves at most once every 5 minutes. It saves nothing it didn't play: opening an app with a restored queue doesn't count.
- It isn't saved in Incognito, for a song from a file, or as a Listen Together guest.
- What's recorded gets the higher `at` of now and 1 ms after the latest session read or recorded, saved or not, unless that one is more than 5 minutes ahead. `at` is set when the state changes, not when it's saved, and stays the same if nothing changed.
- A saved `at` more than 5 minutes ahead of this device's clock counts as older, so it can be replaced.
- On a 409, the higher `at` stays. A device whose `at` is lower drops its own. Otherwise it tries again with the current version, at most 3 times. If a save fails without an answer, the device tries again when it's back online.
- A `format` above 1, or a blob that can't be opened, is left as it is and never replaced.
- A device reads it when it opens or comes to the front, when it connects, and when another device says `bye` or is gone.
- The bar offers it when all of these are true: it's from another device, that device isn't connected, no connected device is in the bar, nothing plays here, and `at` is less than 24 hours ago and not more than 5 minutes ahead. The bar shows the song, "Last played on <device>" and **Play Here**, and no other controls. Closing it hides that session until `at` changes.
- **Play Here** plays the saved queue from its position. It sends no `take`. Once the song plays, this device saves its own session, which takes the offer away on the others.
- If two devices take the same session while both are offline, both play. Nothing can prevent that.

### 4. Connections come back at once

- When the network comes back or changes, the app comes to the front, or the computer wakes up, the wait before the next try starts again at 0 s.
- An open connection is checked with `ping` at those moments. Without any answer for 5 s, it's closed and opened again.
- Each connection sends the device's id in the header `Woof-Device`.
- Woof Cloud closes the older socket of the same device and channel with code 4000. If an app gets a 4000 on the connection it still uses, another device has the same id, for example after a backup was restored. It makes a new id, waits 2 s and connects again.

Unknown types and fields are still ignored.

## Woof Cloud

Its log says that the live checks passed. `wrangler rollback` can't go back past the version that added the `LiveRelay` class: removing the relay takes another deploy.

- [x] Review the relay and bring it into the real folder.
- [x] Add `Woof-Device`: 1 to 64 letters, digits or dashes, else 400. A new socket closes the same device's older ones in that channel, and they don't count towards the 10. Without the header, nothing changes.
- [x] Keep the device's id with its socket, so it's still known after hibernation.
- [x] Never log the code, the frames or the device's id.
- [x] Test: the same device connecting again 11 times, two devices with different ids, two channels, the 11th device (429), a frame over 256 KB (1009), an unknown code (401), a deleted account (1008), and `pong` after hibernation.
- [x] Test that `woofmusic.session` can be saved, read, replaced and answered with a 409.
- [x] Check on the free plan how many requests, Durable Object requests and D1 writes 3 devices that play 8 hours a day would use.
- [x] Deploy **before** the apps.
- [x] After it: check the pages, sync and Flarestore, and two sockets with a test account that's deleted at the end.

## WoofMusic on iPhone

The work is on the branch `feature/plays-and-devices` (`5c82903`), on top of `release/1.7` (`3bcd03d`). Build 235 never started, because GitHub had no free Mac.

- [x] Review the work and bring it onto the current `release/1.7`, without losing uncommitted files.
- [x] Add the rules above to `docs/devices.md`.
- [ ] Compile and test what changed since `5c82903`. It's in `docs/devices.md` and the code, but not committed: the song right after the sent one is paused too, a session from a clock that's far ahead can be replaced, a new session is later than the latest one read or recorded, and one is saved at most every 5 minutes while music plays.
- [ ] Run `check_devices.py` with all its cases. It needs Swift.
- [ ] In the background, after the music stops, stay connected for as long as iOS gives time, up to 25 s. Commands and `take` still work. Save the session first, then say `bye`. Start this when the music stops, and end the background time in every case.
- [ ] Reset the wait before connecting when `NWPathMonitor` sees a new network, or the app comes to the front.
- [ ] Show a failed move when the app is opened again, if it was closed when it failed.
- [ ] Close these gaps:
  - The moved song ends while disconnected: the next one must not start, and the move fails.
  - A phone call interrupts the moved song: iOS must not resume it after the 25 s limit.
  - The limit comes just as a retry or a load starts the song: the song must stay paused.
- [ ] Check that a late `FILE_LOADED` of the song before can't count as the moved song's (`PlayerController.swift`).
- [ ] Compile it and run every script in `checks.yml`, with `check_player_surface.py`. None of the Swift parts has run yet.
- [ ] Ship play sync in the same build. Without it, History, badges and Recap can't count both devices.

## WoofMusic Desktop

- [x] Add the rules above.
- [x] Say that the music didn't move when the moved song ends while disconnected, and don't start the next one.
- [x] Reset the wait before connecting when the network comes back or the computer wakes up.
- [x] Test against the updated relay run locally, with a pretend phone that loses messages.
- [ ] Try it with a real iPhone, a real network change and a computer that sleeps, on Linux and Windows.

## Order

1. Woof Cloud deploys the relay. (Done)
2. The iPhone build and the desktop build can follow in any order.
3. The checks below are done together, with the same sync code and Google account on both.

## Checks

| Do this | It must do this |
| --- | --- |
| Play on the iPhone, look at the desktop | The bar shows the song within 2 s, and follows pause, seek and next |
| Press each button of the bar, on both sides | The other device does it within 1 s |
| Play Here, on both sides, with the screen on and locked | The music goes on within 2 s of its place. The other one pauses, and they never play together for more than 3 s |
| Send the music to the other device | The sender shows that it's moving, then pauses |
| Pause the iPhone, lock it, wait a minute, open the desktop | "Last played on" the iPhone. Play Here goes on from the same place |
| Close the desktop during a song, open the iPhone | The same, the other way round |
| Switch the iPhone from Wi-Fi to mobile data while it plays | It's back in the bar within 5 s, and only once |
| Put the computer to sleep and wake it | The same |
| Lose the connection right after Play Here starts the song | The other one pauses when the connection is back within 60 s |
| Move a song that can't play | Both devices say so. The first one goes on, and no other song starts |
| Get a phone call during a move | Only one device plays afterwards |
| Use Incognito, a song from a file, and Listen Together | Nothing is shared that shouldn't be, and each says why it can't move |
| Play a song on each device, open Recap on both | Both have the same minutes and songs |
