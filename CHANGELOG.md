# Astrograph changelog

## 0.4.1 (not released yet)

- **Save as** in the Trim window lists the videos in the folder. It offered PNG and JPEG as file types and hid them.
- On Ubuntu 24.04 and Debian 13, a trimmed video no longer loses its last picture.

## 0.4.0 (2027-01-01)

- **Trim**, on a video's thumbnail, opens a window with a timeline of small pictures. Drag its ends to what you want to
  keep and click **Save**. The cut is exact, and the first version goes to the trash.
- **Save as GIF**, in the same window, writes the chosen part as a GIF and shows the expected size before.
- A video with sound no longer starts with up to two seconds of gray. About one in three did.

## 0.3.0 (2027-01-01)

- Screen recording: choose **Video** in the selection, then a region, a window or a screen. Super+Shift+S stops it. The
  video is an MP4 in Videos/Screen recordings, and gets a thumbnail like a picture.
- Under **Options**, a video can have the system sound, the microphone or both. There is none at first.
- **Pointer** hides the pointer in a video, shows it, or highlights it with a yellow ring.
- **Make smaller**, on a video's thumbnail, writes the video again with more compression while you go on working. The
  first version goes to the trash. **Make smaller when done**, under **Options**, does it for every video, in H.265 or AV1.
- Screens wider than 4096 pixels can be recorded at full width in H.265, a switch under **Options**.
- The markup window has a button beside **Copy** that you drag into another app to give it the picture as it is
  now, with its marks.
- A picture dropped on the markup window opens in a window of its own.
- **Copy** in the markup window works for a JPEG that carries a color profile.
- A second picture of the same name gets (1), then (2), instead of starting at (2).
- An open panel menu stays in the picture. It used to close before the picture was taken.
- With a timer, the chosen region stays marked and the rest of the screen stays dimmed during the countdown.

## 0.2.5 (2026-12-30)

- Buttons and spacing follow the density set in COSMIC.
- Problems are written to the system log.

## 0.2.4 (2026-12-27)

- Messages in plain words.
- **Ctrl** with a key sends the picture to the other place: **With Ctrl** under Options, **Clipboard only** unless you
  choose otherwise. It works on release or click in a selection, and as Ctrl+Print Screen and the other keys with Ctrl.
  Keys set up before are offered the new ones once.
- The line at the pointer says where the picture will go.
- New `--other` and `--save` on the capture commands, and `--copy` on all of them.
- A new icon: a camera between the corners of a selection, on brass.
- A new ID, `dev.kuiperbelt.Astrograph`. Your settings, keys, login choice and default picture app carry over.
- In the markup window, **Keyboard shortcuts** and **About** open beside the picture when the window is wide enough.
- **Quit** (Ctrl+Q) ends the File menu. Ctrl+W still closes the window.
- The color dots follow the desktop's Square style.
- **About** has a link to send feedback.
- Cover something with **Hide** and the clipboard's copy of the picture is covered too.
- After **Save**, marks can still be moved and undone until you close the window. A save with something covered is
  final, and says so.
- A picture that is only copied gets a thumbnail too. It says **Copied, not saved** and has a **Save** button.
- While **Clipboard only** is chosen, the Options button says so.
- A pinned picture has a close button under the pointer, and a right-click menu with Copy, Mark up and Close.
- The Options button names a chosen timer. A click on the countdown cancels it.
- A new mark stays selected, so color, thickness and **Delete** act on it.
- **Crop** has handles, and **Crop** and **Cancel** buttons (Enter and Esc). The picture then shows only what is kept, and
  **Undo** brings the rest back.
- A thumbnail stays after **Copy** and **Copy text**, and says what was copied.
- **Show in Files** on the thumbnail and in the editor's **File** menu.
- The capture toolbar has a close button. Until your first picture, **Drag to select** follows the pointer.
- The line and the magnifier at the pointer no longer go under the capture toolbar.
- On a low screen the options open in two columns, so they no longer cover the capture toolbar.
- Closing the markup window after **Copy** no longer asks to save.
- In the markup window the **Redact** tool is now a button that says **Hide**, and **Save** is a button with its
  name. **Save as** and **Copy text** of the whole picture are in the menus.
- In the markup window, hold Space and drag, or scroll, to move a zoomed picture. **Ctrl** and scroll zooms.
- Closing the notification about the Print Screen keys no longer stops the question for good, and the notification
  names all the keys it sets up.
- The size shown for a window that is partly off the screen is the size that is saved.
- The Options panel is no longer see-through.
- In the markup window a right-click on a mark offers **Delete**, the tool buttons are easier to hit in a small window,
  the style panel makes way for the list of keys, and the highlighter shows its color.

## 0.2.3 (2026-12-26)

- Double-clicking an entry in a menu no longer closes the app.
- Keeps running when its log cannot be written.

## 0.2.2 (2026-12-25)

- **Save as** uses the system's file chooser.
- Closing with unsaved marks says which file Save writes. Enter saves.
- Results such as "Saved" and "No text found" show briefly at the bottom and no longer move the picture.
- Setting up the keys takes one click, with Undo. A switch under **Options** turns them on or off.
- The thumbnail is a little larger, and its buttons stand beside the picture instead of over it. Each shows its name
  under the pointer.
- **Delete** on the thumbnail can be undone for a few seconds.
- Pictures of a window on a scaled screen are saved at the screen's real pixels, as pictures of a screen or region are.
  Parts that are covered or off the screen are a little softer.
- The thumbnail of a window taken with Alt+Print Screen is sharp on a scaled screen.
- A click on Options or another button of the selection bar always shows its result at once, also on a busy computer.
- Shorter texts.
- About says "Source code" instead of "Repository".
- Menus open on every click, also right after another menu was used or closed. Escape closes an open menu.

## 0.2.1 (2026-12-24)

- Voice typing and input methods such as Fcitx can write in the text you add to a picture.
- A shutter sound when you take a picture. Turn it off with **Shutter sound** under Options.
- The package now includes the licenses of the fonts built into it.

## 0.2.0 (2026-12-22)

- A thumbnail after each picture, to copy, drag into another app, pin, delete or mark up.
- A markup window with arrows, boxes, pen, text, numbered steps, redaction and crop.
- Copy the text in a picture, read on your computer with Tesseract.
- Shift+Print Screen takes all screens, and Alt+Print Screen takes the focused window.
- The magnifier is off at first. Press Z or turn it on under Options.
- A list of keys while selecting (? or F1), and new options for the thumbnail, magnifier and clipboard.
- Error messages say what to do next.

## 0.1.0 (2026-12-19)

- First release: takes a screenshot of a region, a window or a whole screen, saves it as a PNG and copies it.
