# Menus
menu-file = File
menu-edit = Edit
menu-view = View
open = Open…
save = Save
save-as-menu = Save as…
show-in-files = Show in Files
quit = Quit
undo = Undo
redo = Redo
copy-picture = Copy the picture
copy-text = Copy text
delete-mark = Delete the selected mark
fit-window = Fit the window
zoom-in = Zoom in
zoom-out = Zoom out
keys-menu = Keyboard shortcuts…
# $app: the program's name
about-app = About { $app }…

# About
about-comments = Take and mark up screenshots on the COSMIC™ desktop
source-code = Source code
send-feedback = Send feedback

# The list of keys
keys-title = Keyboard shortcuts
close = Close
group-file = File
group-edit = Edit
group-view = View
group-tools = Tools
group-typing = While typing
group-controls = Controls
group-zoomed = Zoomed in
key-open = Open
key-save-as = Save as
key-crop = Crop
key-deselect = Deselect
key-delete = Delete
key-esc = Esc
key-enter = Enter
typing-finish = Finish the text
typing-finish-keys = Esc, Ctrl+Enter
typing-line = New line
typing-undo = Undo the typing
typing-undo-keys = Ctrl+Z
typing-select = Select all, paste
typing-select-keys = Ctrl+A, Ctrl+V
controls-move = Move between buttons
controls-move-keys = Tab, Shift+Tab
controls-press = Press the focused button
zoomed-move = Move the picture
zoomed-move-keys = Space and drag, scroll
zoomed-zoom = Zoom
zoomed-zoom-keys = Ctrl and scroll

# Tools
tool-select = Select
tool-arrow = Arrow
tool-line = Line
tool-rectangle = Rectangle
tool-ellipse = Ellipse
tool-pen = Pen
tool-highlighter = Highlighter
tool-text = Text
tool-step = Step number
tool-hide = Hide
tool-crop = Crop
tool-grab = Copy text from an area
# $name: the tool; $key: its letter
tool-tip = { $name }  ({ $key })

# Controls
color = Color
thickness = Thickness
text-size = Text size
hide = Hide
solid = Solid
blocks = Blocks
crop = Crop
cancel = Cancel
style = Style
reading-text = Reading text…
tip-undo = Undo  (Ctrl+Z)
tip-redo = Redo  (Ctrl+Shift+Z)
tip-copy = Copy  (Ctrl+C)
tip-drag = Drag to another app
tip-save = Save  (Ctrl+S)
dismiss = Dismiss
delete = Delete

# No picture open
cannot-open = Cannot open this file
open-another = Open another picture…

# The question before closing
save-changes = Save your changes?
discard = Discard
# $name: the file Save writes; $original: the opened file; $folder: the folder's name
close-new = Save makes { $name }. { $original } stays as it is.
close-new-in = Save makes { $name } in { $folder }. { $original } stays as it is.
close-replace = Save replaces { $name }.
close-replace-in = Save replaces { $name } in { $folder }.

# File windows
open-picture-title = Open a picture
save-as-title = Save as

# Notices
saved = Saved
saved-over = Saved over the original
saved-final = Saved. What you covered is final
saved-as = Saved as { $name }
saved-as-covered = Saved as { $name }. The original still shows what you covered
note-other-names = Another name for this file still has the old picture
note-clipboard-history = Clipboard history may still have the original
# Two notices in one
note-join = { $first }. { $second }
copied = Copied
text-copied = Text copied
no-text-found = No text found
stale-read = The picture changed, so no text was copied

# Problems
no-chooser = The file window did not open. Install the “xdg-desktop-portal-cosmic” package, then log out and back in.
text-not-copied = The text could not be copied to the clipboard.
cover-failed-closing = The picture without the cover may still be on the clipboard. Copy something else, then close.
cover-failed = The picture without the cover may still be on the clipboard.
cover-failed-dragged = The clipboard or a file you dragged out may still hold the picture without the cover.
picture-not-copied = The picture could not be copied to the clipboard.
window-not-started = Another window did not start.
no-browser = Could not open a browser. The address is { $url }
no-font = No font could be loaded: { $why }.
outside-picture = The area is outside the picture.
open-missing = This file is gone. It was moved or deleted. Open another picture.
open-not-a-picture = This file is not a picture the editor can open. It opens PNG, JPEG, WebP and GIF.
open-denied = This file cannot be read: permission denied. Check its permissions.
open-unreadable = This file cannot be read: { $why }. Check its permissions.
save-vanished = The file is gone. Use Save as to keep your marks.
save-read-only = This file or its folder is read-only. Use Save as to pick another.
save-changed = Another program changed this file. Saving would undo that. Use Save as to keep your marks.
save-exists = A file with this name already exists.
save-bad-name = The name must end in .png, .jpg or .jpeg.
save-no-folder = That folder does not exist. Pick another name.
save-full = There is no space left on the disk. Free some space and save again, or use Save as to save somewhere else. Your marks are still here.
save-no-free-name = Saving failed: no free file name beside the original. Your marks are still here; try Save as.
save-other = Saving failed: { $why }. Your marks are still here; try Save as.
drag-failed = The picture could not be made ready to drag.
only-pictures = Only pictures can be dropped here.
drop-not-saved = The dropped picture could not be saved.

# The trim window
save-as-gif = Save as GIF…
start-here = Start here
stop-here = End here
keep-all = Keep everything
play = Play
pause = Pause
tip-play = Play  (Space)
tip-pause = Pause  (Space)
tip-trim-save = Save  (Ctrl+S)
# $part: the time that is kept; $all: the length of the recording
part-of = { $part } of { $all }
saving = Saving…
making-gif = Making the GIF…
gif-width = Width
gif-rate = Pictures a second
save-gif = Save GIF
# $size: a number; $length: a time like 0:40
about-megabytes = About { $size } MB, { $length }
measuring = Working out the size…
key-save-as-gif = Save as GIF
key-step = One picture back or on
key-step-keys = Left, Right
key-play = Play or pause
key-play-keys = Space
key-ends = Go to the start or the end
key-ends-keys = Home, End
# $length: a time like 0:40.8
close-trim = Save keeps { $length } of the recording. The original goes to the trash.
trim-saved = Saved. The original is in the trash
trim-changed = Another program changed this recording meanwhile. Save again.
trim-failed = The recording could not be saved. It is still as it was.
gif-failed = The GIF could not be saved.
recording-unreadable = It is not a recording, or a video package is missing. The manual lists the packages.
