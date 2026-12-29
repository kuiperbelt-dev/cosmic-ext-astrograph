<img src="res/dev.kuiperbelt.Astrograph.svg" alt="" width="96" align="right">

# Astrograph

A better screenshot tool that feels familiar. Grab the whole desktop, one window or just a piece of it, draw an arrow on it, black out the private stuff and show somebody exactly what you mean.

[Manual](docs/MANUAL.md) · [kuiperbelt.dev/astrograph](https://kuiperbelt.dev/astrograph/) · [What's new](CHANGELOG.md)

![The markup window: a map with numbered steps, a text with an arrow, a highlighted line and two hidden ones](docs/images/editor.png)

The picture is saved and copied, and a thumbnail shows up in the corner. Click it to draw on the picture, drag it into another app, or pin it above your other windows. It can also copy the text out of a picture.

## Install

Add my package source once, and you get updates with the rest of your system:

```sh
curl -LO https://apt.kuiperbelt.dev/kuiperbelt-archive.deb
sudo apt install ./kuiperbelt-archive.deb
sudo apt update
sudo apt install cosmic-ext-astrograph
```

After that all my apps are in COSMIC Store too.

If you'd rather not add it, download the `.deb` from the [releases page](https://github.com/kuiperbelt-dev/cosmic-ext-astrograph/releases), open a terminal in the folder it's in, and run:

```sh
sudo apt install ./cosmic-ext-astrograph_*_amd64.deb
```

On Fedora:

```sh
sudo curl -Lo /etc/yum.repos.d/kuiperbelt.repo \
  https://dnf.kuiperbelt.dev/kuiperbelt.repo
sudo dnf install cosmic-ext-astrograph
```

It's for Pop!_OS, Ubuntu 24.04 or newer, Debian 13, and Fedora 44 and 45, on 64-bit Intel and AMD processors. Astrograph needs COSMIC. Copying text from a picture needs `tesseract-ocr`, which `apt` normally installs along with it.

## First steps

Open Astrograph from the app library. It asks whether Super+Shift+S and Print Screen should open it from now on; press **Set up**. You can change that later under **Options**.

| Key | Does |
|---|---|
| Super+Shift+S, or Print Screen | Drag over a part of the screen |
| Space | Switch to picking a window, and back |
| Enter | Take the whole screen |
| Ctrl, while letting go | Copy only, save no file |
| Shift+Print Screen | All screens at once |
| Alt+Print Screen | The window you're using |

Press `?` while selecting, or Ctrl+? in the markup window, for the other keys. The timer, the folder for your pictures and the shutter sound are under **Options**.

## Known limits

- It doesn't record the screen.
- A region stays on one screen. No HDR.
- If you hide something in a picture you already copied, a clipboard history can still have the first version.
- There's no Flatpak. COSMIC doesn't let sandboxed apps capture the screen.
- English only.

## Privacy and files

Astrograph doesn't collect anything and makes no network connections. Text is read from pictures on your own computer.

| Where | What |
|---|---|
| `~/Pictures/Screenshots/` | Your pictures, unless you choose another folder |
| `~/.config/cosmic-ext-astrograph/settings.ron` | Settings |
| `~/.local/state/cosmic-ext-astrograph/` | A log with times and errors, and what your keys did before |

To remove Astrograph, run `cosmic-ext-astrograph keys remove` first, so the keys do again what they did before. Then `sudo apt remove cosmic-ext-astrograph`.

## Build it yourself

You need a current stable [Rust](https://rustup.rs) and these packages:

```sh
sudo apt install build-essential just pkg-config libxkbcommon-dev libwayland-dev
git clone https://github.com/kuiperbelt-dev/cosmic-ext-astrograph
cd cosmic-ext-astrograph
just build-release
sudo just install
```

`tools/build-deb.sh` makes the `.deb`. Run it on Ubuntu 24.04 with Rust installed; it gets the rest with `apt`.

## Feedback and contributing

My apps don't phone home, so I only know what you tell me. What broke, what's missing, what gets on your nerves? [Send feedback](https://kuiperbelt.dev/feedback/) or open an [issue](https://github.com/kuiperbelt-dev/cosmic-ext-astrograph/issues). Tell me if you like something, too.

If you like to tinker, it's all here. Take Astrograph apart, build your own version, send me a pull request. [docs/DESIGN.md](docs/DESIGN.md) explains how it works inside.

## License

[GPL-3.0-or-later](LICENSE). [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md) lists everything built into it.

COSMIC is a trademark of System76, Inc. Astrograph is an independent project and is not affiliated with or endorsed by System76.

This project was written with substantial help from AI coding tools, and reviewed and tested by a human.
