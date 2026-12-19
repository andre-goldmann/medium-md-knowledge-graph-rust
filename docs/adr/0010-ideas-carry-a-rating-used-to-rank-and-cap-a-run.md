---
status: accepted
---

# Ideas carry a rating used to rank and cap a run

An ideas run asks the Agent for a rating from 1 to 5 on each Idea, ranks published Ideas by that rating, and keeps the highest-rated Ideas up to `max_ideas`. The rating is the Agent's score of the Idea. It is not a Standing. Standing remains the product owner's judgement of one Idea after a pass.

## Considered options

- Publishing every Idea the Agent returns. A run could then fill the Idea report with more Ideas than a person will read.
- Ranking by name or by Combination first. A weaker Idea could then outrank a stronger one.
- Using Standing as the Idea rating. Standing is written later, for one named Idea, after the live look.

## Consequences

- An Idea without a rating from 1 to 5 is dropped.
- The Idea report shows the rating and its rationale.
- Changing `max_ideas` changes which Ideas a later run keeps.
