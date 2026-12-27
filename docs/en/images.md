# Inspect images

[ForkRock](../../README.md) · English / [Русский](../user/images.md)

Select an image in **Changes** or the **History** file list. If the window has room for a preview pane, ForkRock shows the image there automatically.

Press `Enter` or `i` to open the image full screen. You can also click **Image i** in the pane header or choose **View image** from the `;` menu.

While preparing terminal graphics, ForkRock shows **Loading image…**. Once ready, the first preview uses full graphics. If the terminal or helper lacks support, the built-in **Pixels** mode draws the image with coloured blocks. Press `p` in graphics mode to switch to blocks and again to restore graphics. The image follows terminal resizes. Press `Esc`, `Enter`, or `q` to return to the selected file.

## Choose a version

In **Changes**, press `d` to switch layers. **Disk** and **Total** show the working file. **Index** shows the staged version. For a deletion, ForkRock reads the version before removal. In **History**, the viewer follows the selected commit or comparison. Use `:image` without a path to inspect the selected file even if it has an unusual extension.

To open another file, use `Space p` or a command with a path relative to the worktree root. Separate components with `/` and quote paths containing spaces.

| Command in ForkRock | Version |
| --- | --- |
| `:image assets/logo.png` | File on disk. You can specify `:disk` explicitly. |
| `:image assets/logo.png :index` | Staged version. Resolve any conflicts for this file first. |
| `:image "assets/old logo.jpg" HEAD~1` | File in the parent of the current commit. Use its name at that revision. |

In a shell, the first command prints the image path, source, size and format. The second opens the current version from the index full screen.

```sh
forkrock --trust image assets/logo.png :index
forkrock --trust --yes image assets/logo.png :index
```

## Formats and limits

ForkRock detects PNG, JPEG, GIF, and WebP by content. The viewer accepts files up to 8 MiB, with up to 4,096 pixels on either side and 8,388,608 pixels in total. The decoder has a 64 MiB allocation budget. The process can use more memory overall.

ForkRock decodes the first frame and scales it down to fit within 1600 × 1200 if necessary. External tools receive only a fresh PNG without the original file path or metadata. ForkRock refuses symlinks in disk paths and excludes Git metadata directories.

## How graphics work

- In an interactive terminal, ForkRock checks [kitten icat](https://sw.kovidgoyal.net/kitty/kittens/icat/) for Kitty. [Chafa](https://hpjansson.org/chafa/man/) can display Sixel, Kitty, or iTerm graphics. In WSL or over SSH, the tool must be on `PATH` where ForkRock runs.
- Inside [tmux](https://man.openbsd.org/tmux.1), Sixel requires server support, the client's `sixel` feature, and known pixel dimensions for a character cell. ForkRock scales the image down if it exceeds the tmux input buffer. Kitty needs an `xterm-kitty` or `kitty` client, `kitten`, and `allow-passthrough` set to `on` or `all`. ForkRock leaves tmux settings in place.
- **Pixels** needs only a colour terminal with the `▀` glyph. Redirecting standard input or output limits the command to metadata.
- For damaged, oversized, or unsupported files, you can still inspect the available metadata. Use `:project files assets` to open the folder and choose a system viewer, or `:project edit assets/logo.png` with a suitable [external tool](projects.md). Both commands operate on the file on disk.
