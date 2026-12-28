# User guide

This guide follows one example from beginning to end: a number in a program that
you own is 128, and you want it to be 9999. [The window](gui.md) is the
easiest way to do that. This guide uses the terminal interface, which can do more. The
[command line](cli.md) and the [terminal interface](tui.md) have guides of their own with every option.

## Before you begin

- Build the program with `cargo build --release`. It is then at
  `target/release/memforge`.
- `memforge capabilities` shows what works on your system. If access is denied,
  see [platform support](platform-support.md).
- Save your work in the other program. A wrong change can crash it or damage what
  it saves.
- Use MemForge only on processes that you own or have permission to examine, and
  not to gain an advantage in online games. A number that a server keeps cannot be
  changed this way anyway: the program only shows a copy of it.

## Finding the number

Open `memforge tui`, choose the process with `/` and press `Enter`. Then press `3`
for the scanner.

1. Press `e`, type `128` and press `Enter`. There are usually many results.
2. Make the number change in the program, for example to 120.
3. Press `e`, replace the condition with `120` and press `Enter`. Only addresses
   that held 128 before and hold 120 now are left.
4. Repeat this until a few results remain.

If nothing is left, the number is probably stored in another way:

| Try this | Because |
|---|---|
| Press `n` for a new scan and `t` until the type is `f32` or `f64` | Many programs calculate with fractions |
| The condition `128 +- 0.5` with these types | The program shows 128 but stores 127.6 |
| `unknown` first, then `decreased by 8` or `decreased` | The number is stored in other units, or only shown as a bar |
| Turn off "Scan only writable memory" in the settings | Rarely, the number is elsewhere |

To go on later, press `S` to save the results and `l` to load them. That works as
long as the program has not been closed.

## Changing it

Select a result and press `w`, type `9999` and press `Enter`. MemForge shows what
it will do and waits for `y`.

- If the program shows the new number, you are done.
- If only the display changes, or the number jumps back, the address is a copy. Try
  the other results.
- To keep the number, press `f` instead. MemForge then writes it again whenever
  the program changes it. The screen `4` lists such values, and `Space` turns one
  off.

## Finding it again

The address differs after the program was started again. To avoid searching from
the beginning, press `p` on the right result. The screen `5` then lists
[paths](pointer-scanning.md) from the program to the number, and `s` saves them.

Next time, attach to the program, press `5` and then `l`. Paths that still lead
to the number are the good ones: select one, press `k` to keep only those with the
same target, and save them again. After one or two restarts, one of them can take
the place of the address:

```sh
memforge memory write 5678 "game.exe+0x1a40,0x10,0x8" 9999
```

If the search says that there are too many pointers, raise "Most pointers in
memory" in the settings. Each million takes up 16 MB.

## Seeing what happens

- `m` on a result adds it to the monitor on screen `6`, which shows every change.
- `Enter` opens the editor, which shows the bytes around a value.
- `c` on the snapshot screen saves memory to a file. Two of them can be compared to
  find out what an action has changed. Such files can contain passwords.

## When something goes wrong

| Message | What it means |
|---|---|
| permission denied | The system does not allow it. The message says what it requires |
| its protection does not allow writing | The program itself may not write there either, so it is the wrong address |
| the process replaced the new value right away | The program keeps the number elsewhere. Try other results, or freeze it |
| not known to be the same | The saved results come from another run of the program. Begin a new scan |
| limit exceeded | The message says which limit, and what to do |
