# The window

`memforge-gui` does one task with as few steps as possible: find a number in a
program, and change it. On Windows it is part of the installer and on Linux it is the
AppImage, both under [releases](https://github.com/deriana/memforge/releases). To build it
yourself, run

```sh
cargo build --release -p memforge-gui
```

and open `target/release/memforge-gui`. Save your work in the other program first.

## Steps

1. **Choose the program.** The ones that were started last are at the top. Type a
   part of the name and press `Enter`, or click.
2. **Find the number.** Type what the program shows, such as `128`, and press
   `Enter`.
3. **Narrow it down.** Make the number change in the program, type the new one and
   press `Enter`. Repeat this until a few matches remain. The buttons "gone up",
   "gone down", "changed" and "stayed the same" help with a number that is not shown.
4. **Change it.** Choose a match, type the new value and press `Enter`. "Undo" puts
   the old value back.
5. **Keep it.** Tick "Freeze" next to a match, and the value stays as it is: MemForge
   looks at it ten times a second and puts it back if the program has changed it.
   Untick it to let the value go. "Change and freeze" does both steps at once.

If nothing is found, the window offers to search for the same number as a decimal
number, because many programs calculate with fractions. It then accepts what the
program may have rounded: `128` also finds 127.6, and `12.5` also finds 12.46.

## Values that are there again next time

Most programs put their values somewhere else after each start. "Remember" next to
"Change and freeze" looks for [pointer paths](pointer-scanning.md) that lead to the
selected match, which can take some seconds. Give it a name, such as `Money`. When
you open the same program again, the value is at the top without a search, and can be
changed with "Set" or frozen there.

- MemForge saves up to 200 paths for a value and goes where most of them lead. Compare
  the number with the program before you change it for the first time after a restart.
- "is this right?" means that only some of the paths still agree. Search for the value
  and remember it again with the same name. Only the paths that were right are kept
  then, so this also makes a good value more reliable.
- An update of the program can make all paths useless.
- "Add a path" at the top takes a path that you already know, such as one from
  `memforge pointer scan`.
- If the program moves a frozen value, MemForge follows it. While its paths lead
  nowhere or disagree, nothing is written.
- Some programs keep a copy of a value or multiply it, for example 1096 as 1096400.
  Then the number here differs from the one in the program.

The values of each program are in a file of their own, which the
[command line](cli.md) also reads as a list of paths. It contains names and paths, but
not the values. The folder is `%APPDATA%\MemForge` on Windows,
`~/Library/Application Support/MemForge` on macOS and `~/.local/share/memforge` on
Linux.

The list of matches shows the values as they are now. One that has changed since the search
stands out in color.

## Good to know

- The number field also takes the [conditions](cli.md#finding-a-value) of the
  command line, such as `> 100` or `10..20`.
- Only writable memory is searched, and the first 100 matches are shown.
- A frozen number does not go up either, so untick it before you want to earn more.
- Below the matches is a list of all frozen values, even after another search. It shows how
  often each was put back, and its boxes pause them.
- Frozen values are let go when you choose another program or close the window.
- "Show protected ones too" lists programs that the system does not let MemForge
  look into. Opening one usually fails.
- If the program is closed, its matches are of no use. Choose it again after the
  restart. Saved values are there again, and everything else needs a new search.

The full search for pointer paths, snapshots, protections, saved results and byte patterns are only in
the [terminal interface](tui.md) and the [command line](cli.md).
