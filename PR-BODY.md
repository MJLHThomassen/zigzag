<!-- claude-projects-attribution: {"github_login":"MJLHThomassenHadrian"} -->
_Requested by **Maarten Thomassen** · [project thread](https://claude.ai/code/project/chan_01ScLf4PmJuH1jUeVJXui9z3?thread=cmsg_01ScLf4PmJuH1jUeVJXui9z3YCZEwFtpL9aPV1UmL24Tdi)_

## What this does

In the Layers panel you could rename an object by double-clicking its name, but double-clicking a group only opened or closed it, so a group couldn't be renamed at all. Now a group is renamed the same way as an object, and there are two more ways to rename either:

- **Double-click a group's name** in Layers: its name turns into a field. A double-click anywhere else on the group's row still opens or closes it.
- **F2** renames what's selected: one object, or a whole group (as a click on its row or on the canvas selects it).
- **Rename** in the right-click menu of a layer or group, and as **Object › Rename** in the menu bar. Its key can be changed in Keyboard Shortcuts.

Enter keeps the new name, Escape leaves the old one, as for objects. It's one undo step. A group's id follows its name (as `Document::rename_group` already did for agents), so whether its row is open moves with it.

| Renaming a group in Layers | Object › Rename (F2) |
|---|---|
| ![Group name field](https://raw.githubusercontent.com/MJLHThomassen/zigzag/rename-groups-screenshots/rename.png) | ![Object menu](https://raw.githubusercontent.com/MJLHThomassen/zigzag/rename-groups-screenshots/menu.png) |

## How

- `Studio::renaming` now says what's renamed: `RenameOf::Object(uid)` or `RenameOf::Group(id, uid)` (the uid says which of a group's rows has the field when it's listed in runs).
- New `Action::Rename` (Object menu, F2). `rename_target()` decides what it's for; `start_rename()` opens the field and brings Layers out; an object's row is revealed (closed groups opened, scrolled to) the way the teacher's `layers_reveal` does.
- The name field is shared by object and group rows (`name_field`).
- The Layers help text, `docs/studio.md` and the guide mention F2 and Object › Rename. "Rename" was already translated, so no new strings.

## Tests

- New `a_group_is_renamed_by_double_click_f2_and_its_menu` (double-click, F2 for an object and a group, the row menu's Rename, undo, the row staying open).
- `cargo test --features gui --bin zigzag-studio`: everything passes except 5 tests that fail on main as well (the flyout tests and the Ukrainian pattern dialog fit test).
- Built and tried on Windows.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZGxENzJSnsETxYj4wu
