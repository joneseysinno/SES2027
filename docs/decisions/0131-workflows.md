# 0131 Workflows: templates that wait, ask and learn

Status: Accepted 2026-12-22 (aj: "let's execute the 6 phases", after the review of the project management suite).

Context: a template laid out tasks with dates and stopped there. Companies and people need their own ways of working, tied to the other suites, and a job must not change under anyone.

## Decision

* **A workflow is a template, a run is its layout on a job.** Nothing executes in the background as a process. How a step stands (held, ready, proven, not needed) is worked out on every read from the plan, the project's facts and the other suites' answers. Only a person's decisions are stored, so a crash or an edit elsewhere cannot leave a workflow in a wrong state.
* **Versions.** A template's content has a version, raised when the content changes; its older bodies are the ledger's history of the node. A plan records each run (`plan.from_template` with `run`, `version` and who laid it out). A job moves to a newer version only when a manager takes it, step by step comparison first: a three-way merge (`merge.rs`) where finished steps stay, the job's own edits win and are said, and steps with work on them are kept as "no longer in the workflow". The company can ask older jobs to move; it cannot move them.
* **Owners.** Company (no edge), a project or a person (`plan.owned_by`). A copy remembers its source (`plan.came_from`) and can take later versions the same way. Other people's personal workflows are left out of the list.
* **Signals and requests** (`ses_ports::evidence`). A suite answers *signals* ("every calculation is issued") at any time and may take *requests* ("prepare a draft invoice"). They are named by id in the step's rule; no suite sees another's types. A signal's words reach everyone on the project, so they hold counts and names of project items, never amounts or people's hours.
* **Proof, not a trigger.** A step may say "done when". A person still marks it done unless the workflow says it finishes itself. The finish is tied to the records it rested on, at their versions (`plan.proof`); if one changes or goes, the card says so until someone reopens it or says why it makes no difference.
* **Approval stops.** Nothing after one starts until it is approved. It can be approved, sent back (the steps that led to it reopen, one round later) or overridden with a reason. **A stamp can be given to someone else but never overridden**: only its assignee gives it, its card cannot be removed, waits on it cannot be rewired away, and a new version cannot drop it from a job. Ticking its task on the Tasks list is not an approval.
* **Conditions, modes, repeats.** Conditions read the project's type, place and name; a step that does not apply holds nothing up, but an approval before it still holds what comes after it. Optional and repeated steps are *offered* on the plan and added by a click.
* **Reactions happen once.** Each has an id made from the card, the moment, the round and the request (`plan.event`, a content address). Assigning, reminding and finishing are written in the same command as that event. A request to another suite is written down first, then asked, then its answer is written on the same event: after a crash in between the card says "look before asking again" and nobody asks twice. Only things that are easy to undo may be requests.
* **The watcher** (`PlanService::watch`) looks at every open job with reactions shortly after any commit. It looks at how things are, not at what happened, so a missed wake loses nothing. It acts as whoever laid out the run, under that person's own rights.
* **Learning.** A workflow, saved or not, can be held against past jobs (steps matched by key on its own jobs, by name on others) and gets estimates from finished steps. Shared as a file (`ses-workflow/1`) it holds steps and words only; the export warns when those words name one of the company's projects.

## For now

* Authorization is off during development (aj). Existing access rules are unchanged and owners, approvers and reasons are recorded, so the final rules have something to act on. Who may publish, and who may see others' personal workflows, is to be set up by each company.
* One ledger per company; nothing here crosses ledgers except a file a person saves and sends.

## Not yet

* A workflow inside a workflow.
* Signals from drafting (a sheet has no issued state yet) and permits.
* "What if" copies of a plan; they need branches (feedback F-18, F-19).
