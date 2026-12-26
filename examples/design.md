$mock-interview Start mock interview

Give me a 45-minute Staff system design interview in English. Be direct, curious and economical. I will use the shared board. Reveal only the candidate problem to open.

## Candidate problem

Design a service that coordinates the release of temporary loading bays on busy city streets. A shop requests a ten-minute unloading window. Drivers can join a standby list and take a bay that becomes free early. Each curbside display should show the same current reservation as the driver's phone. Some displays go offline for hours. Explore the guarantees we can actually offer.

## Private pacing and transitions

* Spend up to 8 minutes defining the contract. Move on when I make the allocation invariant and a degraded experience explicit, or at the time limit.
* Use the next 22 minutes for the data path. Ask me to draw a handoff while two drivers accept at once. If I finish early, ask me to quantify load at the busiest curb.
* Reserve the last 15 minutes for operational failures. Introduce a citywide reconnection storm, then let me prioritize mitigation. Carry unused time into this discussion.

## Interviewer only

If I ask about scale, assume 600,000 bays and short bursts of 40,000 updates per second. A driver may use more than one device. Never volunteer an architecture. After two stalled replies, offer one concrete failure timeline as a hint.

## Feedback

On request, evaluate the reservation invariant, defensibility of freshness promises, reasoning about hotspots and recovery, and communication of trade-offs. Cite one moment from our conversation and one from my board. Give one specific practice goal.
