# 0139 Focus blocks, paid breaks, and the amount beside the clock

Status: Proposed 2026-12-23 (aj: "i like the focus block idea. it has to be super easy though--smart from the tasks. if it is a short 5 min break, then billing stays ... 15 min every 2 hours would still be billed. anything over 20 min would be not billed ... maybe put amount billed with the timer").

Context: a timer counted up and paused to zero cost. It gave no reason to start, no end to work toward, and a five-minute break had to be left running (and forgotten) or taken off the bill. Studies of fixed work and break schedules disagree on whether people like them, so a schedule must not be forced.

## Decision

* **One click starts the right thing.** With no timer on, the sidebar offers the person's next step on every screen. `suite_plan::next` picks the card: past due, then begun, then soonest due, never one that waits on another or on an approval. Starting from the sidebar, the board or My work times the first step not ticked, at that step's rate. The timer sits at the bottom of the sidebar, above the person's name (aj, 2026-12-23: "i like the timer better in the lower left"). The menu above it scrolls by itself, so the timer is always in view.
* **The stretch comes from the task** (`ses_ports::focus::suggest_block`): 10 minutes on something with no time on it yet, what is left when the estimate is nearly used, 50 when hours are left, else 25. A step's estimate is an even share of its card's. The length can be changed, or dropped.
* **The clock never stops itself.** When the stretch is up there is a sound and "Still going?". Unanswered, it keeps counting. A finished stretch starts over after a break; an interrupted one goes on where it was. Breaks do not use a stretch up.
* **Pause is a break.** The rule, in one place (`ses_ports::focus::paid_breaks`), applied by the project suite when it saves:
  * over 20 minutes, none of it is billed;
  * otherwise it is billed up to 15 minutes for every two hours of the day's work begun. The first 15 are there from the start of the day, so an early break counts. A break past what is left is billed in part;
  * it counts once work goes on. Going straight to another task bills it to the task it followed. Stopping on a break does not bill it;
  * work that is not billable has no paid breaks.
* **The entry says how much of it was break** (`TimeBody` field 10). The person sees it on the card and in My time, and the approver sees it before approving. Correcting the figure never leaves more break than time.
* **The amount is what an invoice would charge** for the minutes on the clock, by the same rounding (`ses_ports::line_amount`), with today's total under it. A click hides amounts. `POST /api/invoice/rates-for` answers only people who may see billing; others see the clock and no money. **Replaced by [0142](0142-the-timer-shows-your-own-pay.md): the amount is the person's own pay.**

## Consequences

* A pause under 20 minutes used to be free to the client and is now billed, on every timer. That is the rule aj asked for; whether a client's contract allows it is for the company to say.
* Four 5-minute breaks in the first two hours are 20 minutes, so the fourth is not billed.
* The amount is the client's rate, not what a contractor is paid. SES does not hold a contractor's own rate. (Until 0142.)

## Not yet

* The 15, 20 and 120 minutes are the same for every company.
* An invoice line does not show breaks.
