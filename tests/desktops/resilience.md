# Interruptions and long sessions

[Desktop test plan](README.md) · [System integration](system.md)

Use a disposable VM and a private session. Keep the control connection outside the interrupted environment. Never interrupt the host network, system services or another user’s session. Save a baseline frame, a known target click, audio counts and the peer session identifier.

## Network interruptions

**Required setup.** The app and local peer must share an isolated test network whose traffic you can interrupt without disturbing VM management. Use an independent control channel to queue a command at the peer. A local fault relay is required for transport selection, HTML substitution and packet impairment. The normal live peer has no switch for those conditions. Mark unsupported cases unverified.

1. Start with a successful control click. Interrupt traffic for 3, 20 and 90 seconds in separate trials. Queue one uniquely tagged click at a known target during each interruption. Restore the connection, then send a different control click. Record session ID, reconnect prompt, retries and acknowledgement times.
2. If the connection survives, confirm that no queued action executes twice. If it ends, restart once by hand. Confirm no old command executes in the new session. Check sound, decoded pictures and distinct target events independently.
3. Block UDP only within the test relay and offer a TCP candidate. Verify the negotiated transport and one received click, picture and sound. Return HTML for the local offer instead of a valid response. Restore the endpoint, click Retry and check for a new connection.
4. Add 200 ms each way and 5% random packet loss. Execute two commands. Count target events and decoded frames. Classify a receiver decoder failure separately from a sender failure. Numeric loopback cannot test DNS failure or an address change.
5. If an isolated app clock is available, advance its wall clock by one hour, then restore it. Leave the VM clock alone. Record continuity of the same session and one command in each direction.

## Desktop services

On Plasma, take a fresh baseline before every row. Save both the desktop view and the peer’s decoded image. Allow at least 90 seconds for a slow recovery and measure the actual time. Distinguish automatic recovery, recovery after Retry and a full process restart.

| Intervention | What to verify |
|---|---|
| End the session in Plasma’s sharing indicator | Both media streams stop and the indicator disappears. A deliberate retry can start again. |
| Restart the private shell, portal front end and KDE portal backend individually | Log the last old frame, first new frame, session change and one target click after recovery. |
| Restart the private PipeWire stack | Record both audio device discovery and screen capture. Retry once if off. Record time to a usable picture. |
| End a disposable KWin session | Verify the peer closes. Start a fresh desktop and check the initial off state. Keep this test last. |
| Start a second local recorder before and then after Othersky | Check decoded frames or buffer counts for both clients in each order. Stop the recorder after each trial. |
| Open another app’s permission dialog or overlay a target | Follow [Permission dialogs](screens.md#permission-dialogs). |

## Audio recovery

Use a private PulseAudio or PipeWire server with two removable synthetic sources and sinks. Start with a known default and a separately selected headset. For Pulse-compatible servers, inspect routing from inside the test session.

```sh
pactl list short sources
pactl list short sinks
pactl list short source-outputs
pactl list short sink-inputs
```

1. Switch the default during synthetic speech. Include 44.1 kHz stereo and a mono virtual headset. Remove the chosen microphone, then the speaker, one at a time. Match the stream to its remaining device. Check the saved preference, device list and live status separately.
2. Remove the final microphone with its page open. Check the missing-device label with the pointer over the cloud. Add it again. Verify the source ID and Listening state without reopening settings. Repeat from a cold start without a microphone.
3. Remove the output used for computer sound. Verify it never becomes an extra microphone capture. Return the output and check that sound uses the intended sink.
4. Restart only the private audio server. Record whether the session stays up or needs a click. Repeat an unplug after recovery. Quit and verify the test app’s audio helpers exited. Packet counts alone cannot prove which source was recorded.

## Long sessions

Use one Xfce process, a silent audio server, a stable test window and the [nine-point grid](../../.agents/skills/verify-othersky/features/skydive-at-work.md). Measure elapsed time with a monotonic clock. Schedule one click every two minutes during active periods, rotating through the nine targets. Keep settings clear of the target when clicking.

| Elapsed time | Action | Expected tasks |
|---|---|---:|
| 0 to 2 hours | Share, beginning at minute zero | 60 |
| 2 to 2½ hours | Stop sharing and leave the cloud idle | 0 |
| 2½ to 8 hours | Restart sharing and resume the schedule | 165 |

Open and close settings eight times and move the cloud seven times across the active periods. Record the latest frame age for each task. Every five minutes, including both endpoints, sample CPU time, RSS, proportional memory, open descriptors, threads and log size for the app and its children.

**Acceptance.** Require 225 distinct tasks and exactly one matching target press per task, 97 resource samples, two planned sessions and no hangs, crashes or unplanned connections. Report resource trends separately by phase. A missing sample leaves resource coverage partial. Stop the session and collect the report.
