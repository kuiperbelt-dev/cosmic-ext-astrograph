# Code carried in this repository

| Path | What it is | Source commit | License |
|---|---|---|---|
| `cosmic-ext-parts/` | menus, drawer, drag and drop and other window parts shared with other apps, and `new-id` for the change of app ID; do not edit it here | named in its `SOURCE` | GPL-3.0-or-later |
| `smithay-clipboard/` | the toolkit's clipboard and drag library with a patch, see its `PATCH.md`; copied by that repository's `tools/copy-to.sh --crate smithay-clipboard` | named in its `SOURCE` | MIT |
| `iced_graphics/` | libcosmic's renderer crate with one change, see its `PATCH.md` | the libcosmic revision in `Cargo.lock` | MIT |
