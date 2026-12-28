# The window

`memforge-gui` does one task with as few steps as possible: find a number in a
program, and change it. Build it with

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

The list shows the values as they are now. One that has changed since the search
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
  restart and search again.

Pointer paths, snapshots, protections, saved results and byte patterns are only in
the [terminal interface](tui.md) and the [command line](cli.md).
