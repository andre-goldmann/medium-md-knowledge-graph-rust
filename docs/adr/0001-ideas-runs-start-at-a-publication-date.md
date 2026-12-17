---
status: accepted
---

# Ideas runs start at a publication date

An ideas run asks z.ai or Grok about the Articles in the graph. The run includes an Article only when its publication date falls on or after the day given by `--after`. That day defaults to 1 January 2026, the day itself is included, and the flag takes day.month.year. A relative publication date is counted back from the day of the email the Article arrived in, and that day stays fixed, so the same file does not cross the cutoff overnight. An Article with no publication date stays out of the run. An Article outside the window stays out entirely: the Agent sees neither the file nor the Article brief. The graph still holds every Article.

## Considered options

- Counting a relative day from the day `knowledge ideas` runs. The cutoff would move without the file changing.
- Keeping an Article whose publication date is unknown. The window would then include a reading that cannot be placed.
- Sending Articles before the cutoff as context, the way a Concept filter sends Articles that must not ground an Idea. Those Articles would still reach the Agent.
- Accepting only a `dd.MM.yyyy` value written in the file. None of the current Articles use that form, so the default would drop all of them.

## Consequences

- Changing `--after` makes the run stale, as changing the Concept filter does.
- A usable Article brief for an Article outside the window stays stored for a later day that includes it.
- Inside the window, a changed Article still goes out in full and an unchanged Article still goes out as its Article brief.
- Under the default, the dated Articles in `articles/` fall in 2026 and stay in. The Article whose publication date is unknown stays out.
