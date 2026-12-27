# Morse Link

Send Morse code between Android phones and Windows or Linux computers. Phones can
also signal by flashlight to anyone who can see you. The apps teach you Morse
code too. They reach each other through a small relay server written in Rust.

## Features

- **Talk over the network.** Everyone on the same named channel hears each other.
- **Talk by line of sight.** The phone's flashlight blinks as you key. This is
  send only, and needs no server. You can use it with the network or without.
  (Phone only.)
- **Two ways to key.** Use one big button (short press for a dit, long press for
  a dah), or separate dit and dah buttons. You hear a beep as you key.
- **Fix mistakes.** Backspace, or **Erase word**, sends the standard signal of 8
  dits, which erases your last word for everyone. You can also key it by hand.
- **Received code** plays as a tone. Phones can also vibrate or use the
  flashlight.
- **Training,** with no server needed:
  - **Learn** adds characters one by one, using the Koch method.
  - **Drill** plays one character at a time and measures your reaction.
  - **Send** grades the timing of your keying.
  - **Copy** plays words, radio terms, and callsigns.
  - **Stats** shows your progress and the characters you mix up.

## Run the server

You need a recent stable [Rust](https://rustup.rs). Run these commands from the
top folder of this repository.

1. Create your server's key:

   ```
   cargo run --release -p morse-server -- keygen
   ```

   This saves the private key in `server.key` and prints the public key.

2. Replace the contents of `server.pub` with the public key it printed. The app
   is built with this key and connects only to the server that holds the
   matching private key, so build the apps after this step.

3. Start the server:

   ```
   cargo run --release -p morse-server
   ```

It listens on port 7373 on all network interfaces. To choose another address or
key file, add them in that order:

```
cargo run --release -p morse-server -- 0.0.0.0:9000 path/to/server.key
```

Keep `server.key` private and back it up. If you lose it, you need a new key and
everyone needs a newly built app. Git ignores `*.key` files.

## Build the phone app

You need:

- Rust, with the Android targets and [cargo-ndk](https://github.com/bbqsrc/cargo-ndk):

  ```
  rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
  cargo install cargo-ndk
  ```

- JDK 17 or newer (tested with 25)
- The Android SDK, with platform 37 and NDK 28.2.13676358. Set `ANDROID_HOME` to
  its folder.

Then build it from the `android` folder. On Windows, use `gradlew.bat` in place
of `./gradlew`.

```
cd android
./gradlew assembleDebug
```

The app is saved as `app/build/outputs/apk/debug/app-debug.apk`. To install it
on a phone with USB debugging turned on:

```
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

It runs on Android 8.0 and newer.

## Desktop app

It runs on Windows and Linux. With [Rust](https://rustup.rs) installed, start it
from the top folder of this repository:

```
cargo run --release -p morse-desktop
```

Building on Linux also needs a C compiler, `pkg-config`, and the ALSA headers. On
Debian and Ubuntu:

```
sudo apt install gcc pkg-config libasound2-dev
```

Like the phone app, it is built with `server.pub`, and connects only to that
server.

Use the on-screen keys, or the keyboard:

| Setting | Keyboard |
|---|---|
| 1 key | Hold Space: short for a dit, long for a dah |
| 2 keys | Z for a dit, X for a dah |
| Mouse | Z for a dit, X for a dah |
| Any | Backspace to erase your last word |

With **Mouse**, left-click the pad for a dit and right-click it for a dah. **Swap
buttons** switches them.

Your settings and training progress are kept in
`%APPDATA%\apollox939\Morse Link\data` on Windows, and `~/.local/share/morselink`
on Linux.

## Connect

On the **Talk** tab, enter the server's address, your callsign, and a channel
name, then turn on **Network** (**Connect** on a computer). Everyone who uses the same channel name hears
each other. A bare address such as `192.168.1.5` uses port 7373. For
another port, add it: `192.168.1.5:9000`.

To use a phone's flashlight, turn on **Line of sight**.

## Security

Traffic between each app and the server is encrypted with the
[Noise protocol](https://noiseprotocol.org), and the app checks that it has
reached the right server. Know the limits:

- The server can read every message. Messages are not encrypted end to end.
- There are no accounts or passwords. Anyone with your `server.pub` who can reach
  your server can join any channel and use any callsign.
- Code is sent as you key it, so someone watching the network can see the timing
  of your keying even though they can't read the messages.

## Releases

Publishing a release on GitHub builds these files and attaches them to it a few
minutes later:

- the signed Android app
- the desktop app for Windows and Linux (x86_64)
- the server for Windows and Linux (x86_64)

Name the release's tag like `v1.2.3`. Each version must be higher than the last,
or phones won't install it as an update. On Linux, run `chmod +x` on the desktop
app or server after downloading it. The server runs on any distribution. The
desktop app needs one from 2022 or newer, with ALSA (`libasound2`) installed.

The apps are built with the `server.pub` in this repository, so they connect only
to that server. To use your own server, build them yourself, or fork this
repository and change `server.pub`. To sign releases in a fork, add two Actions
secrets: `RELEASE_KEY_BASE64`, a Base64-encoded keystore holding a key named
`release`, and `RELEASE_KEY_PASSWORD`, the password of both the keystore and the
key.

## Tests

```
cargo test --workspace
cd android
./gradlew testDebugUnitTest
```

## Project layout

| Folder | Contents |
|---|---|
| `crates/morse-core` | Morse timing, messages, encryption, and training logic |
| `crates/morse-server` | The relay server |
| `crates/morse-desktop` | The app for Windows and Linux |
| `crates/morse-android` | Connects the Rust code to the app |
| `crates/uniffi-bindgen` | Generates the Kotlin side of that connection |
| `android` | The phone app, in Kotlin and Jetpack Compose |

## License

[MIT](LICENSE). The word lists come from
[morse-trainer](https://github.com/stevet11/morse-trainer) by Steve Thielemann,
also under the [MIT license](crates/morse-core/src/training/words/LICENSE).
