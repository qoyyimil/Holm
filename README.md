<div align="center">

<img src="assets/readme/logo.png" width="96" alt="Holm logo: a white capsule with an orange fill">

# Holm

**Move your cursor to the top of the screen. Your music, prayer times, and parked files are there.**

A dynamic island for Windows 10 and 11.

[A day with Holm](#a-day-with-holm) · [Tabs](#tabs) · [Install](#install) · [Usage](#usage) · [Privacy](#privacy) · [Limitations](#limitations) · [Development](#development)

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/island-still.webp">
  <img src="assets/readme/island.webp" alt="The cursor touches the Holm capsule at the top of the screen. It opens on the Music tab, switches to Today, and closes again when the cursor leaves.">
</picture>

</div>

While you work, Holm is a small capsule at the top edge of your screen, showing the day and time. Move your cursor to it and it widens into a panel with eight tabs. Move away and it closes, leaving you in the window you were using.

When an app is maximized, Holm slips behind the top edge. It comes back when you minimize the app or return to the desktop, and you can touch the top edge to open it at any time. Prayer times, phone requests, and other alerts still appear.

The app is a single `holm.exe` of about 2 MB, written in Rust and drawn directly with Direct2D. You don't need an account. It speaks English and Indonesian.

<sub>All images on this page use sample data, on top of a wallpaper drawn by Holm.</sub>

## A day with Holm

<img src="assets/readme/day.webp" alt="The same mountain lake in six capsules, from sunrise through midday and golden hour to night">

This is one wallpaper at six different hours, drawn by Holm. The features below run in the same order, from morning to night.

<img src="assets/readme/at-0900.svg" width="100%" alt="">

### `09:00` Send files to your phone without installing an app

<img src="assets/readme/shelf.webp" alt="Shelf tab holding four files, with Send to phone and Get from phone buttons">

Click **Send to phone**, scan the QR code, and download the files on your shelf in your phone's browser. To go the other way, click **Get from phone**. Your phone can send text too, and text you accept is copied straight to the clipboard. The PC and phone must be on the same Wi-Fi network.

<img src="assets/readme/at-1220.svg" width="100%" alt="">

### `12:20` Know how long until Asr

<img src="assets/readme/prayer.webp" alt="Prayer tab with a countdown to Asr and six capsules for the times of the day">

Each time of day has its own capsule. The longer the wait until the next one, the longer the capsule.

Times are calculated on your PC for every regency and city in Indonesia, plus Makkah, Madinah, and Jeddah. When a prayer time arrives, Holm can stay silent, play a sound, or play the adhan.

<img src="assets/readme/at-1510.svg" width="100%" alt="">

### `15:10` A desktop that follows the sun

<img src="assets/readme/desktop.webp" alt="The Holm desktop widget over a mountain lake wallpaper in the afternoon">

The desktop widget draws your day as a mountain ridge. The sun climbs from morning, reaches the peak at midday, then descends and gives way to the moon. The clock, date, and prayer times share the same card.

Your wallpaper and lock screen can change with it: a lake at the foot of the mountains, bright in the morning and orange towards evening. After dark, the cabin lights come on and fireflies appear. Holm draws the whole scene in code, in `src/scene.rs`.

The widget, wallpaper, and lock screen are all off by default. Turn on the ones you want in **Settings > Desktop & Info**.

<img src="assets/readme/at-1645.svg" width="100%" alt="">

### `16:45` See when golden hour starts

<img src="assets/readme/sky.webp" alt="Sky tab with seven nights of moon phases and a daylight capsule that marks golden hour">

The orange sections mark golden hour, when the sun is between 6° above and 4° below the horizon. Holm uses the city you chose for prayer times.

<img src="assets/readme/at-1750.svg" width="100%" alt="">

### `17:50` Useful even when it's closed

<img src="assets/readme/compact.webp" alt="Three capsule states: a pair of eyes, a song with a timer bubble, and a request to send text from an iPhone">

From left to right:

1. The **Eyes** style follows your cursor and dances when music plays. Leave the PC alone for 3 minutes and the eyes close. At 10% battery or less, they go wide.
2. When a song and a timer run together, the timer splits off into its own bubble.
3. Anything your phone sends waits until you click **Accept**.

<img src="assets/readme/at-2130.svg" width="100%" alt="">

### `21:30` Sing along without switching windows

<img src="assets/readme/music.webp" alt="Music tab with a record-shaped cover, playback buttons, a waveform, and moving lyrics">

Lyrics move with the song. Click the waveform to jump to another part, if your player allows it. The waveform is decorative and is generated from the song title. Lyrics are off by default; turn them on in **Settings > Music & Shelf**.

## Tabs

| Tab | What it does |
| --- | --- |
| **Music** | Play, pause, and skip in Spotify, YouTube, or another player. Synced lyrics are optional. |
| **Today** | A week of dates either side of today, weather, your next event, a note, a timer, and a camera mirror. |
| **Prayer** | Prayer times, a countdown, the Hijri date, and qibla direction. Follows either Kemenag (Indonesia's Ministry of Religious Affairs) or Muhammadiyah. |
| **Shelf** | Park a file for a moment, then drag it to another folder or send it to your phone. |
| **Tasks** | Type, press Enter, and tick it off when it's done. |
| **Focus** | A 25-minute timer you can adjust, followed by a 5-minute break. |
| **PC status** | CPU, GPU, memory, disk, internet, and the apps using the most. |
| **Sky** | Moon phase, sunrise, sunset, and golden hour. |

Turn off the tabs you don't use and put the rest in any order.

Pick a Solid, Glass, or Sunset theme. The Auto theme uses Sunset around dusk and Solid the rest of the time. The island comes in three sizes: XS, S, and M. Light and dark mode follow Windows. So does the language: Indonesian if Windows is in Indonesian, English otherwise.

## Install

You need Windows 10 or 11, [Rust](https://rustup.rs), and Visual Studio Build Tools with the C++ component. The Rust installer offers to add Build Tools if you don't have them.

In the folder that contains `Cargo.toml`, run:

```powershell
cargo build --release
```

Then:

1. Copy `target\release\holm.exe` to a permanent folder, such as `Documents\Holm`.
2. Double-click it. The island appears at the top center of your screen.
3. If you like, turn on **Start with Windows** in **Settings > General**.

`holm.exe` isn't digitally signed, so SmartScreen may show a warning when you run it on another PC.

Used Nangkring or Pulau, Holm's earlier names? Holm closes the old version and brings over your settings, tasks, shelf, and startup entry. It leaves the old folder in place.

**Updating:** click **Quit** first, build again, then replace the old `holm.exe`. Holm doesn't update itself.

## Usage

| To | Do this |
| --- | --- |
| Open the island | Move your cursor to it. You can switch this to a click in **Appearance**. |
| Keep it visible over maximized apps | Turn off **Settings > General > Hide behind maximized apps** |
| Keep it open | Click the pin icon |
| Move the island | Hold the clock row at the top, then drag left or right |
| Move the desktop widget | Use the two position sliders in **Settings > Desktop & Info** |
| Put a file on the shelf | Drag the file onto the island and drop it |
| Take a file off the shelf | Drag it out to a folder or another app |
| Send files to your phone | **Shelf > Send to phone**, then scan the QR code |
| Get files or text | **Shelf > Get from phone**, scan the QR code, then click **Accept** on the PC |
| Reorder tabs | Hold ☰ in **Settings > Features** and drag. The leftmost tab opens first. |
| Turn on the eyes | **Appearance > When idle > Eyes** |
| Connect a calendar | Copy your calendar's secret iCal link, then click **Paste link** in **Desktop & Info** |
| Open settings | Click the icon next to the pin, right-click the island, or open `holm.exe` again |

### Keeping it light

Use the Solid or Sunset theme, since Glass takes more work to draw. Leave **Music animation** off, and choose the **Clock** style over **Eyes**. On the one PC tested, Clock used about 0.2% of a single CPU core and Eyes about 2.5%.

## Privacy

Holm has no accounts and sends no usage statistics. Only these features use the network:

| Feature | What is sent or fetched | Where | Default |
| --- | --- | --- | --- |
| Lyrics | The song's title, artist, album, and length | `lrclib.net` | Off |
| Weather | The location of the city you chose, every 30 minutes | `api.open-meteo.com` | Off |
| Calendar events | Fetches your iCal link every 5 minutes and when the island opens | The address in that link | Off |
| Phone transfer | The files and text you choose | A phone on the same Wi-Fi | On only while the QR code is open |

> [!WARNING]
> Files and text sent between your PC and phone are not encrypted. Don't send passwords, and don't use this feature on public Wi-Fi. Any phone that scans the **Send to phone** QR code can download every file on the shelf. Folders are not sent.

The phone server stops when you click **Close**, or after 10 minutes with no phone connected.

The camera is on only while the mirror is open. Its picture is never saved or sent. To find your city, Holm asks the Windows location service, which may use the internet. Holm stores only the name of the city.

### Data on your PC

| Location | Contents |
| --- | --- |
| `%APPDATA%\Holm\holm.json` | Settings, tasks, your note, the paths of files on the shelf, and your calendar link |
| `%APPDATA%\Holm\sky-0.bmp`, `sky-1.bmp` | Wallpapers drawn by Holm |
| `Downloads\Holm` | Files from your phone. Change the folder in **Music & Shelf**. |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `Holm` | Present only while **Start with Windows** is on |

Your calendar link is stored as plain text in `holm.json`, and anyone who has it can read your calendar. Don't share that file.

## Limitations

- Fajr uses the regular sound, because the adhan recording doesn't include the line that is specific to Fajr.
- The Glass theme needs Windows 10 version 2004 or later. With this theme, the island doesn't show up in screenshots.
- When the wallpaper or lock screen stops following the time, Holm restores your old picture. You need to turn slideshows and Windows Spotlight back on yourself.
- While **Wallpaper follows the time** is on, Holm replaces any wallpaper you set elsewhere within 10 minutes. Turn it off first to use your own.
- On ASUS laptops with OLED Shifter, turning it off sets the Windows default wallpaper, because OLED Shifter overwrites its copy of your old one.
- Event times can be off by an hour for calendars in time zones that use daylight saving time.
- Settings work with a keyboard but don't support screen readers yet.

## Development

```text
src/            the Windows app: windows, drawing, tabs, settings
  main.rs       message loop, animation, and the island's shape
  pages.rs      capsule and tab contents
  panel.rs      settings window
  net.rs        the only code that contacts the internet
  phone.rs      Wi-Fi server for phones
  store.rs      reads and writes holm.json
engine/         logic without Windows: prayer times, Hijri dates, sky, lyrics, iCal, QR
assets/         icon, adhan recording, city list, README images
```

Run both test suites:

```powershell
cargo test
cargo test --manifest-path engine\Cargo.toml
```

To see the interface with sample data, use the `demo` feature. This build doesn't read or change `holm.json`, and it can run alongside your real copy of Holm.

```powershell
$env:HOLM_DEMO = "info,music,pin"
cargo run --features demo --target-dir target\demo
```

The full list of `HOLM_DEMO` options is in the `demo` function in [src/main.rs](src/main.rs).

## Uninstall

1. Turn off **Start with Windows**, **Wallpaper follows the time**, and **Lock screen follows the time**.
2. Click **Quit** in **Settings > General**.
3. Delete `holm.exe` and the `%APPDATA%\Holm` folder.

## License

Holm's code is released under the [MIT License](LICENSE). Third-party parts keep their own licenses:

- The `engine` folder and `assets/places.json` come from oyenza-studio, © 2026 Jatevo Labs, under the [MIT License](engine/LICENSE). Holm adds its own modules to `engine` and is not affiliated with Oyenza.
- `assets/adhan.m4a` is adapted from "The Adhan - Muslim Call to Prayer - Aaqib Azeez" by Atcovi, Wikimedia Commons, [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). The changes are listed in [assets/NOTICE.txt](assets/NOTICE.txt).
- Weather data comes from [Open-Meteo](https://open-meteo.com), CC BY 4.0.
