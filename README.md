# PadCuts

While NumLock is **off**, your numpad keys open apps and run scripts. While it is **on**, the numpad types numbers as usual.

It is for Windows and for Linux, with any desktop. You choose the keys in a window:

![The window: key 7 opens Firefox, and other keys open apps or run scripts](screenshot.png)

## Install

Download the file for your system from the [latest release](https://github.com/javid-guluzada/padcuts/releases/latest). It is all you need.

| System | File | How to install it |
| --- | --- | --- |
| Windows 10 and 11 | `-setup.exe` | Open it |
| Debian, Ubuntu, Linux Mint | `.deb` | `sudo apt install ./padcuts_*.deb` |
| Fedora | `.rpm` | `sudo dnf install ./padcuts-*.rpm` |
| openSUSE | `.rpm` | `sudo zypper install --allow-unsigned-rpm ./padcuts-*.rpm` |
| Arch, CachyOS, Manjaro | `.pkg.tar.zst` | `sudo pacman -U padcuts-*.pkg.tar.zst` |
| Other Linux | `.tar.gz` | Unpack it and run `./install.sh` in its folder |

Windows may say "Windows protected your PC", because the program is not signed. Click **More info** and then **Run anyway**. If **Smart App Control** is turned on in Windows 11, it may block the program without such a button. It [makes no exceptions for single apps](https://support.microsoft.com/windows/smart-app-control-faq-285ea03d-fa88-4d56-882e-6698afdb7003).

It is for PCs with a 64-bit processor from Intel or AMD. Alpine Linux and NixOS are not supported.

## Use

1. Open **PadCuts** from the start menu or your app menu.
2. Click a key, or press it on your numpad.
3. Choose an app. For a script or a command, click **Script** first. Turn on "Show in a terminal" if it prints something you want to read or asks you questions.
4. Turn NumLock off and press the key.

Then you can close the window. The shortcuts go on working, also after a restart. The switch at the top right turns them off.

Hyprland, Sway, i3 and niri start nothing by themselves when you log in. If yours needs a line in its config for that, the window shows it with a button that copies it. In other small desktops like these, such as labwc or bspwm, add the command `padcuts background` to what is started at login.

## Updates

When you open the window, it looks for a new version, at most once a day. If there is one, it says so at the top right:

- **On Windows**, click **Update**. PadCuts downloads the installer, runs it and opens again.
- **On Linux**, click **Download** and install the new file like the first one. Your shortcuts go on with the new version a few seconds later.

For this, PadCuts downloads a small list of files from this project's releases on GitHub. It sends nothing about you, your keys or your PC, but GitHub sees your IP address, as every website does. This is the only time that PadCuts goes online. To turn it off, use the switch **Look for updates** in the window, which is there until you click a key.

Version 1.0.0 does not look for updates yet. Download the new version from the [latest release](https://github.com/javid-guluzada/padcuts/releases/latest) and install it over the old one.

## Good to know

- Keys you do not set keep their usual job. A key you set loses its second job while NumLock is off: if 8 opens an app, it is not the up arrow.
- Shortcuts with Ctrl, Shift, Alt or the Windows key and a numpad key work as before.
- Nothing starts while the screen is locked.
- On Windows, the shortcuts do not work while a program that runs as administrator is in front. Windows does not show its keys to other programs.
- Your choices are in the file `keys.tsv`, in `~/.config/padcuts` or, on Windows, in `%APPDATA%\padcuts`.
- With the [caelestia](https://github.com/caelestia-dots/shell) shell, the window takes its colours and font.

## Remove it

| System | How to remove it |
| --- | --- |
| Windows | Settings > Apps, then PadCuts in the list |
| Debian, Ubuntu, Linux Mint | `sudo apt remove padcuts` |
| Fedora | `sudo dnf remove padcuts` |
| openSUSE | `sudo zypper remove padcuts` |
| Arch, CachyOS, Manjaro | `sudo pacman -R padcuts` |
| Other Linux | Run `./install.sh remove` in the folder that you unpacked |

Your choices are kept, in case you install it again. If you do not want them, delete the folder `~/.config/padcuts` or, on Windows, `%APPDATA%\padcuts`. If you added a line to your desktop's config, delete that too.

## How it reads the keyboard on Linux

Linux desktops do not tell an app about keys that are pressed in other apps. So one small program, `padcuts-keys`, is installed with the right to read keyboards (the group `input`). It takes only the keys that you set, passes on all others, and tells nobody about them. It never goes online. The rest of PadCuts has no special rights. Its code is in the folder [catcher](catcher).

## Build it yourself

You need [Rust](https://rustup.rs) 1.95 or newer. On Linux you also need the development files of fontconfig, and [nfpm](https://nfpm.goreleaser.com) to make the packages.

```sh
cargo test --workspace && cargo build --release --workspace   # Linux
packaging/linux/build.sh                                      # makes the packages, in the folder dist

cargo test && cargo build --release                           # Windows
```

GitHub does the same for each release. It also installs the program on Windows, Debian, Ubuntu, Fedora, openSUSE and Arch and tries it out, see [build.yml](.github/workflows/build.yml).

| Folder | What is in it |
| --- | --- |
| `src` | The program: the window's logic, and what is different on `linux` and `windows` |
| `ui` | What the window looks like, written in [Slint](https://slint.dev) |
| `catcher` | The part that reads the keyboard on Linux |
| `packaging` | The Linux packages and the Windows installer |

## License

Copyright (c) 2026 Cavid Quluzadə

PadCuts is free software under the [GNU General Public License 3.0](LICENSE) (`GPL-3.0-only`). You may use, change and share it. If you share a changed version, you have to share its code too, under the same license.

The libraries in it have their own licenses. They come with the program, in the file `LIBRARIES.txt`.
