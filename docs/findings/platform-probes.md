# What macOS 27.3 allows

Tried on 2026-12-30 on macOS 27.3.1 with the installed test build. Helios was allowed to use all apps and to see the screen.

| # | Question | Answer |
|---|---|---|
| P1 | Is Helios told what it may do? | Yes, with no app allowed and with all apps allowed. "Some apps" was not tried |
| P2 | Do its clicks and keys arrive? | Yes, 5 of 5, both ways of sending. Whether macOS holds them back for an app that is not allowed was not tried |
| P3 | Can it tell its own input from the user's? | Yes. Its own events do not move the hardware counters, a real key press does |
| P4 | Can Escape be the stop key? | Yes. Escape sent to one app reaches that app and does not stop Helios |
| P5 | Where does the cursor stay visible? | At the level of the menu bar: over windows, open menus, full-screen windows and Mission Control |
| P6 | Do Helios' own windows stay out of its pictures? | Yes. First picture 78 ms, the next 29 ms |
| P7 | How does an app come to the front? | `activate(from:)`, 11 ms |
| P8 | How long does it take to read an app's controls? | 0 to 228 ms. VS Code gave only 12 controls, it has to be woken first |
| P9 | Does it notice a locked screen? | Yes, within 0.1 s, unlocking too |

**Open:** macOS showed no dialog when Helios asked for a list of apps; it had to be allowed by hand in System Settings. The cause is not
known. A downloaded copy (P11) and an app that is not allowed were not tried.
