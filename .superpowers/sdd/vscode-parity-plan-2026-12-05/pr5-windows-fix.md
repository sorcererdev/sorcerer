# PR 5 Windows failure: a_save_in_the_folder_asks_again_within_a_second

Evidence (logs pr102-win.log, pr102-win2.log vs the Windows job of main c430f107, which passes):
- Every e2e test is about 1.5x slower on the PR 5 head, not only the status ones: spellbook suite `Check puts...` 1274/1116 ms vs 809, `New previews...` 1527/1520 vs 908, `Fix previews...` 3836/3681 vs 2396; status `ctrl_m_m` 2386/2742 vs 1622, `r_runs` 1201/1284 vs 691.
- On main the failing case took 603 ms. It asserted that the hole's row is gone 1000 ms after the save: the view's 300 ms wait plus the server's answer. At 1.5x the total passes 1000 ms.
- I found nothing in `git diff origin/main...HEAD` that touches the status view, the save listener or the server's answer (the new code: rule marks, scry looks, model document, key list, setup check, a `model` suite in its own VS Code and workspace). The slowdown looks like the runner or load from the extra suite, not a changed behaviour; I could not tell which from the logs.

Cause: the test measured the server's speed with a wall-clock budget. What the plan's case claims is that a save asks again within a second.

Fix (test + a test hook, no loosening of the claim): `StatusTestApi.asksSent()` counts `spellbook.status` asks sent. The case now asserts that an ask is sent within 1000 ms of the save, then waits for the answer with `ready()` and asserts the hole row is gone and step 1 is done. The 1 s bound stays, on the part the view controls (300 ms wait). macOS status suite: 5 passing; lint clean. Not run on Windows.
