# Test plan before calling it usable

The automatic tests run against a small program of our own. They cannot show
whether MemForge works with a real program, in a real terminal or on a Mac. This
list covers that. Tick an entry off only after trying it, and note the version,
the system and the program that was used.

Use a program that you own and that runs offline, and save its data first.

## 1. A real program (required)

- [ ] `memforge process list --filter <NAME>` shows it, and attaching works
- [ ] Search for a number that is visible, change it in the program, narrow the
      results down to fewer than ten
- [ ] Change the number with `w`. The program shows it and keeps running for ten
      minutes
- [ ] Freeze it with `f`, then use the program so that it would change. It stays
- [ ] Turn freezing off. The number changes again
- [ ] Find pointer paths with `p`, save them, start the program again, load them:
      at least one still leads to the number
- [ ] Repeat the search with a number that is stored as a fraction, with `+-`
- [ ] Close the program while MemForge is attached and has a frozen value. MemForge
      says so and does not crash
- [ ] The computer stays usable during a scan

## 2. The terminal interface on Windows (required)

- [ ] It looks right in Windows Terminal, at 80 by 24 and at full size
- [ ] All nine screens open, and `?` lists the keys
- [ ] The terminal is normal again after `q` and after Ctrl+C
- [ ] Change a protection on the test program, then quit: it is restored
- [ ] The same with `memforge memory protect` and Ctrl+C

## 3. The window on Windows (required for `memforge-gui`)

- [ ] The steps of [the window](gui.md) work with a real program, from choosing it to a
      frozen value
- [ ] Everything is readable at the smallest and at full size, in light and dark mode
- [ ] Closing the window lets a frozen value go
- [ ] A value saved with "Remember" is right again after a restart of the computer

## 4. An AI agent (required for `memforge mcp`)

- [ ] Set it up as in [AI agents](mcp.md) without `--write`. The agent finds a value
      and cannot change it
- [ ] With `--write`, "make 128 to 9999" works from beginning to end
- [ ] Asked about a process that was not allowed, the agent gets nowhere
- [ ] A frozen value is let go when the agent's program is closed

## 5. Other systems (required for a release)

- [x] CI passes on Windows, Linux and macOS
- [ ] The audit workflow finds no vulnerability
- [ ] The release workflow creates a draft, and its archive for Windows runs on a
      computer without Rust
- [ ] Attaching to a program on a real Mac, or macOS stays marked as only tested in CI

## 6. Good to have

- [ ] A 32-bit program
- [ ] A program with more than 4 GiB of memory
- [ ] A native Linux system, not WSL
- [ ] One hour with ten frozen values: memory and processor time stay the same
- [ ] Someone else follows the [user guide](user-guide.md) without help

## When is it usable?

- **For yourself:** part 1 is done, and part 2 or 3 for the interface that you use.
- **With agents:** part 4 is done as well.
- **For others, as version 0.1.0:** part 5 is done, too.

Anything that fails becomes an issue with the steps to repeat it, and a test if the
test program can show the problem.
