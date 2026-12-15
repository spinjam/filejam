# filejam

A fast, native, dual-pane SFTP client written in Rust with GPUI, in the
spirit of ForkLift. Its look and widget vocabulary come from dbdelve.

## Running

```sh
cargo run            # debug
cargo run --release  # optimised
```

## What it does

- Two panes side by side. Each one shows this computer or any saved site.
  The focused pane is the brighter one.
- Sidebar with Favorites (Home, Desktop, Documents, Downloads, Computer) and
  saved sites. Each site shows a connection dot and has Edit and Disconnect
  buttons when you hover it.
- SFTP over SSH, using `russh` and `russh-sftp` (pure Rust). It signs in
  with the SSH agent first, then a key file (or `~/.ssh/id_ed25519`,
  `id_ecdsa` and `id_rsa`), then a password (also sent as
  keyboard-interactive).
- Host keys are checked against `~/.ssh/known_hosts`. A new key asks you to
  trust its SHA256 fingerprint. A changed key is refused.
- Copy between the panes with F5, the toolbar button or drag and drop. That
  covers upload, download, local to local and remote to remote. Folders are
  copied recursively, with progress, cancel and preserved modification
  times. You are asked before anything is overwritten.
- Drop files and folders on a single folder, in a list or a folder tree, to
  put them inside it. From the same pane they are moved, from the other pane
  copied. A move never overwrites: if a name is taken, nothing is moved.
- Open in Editor (F4, the File menu or a file's right-click menu) opens
  files in the text editor named in Settings, or the system's own if none
  is named. On macOS that is an app's name, like `Visual Studio Code`;
  elsewhere it is a command, like `code`. A local file opens where it is.
  A remote file is downloaded to a temporary copy, and every save is
  uploaded back, as in ForkLift. The copy is deleted when you disconnect
  or quit, unless its last upload failed.
- New folder, rename (also in the right-click menu), recursive delete (with confirmation), a filter,
  sorting by name, size, date or kind, hidden files, a breadcrumb (double
  click it to type a path, `~` works) and back/forward history.
- Tabs in each pane, each its own folder, selection and history. Tabs on one
  site share its connection, and closing the last of them ends it. Right click
  a tab or a site for what it offers.
- Duplicate Site, in a site's right-click menu, opens the form for a new site
  filled in from that one, password included. Nothing is saved until you do.
- Themes: Filejam Black, Dark and Light, Gruvbox, Catppuccin, GitHub, Tokyo
  Night, Dracula and One, each dark and light, all but Black also as glass.

Sites and settings are saved in `sites.toml` in the platform config directory
(`~/Library/Application Support/filejam` on macOS). Passwords and
passphrases go in the system keychain, never in the file.

## Keys

| Key | Action |
|---|---|
| ↑ ↓, ⇧↑ ⇧↓, ⌘A | move, extend the selection, select all |
| a letter or digit | first folder starting with it, else file; again for the next |
| ↩ / ⌘↓ | open |
| ⌫ / ⌘↑ | enclosing folder |
| ⌘[ ⌘] | back / forward |
| Tab | switch pane |
| F4 | open in editor |
| F5 / ⌘⇧C | copy to the other pane |
| F7 / ⌘⇧N | new folder |
| F2 | rename |
| F8 / ⌘⌫ | delete |
| ⌘R | refresh |
| ⌘L | go to folder |
| ⌘⇧. | show hidden files |
| ⌘N | new site |
| ⌘T, ⌘W | new tab, close tab |
| ⌃⇥, ⌃⇧⇥ | next tab, previous tab |
| ⌘⇧D | disconnect |
| ⌘⇧T | transfers |
| ⌘⌥S | sidebar |

## Tests

```sh
cargo test
# Against a real server:
docker run --rm -d --name sftp -p 2222:22 atmoz/sftp:alpine tester:secret:::upload
FILEJAM_TEST_SFTP=localhost:2222:tester:secret cargo test -- --ignored
```

`FILEJAM_KNOWN_HOSTS` points host-key checks at a different file. The live
test uses it so it never touches `~/.ssh/known_hosts`.

## Notes

- `vendor/` holds the gpui and gpui-component patches from dbdelve (backdrop
  blur, alpha compositing). The versions are pinned exactly, the same as in
  dbdelve.
- The licence is GPL-3.0, because code comes from dbdelve.
