# Terminal interface

```sh
memforge tui                      # snapshots are kept in the current folder
memforge tui --folder snapshots
```

It needs a terminal of at least 80 by 24 characters to be comfortable. Smaller
ones work, but cut text off. From 100 columns on, some lists have more columns
and the screens have longer names.
`?` shows all keys.

| Key | Action |
|---|---|
| `1` to `9`, `Tab` | Switch between screens |
| Arrows, `PgUp`, `PgDn`, `Home`, `End` | Move |
| `/` | Filter the list |
| `Esc` | Cancel the running operation, or go back |
| `q`, `Ctrl+C` | Quit |

## Screens

**Processes.** `Enter` attaches to the selected process and `x` detaches from
it. `s` changes the order and `r` reads the list again. The ACCESS column says
"not tried" until you attach. MemForge does not try every process by itself,
because security software can take that for an attack.

**Memory.** The regions of the attached process. `r`, `w`, `x`, `p` and `m` show
only readable, writable, executable, private or module regions, and `o` only
those with the same protection as the selected one. `Enter` opens the editor at
the start of a region, and `g` at an address or a
[pointer path](pointer-scanning.md#paths) such as `game.exe+0x1a40,0x10`. While the process is being watched, the list follows its changes.

`c` changes the protection of the selected region, after you have confirmed it.
The list then shows both, such as `r-- was rw-`. `u` restores it, and so do
detaching and quitting. The [command line guide](cli.md#changing-the-protection)
lists what is not possible.

**Editor.** It covers the memory screen until you press `Esc`, and `Enter` opens it
from the other screens as well. The arrows move over the bytes, where `??` stands
for the ones that cannot be read. Above them are the value under the cursor, what
it would be as another type, and whether you or the process changed it. This value
is always up to date; `r` reads the bytes around it again. `t` and `T` choose the
type. With the type `bytes`, 16 bytes are shown and you can write as many as you
type. `w` changes the value and `f` freezes it, after you have confirmed it. `m`
adds it to the monitor, `p` looks for pointer paths to it, and `g` goes to another
place.

**Scanner.** `t` chooses the type and `e` the [condition](cli.md#finding-a-value).
`Enter` starts the scan. Every further scan narrows the results down until `n`
begins a new one. The first 1000 results are listed, but all of them are kept.
If a scan fails or is cancelled, the results of the one before remain. `w`
changes the value of the selected result, after you have confirmed it. `S` saves
the results in the folder for snapshots, under the name of the program, and `l`
loads them, as long as the program has not been started again. `f`
freezes it, which means that MemForge writes the value again whenever the
process changes it. `m` adds it to the monitor. `p` looks for pointer paths to it.

**Freeze.** All frozen values with their current value and status. `Space` turns
one on or off and `a` all of them. `e` changes the value, `i` the interval in
milliseconds, and `d` lets the value go. Detaching ends all of them. The
[freeze engine](freeze-engine.md) has more details.

**Pointers.** Paths that lead to a value, and where they lead now. They stay when
you detach. After the program was started again, attach to it and press `r` to
follow them. `k` keeps only the paths with the same target as the selected one.
`s` saves the list in the folder for snapshots, under the name of the program, and
`l` loads it. `Enter` opens the editor at the target. The
[limits](pointer-scanning.md#limits) of the search are on the settings screen, and
the command line has more of them.

**Monitor.** Watched values with the current and the previous one, how often they
changed and when. Below the list are the latest changes of the selected value,
up to 100 of which are remembered, and when it was last read. `a` adds an address
or a pointer path, with a type such as `0x7ff61a2b3c40 f32` or else the one of the
scanner. `ptr` stands for an integer as large as a pointer. `n` gives
the value a name, `g` puts it in a group, `i` changes the interval in milliseconds
and `d` removes it. Detaching removes all of them. The times are in UTC.

**Snapshots.** `c` saves the regions that the memory screen shows, after you
have confirmed it. `Enter` checks whether a file is intact. To compare two
snapshots, press `b` on the older one and `d` on the newer one.

**Capabilities.** What MemForge can do on this system.

**Settings.** `Space` and the arrows change them. They last until MemForge is closed. By default only writable
memory is scanned, because values that change are stored there. Programs with much
memory can need a higher number of pointers for finding paths. A change of the
watch setting applies the next time you attach. Colors can also be turned off
with the environment variable `NO_COLOR`; nothing is shown by color alone.
