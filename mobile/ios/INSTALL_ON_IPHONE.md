# Install MirrorBridge on your iPhone

For first-timers. You need this Mac with Xcode, your iPhone, a USB cable that carries data, and a
normal Apple Account. A free account works, but the app stops opening after **7 days** until you
repeat step 5.

## 1. Open the project

In Terminal, from the repository folder:

```bash
cd mobile/ios
brew install xcodegen
```

Apple needs an app ID nobody else uses. Create the file `Config/Local.xcconfig` with one line,
replacing `yourname` (letters and numbers only):

```text
MB_BUNDLE_ID = com.yourname.mirrorbridge
```

Then create and open the project:

```bash
xcodegen generate
open MirrorBridge.xcodeproj
```

Only run `xcodegen generate` again if `project.yml` changes: it clears the team chosen in step 4.

## 2. Add your Apple Account to Xcode

1. In the menu bar choose **Xcode → Settings**, then the **Accounts** (or **Apple Accounts**) section.
2. Click **+**, choose **Apple Account**, and sign in.

## 3. Connect the iPhone

1. Plug the iPhone into the Mac and unlock it.
2. If the iPhone asks **Trust This Computer?**, tap **Trust** and enter your passcode.
3. At the top centre of the Xcode window, click the device name and pick your iPhone. If Xcode offers
   to download iOS support, accept and wait.
4. On the iPhone open **Settings → Privacy & Security → Developer Mode** (near the bottom), turn it
   on, restart when asked, then unlock and confirm **Turn On**. If Developer Mode isn't listed, keep
   the phone plugged in with Xcode open and look again after a minute.

## 4. Choose who signs the app

1. In Xcode's left sidebar click the blue **MirrorBridge** icon at the very top.
2. Under **TARGETS** click **MirrorBridge**, then the **Signing & Capabilities** tab.
3. Tick **Automatically manage signing** and set **Team** to your name **(Personal Team)**.
4. Click the **MirrorBridgeBroadcast** target and choose the **same team**.

Red text that mentions the bundle identifier means the ID is taken: change `Local.xcconfig`, run
`xcodegen generate`, and redo this step.

## 5. Install it

1. Check that **MirrorBridge** and your iPhone are selected at the top, then press the **▶** button.
2. If the Mac asks for a password to use your keychain, enter your Mac login password and click
   **Always Allow**.
3. The first time, the iPhone may say **Untrusted Developer**. Open **Settings → General → VPN &
   Device Management**, tap your Apple Account, tap **Trust**, then press **▶** again.

You can unplug the phone now and open MirrorBridge from the Home Screen.

## 6. Use it

1. Put the Mac and iPhone on the same Wi-Fi and open MirrorBridge on the Mac.
2. In the iPhone app tap **Scan QR** and scan the code on the Mac. Allow **Camera** and
   **Local Network** when asked; without Local Network it can't connect.
3. The Mac screen opens full screen. Turn the phone sideways to fill the display (turn off rotation
   lock in Control Center). The controls hide after 4 seconds; tap the picture to bring them back.
4. **To hear the iPhone on the Mac:** tap the picture, tap the round **Audio** button, then **Start
   Broadcast**. Sound from your iPhone apps plays through the Mac. Stop it from the red recording
   indicator at the top of the iPhone.

If you hear your own voice echo, tap **PC Mic** to mute it.

## If something goes wrong

| Message | What to do |
|---|---|
| "No profiles for … were found" | Choose the team on **both** targets (step 4). |
| "Developer Mode disabled" | Step 3, item 4. |
| "App is no longer available" or it closes at once | The 7 days are up. Plug in and press ▶ again. |
| It can't connect | Settings → Apps → MirrorBridge → turn on **Local Network**, and check the Wi-Fi. |
| "The PIN has changed" | Scan the QR code on the Mac again. |
| Broadcast runs but a call is silent | iOS keeps some live calls private. Use Direct Live on the Mac. |
