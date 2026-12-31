# Installing zettel

zettel is not yet something you can download and double-click.
You download its *source code* (the text its authors wrote), and your own computer turns it into a program.
The tools that do this come from the Rust project.
You install them once, and you do not have to learn any Rust to use them.

## Which computers

| System | State |
|---|---|
| macOS | tried, on a Mac with an Apple processor, with Rust 1.101 |
| Linux | should work, but it has not been tried |
| Windows | not tried; these instructions do not cover it |

zettel needs version 1.89 of Rust or newer.
You also need an internet connection, for the downloads.

## 1. Open a terminal

On macOS, open the application called *Terminal* (press Command and the space bar, type `Terminal`, and press Return).
On Linux, look for *Terminal* among your applications.

In what follows, type or paste each line into the terminal and press Return.
Wait until it finishes, which is when the terminal is ready for a new line again, before you type the next one.

## 2. Get the basic tools

You need `git`, which downloads source code, and a *C compiler*, a standard tool that the Rust tools rely on.

On macOS, this command installs both.
If it answers that they are already installed, carry on.

```sh
xcode-select --install
```

On Debian, Ubuntu, and their relatives, the following should do (not tried here).
`sudo` asks for your password, and nothing appears on the screen while you type it.

```sh
sudo apt install git curl build-essential
```

## 3. Get the Rust tools

The installer is called *rustup*.
Its home page, <https://rustup.rs>, shows the command to run. For macOS and Linux it is this:

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

The command downloads a script and runs it, so it is reasonable to check the address against the page before you press Return.
The installer asks a question or two; accept the standard installation that it proposes.

Then **close the terminal and open a new one**, so that it notices the new tools.
This command should answer with a version number of 1.89 or higher:

```sh
rustc --version
```

```text
rustc 1.101.0 (4fe83d837 2026-12-22)
```

Your numbers will differ.
If you had Rust already and its number is lower than 1.89, run `rustup update`.
`cargo`, which you meet below, is the tool that rustup installs to build and install programs.

## 4. Download the source code

These two lines copy the source code into a new folder called `Zettel`, inside your home folder, and move the terminal into it.

```sh
cd ~
git clone https://github.com/rafaelab/Zettel.git
```

```sh
cd Zettel
```

## 5. Build and install

```sh
cargo install --locked --path crates/zettel-cli
```

This takes a while, and many lines scroll past.
`--path` says which part of the folder holds the program.
`--locked` asks for exactly the versions of the borrowed components that are recorded with the source code.
The last lines should say that zettel has been installed.

## 6. Check that it works

```sh
zettel --version
```

```text
zettel 0.1.1
```

That is all.
You can now use zettel from any folder.

## If the terminal does not find zettel

You may see `command not found: zettel`.
The terminal looks for programs in a list of folders called the `PATH`, and zettel was put in the folder `.cargo/bin` of your home folder.
rustup normally adds that folder to the list, so first try a new terminal.

If that does not help, add the folder yourself.
On macOS:

```sh
echo 'export PATH="$HOME/.cargo/bin:$PATH"' >> ~/.zshrc
```

On most Linux systems, write `~/.bashrc` in place of `~/.zshrc`.
Then open a new terminal and try `zettel --version` again.

## Updating

To get a newer zettel, download the changes and install again.

```sh
cd ~/Zettel
git pull
cargo install --locked --path crates/zettel-cli
```

To update the Rust tools, run `rustup update`.

## Removing

`cargo uninstall zettel-cli` removes the program, and `rustup self uninstall` removes the Rust tools as well.
The folder `Zettel` can then be deleted like any other folder.

## If something goes wrong

| What you see | What to do |
|---|---|
| `command not found: git` | do step 2 |
| `command not found: cargo` or `rustc` | open a new terminal; if that does not help, do step 3 again |
| a complaint about `linker` or `cc` | the C compiler is missing: do step 2 |
| a message that mentions `rustc 1.89` | your Rust tools are too old: run `rustup update` |
| a message that `Cargo.toml` cannot be found | you are not in the folder `Zettel` (run `cd ~/Zettel`), or your copy does not contain the source code |
| `git clone` says that the folder already exists | you downloaded it before: follow *Updating* |
| `git clone` asks for a password, or says `not found` | the source code is not available to you at that address: ask whoever pointed you to zettel |

Next: [Your first five minutes](first-steps.md).
