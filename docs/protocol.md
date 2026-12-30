# What we know about Skydive's messages

Written down from observing the service in December 2026. It is undocumented and can change at any time, so read this as what worked, not as a promise. Limits are ours unless the text says the service set them.

## Messages

### Drawing and text

These are command types inside ready updates except where explicitly standalone. The dispatcher takes the suffix after the final dot, so bare and qualified forms work. Parser support alone does not prove Skydive emits a particular alias. Live examples are in D:95–107.

|Type or field|Shape, limits and function|
|---|---|
|computer.ink, tool=text1|tool:s, text:s, points:P[], size?:n default 26, color?:s default primary. First point anchors, last seeds the next path. Nonblank, no NUL, ≤65,536 UTF-8 bytes in normal ink. Also suffix text1 with array points.|
|size, font size, width|Ink size must be >0 and ≤2×max(frame width,height). Frame width ≥900 pixels triggers 2/3 font scaling, then 1 to half the smaller frame dimension, with further fitting. No wire font_size or fontSize read anywhere in this path. width and style.width are shape fields, not alternate ink font sizes.|
|color|Trimmed, ASCII case-insensitive red, green, blue, yellow, orange, purple, pink, magenta, white, black, gray/grey, primary, secondary, #RRGGBB or #RRGGBBAA. Six-digit alpha .92. Unknown names use cyan-like (.15,.88,.95,.92). Missing ink uses primary. Background changes with luminance.|
|computer.ink, pen, pen2…pen7|tool defaults to pen. Bare or dotted pen variants work directly. points:P[] nonempty, size?:n default 5 with same bounds, color as above. Independent tool cursors. Single-point dots and round paths. Unknown ink tools fail.|
|points, P|Each P is "x,y", [x,y] or {x,y}. Axis n, numeric s, {absolute:n or numeric s} or {relative:n or numeric s}. Signed bare strings are deltas, negative numbers absolute. Relative requires prior point, including across commands per tool. Finite resolved magnitude ≤1,000,000. No explicit point count cap found.|
|computer.ink, bg|The colour behind words. `gesture:"text"` paints the answer that is there. `gesture:"on"` with a colour and later `gesture:"off"` stand around the words that get it. Points are empty. Seen live on 28 December 2026.|
|eraser|tool or suffix, same points and size as pen. Clears intersecting ink pixels including card background and prior raster, leaves separate shapes intact. A hit on replies can signal speech clear.|
|annotations.clear|Standalone event or batched command. Any command ending in clear also works, including drawing.clear, computer.clear and computer.annotations.clear. No payload. Reset raster, cards, shape list and tool origins. Only batched commands receive results.|
|@label prefix and inferred diagram text|Exact leading "@label " in text1. Upstream X11 infers short labels inside intact closed pen rectangles, preferring innermost, then newest. Centres ≤2 lines, minimum fitted 12. Explicit callouts use 17 scaled, one line ≤480 scaled. Invalid placement or long content falls back to floating text.|
|Math in text|No special event. Inline backslash parentheses or single dollars, display backslash brackets or double dollars. Escape and backtick handling, currency safeguards, literal fallback. 64 attempts including failures, 2,048 source bytes per formula, extent guard 400, scale 1.2. Paragraph direction and formula slots matter.|
|label, text1 without array points, annotation.text, annotations.text, drawing.text|at:P or origin:P or top-level x,y. First s among label,title,text,label_text. size:n default 22, floor 1. Only those exact dotted text aliases draw. computer.text types.|
|Shape styles and replacement|First string in style.color, style.stroke, style.fill, color, stroke, fill, tint, default cyan. First n in style.width, stroke_width, width if height null/absent, default 4 clamped 2–512. Non-null drawing_id:any JSON replaces matching shape. Validate before retaining, FIFO 200.|
|box, rect, fill, platter|origin:P plus size:{width,height} or point pair, or from:P and to:P (relative allowed), or x,y plus width_px/w/width and height_px/h/height n defaults 120,60 bounded ±1e6. Normalize reversed extents. Optional label aliases above at 20. Fill alpha .25, platter .72.|
|line, polyline, angle|line uses from/to:P or x1,y1,x2,y2. Others use points:P[] or ink.points:P[] without prior tool origin.|
|circle, arc|center:P or x,y, radius:n default 30 in (0,1e6]. Arc start_degrees/end_degrees:n default 0/180, each ±720 maximum.|

### Delivery, approvals, safety and lifecycle

Every JSON event has type:s. Client events add unique event_id:s (evt_ plus UUID). The client does not require a server event ID. Arrows are relative to othersky.

|Direction and name|Fields and behaviour|
|---|---|
|← computer.commands|batch_seq integer described in docs, not trusted or required. updates:[{op:s,command_id:s,command?:object}]. begin/delta may omit type, can span batches. Execute only ready with complete command.type:s. First ready per ID wins per connection. Local arrival sequence and array index order cancellations. Missing updates array or ready ID is fatal. Unknown command fails, unknown event ignored.|
|→ computer.command.results|results:[{command_id:s,status:succeeded/failed,timestamp:u monotonic µs,code?:execution_failed only on failure}], held_modifiers:s[] excluding buttons and ordinary keys. One ordered result per unique ready, skip empty result sets. No extra diagnostics.|
|← computer.confirm command|First string title/prompt/text/message/description/action, collapse whitespace, fallback “Action confirmation requested”. Detail description/message/body/detail/reason/text/action, discard duplicate, preserve nonempty lines. Bind to outer command_id. Explicit approval only, 60 s default. Denial, cancellation, timeout or unavailable UI fail closed while receive and capture continue.|
|← computer.confirm, live|`{action:"Send this email?", at:[875,689], ms:5000}`, seen on 28 December 2026 with the `confirm` extension on. `at` is the button in picture pixels. We do not know what `ms` stands for: nothing happened on their side after 5 s, and a spoken yes came as `computer.confirm.cancel` 0.7 s to 15 s later, followed by the click. We never take time running out for a yes.|
|Congestion feedback|Skydive negotiates transport-wide congestion control for sound and picture, plus NACK and PLI, and really sends the reports. On a good connection the estimate rose from 3.5 to 8.9 Mbit/s in about ten seconds, and voice loss stayed at 0 to 1%.|
|When it is done|Skydive never says so. In two sessions of six and four minutes there was no title, no wait command and no other sign after the last step. `begin` updates come only 0.1 to 0.3 s before a text. So "Working" has to go by time.|
|When it asks|With the `confirm` extension but without a word about it in the context, Skydive sent an email without asking, and once asked in a note. So the context says when to ask.|
|→ command_extensions|Seen live on 28 December 2026: with `["hangup"]` only, Skydive says the confirmation control "wasn’t provided among this session’s commands" and asks in a note instead. We send `["hangup","confirm"]`, and leave `confirm` out if that is refused. It worked on the first try.|
|→ held_modifiers|`alt` and `control` make the service reject the whole result as `invalid_event`. We send the names it uses itself: `ctrl`, `option`, `shift`, and `cmd`, which has not been seen live yet.|
|→ yes to a question|A plain `succeeded` for `computer.confirm` is refused (`invalid_result`, "Unexpected command result output."), and so is any `output` field (`invalid_event`, 14 forms tried live). What works: report it as `failed`, and send typed text that says yes. Skydive clicked 0.6 s later.|
|← computer.confirm.cancel|Standalone or ready command. target_command_id/confirm_id/command_id:s trimmed, optional. Untargeted cancels eligible earlier request. Pre-scan ready cancels before blocked execution. Cancelled confirmation fails, ready cancellation gets its own result.|
|← computer.safety.started / finished|started has no consumed fields. finished.outcome:s exactly blocked triggers warning/error with explanation?:s default Action blocked, otherwise clears status. Planner additionally revokes work and resolves pending approval false on block.|
|← session.created|session?:object, normalized computer including reasoning_effort, reported style_profile ink, optional session.state_revision:u, history.id:s, state_snapshot:object. Readiness gate, not HTTP or ICE success. Ordinary commands before ready are fatal. 8 s internal startup timeout, the app also wraps startup at 35 s.|
|← error|error:{message?,code?,param? strings}. Examples invalid_session, invalid_value, rate_limit_exceeded. Fields sanitized, each clipped at 200 characters. Startup failure versus post-ready diagnostic.|
|← computer.hangup / computer.stop commands, session.closed event|Commands take no fields, set end flag and acknowledge batch before exit. Closed reason?:s, empty or idle_timeout normal, suffix _error fails. Channel close also ends session. No result for standalone closed.|
|→ input.text.append, ← input.accepted|text:s, source:"typed", submission_id:s UUID distinct from event_id. Trim, ignore blank, await ready. Receipt client_event_id:s matches event_id, does not imply completion. No ordinary wire length cap found.|
|← computer.label.updated|First s title/text/label or empty. Activity status, not ink. Optional planner report.|
|← telemetry.frame|Only type consumed. Trace before skipping. Does not extend idle. No schema, outbound telemetry or response established.|
|→ updated session notes|Ordinary typed event with prefix “[Updated session context — apply for the rest of this session]:” then newline and notes or explicit cleared marker. No session.update event.|
|→ audio_clear|Only type and event_id from Chrome UI. Local sent echo cancels speech. No server acknowledgement established.|

### Desktop commands

All names below have the computer. prefix. L = backend/linux.rs, K = backend/keys.rs. Mouse axes are video pixels, not desktop or normalized coordinates. Each x?,y? accepts n or {absolute:n} or {relative:n}, omitted axis stays put. Round then reject outside the X11 frame or a selected region. Ink strings do not apply. Buttons are left (default for click/drag), middle or right. .

|Name|Arguments, legacy forms and behaviour|
|---|---|
|release, hold|First nonempty button:s, otherwise key:s then character:s. Lowercase. Button down can reposition via x,y. Modifiers persist logically, ordinary keys physically across batches. Empty release releases all, including held buttons. Empty hold unsupported. Use button for mouse, key left/right can mean arrows.|
|click|x?,y?,button?, count?:u or clicks?:u default 1, range 1–3. Move, apply held modifiers, press/release each time.|
|move|x?,y? as above, including relative held drag moves. the app adds speed and pointer feedback.|
|drag|button?, from?:{x?,y?} default current, to?:{x?,y?} or top-level x,y relative to start. No target means hold until moves/release. Endpoints if supplied need ≥1 axis. X11 rejects path. Eight interpolated samples, check intervening gaps before pressing.|
|text|text:s types into focused app. No NUL, empty succeeds, CRLF/CR normalized, newline and tab become key presses. No explicit length limit found here.|
|press|character:s then key:s, with held modifiers. One unmodified printable character uses text path. Uppercase ASCII with modifiers adds Shift. Chord modifiers released in reverse.|
|hotkey|name:s case-insensitive takes precedence. spotlight/spotlight_window launch, show_desktop and space_left/space_right depend on compositor. Otherwise keys:s[] nonempty, last key, earlier modifiers.|
|scroll|dx/delta_x:n, dy/delta_y:n, omitted 0. Lone numeric y without x or delta fields is legacy vertical delta. Otherwise x,y target. Per nonzero axis round even abs(delta)/40, clamp 1–10, restore sign then invert for X11. Negative y delta scrolls down.|
|sleep, wait|duration:n seconds then seconds:n then ms:n. Defaults 100 ms sleep, 250 ms wait, clamp 0–2 s. Overlap only consecutive sole sleep updates without holds.|
|inspect|No fields used. Local diagnostics only, no inspection payload in results.|
|text carrying @ff NAME|Local extension only when actions configured, exact name, no extra arguments. Up to 48 actions, names 1–48 bytes, descriptions ≤160 bytes. Output drawn into capture only. With empty configuration this is ordinary text.|

**Key vocabulary.** Modifiers shift, right_shift, ctrl/control, right_ctrl/right_control, alt/option, right_alt/right_option, cmd/command/super/meta/logo/win/windows. No fn mapping found despite macOS profile. Physical hold uses US printable ASCII key positions, escape/esc, minus, equal, backspace, tab or tab character, left_bracket/bracketleft, right_bracket/bracketright, enter/return/CR/LF, semicolon, apostrophe, grave, backslash, comma, period, slash, space or blank, f1–f12, home/end, up/down/left/right, pageup/page_up, pagedown/page_down, delete. Press also accepts a single non-NUL Unicode scalar, plus, quote, backquote, tilde, arrowup/down/left/right, pgup/pgdn, del, insert, printscreen/print_screen/prtsc/print, pause, num_lock/numlock, caps_lock/capslock, volume_up/volumeup, volume_down/volumedown, volume_mute/volumemute/mute, media_play_pause/play_pause, media_next/media_next_track, media_prev/media_prev_track, f13–f24. Platform injection can still fail.

### Signalling, media and account endpoints

|Message|Fields and function|
|---|---|
|→ POST https://chatgpt.com/realtime/sd|HTTPS, no redirects, 20 s HTTP client. Authorization Bearer, optional chatgpt-account-id, Accept application/json, User-Agent othersky/version (linux) SkydiveEvents/1. Body {session,transport:{type:"webrtc",dcid:0,sdp:s}}. ← transport.sdp:s required.|
|session and computer|type:"skydive", context:s, computer:{platform:"macos" for Linux or "windows",command_extensions:["hangup"],reasoning_effort:s,timing:{sleep_mode:"relative",client_monotonic:true,client_action_freshness:true},drawing?:{supported:["ink","annotations.clear"]},keyboard?:{keys:s[],symbolic_hotkeys:s[]}}. Windows adds f1–f12. Keyboard lists additive only. Linux corrects profile in context.|
|session.context, input?|Image dimensions, controls, request and stop rules, optional user context, transient notes, shortcuts, layout, drawing instructions. Optional input:[{type:"message",role:"user",content:[{type:"input_text",text:s}]}]. No prompt required for voice. Additional submission_id:s with memory.|
|← HTTP failure|HTTP status and cf-mitigated: challenge. Read ≤16 KiB JSON. String detail, detail.message, error.message, message, error. Code detail.code/error.code/code. Redact token/account, sanitize, ≤200 chars per field. Discard opaque bodies.|
|WebRTC|Ordered pre-negotiated SCTP channel 0 empty label, UTF-8 JSON except binary history. Send-only H.264/90000, profile 42e01f, packetization 1, level asymmetry. Opus/48000/2 sendrecv, minptime 10, in-band FEC, 20 ms mono source. Optional system-audio sendonly. Gather complete before POST, 5 s gather timeout.|
|ChatGPT sign-in|GET https://auth.openai.com/oauth/authorize with the Codex public client ID, originator=othersky, response_type=code, id_token_add_organizations=true and codex_cli_simplified_flow=true. Request openid, profile, email and offline_access with fresh state, nonce and S256 PKCE. Bind the first available [registered loopback port](https://github.com/openai/codex/blob/main/codex-rs/login/src/server.rs#L78-L80), 1455 or 1457. Use the same http://localhost:PORT/auth/callback redirect for authorization and exchange. Ignore stale callbacks with a different state.|
|Exchange and refresh|POST /oauth/token with the fixed client ID and grant_type. Exchange the code as a form with redirect_uri and code_verifier. Refresh with a JSON body containing refresh_token. Verify the ID token against /.well-known/jwks.json and check issuer, audience, expiry, subject and sign-in nonce. Schedule refresh within 120 s of expiry using expires_in or the access token’s exp. Sign-out clears the local session and attempts /oauth/revoke.|

Othersky stores one login in its own private `auth.json`. Missing or incompatible credentials mean signed out. It never looks up a Codex login. The experimental dynamic registration grant worked for browser sign-in but returned HTTP 401 from Skydive. Simulated tests cannot confirm live access.

**Rejected or unproven offer fields.** D:40–53 reports minimal effort, computer.speed, computer.model_speed, session.speed and session.service_tier rejected. session.model recognized but value skydive unavailable. linux/ios/android invalid platform. macos dropped volume_up, alt and super additions but accepted show_desktop and space_left/right. Windows dropped tested symbolic additions. No proven service context limit or five-word switch. The 16 KiB shortcut budget is local (D:57–59).

### Task memory

**Off throughout the app.** . Both M = task_memory.rs, same line numbers. Counters are u, helper-validated identifiers nonempty s ≤256 bytes. Task IDs numeric. The archive is scoped to account, subject and sandbox, locked and private. Treat opaque fields as data. Do not execute history.

|Message|Shape and limits|
|---|---|
|→ session.history and state_snapshot|history:{id:s,number:u,resume:b,retention_days:30,remaining_items:u,last_item_sequence?:u only on resume}. state_snapshot:{version:1,revision:u,next_task_id:u,tasks:[],files:[],items:[],last_update_id?:s}. Resume only revision>0 with active/queued task. Otherwise rotate ID, retain revision. Validate created history.id and state_revision if present. Snapshot ≤7 MiB, session ≤8 MiB.|
|← memory.update|update:{update_id:s,base_revision:u,next_task_id?:u,last_item_sequence?:u,delete_task_ids?:u[],delete_file_ids?:s[],delete_item_ids?:s[],upsert_tasks?:object[],upsert_files?:object[],upsert_items?:object[]}. Missing/null lists empty. Delete before upsert. Task id:u, state/title:s, hidden:b examples. File/item id:s, owner_task_id or task_id:u, ciphertext/text/summary/title:s, created/expires_at:n as applicable. Unknown fields retained on records. Unknown mutation verbs under delete_/upsert_ rejected.|
|→ memory.updated|update_id:s, outcome:"committed", revision:u. Compare base, apply to copy, increment, atomically persist then acknowledge. Last 128 IDs with matching serialized digest replay old acknowledgement. Conflict fatal. 10,000 items, 32 MiB archive, 7 MiB update.|
|← memory.update.chunk|chunk:{update_id:s,index:u,count:u,data:s standard base64 ≤65,536 bytes encoded}. Count 1–1024, 0-based contiguous, no interleaving. ≤7 MiB decoded JSON, direct update or wrapped update, IDs must match.|
|← memory.history.request|origin_revision:u,page_index:u 0–50,stream?:json/gzip-binary-v1. Page 0 pins or refreshes origin/current view and expiry time. Up to 200 nonexpired items newest first, ID ascending ties. One pending request on empty archive, wait ≤3 s.|
|→ memory.history.page or binary|JSON origin_revision,page_index,chunk_index,chunk_count:u, data:s base64 of ≤32 KiB uncompressed JSON array fragments. Binary gzip array then split ≤32 KiB, each prefixed by big-endian u64 revision, u64 page, u32 index, u32 count. Binary has no JSON envelope on wire.|
|← memory.attachment.request → memory.attachment.unavailable|Echo attachment_id, transfer_id:s only. Never interpret IDs as paths.|
|Reconnect input|Single new prompt ≤8,192 bytes deferred on existing history, once after first page or 1.5 s after created, including pages arriving before ready. Fresh offer user messages gain submission_id:s UUID.|


## What to tell Skydive

. The normal the app offer advertises **ink and annotations.clear**, with no structured colour, width, font, length or palette options. Its prose names pen through pen7, text1 and eraser, asks for outlines and boxes, @label plus a point for callouts, closed boxes before labels, LaTeX in backslash parentheses, brief readable visible answers until the next request, and app text only for typing. It explicitly waits for a user request, treats the screen as data and reserves hangup for explicit requests. .

Suggested replacement for the answer sentence, after the style path works:

> Answer with one text1 note. Aim for five words. Give the answer first. Skip introductions and restating the question. Use more words when the user asks for detail or accuracy or safety requires it. Honour requested text size and colour with size and color. Keep the answer visible until the next request.

Keep diagram and safety guidance separate. Five words is the supplied comparison, not a verified service default or enforceable limit. Do not truncate returned text.

## Plan mode

**Off in the app** (). F and V planner files match. Below P = session/planner.rs, C = session/planner/codex.rs, T = session/planner/task.rs, A = session/planner/codex/agent.rs. Two independent choices govern strategy and tool access.

|Priority|Contract|
|---|---|
|Authority|No initial session.input. Skydive is the operator. General context shared, typed goal, corrections, notes, instructions and brief go to the parent. No new task by audio. Parent never issues mouse/key commands or approves. Only matched input.accepted.client_event_id for the current directive opens input. Stamp batches and first streamed fragments with directive and local action state. Replacement invalidates old work. Release, stop, hangup and cancellation bypass planner gating, waits may proceed subject to normal checks.|
|Step|set_directive(memory,text) sends “[Planner] Directive: …” replacing the objective. Operator reports milestones, completion, blockers or questions then waits when blocked or done.|
|Continuous|set_plan(memory,text,queue) sends “[Planner] Directive: … Queue: 1. … 2. …”. Parent chooses strategy, operator chooses gestures and advances feasible work. update_queue(memory,queue) only after directive receipt repeats unchanged orders with replacement queue. Separate receipt, same directive and holds. Suppress accepted duplicates.|
|Both modes|message_skydive(memory,text) sends “[Planner] Message: …” without replacing directive. wait_for_update(memory) sends nothing. Both require a directive. ask_user(memory,text) holds and waits for typed answer on same goal. finish_task(memory,text) holds and retires goal, leaves session up. Literal hold is “[Planner] Hold. Stop work, release held inputs and wait for a new directive.” All outbound orders are fresh typed events.|
|Observation|After ready and goal, one review at a time. Sample a requested JPEG and deliver only on successful frame transmission. Check fresh display epoch before and after inference. Context platform, session_context, session_notes, elapsed_seconds, task, optional planner_brief and continuous input_idle_seconds. Task has goal, updates, memory, directive, optional queue, last_message, waiting_for_user, progress. Dispatch text, accepted, age_seconds. IDs and exchange stay private.|
|Reports|Route ordinary text1 to parent without drawing even with overlay disabled, except @label. “[To Planner]” in label or reply creates report with text, directive_number, queue_number, age_seconds. Last 16 per bounded history, report/reply 512 chars, label 256. Deduplicate adjacent repeats. Progress includes succeeded, failed, recent_actions, observations, reports, new_reports. Summarize actions without raw text, keys or coordinates. Reports never authorize actions.|
|Interruptions|Correction, notes or pause cancel pending review and revoke orders. Release holds locally, send Hold when retiring active work. Safety and confirmation suspend reviews. Block or refused active confirmation ends goal. Ignore stale results, late report prevents finish, new blocker/question prevents queue replacement and prompts immediate review. Step errors pause. Continuous with active directive may keep it through two failed reviews and pauses on the third.|
|Timing|Interval from review start. Unread reports may advance next review to 5 s. Continuous also checks 2 s quiet, floor 5 s since start, 250 ms tick. Movement and reports break quiet, waits do not. Input idle starts on receipt and resets on successful click, drag, scroll, press, hotkey, hold or text. review_on_report=false disables both accelerators. Runtime interval/report changes reschedule without revoking.|
|Validation|Strict decision schema. memory:s ≤1,600 characters, empty retains prior. Required text:s 1–480 trimmed single line. Queue 1–6 single-line strings each ≤240 characters. No controls, Unicode line separators or @ff in text/orders. Call ID nonempty ≤256 bytes without spaces/control. Reject unexpected arguments or unavailable tools.|
|Limited backend|POST https://chatgpt.com/backend-api/codex/responses with signalling client, 25 s review deadline, ≤1 MiB stream. model, instructions, store=false, stream=true, tools, tool_choice=required, parallel_tool_calls=false, reasoning.effort, include reasoning.encrypted_content, optional service_tier, input user input_text JSON + input_image.image_url JPEG data URL. Carry prior reasoning with encrypted_content if provided, function_call name/call_id/arguments and function_call_output call_id/output. Parse response.output_item.done item, optional completed status, allow assistant commentary output_text preamble. Require one validated call and response.completed. Reject error, response.failed/incomplete or truncated streams.|
|Full backend|Local codex app-server stdio. initialize/initialized, thread/start model, ephemeral, developerInstructions, sandbox danger-full-access, approvalPolicy never, live search. turn/start threadId, input text/image, outputSchema, effort, optional serviceTier. Match thread and turn on item/completed agentMessage final_answer or null phase and turn/completed completed. Require tool,memory,text,queue with unused fields empty. 90 s. Retains thread until invalidated. Tool side effects can occur before validation and escape the input gate.|
|Settings|enabled=false, mode=step, tools=limited, model=gpt-6.3-astra (1–128 bytes, no whitespace/control), interval_seconds=15 (5–3600), review_on_report=true, use_audio_settings=false (text-only), reasoning_effort=low, service_tier, instructions (alias meta_prompt) and brief empty. Effort and nonempty tier 1–32 lowercase ASCII letters/underscores. Empty/default tier omitted, fast→priority, flex reported rejected. /planner status, pause, resume, interval N, reports on/off.|
|Preparation and diagnostics|Optional planner-prepare uses separate local 180 s turn, read-only by default, emits brief before capture. planner-brief overrides saved brief. Pass every limited review or first full turn. planner.review, planner.tool and planner.prepared are private local traces, never Skydive events.|

**Smallest worthwhile version.** Opt-in step + limited only, one fresh screenshot per review, one directive and receipt gate, message/wait/ask/finish, bounded reports and memory, pause/correction, explicit human confirmation and fail-closed cancellation. Show current goal, directive, receipt and latest report. Keep the planner outside the input executor. Defer continuous strategy, local tools and preparation. A periodic second model without the receipt and revocation checks is unsafe.

## What to keep, and why


|Priority|Behaviour and reason|
|---|---|
|1|Keep same-epoch delivery checks at ingress and execution because a queued capture or changed display must not authorize old clicks. Max age max(2 frame periods,2 s), delivery timeout 4 s. Before first success fail after 3 failures, later require ≥3 over ≥10 s.|
|2|Keep the app's denial cutoff, streamed start stamps, own-window protection and unconditional local release because a late ready or synthetic click must not bypass a refusal.|
|3|Omit oai-client-version and use macos plus Linux instructions because live minimums moved and linux was rejected after signalling.|
|4|Precreate negotiated ordered channel 0 and attach receive before offer because session.created can arrive with the SCTP handshake in either role.|
|5|Keep SDP answer validation separate from readiness and report startup errors promptly because a rate limit can arrive after ICE succeeds.|
|6|Keep result fields minimal and acknowledge before shutdown because extra failure fields were rejected and hangup can race closed and channel close.|
|7|Keep passive ICE-TCP dialling as well as UDP because some paths can reach only the answer's TCP candidates.|
|8|Preserve sign conversion, lone-y scrolling and held drag/key state because a coordinate misread can move the pointer or leave input down across batches.|
|9|Overlap independent sleep polls only because backlog otherwise accumulates while mixed waits or held gestures require relative timing.|
|10|Retain mic fallback when secondary audio negotiates inactive because live answers disabled that track. Keep 100 ms preroll and 400 ms mic priority. A sendrecv answer can still yield zero received audio, so preserve ink and optional local speech.|
|11|Keep offer as the first worker line and repeat frames tied to actual transmission because callbacks can race signalling and discarded frames must not poison the cache.|
|12|If adding reconnect memory, delay the new prompt and rotate completed history IDs because one documented recall succeeded this way. ID versus resume causality, active resume and voice recall remain unverified.|
|13|If adding continuous planning, send a new message after idle because Skydive can end its turn at an unfinished prerequisite and never restart itself.|
