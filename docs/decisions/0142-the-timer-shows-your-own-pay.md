# 0142 The timer shows your own pay

Status: Accepted 2026-12-23 (aj chose "Their own private pay rate").

Context: the amount beside the clock was the client's billing rate (0139). Only people with billing access saw it, and it is not what a contractor is paid.

## Decision

* **Each person sets their own hourly rate**, from the timer. The clock and the day's total use it. It replaces the client's rate there for everyone, and `POST /api/invoice/rates-for` is gone.
* **It is theirs alone.** `GET/PUT /api/me/pay-rate` answers for the caller only. There is no route that takes another person's id, for an administrator or anyone else. It is a field of the person's preferences record, whose change notices go only to that person.
* **It counts billable time**, paid breaks included, before approval. Time marked non-billable shows on the clock and earns nothing.
* It is a figure for the person, not a payroll record. Nothing is paid, invoiced or reported from it.

## Consequences

* Private means private in the app. The rate is in the company's database, not encrypted, so whoever can read the server's files could find it. Changing it leaves the old figure in the ledger's history. (Since ADR 0181 the whole ledger can be encrypted.)
* With sign-in turned off (development), everyone is the same administrator, so they share one rate.
* A new rate applies to the whole of today at once.

## Not yet

* A different rate per project or type of work, a share of the bill, weekly totals.
