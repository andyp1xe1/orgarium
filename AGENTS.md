# Agents

Follow CONTRIBUTING.org.

- Write each commit message as one line.
- Leave out co-author lines and notes about the tools that helped, in commits, pull requests, and issues.

## Working with the owner

- A question gets an answer and, at most, a proposal. Change files or start work only when asked.
- Open a request for sign-off in plain words: what the owner will notice, what could go wrong, and what they decide. Detail comes after.
- Fix small review findings in the same change instead of noting them for later. Judge for yourself what blocks, and stop reviewing when the owner says it is enough.
- Each piece of guidance lives in one place: this file steers in general, CONTRIBUTING.org holds the conventions, `docs/architecture/` the principles and owners, `docs/plan.org` the order of work and its state, and the skills the procedures. Point to it instead of restating it.

## Hard rules

The ownership map in `docs/architecture/map.org` names one owner for each concept. Where it marks "Today", the code still breaks one of these rules; don't add another such place.

- Before adding a concept, a mechanism, or a place that decides something, find its owner in the map and use it. A new owner, or a change to who owns or derives what, changes the map first.
- A change reaches its readers from its owner, by an event or a snapshot they read, never by a call placed by hand.
- The UI thread never calls the disk. File calls go through `runtime` on the `blocking` pool.
- No `Mutex` and no thread of our own: a service is a GPUI task that owns its state.
- Data that can be partial is never used as complete: a reader that needs the whole notebook waits for it, quietly, or leaves the entry out.
- A change to ownership, threads, data flow, lifecycles, or partial data starts with a design note in `docs/notes/`, reviewed and signed off before code.
