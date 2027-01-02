# Toolbar of the selection screen
photo = Photo
video = Video
record = Record
screen = Screen
window = Window
region = Region
options = Options
options-timed = Options · { $seconds } s
options-clipboard = Options · Clipboard only
options-timed-clipboard = Options · { $seconds } s · Clipboard only
tip-photo = Photo · V
tip-video = Video · V
tip-record = Record · Enter
tip-record-off = Drag a region to record it
tip-screen = Screen · Enter
tip-window = Window · Space
tip-region = Region · Space
tip-options = Options · O
tip-cancel = Cancel · Esc
save-to = Save to
save-screenshots = Pictures/Screenshots
desktop = Desktop
clipboard-only = Clipboard only
other-folder = Other folder…
other-folder-named = Other folder: { $name }
with-ctrl = With Ctrl
timer = Timer
timer-none = None
timer-seconds = { $seconds } s
show-pointer = Show pointer
pointer = Pointer
pointer-hide = Hide
pointer-show = Show
pointer-highlight = Highlight
record-h265 = Full width, in H.265
make-smaller-when-done = Make smaller when done
smaller-off = Off
sound = Sound
sound-none = None
sound-system = System
sound-microphone = Mic
sound-both = Both
remember-selection = Remember last selection
show-thumbnail = Show thumbnail
show-magnifier = Show magnifier
copy-to-clipboard = Copy to clipboard
shutter-sound = Shutter sound
keys-switch = Super+Shift+S and Print Screen
keys-button = Keys  ?
keys-heading = Keys
offer-question = Use Super+Shift+S and Print Screen for this?
offer-question-ctrl = Add the keys with Ctrl too?
set-up = Set up
not-now = Not now
ok = OK
undo = Undo
cancel = Cancel
keys-set = Keys set
# $keys: key names such as "Super+Shift+S", with commas between them
keys-taken = { $count ->
    [one] { $keys } is taken
   *[other] { $keys } are taken
}
keys-not-set = Could not set up the keys
keys-not-removed = Could not remove the keys

# The list of keys on the selection screen: a key, then what it does
help-drag = Drag
help-drag-does = Take that region
help-space = Space
help-space-does = Region or window
help-space-drag = Space while dragging
help-space-drag-does = Move the region
help-shift-alt = Shift, Alt while dragging
help-shift-alt-does = Lock a direction, size from center
help-ctrl = Ctrl on release or click
help-ctrl-does = The other place (With Ctrl)
help-arrows = Arrows, Shift+arrows
help-arrows-does = Nudge by 1 or 10 pixels
help-enter = Enter
help-enter-does = Whole screen or drawn region
help-tab = Tab
help-tab-does = Next window under the pointer
help-o = O
help-o-does = Options
help-f6 = F6
help-f6-does = Move to the toolbar and back
help-v = V
help-v-does = Photo or video
help-z = Z
help-z-does = Magnifier
help-list = ?, F1
help-list-does = This list
help-esc = Esc
help-esc-does = Close, then cancel

# The line at the pointer
hint-drag = Drag to select
# $what: the size or the hint; $to: where the picture goes
label-to = { $what } · { $to }
place-screenshots = Screenshots
place-desktop = Desktop
place-clipboard = Clipboard
place-folder = Folder

# Thumbnails and pinned pictures
copy = Copy
copy-text = Copy text
pin = Pin
show-in-files = Show in Files
trim = Trim
make-smaller = Make smaller
making-smaller = Making it smaller…
delete = Delete
save = Save
mark-up = Mark up
close = Close
saved = Saved
copied = Copied
text-copied = Text copied
copied-not-saved = Copied, not saved
deleted = Deleted

# The offer of keys, as a notification
offer-summary = Use Super+Shift+S and Print Screen for screenshots?
offer-body = Also with Shift, Alt or Ctrl. Click to choose.
offer-result = Astrograph keys

# File windows
folder-title = Folder for screenshots
png-image = PNG image
jpeg-image = JPEG image
mp4-video = MP4 video

# Notifications about problems
folder-not-kept = Could not keep the folder
folder-not-kept-body = The settings could not be saved. The disk may be full, or your settings folder is write-protected.
folder-not-chosen = Could not choose a folder
folder-not-chosen-body = The folder window did not open. Install the “xdg-desktop-portal-cosmic” package, then log out and back in.
shot-failed = Could not take the screenshot
selection-failed = The selection screen failed to open. Press the key again.
picture-not-made = The picture could not be made. Take it again.
nothing-to-capture = Nothing to capture
no-window-active = No window is active. Click a window, then press the key again.
screen-no-picture = the selected screen has no picture.
window-no-picture = the selected window has no picture.
no-screen-to-capture = there is no screen to capture.
screens-not-joined = the screens could not be put together.
# $name: the screen asked for; $screens: the names of the screens there are
screen-unknown = no screen is named { $name }; the screens are { $screens }.
screen-unknown-none = no screen is named { $name }; the screens are none.
screen-none = no screens.
screen-failed = { $name }: { $why }
capture-unreadable-screen = The screen could not be read. Try again, or log out and back in.
capture-old-desktop = This version of the desktop can’t take screenshots with Astrograph. Update COSMIC, then try again.
capture-refused = COSMIC did not allow the screenshot. Install the Astrograph package from its website, then try again.
capture-stopped = COSMIC stopped the screenshot. Try again.
capture-timed-out = COSMIC did not answer in time. Try again.
capture-not-ready = The screen was not ready. Try again.
capture-window-gone = That window is gone. Pick another one.
capture-bad-picture = The picture could not be read. Update COSMIC, then try again.
screenshot-problem = Screenshot problem
save-failed = { $reason ->
    [full] Could not save the screenshot: there is no space left on the disk.
    [permission] Could not save the screenshot: Astrograph has no permission to write there.
    [read-only] Could not save the screenshot: the folder is read-only.
    [no-folder] Could not save the screenshot: the folder does not exist.
    [not-folder] Could not save the screenshot: the folder is a file.
    [too-many-files] Could not save the screenshot: too many files are open.
   *[disk] Could not save the screenshot: the disk reported an error.
}
copy-failed = Could not copy the screenshot to the clipboard.
kept-in-folder = It is saved in the folder.
kept-on-clipboard = It is on the clipboard.
picture-lost = The picture was lost. Take it again.
advice-free-space = Free some space, or pick another folder under Options.
advice-other-folder = Pick another folder under Options.
could-not-copy-text = Could not copy text
could-not-copy-text-body = The text could not be read. Open the picture and try the Copy text tool.
could-not-copy = Could not copy
could-not-copy-body = The picture could not be copied. Open it and copy it from there.
could-not-save = Could not save
could-not-save-body = The picture is still on the clipboard. Pick another folder under Options.
could-not-delete = Could not delete
could-not-delete-body = The picture could not be moved to the trash. Delete it in your file manager.
could-not-undo = Could not undo
could-not-undo-body = The picture is still in the trash. Restore it in your file manager.
editor-not-opened = Could not open the editor
editor-not-opened-body = The editor did not start. Install Astrograph again.
file-not-shown = Could not show the file
file-not-shown-body = No program opened the folder. Open it in Files.
could-not-pin = Could not pin
could-not-pin-body = The picture could not be pinned. Take it again.

# Copy text, in the editor and on thumbnails
ocr-missing = Copy text needs one more part. Install the “tesseract-ocr” package, then try again.
ocr-no-text = No text was found in the picture.
ocr-canceled = Reading the text was canceled.
ocr-missing-language = Copy text can’t read English yet. Install the “tesseract-ocr-eng” package, then try again.
ocr-failed = The text could not be read.

# Recording
recording-failed = Could not record
recording-problem = Recording problem
recording-target-gone = What was to be recorded is no longer there.
recording-refused = The desktop did not allow the recording.
recording-no-encoder = No video encoder works here. Install the GStreamer plugins (good, bad, extra, gl and libav) and try again.
recording-still-saving = The last recording is still being saved. Try again in a moment.
recording-no-sound = The microphone or the system sound could not be opened.
recording-no-file = The video could not be written to the Videos folder.
recorder-stopped = The recorder stopped on a fault, and nothing was saved.
recording-broke-off = The recording broke off early. What was recorded until then is saved.
made-smaller = Recording made smaller
made-smaller-body = { $before } MB is now { $after } MB. The first version is in the trash.
already-small = Recording left as it was
already-small-body = It is about as small as it gets.
not-made-smaller = Recording not made smaller
not-made-smaller-body = The recording is unchanged.
recording-low-disk = The disk is almost full, so the recording was stopped and saved.
video-not-opened = Could not open the video
video-not-opened-body = No app opened it. Show in Files finds the file.

# The signs on screen while recording
record-pause = Pause
record-resume = Resume
record-stop = Stop
record-saving = Saving…
record-icon-title = Recording
record-icon-tip = Click to stop
recording-no-sign = Nothing on the screen could show that it is recording. Add the status area to the panel, or record a smaller region.
