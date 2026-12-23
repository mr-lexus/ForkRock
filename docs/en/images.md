# Inspect images

[ForkRock](../../README.md) · English / [Русский](../user/images.md)

Use `image` to inspect metadata from the worktree, index, or a commit. To display the picture, use an interactive terminal with [Kitty graphics](https://sw.kovidgoyal.net/kitty/graphics-protocol/) support and install [kitten icat](https://sw.kovidgoyal.net/kitty/kittens/icat/).

## Choose a version

Use a path relative to the worktree root. Separate components with `/` and quote paths containing spaces.

| Command in ForkRock | Version |
| --- | --- |
| `:image assets/logo.png` | File on disk. You can specify `:disk` explicitly. |
| `:image assets/logo.png :index` | Staged version. Resolve any conflicts for this file first. |
| `:image "assets/old logo.jpg" HEAD~1` | File in the parent of the current commit. Use its name at that revision. |

1. Check the path, source, size, and detected format. For a Git object, check the blob ID. ForkRock reads the header and computes SHA-256 for files up to 8 MiB.
2. Press `Y` to display the image or `Esc` to cancel. If the file changed since the preview, ForkRock asks you to review it again.
3. Press `Enter` or `Esc` to close the image. ForkRock removes its own image by ID and restores the terminal screen.

In a shell, the first command prints the metadata. The second displays the version in the index at the time of that invocation.

```sh
forkrock --trust image assets/logo.png :index
forkrock --trust --yes image assets/logo.png :index
```

## Formats and limits

ForkRock detects PNG, JPEG, GIF, and WebP by content. The viewer accepts files up to 8 MiB, with up to 4,096 pixels on either side and 8,388,608 pixels in total. The decoder has a 64 MiB allocation budget. The process can use more memory overall.

ForkRock decodes the first frame, scales it down to fit within 1600 × 1200 if necessary, and sends a new PNG to `kitten`. The original file, path, and metadata stay out of the stream. ForkRock refuses symlinks in disk paths and excludes Git metadata directories.

## If you see only text

- Check that `kitten` is on `PATH` where ForkRock runs. Over SSH, this means the remote host. Redirected standard input or output disables graphics.
- In `tmux`, ForkRock checks the client terminal name and [allow-passthrough](https://man.openbsd.org/tmux.1). The client must identify as `xterm-kitty` or `kitty`. The value of `allow-passthrough` for the current pane must be `on` or `all`. ForkRock leaves those settings in place. Kitty uses Unicode placeholders through tmux. If detection fails, run ForkRock directly in Kitty.
- For damaged, oversized, or unsupported files, you can still inspect the available metadata. Use `:project files assets` to open the folder and choose a system viewer, or `:project edit assets/logo.png` with a suitable [external tool](projects.md). Both commands operate on the file on disk.
