# Pointer scanning

The address of a value usually differs each time a program runs. The variables of
the program itself keep their place relative to the program file, though, and a
chain of pointers often leads from one of them to the value. MemForge finds such
chains and follows them again later.

## Paths

```text
game.exe+0x1a40,0x10,-0x8
```

This path means:

1. Find where `game.exe` was loaded and add `0x1a40`.
2. Read the pointer there and add `0x10`.
3. Read the pointer at that address and subtract 8. This is the target.

The number of pointers is the depth, here 2. A path without offsets, such as
`game.exe+0x1a40`, is the address of a variable itself. An address can take the
place of the module: `0x7ff61a2b3c40,0x10`.

Modules are found by their file name without the folder. If two have the same
name, they cannot be the beginning of a path. On Linux, the memory without a name
right after a module holds its variables that begin as zero, and counts as a part
of it.

## Finding paths

The search goes backwards from the target:

1. Every aligned value in the searched memory that is an address of readable
   memory goes into a list, sorted by value. By default only writable memory is
   searched. Pointers have 4 or 8 bytes, depending on the process.
2. The list tells which pointers lead to the target or to a place shortly before
   it. These are the first level.
3. The same is done for each place of a level, which gives the next one. A place
   in a module ends the search in that direction and is the base of a path.

A place outside of the modules is only used in the first level that it appears in.
This rules out circles, but it also means that a longer way through the same place is
not found. The base in a module can have short and long paths.
At the end every path is followed once more, and those that no longer lead to
the target are dropped.

An offset never leaves the memory without gaps that the pointer points into.

## Limits

| Limit | Default | When it is reached |
|---|---|---|
| Depth | 5, at most 10 | Longer paths are not found |
| Offset | 4 KiB forwards, 0 backwards, at most 16 MiB | |
| Paths | 100,000 | The scan stops and says so |
| Paths of the same length from the same base | 100 | The rest is left out, and the scan says so |
| Links between pointers | 10 million | The scan stops and says so |
| Pointers | 50 million | The scan fails, as each takes up 16 bytes |

A smaller offset is the best way to get fewer and better paths. A program that uses
several gigabytes can have more than 50 million pointers. `--max-pointers` and the
settings of the terminal interface raise that limit.

## After a restart

Many paths work only by chance. Those that still lead to the value after the
program was started again are much more likely to be right:

1. Find the value with a scan, then its paths, and save them.
2. Start the program again and check the list. MemForge shows the most common
   targets.
3. Look at the targets and find the one that holds the value. The most common one
   is a good first guess, but paths that work by chance can agree as well.
4. Keep only the paths that lead there. Repeat this until few are left.

A snapshot can take the place of the process everywhere. It has to contain the
beginning of a module, or the module is treated as missing. A snapshot of all
readable regions always works.

An update of the program usually makes its paths useless.

## What is not found

- Pointers at addresses that are not a multiple of their size.
- Pointers that the program stores in another form, for example compressed or
  encrypted.
- Paths whose offsets change, such as a position in a list.
