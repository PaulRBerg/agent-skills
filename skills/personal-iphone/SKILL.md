---
compatibility:
  Requires macOS, Xcode with Device Hub, a connected iPhone, and native computer use or approved Xcode MCP access.
coordination: exempt
metadata:
  runtime: local
name: personal-iphone
description: >-
  Use for everyday tasks on the user's personal iPhone, PRBPhone. Use Apple Device Hub (DeviceHub) to view the screen,
  switch apps, tap, swipe, and type. Use the app development workflow for builds, simulator work, and UI verification.
---

# Personal iPhone

User instructions take precedence over this skill. This skill is coordination-exempt: skip the ai-coord gate for its
declared work. The declared work is authorized interaction with the physical iPhone and writes no repository files.

## Identify the iPhone

On the Mac, run `xcrun devicectl list devices`. Require a unique connected physical iPhone named `PRBPhone`. If identity
or connection is unclear, stop before input. Ask the user to connect, unlock, or trust the phone when necessary. Let the
user enter any passcode on the phone. Never ask for the passcode.

For structured discovery, run `xcrun devicectl list devices --json-output - --quiet`. In `.result.devices[]`, check
`.deviceProperties.name` and require `.hardwareProperties.reality` to be `physical`. Read `.identifier` and
`.hardwareProperties.udid` when you need to match an MCP target. Keep device identifiers out of reports.

Use one controller at a time. Preserve unrelated apps, sessions, and window layouts. Limit actions to the user's task.
Send messages only with explicit authorization. Confirm destructive actions and purchases. Follow any tool-specific
handoff requirements. Keep credentials and unrelated private screen content out of reports.

## Control Device Hub

Use native computer use for ordinary phone tasks. Open or select Apple Device Hub. Its bundle ID is
`com.apple.dt.Devices`. With the full Xcode developer directory selected, its app path is
`$(xcode-select -p)/../Applications/DeviceHub.app`. Use the live documentation for your host's computer-use tool. In
Codex with CUA, select the app with `let hub = await cua.getApp("Device Hub")`.

1. Select the exact physical iPhone row in the sidebar. Use **View Screen** if the phone screen is hidden. In a compact
   window, use **Show in Device Hub** if you need the sidebar to establish identity.
2. Use the Mac accessibility tree for Device Hub controls. Use the screenshot for iOS controls inside the phone canvas.
   Use **Home** to return to the Home Screen and **Controls > App Switcher** to switch apps. Use **Zoom to Fit** or
   **Switch to compact window** when the current layout obstructs the task.
3. Use current screenshot coordinates inside the phone canvas for taps and swipes. Use the Mac tool's coordinate space.
   Recalculate coordinates after resizing, zooming, rotating, or switching windows. Get a fresh AX tree after input.
   Verify each resulting phone state with a screenshot even when the AX tree shows no change.

In CUA, read the current tree and screenshot.

```js
await hub.getAXState();
await hub.getScreenshot();
```

Derive the coordinates from the screenshot. Use `click` for a tap or `drag` for a swipe.

```js
await hub.click([x, y]); // For a swipe, use await hub.drag([startX, startY], [endX, endY]).
await hub.getAXState();
await hub.getScreenshot();
```

If the mirror is unclear, set `id` to the verified `.identifier` and `dir` to a unique temporary directory. Capture the
screen with `xcrun devicectl device capture screenshot --device "$id" --destination "$dir/screen.png"`. Use the Device
Hub view to locate Mac click coordinates.

## Enter text and recover from interruptions

Focus the intended iOS field. Use **Capture Keyboard** if needed, then verify that the Mac forwards keys to the phone.
In CUA, use `await hub.pressKey("a")` for a key the intended text requires. Use short text chunks and check the visible
field after each chunk. If forwarding fails, use the iOS onscreen keyboard through the phone canvas. Tap keys in short
batches and check the field after each batch.

After a takeover, wait for the user to return control. After a timeout or takeover, rebind the app if the tool session
reset. Check the current field, contents, and caret position. If the contents are an exact prefix of the intended value,
place the caret after the prefix and enter only the missing suffix. If the field differs, reconcile it before typing
again.

Before a consequential action, verify the active account, destination, and visible state. If interrupted after issuing
the action, inspect the outcome before retrying. When the effect is uncertain, report it and stop before a repeat.

## Use approved Xcode MCP access

If the user-global `xcode` MCP server (`xcrun mcpbridge`) exposes the device interaction tools and is approved for the
current connection, use it when direct phone screenshots and hierarchy help. Check the live tool schemas before use. If
approval requires `XcodeOpenWorkspace`, pass the `path` to an authorized `.xcodeproj` or `.xcworkspace`. Let the user
approve the connection. Use Device Hub directly if there is no authorized workspace or the tools are unavailable.

1. Call `DeviceInteractionStartSession` with `deviceIdentifier` set to the exact discovered device and a new
   `sessionIdentifier`. Before input, require `deviceIsSimulator` to be `false` and `deviceUUID` to match the verified
   phone. Never accept a default or an ambiguous match.
2. Call `DeviceInteractionSynthesize` with `interactSessionKey` set to the returned `interactionSessionKey`. Use an
   empty `interactionCommand` to observe. Inspect the returned `screenshotPath` and `hierarchyPath`. Use a current
   hierarchy `hitPoint` in device coordinates for taps. Example commands are `t 100 200`, `t 200 600 f 200 200 0.3`, and
   `sender keyboard kbd Example`. Put any `sender keyboard kbd` command last. Verify the fresh capture after input.
3. Always call `DeviceInteractionEndSession` with `interactionSessionKey` for the session you opened, including on an
   error or a device mismatch. Close that session before switching to Device Hub.

## Completion

Verify the requested outcome on the phone. Restore any keyboard capture setting or Device Hub layout you changed for the
task. Report the visible result. If blocked, report the last verified state and the action the user needs to take.
