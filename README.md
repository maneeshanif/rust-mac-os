# NovaOS 0.11

## New in 0.11

- Mac-style motion: the minimise "genie" effect, windows growing out of the dock, a bouncing dock icon and a fade on sign-in
- Text selection: drag or Shift+arrows in Editor, drag lines in Terminal
- Disk safety: NovaOS only writes to a blank disk or its own, never to a disk holding Windows or other data
- `hardware-check.cmd` reports what is in your PC (it only reads)

## New in 0.10: a Mac-style desktop

- Close, minimise and zoom lights on the left of each window, with centred titles
- A global menu bar: Nova menu, app name, File, Edit, View, Window and Help
- About This Nova, date and time in the menu bar
- A dock that magnifies and spreads its icons, with a Trash
- A Nova Disk icon on the desktop
- New flowing wallpapers, a blue accent and a cleaner light and dark theme


A Mac-style, AI-native operating system in Rust, with original artwork.

| Folder | What it is |
|---|---|
| `kernel/` | Bootable x86_64 kernel with its own graphical desktop |
| `llm/` | One AI client for any provider |
| `bridge/` | Connects the booted OS to that AI client |
| `desktop/` | Richer desktop app that runs on Windows/Mac/Linux (AI workers, MCP) |

## New in 0.9

- Apps as signed packages: `app store`, `app install <name>`, `app remove`, `app update`, `app fetch <http://...>`, then `run <name>`. The signature is checked at install and at every start, and older versions are refused.
- Backup to a second disk: `backup`, `restore-backup yes`. The backup is encrypted if the system disk is.
- Recovery mode: pick "NovaOS Recovery" in the boot menu. Restore the backup, go back to the previous save, or erase.
- Outgoing firewall: `firewall on`, `firewall allow <ip:port>`.
- Restore button in the Files Trash. Magnifier (Ctrl+M) and `contrast on`.

`signing.key` signs app packages (`python3 tools/apps/make-store.py signing.key`). It is ignored by git. Keep it private.

## Boot it (Windows)
Double-click `setup-windows.cmd` (installs QEMU the first time, then boots).
Later use `run-windows.cmd`. Click the window to capture the mouse; Ctrl+Alt+G releases it.

## AI, option A: directly from the OS (local model, no Rust needed)
Start Ollama on your PC, then in the NovaOS Terminal:

    ai url http://10.0.2.2:11434/v1
    ai model <a model you have pulled>
    ask make me a folder called projects

`10.0.2.2` is your PC as seen from the VM. Any OpenAI-compatible server on plain
HTTP works. If the model proposes a command, type `y` in the AI window to allow it.

## AI, option B: hosted providers (HTTPS) through the bridge
Needs Rust (https://rustup.rs, with the Visual Studio C++ build tools). Run `ai off`
in the OS, then in PowerShell here:

    $env:NOVA_PROVIDER="openai"          # or anthropic
    $env:NOVA_BASE_URL="<server url>"    # omit for the vendor's own address
    $env:NOVA_API_KEY="<key>"
    $env:NOVA_MODEL="<model>"
    cargo run -p bridge

The desktop app (`cargo run --release -p nova-os`) reads the same variables.

## Kernel features
- Memory: frame allocator, heap, paging, separate address space per process
- Ring 3 processes with system calls; a faulty one is killed, the OS keeps running
  (`run hello|count|spin|crash`, `ps`, `kill <pid>`)
- Preemptive scheduler with per-process CPU time
- Network: Intel e1000 driver, DHCP, TCP/IP, HTTP client (`net`)
- File system with folders, saved to an ATA disk (a blank disk is formatted at first sign-in)
- Desktop: Terminal, Files, Activity, AI, Editor; draggable and resizable windows
- Clock (`tz 5` for Karachi), PCI list (`lspci`)

Firmware (BIOS/UEFI) belongs to the machine; NovaOS boots through it using GRUB.

## Not in the kernel yet
Multi-core, USB, Wi-Fi, HTTPS, sound, GPU drivers, loading programs
from disk, a web browser. MCP exists only in the desktop app.
The four programs are built into the kernel image.

## Warning
Use a virtual machine. `format yes` overwrites the first ATA disk.

## Rebuild the ISO (Linux or WSL)
    sudo apt install grub-pc-bin grub-efi-amd64-bin xorriso mtools
    rustup component add rust-src
    ./build-iso.sh

## New in 0.4: motion and apps
- Boot splash, windows that fly to and from the dock, fade on close, smooth zoom
- Dock magnification and launch hop, sliding notifications
- F1 (or "Search" in the menu bar) finds and opens apps; `open <app>` does the same in Terminal
- Calculator, Snake, and Settings (4 themes, animations on/off, clock offset)

## New in 0.5: rebuilt visuals

- Inter and JetBrains Mono text (anti-aliased, via `fontdue`) in place of the 8x8 bitmap font; Lucide icons.
- Rounded corners, soft shadows, frosted top bar and dock, four calmer wallpapers, light and dark appearance.
- Each window is drawn once into its own surface and reused until its content changes.
- AI suggestions show Allow and Deny buttons. The path filter now resolves `.` and `..` first, closing a bypass into `system/`.
- Fonts are trimmed to Latin characters; other scripts will not display. Licences are in `kernel/assets/`.

## New in 0.7: accounts and data safety

- **First start** asks you to create the administrator account. After that NovaOS opens at a sign-in screen.
- **Accounts:** `useradd <name> [admin]`, `users`, `passwd`, `lock`, `logout`. The screen locks after five idle minutes; repeated wrong passwords are slowed down. Passwords are stored as salted PBKDF2-SHA256.
- **Permissions:** standard users cannot open other users' `home/` folders or `system/`, or run administrator commands.
- **Audit log:** `log` (administrators) records sign-ins, failures, locks, account changes, permanent deletions and allowed AI commands.
- **Trash:** `rm` moves files to your Trash; `trash`, `restore <name>`, `emptytrash`, `rm -f`.
- **Crash safety:** the disk keeps two copies and a save never overwrites the newest one. A faulty program is ended; a kernel crash restarts the machine.
- Also `echo grep wc head tail sort uniq history man cp mv touch`, pipes and `>` / `>>`, and new app icons.

Limits: Programs run from the built-in set only. It has been tested in the QEMU emulator, not on physical hardware. It is not yet ready for production or business data.

## New in 0.8

Progress against macOS, Ubuntu and Windows is tracked in [PARITY.md](PARITY.md).

- **Storage:** 8 MB of files on a 64 MB disk (older small disks stay at 1 MB).
- **Disk encryption:** `encrypt` (administrator) sets a disk password, asked at every start. `encrypt off` removes it. A forgotten password cannot be recovered.
- **Files:** N new file, F new folder, R rename, C copy, X cut, V paste, D or Delete moves to Trash. Or use the buttons.
- **Clipboard:** Ctrl+C, Ctrl+X, Ctrl+V copy the whole document or input line.
- **Screenshots:** F12 or PrintScreen, saved in your `shots` folder.
- **Windows:** Ctrl+arrows snap left, right, maximize, restore.
- **Search:** F1 also finds files by name.

Encryption has had no outside security review. Saving a large disk pauses the screen briefly.
