# Astrograph manual

Astrograph takes screenshots on the COSMIC desktop, marks them up, and records the screen. For installing and for what it stores,
see the [README](../README.md).

## Contents

- [Setting up the keys](#setting-up-the-keys)
- [Taking a picture](#taking-a-picture)
- [Recording the screen](#recording-the-screen)
- [Options](#options)
- [The thumbnail](#the-thumbnail)
- [Marking up a picture](#marking-up-a-picture)
- [Hiding private details](#hiding-private-details)
- [Copying text from a picture](#copying-text-from-a-picture)
- [Keyboard reference](#keyboard-reference)
- [Command line](#command-line)
- [Troubleshooting](#troubleshooting)

## Setting up the keys

The first time the service starts, a notification asks whether to use Super+Shift+S and Print Screen. Click
it: a selection opens with **Set up** and **Not now** above the toolbar. Closing the notification only puts the
question off: it comes again at a later start, three times in all. After **Set up**, **Undo** takes the keys back. The switch **Super+Shift+S and Print Screen** under
[Options](#options) does the same at any time.

From a terminal:

```sh
cosmic-ext-astrograph keys install
```

A key that is already bound is left alone. Add `--replace` to take it anyway. Add `--mac` to also bind
Super+Shift+3 (all screens), 4 and 5 (selection); COSMIC uses those to move a window to a workspace.

`cosmic-ext-astrograph keys status` shows what is bound. `cosmic-ext-astrograph keys remove` puts back what
was there before. An entry you changed yourself since is left as you set it.

## Taking a picture

Press Super+Shift+S or Print Screen. The screen freezes, dims, and shows a toolbar:
**Photo**, **Video**, **Screen**, **Window**, **Region**, **Options** and a close button. Esc or the close button cancels, and so does
pressing the key again.

**A region.** Drag a rectangle and let go. The size in pixels shows beside the pointer. Hold Space while
dragging to move the rectangle, Shift to lock one direction, Alt to size it from the center. Press Z for a
magnifier.

**A window.** Press Space or click **Window**, then click the window. The picture is the window's own
contents, so anything covering it is left out, and its shadow is not included. Tab picks the next window under
the pointer.

![Window mode: the window under the pointer stays bright, with its size](images/window.png)

**A screen.** Click **Screen**, or press Enter with no region drawn.

**Without the selection.** Shift+Print Screen takes all screens in one picture, arranged as they are. Alt+Print
Screen takes the focused window.

**The other place.** The usual key sends a picture where **Save to** says. The same key with Ctrl sends it where
**With Ctrl** says, and so does holding Ctrl when you let go or click. The line at the pointer names the place.

| Keys | Takes |
|---|---|
| Ctrl+Print Screen, Ctrl+Super+Shift+S | The selection |
| Ctrl+Shift+Print Screen | All screens |
| Ctrl+Alt+Print Screen | The focused window |

With `--mac`, Ctrl+Super+Shift+3, 4 and 5 too. If your keys were set up before there were Ctrl keys, the next
selection asks once whether to add them.

You can keep holding Ctrl while you drag. Let it go and press it again to go back to **Save to**.

**With a timer.** Choose 5 s or 10 s under Options, then select. A countdown shows on the live screen and the
picture is taken at zero. Click the countdown or press the shortcut again to stop it.

Files are named like `Screenshot 2026-12-18 at 20.42.10.png`. Pictures are saved at the screen's real pixels.
On a scaled screen, the parts of a window that another window covers or that are off the screen are a little softer.

## Recording the screen

Press Super+Shift+S and click **Video** or press V. Then choose what to record:

- **A region.** Drag a rectangle, adjust it if you like, and click **Record** or press Enter.
- **A window.** Click **Window**, then the window. Anything covering it is left out.
- **A screen.** Click **Screen**.

A countdown from 3 runs before it starts. Click it to cancel.

![A region being recorded: a red border around it, and the time, Pause and Stop below](images/recording.png)

To stop, press Super+Shift+S again, click **Stop**, or click the red icon in the panel. The time, **Pause** and **Stop**
stay where they aren't in the video. When you record a whole screen they are on another screen, and with one screen
there is only the panel icon.

The video is saved in Videos/Screen recordings as `Screen recording 2027-01-01 at 16.12.43.mp4`. If the disk is almost
full, the recording stops and is saved.

**Make smaller.** This button on the video's thumbnail writes the video again with more compression. It runs in the
background, and a notification says how large the video was and is. The first version goes to the trash. The new one is
H.265, unless you chose AV1 under **Options**. Without a program for H.265 it is AV1, as on a plain Fedora.

### Trimming a video

Click **Trim**, the scissors on the video's thumbnail. For an older recording, run `cosmic-ext-astrograph edit FILE`.

![The Trim window: the recording, and below it a timeline of small pictures with a handle at each end](images/trim.png)

- Drag the handles at the ends of the timeline to what you want to keep. The large picture shows the exact spot.
- Hold a handle still for a moment, and the timeline spreads to the seconds around it.
- The arrow keys move the handle you dragged last by one picture. I and O set the start and the end to the picture on show.
- Point at the timeline to see what is there. Click to go there, and press Space to play the part you keep.

**Save** (Ctrl+S) cuts the video there and puts the first version in the trash. **Save as** (Ctrl+Shift+S) writes another
file instead. Most of the video is copied as it is, so it loses no quality.

**Save as GIF** writes the chosen part as a GIF beside the video, without sound. Choose the width and the pictures a
second; the expected size is shown. Ten seconds at 800 wide are often a few megabytes, and 1280 wide with 25 pictures
a second three times as much.

### Options for videos

With **Video** chosen, **Options** has other choices.

- **Sound**: none, what the computer plays (**System**), the microphone chosen in COSMIC Settings (**Mic**), or both mixed.
- **Pointer**: hide it, show it, or highlight it with a yellow ring.
- **Make smaller when done**: do what **Make smaller** does with every video, as soon as it is saved. **H.265** plays on
  nearly all phones and computers; some browsers don't play it. **AV1** is often smaller, and browsers play it, but older TVs
  and phones don't, nor does QuickTime on Macs before the M3.
- **Full width, in H.265**: only there on a screen wider than 4096 pixels. Without it, such a screen is scaled down to 4096.
- **Remember last selection** and **Show thumbnail**: the same as for pictures.

## Options

Click **Options** or press O.

![The Options panel](images/options.png)

- **Save to**: Pictures/Screenshots, Desktop, Clipboard only, or another folder.
- **With Ctrl**: the same four places. Clipboard only at first; Pictures/Screenshots if **Save to** is Clipboard only.
- **Timer**: none, 5 s or 10 s.
- **Show pointer**: include the pointer in the picture.
- **Remember last selection**: draw the last region again, so Enter takes it.
- **Show thumbnail**: show the corner thumbnail after saving.
- **Show magnifier**: show the magnifier in every selection.
- **Copy to clipboard**: also copy each saved picture.
- **Shutter sound**: play a camera sound when a picture is taken.
- **Super+Shift+S and Print Screen**: whether these keys open Astrograph.

**Keys** at the top of the panel, or `?`, lists the keys.

![The list of keys over the selection](images/keys.png)

## The thumbnail

After a picture is saved, its thumbnail appears at the bottom right of that screen for 5 seconds.

![The thumbnail: the picture, and the buttons Copy, Copy text, Pin, Show in Files and Delete beside it](images/thumbnail.png)

- The buttons beside the picture are **Copy**, **Copy text**, **Pin**, **Show in Files** and **Delete**. Each shows
  its name under the pointer. The thumbnail stays after copying.
- A picture that was only copied says **Copied, not saved** and has **Save** in place of the last two.
- Put the pointer on the thumbnail to keep it.
- Click the picture to mark it up.
- Drag it into another app to drop the file there.
- Swipe it to the right to dismiss it.

A video's thumbnail shows its length and has **Show in Files**, **Trim**, **Make smaller** and **Delete**. A click on it
plays the video.

Up to three stack. **Delete** moves the file to the trash. **Undo**, shown in the thumbnail's place for a few seconds,
brings it back.

**Pin** keeps the picture above other windows. Drag it to move it, scroll to resize it. Double-click it, or
click it and press Esc, to close it.

![A pinned map above a packing list](images/pin.png)

## Marking up a picture

Click a thumbnail, choose **Open With, Astrograph Markup** on a picture file, or run
`cosmic-ext-astrograph edit FILE`. It opens PNG, JPEG, WebP and GIF. **File, Open** opens another picture in a
window of its own.

![The markup window: a map with numbered steps, a text with an arrow, a highlighted line and two redactions](images/editor.png)

- Pick a tool in the toolbar or press its letter, then drag on the picture. Right-click a mark to delete it.
- Color, thickness and text size are on the right. In a narrow window they are under **Style**.
- **Select** (S) moves, resizes and deletes marks.
- **Text** (T): click and type. Esc finishes. Double-click text to edit it again.
- **Step** (N): each click adds the next number. Deleting one renumbers the rest.
- **Crop** (C): pull the handles or drag the area to keep, then press **Crop** or Enter. **Cancel** or Esc leaves the
  picture as it was.
- Ctrl and scroll to zoom. To move around a zoomed picture, scroll with two fingers or the wheel (Shift and the wheel
  go sideways), or hold Space and drag.
- The **View** menu has the zoom commands, the list of keys, and About with the version and links.

**Save** (Ctrl+S) writes the marks into the file and copies the result. A WebP or GIF file, or an animated or
16-bit PNG, is saved as a new PNG beside the original. **Save as** (Ctrl+Shift+S) opens the file chooser to write
another file, PNG or JPEG. **Copy** (Ctrl+C) copies the result without saving. Closing with unsaved marks asks
whether to Save, Discard or Cancel, and says which file Save writes.

To give the picture to another app, drag the button beside **Copy** into it. The app gets the picture as it is now,
marks and redactions included, as a PNG. Your file is not changed.

A picture file dropped on the window opens in a window of its own, as **Open another picture** does. A picture
dragged from a web browser, or a page from Paperchute, is first saved in your Pictures folder.

## Hiding private details

Use **Hide** (B) and drag over what to hide.

- **Solid** paints a flat block.
- **Blocks** paints random gray squares that use nothing from the picture.

Saving replaces the pixels in the file; nothing under the block is kept. Two places can still hold the old
picture: a clipboard history, if the picture was copied before you redacted it, and any other copy of the file.

## Copying text from a picture

This needs the `tesseract-ocr` package.

- **Copy text** on a thumbnail, or Ctrl+Shift+C in the markup window, copies the text in the whole picture.
- The **Copy text** tool (G) copies the text in an area you drag.

Text under a redaction is not read. Reading happens on your machine. A large picture takes a few seconds.

## Keyboard reference

### While selecting

| Key | Does |
|---|---|
| Space | Switch between region and window |
| Space while dragging | Move the region |
| Shift, Alt while dragging | Lock a direction, size from the center |
| Ctrl on release or click | The other place (**With Ctrl**) |
| Arrows, Shift+arrows | Nudge a drawn region by 1 or 10 pixels |
| Enter | Take the whole screen, or the drawn region |
| Tab | In window mode, the next window under the pointer |
| V | Switch between photo and video |
| O | Options |
| F6 | Move the keyboard to the toolbar and back |
| Z | Magnifier |
| ?, F1 | List of keys |
| Esc | Close the panel, then cancel |

With the keyboard on the toolbar, Tab, Shift+Tab and the arrows move, and Enter or Space presses.

### In the markup window

| Key | Does |
|---|---|
| Ctrl+O | Open another picture |
| Ctrl+S, Ctrl+Shift+S | Save, Save as |
| Ctrl+Q, Ctrl+W | Quit, close the window |
| Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y | Undo, redo |
| Ctrl+C, Ctrl+Shift+C | Copy the picture, copy its text |
| Delete, Esc | Delete the selected mark, deselect |
| Ctrl+0, Ctrl++, Ctrl+− | Fit, zoom in, zoom out |
| Ctrl+?, F1 | List of keys |
| Tab, Shift+Tab, Enter | Move between buttons, press one |
| S A L R E | Select, arrow, line, rectangle, ellipse |
| P H T N B C G | Pen, highlighter, text, step, hide, crop, copy text |

While typing text: Esc or Ctrl+Enter finishes, Enter starts a new line, Ctrl+Z drops the typing,
Ctrl+A selects all and Ctrl+V pastes. Tab does nothing until you finish.

## Command line

```
cosmic-ext-astrograph region            open the selection; again to close it. Ends a recording
cosmic-ext-astrograph window            open it in window mode
cosmic-ext-astrograph screen [NAME]     take a whole screen
cosmic-ext-astrograph desktop           all screens in one picture
cosmic-ext-astrograph window --active   the focused window
cosmic-ext-astrograph edit FILE         mark up a picture, trim an MP4 video
cosmic-ext-astrograph cancel | status | quit
cosmic-ext-astrograph serve             run the service
cosmic-ext-astrograph keys install [--replace] [--mac] | remove | status
```

The commands that take a picture accept one of `--other` (the **With Ctrl** place), `--copy` (the clipboard only,
no file) or `--save` (into a folder even if **Save to** is Clipboard only). Commands that take a picture start the service when none
is running.

## Troubleshooting

**The key does nothing.** Run `cosmic-ext-astrograph keys status`. If a key is bound to something else, run
`keys install --replace`, or pick a key in COSMIC Settings with the command `cosmic-ext-astrograph region`.

**"COSMIC did not allow the screenshot."** Install the Astrograph package from its website, then try again.

**"Could not save the screenshot."** The notification says why. The picture is on the clipboard. Free disk
space, or pick another folder under Options.

**"No video encoder works here."** Install the GStreamer plugins: `gstreamer1.0-plugins-good`,
`gstreamer1.0-plugins-bad`, `gstreamer1.0-plugins-extra`, `gstreamer1.0-gl` and `gstreamer1.0-libav`.

**Copy text says it needs one more part.** Install the `tesseract-ocr` package (and `tesseract-ocr-eng` if it
says it can’t read English).

**The file or folder window does not open.** Install `xdg-desktop-portal-cosmic`, then log out and in.

**Something else.** Errors are in the system log: `journalctl -t cosmic-ext-astrograph -t
cosmic-ext-astrograph-editor`. `cosmic-ext-astrograph quit` stops the service; the next command that takes a picture starts it again.
