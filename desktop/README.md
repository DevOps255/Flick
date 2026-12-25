# Flick for Windows and Linux

The desktop app of Flick. A phone and a PC pair the way two phones do: the phone makes the gesture, the PC hears it over Bluetooth,
and the files travel over Wi-Fi. Two PCs pair with the camera and a hand gesture. It uses the same pairing engine (`flick-proto`) and the same transfer core (`flick-core`) as the
phone, and a [Slint](https://slint.dev) interface drawn as a desktop application: a sidebar on the left, a soft white background, and a window that adapts to its size.

## Use it

1. Open Flick on the PC and on the phone. The PC shows the phone in Nearby.
2. To send to the phone, tick files in Files, press **Send**, and press **Send** again on the large card, or tilt the phone. The send starts by itself when the phones meet.
3. To send to the PC, choose files on the phone, then tilt the phone. Holding the phone against the PC does nothing: only a gesture pairs.
4. Between two PCs, open the **PC to PC** screen on both and use your hand. See [Between two PCs](#between-two-pcs).
5. Received files are in your Downloads folder, inside `Flick`.

No router, no internet and no shared network are needed. When the PC and the phone are not on the same network, the phone creates a private network and the PC joins it, like any Wi-Fi network, then goes back to its own network when the phone leaves. Bluetooth must be on, and the PC needs a Wi-Fi card.

## Files

The home screen is the file browser. At the top, a search bar. Under it, the storage of the disk as a percentage. Then one tile for each category: All, Documents, Downloads, Videos, Audio, Apps, Images and Recent, each with the number of files it holds. All lists the files that belong to a category, not the libraries and build files that sit in a folder. The files come from the Downloads, Documents, Pictures, Videos, Music and Desktop folders of the user, a few levels deep, and the refresh button reads them again. Click a file to tick it. The bar at the bottom shows what is ticked, with **Clear** and **Send**. **Browse files** opens the file picker of the system for a file that is not in those folders. Recent holds what was sent and received.

## Profile

The Profile screen holds the name and the photo that the devices nearby see. Saving the name plays the boost effect of Asphalt on the button, burst B: cyan bars, a zoom, a cut in two halves, then a hologram that turns back into the real button. The effect lasts about two thirds of a second, and its numbers come from the frames of the original video (`src/glitch.rs`).

The sound is `assets/glitch.mp3`, `glitch.wav` or `glitch.ogg`. It is built into the program when the build finds it, and it starts with the effect. Without that file the effect plays in silence. On Android the sound is `res/raw/glitch.mp3`, and it works the same way.

## How a pairing works

A device that lies next to this PC never pairs, even if it touches it. Only a gesture does.

1. A gesture pairs the PC with one device, once. Making it again while the two stay linked does nothing new, except that it sends the chosen files if there are any.
2. Without a pairing, nothing is ever sent. A send that fails is shown once, and the files stay chosen. Nothing is tried again by itself.
3. While a transfer runs, every gesture is ignored. When it ends, the files leave the selection and nothing is sent again.
4. The private network is set up only for a device that was just paired, at most twice, and a failure is shown once.
5. A device that stays in range stays linked. A new pairing is possible after it has gone away, or by a new gesture.

The file `flick.log`, in the settings folder (`%APPDATA%\flick` on Windows, `~/.config/flick` on Linux), records each pairing, the private network and every send with its error. It holds no file content.

## Between two PCs

Two PCs pair with the camera, the way Xiaomi's gesture works. This is the **PC to PC** screen of the sidebar, and the only place where the camera and the hand are used. Between a phone and a PC there is no camera and no hand: it is the phone gesture and the **Send** button.

1. On the receiving PC, open the PC to PC screen and show an open palm to the camera. The PC is ready to receive for a few seconds after each open palm.
2. On the sending PC, tick the files in Files, open the PC to PC screen and press **Show my file**. The first file appears large, with the rest of the window blurred.
3. Show an open palm to the camera of the sending PC, then close it into a fist. The card slides away, as if the file were in your hand.
4. The sending PC pairs with the receiving PC, one of them creates a private network and the other joins it, and the files go.
5. The file comes back on the screen of the receiving PC, large, and the window clears.

The camera is on only while the PC to PC screen is open, and its light goes out when you leave it. The screen says in words what the camera sees: no hand, an open palm, a closed fist. The picture of the camera is not shown. If the gesture does not work, that picture shows why. Hold your hand about 50 centimetres from the camera, with the whole hand in the picture. A grabbed file that no PC takes comes back on the screen after nine seconds, and you can grab it again. A PC that does not show an open palm cannot receive from another PC, and two PCs placed side by side never pair on their own. The **Grab** and **Release here** buttons do the same as the hand, for a PC without a camera.

The hand is found by Google's MediaPipe models, run with ONNX Runtime. They are about ten megabytes, under the Apache 2.0 licence, and are downloaded the first time a camera is needed into the cache folder of your user, then checked at each start.

## To a phone

The chosen file is shown large, with the rest of the window blurred, and a **Send** button when a phone is nearby. Send goes to the closest phone. A phone that makes the gesture still receives the files without any button, as before. No camera is used.

## Profile photo

The Profile screen has **Add a photo**. The picture is cut to a square and reduced to 160 pixels, kept in the settings folder, and offered to the devices nearby, as on the phone. The photos of the devices nearby are fetched once and shown on the radar and in the list.

## Software

The Software screen shares programs with another PC.

- **Send a program folder** packs the folder of a program that lives in one place, such as a portable one, into a zip and adds it to the files to send.
- **Pick installed programs to send** lists the programs of this PC with `winget`. You search, tick one or two, and only those go in a small file added to the files to send. The rest of the list stays on this PC.
- **Install programs from a received file** reads such a file and installs the same programs on this PC with `winget`, from their official sources.

An installed program writes to the Windows registry and to system folders, so copying its files rarely makes it run on another PC. The file and `winget` cover those programs without sending them. `winget` comes with Windows 10 and 11, and is not on Linux, where only the folder zip is available.

## The spotlight

When files are chosen, the first one appears large in the middle of the window, with everything else blurred, like the pause menu of a
game. A picture shows its content when it is an image, and the big letters of its type otherwise. The closed fist, or the **Grab**
button, plays the move of a closed hand: the card shrinks and slides away toward the bottom while the blur clears. **Release here**, on the Nearby screen,
plays the opposite: the card comes back from the bottom and settles in the middle.

## Build

You need [Rust](https://rustup.rs). The toolchain version is read from `rust-toolchain.toml` at the root of the repository.

Linux (Debian and Ubuntu), once:

```bash
sudo apt install libdbus-1-dev pkg-config libfontconfig1-dev libxkbcommon-dev libv4l-dev libclang-dev libasound2-dev
```

Windows needs nothing more than Rust and the Visual Studio C++ build tools. The first build downloads ONNX Runtime, so it needs the internet.

From the root of the repository, on both systems:

```bash
cargo run --release --manifest-path desktop/Cargo.toml
cargo test --manifest-path desktop/Cargo.toml
```

## How it is built

| File | Role |
| --- | --- |
| `src/main.rs` | Starts the node, the Bluetooth tasks and the window, and connects the screens to them |
| `src/bluetooth.rs` | Scans for the Bluetooth frames of phones with `btleplug` and reports their signal strength |
| `src/advertise.rs` | Advertises this PC to phones: BlueZ through `bluer` on Linux, the Windows Bluetooth API on Windows |
| `src/discovery.rs` | Feeds the pairing engine, trusts the closest phone, asks phones for their name, joins the phone's network when needed, reports pairings |
| `src/wifi.rs` | Joins the private network of a phone, or creates one for another PC, and gives the PC its own network back: NetworkManager on Linux, `netsh` and a Wi-Fi Direct group owner on Windows |
| `src/wifi_text.rs` | The text those tools want and give, tested apart |
| `src/identity.rs` | The certificate of this PC, with a fingerprint that starts with zeros so that the phone always creates the network |
| `src/catalog.rs` | Lists the files of the user's folders into the tabs of the home screen, and reads the free space of the disk |
| `src/log.rs` | Writes `flick.log`, the record of pairings, networks and sends |
| `src/glitch.rs` | The frames of the boost effect of the Save name button, as data, in fractions of the size of the button |
| `src/audio.rs` | Plays `assets/glitch.*` when the effect starts |
| `src/camera.rs` | Opens the camera on the PC to PC screen and reports an open palm or a closed fist |
| `src/hand.rs` | Tells an open palm from a closed fist with the 21 points of a hand, and follows them over time |
| `src/vision.rs` | Finds a hand in a picture with the MediaPipe models: anchors, boxes, rotated crop, landmarks |
| `src/models.rs` | Downloads the two hand models once and checks them with a SHA-256 at each start |
| `src/software.rs` | Packs a program folder into a zip, lists the programs with `winget`, keeps the picked ones, installs a received file |
| `src/avatar.rs` | Makes the 160 pixel profile photo and reads the photos of the devices nearby |
| `src/airdrop.rs` | The timeline of the pairing effect, the same as on Android |
| `src/spotlight.rs` | The timing of the spotlight: the card appearing, being grabbed, being released |
| `src/stage.rs` | Puts the spotlight on the window: snapshot, blur, card position, frame by frame |
| `src/effect.rs` | The pairing effect: the maths of the phone's shader, run on a snapshot of the window and shown over it |
| `ui/app.slint` | The interface: sidebar, files, nearby, PC to PC, software, profile, the transfer card and the effect |
| `ui/logo.png` | The logo, used as the icon of the window |

This crate has a workspace of its own, like `tools/ble-probe`, because it needs system libraries that the main workspace does not.
