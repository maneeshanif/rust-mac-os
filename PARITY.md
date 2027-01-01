# NovaOS feature parity (vs macOS, Ubuntu, Windows)

Status: DONE = works and tested · PARTIAL = basic version · TODO = missing.
A row only becomes DONE after it has been tested in the emulator.
All three other systems have every row, except where noted.

| # | Feature | NovaOS | Batch |
|---|---------|--------|-------|
| 1 | Accounts, sign-in, lock screen | DONE | 0.7 |
| 2 | User permissions and audit log | PARTIAL | 0.7 |
| 3 | Crash-safe storage | DONE | 0.7 |
| 4 | Storage bigger than 1 MB (8 MB so far) | DONE | 0.8 |
| 5 | Disk encryption | DONE | 0.8 |
| 6 | File manager: create, rename, copy, move, delete | DONE | 0.8 |
| 7 | Trash: delete and restore from the file manager | DONE | 0.9 |
| 8 | Copy and paste, with text selection in Editor and Terminal | DONE | 0.11 |
| 9 | Screenshots | DONE | 0.8 |
| 10 | Window snapping | DONE | 0.8 |
| 11 | Search for files by name, not only apps | DONE | 0.8 |
| 12 | Install and remove apps (small command-line apps only) | PARTIAL | 0.9 |
| 13 | Signed updates (apps only, not the OS itself) | PARTIAL | 0.9 |
| 14 | Backup and restore (to a second disk) | DONE | 0.9 |
| 15 | Recovery mode | DONE | 0.9 |
| 16 | HTTPS inside the OS | TODO | 3 |
| 17 | Firewall (outgoing; nothing listens for incoming) | DONE | 0.9 |
| 18 | Web browser | TODO | 5 |
| 19 | Text documents, spreadsheets, slides (Windows: paid) | TODO | 4 |
| 20 | Photo, PDF and media viewers | TODO | 4 |
| 21 | Accessibility: magnifier and high contrast (no screen reader) | PARTIAL | 0.9 |
| 22 | Multi-core CPU | TODO | 6 |
| 23 | USB keyboard, mouse and drives | TODO | 6 |
| 24 | Sound | TODO | 7 |
| 25 | Sleep and battery | TODO | 7 |
| 26 | Wi-Fi | TODO | 8 |
| 27 | Bluetooth | TODO | 8 |
| 28 | Printer and camera | TODO | 8 |
| 29 | Phone linking | TODO | 8 |
| 30 | Cloud sync | TODO | 8 |
| 31 | Built-in AI assistant (Ubuntu has no system assistant) | PARTIAL | 0.7 |

Batches 5 to 8 are each large projects. Drivers (6 to 8) also need real
hardware to test; NovaOS has only run in an emulator so far.
