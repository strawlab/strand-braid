# exe-dirs

Find the files installed beside the running program, also when it was started
through a symbolic link.

Our programs are shipped as a folder of files which belong together:
`braid-run` starts the `strand-cam` beside it, and `strand-cam` loads the Pylon
shim library beside it. The obvious way to find such a neighbour is to look in
the directory of `std::env::current_exe()`. That fails when the program was
started through a symbolic link in another directory, because on macOS and
Windows `current_exe()` gives the path of the link, not of the file it points
to. (On Linux it gives the file.) Package managers install programs just so:
the files go into a directory of their own and only links to the programs are
put on `PATH`.

`exe_dirs::dirs()` returns the directories to look in: the one the program was
started from and then, if it differs, the one in which the program's file
really is.

```rust
// The `strand-cam` beside this program, or `None` if there is none.
let strand_cam = exe_dirs::find(format!("strand-cam{}", std::env::consts::EXE_SUFFIX));
```

The directory the program was started from comes first, so an installation
made entirely of links (every file a link into a directory of its own, as Nix
and GNU Stow make them) finds its neighbours where the links are.
