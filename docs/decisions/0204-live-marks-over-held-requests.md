# 0204 People at work on a set are seen over held requests, not a socket

Status: Proposed 2026-12-25 (aj: see what the others are doing while they
mark up a set). Extends 0199. Keeps 0002's "no websockets".

Context: the change feed (0120) carries finished marks. Pointers and strokes
as they are drawn are not saves, and must not become any. The plan expected
to need a websocket for them, against 0002. It was measured first.

Decision:

* **One room for each open set, in the server's memory** (`server/live.rs`).
  A window says what it shows and does with `POST /files/{id}/live`, and hears
  the others with `GET /files/{id}/live?seat=&after=`, held until something
  moves, as the change feed is. Each goes at most every 35 ms, so ten busy
  people cost each other one message a beat and not ten.
* **Only a stroke's new points travel.** The server keeps the stroke while it
  is drawn, so someone who comes late, or missed a turn, gets what they lack.
* **Nothing here is stored or trusted.** A lost message does no harm, because
  the finished mark comes by the outbox (0199). A restart empties the rooms
  and the windows fill them again.
* A window silent for 10 s is gone. One that cannot reach the server shows
  nobody, rather than a pointer that stands still.
* **Following is the follower's choice.** "Ask everyone to follow me" only
  offers. Moving the sheet yourself stops it. A follower's own view is not
  sent, or two people following each other would zoom out without end.
* **A room is one edition of a file** (0203). People with another edition open
  look at other sheets, so they are not shown to each other.
* Who may read the project may see who is there. Only who may work on it is
  shown drawing.

Measured 2026-12-25, a debug build of the server, everyone drawing and
pointing without pause, all on one machine. Time from one person's message
leaving to another having it:

| People | Network delay, each way | Half within | 99% within | Worst |
|---|---|---|---|---|
| 10 | none | 17 ms | 33 ms | 36 ms |
| 10 | 25 ms, simulated | 78 ms | 104 ms | 107 ms |
| 20 | none | 17 ms | 33 ms | 37 ms |

Between two desktop apps, a moved pointer showed on the other screen after
about 77 ms, of which about 54 ms is the time one look at the screen takes.

Consequences:

* No second way to connect, sign in or get through a proxy.
* Rooms live in one server process. Two servers behind one address would
  need to share them.
* If sets with far more people or slower networks need it, a socket can
  replace the two routes without touching `live.rs`' types.
