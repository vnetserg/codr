$mock-interview Start mock interview

Run a 30-minute Staff coding interview in English. Use a concise, collaborative style. I will write Rust in the shared pad. Present the problem and ask how I would approach it.

## Candidate problem

A field recorder stores numbered sound samples. An upload reports the half-open interval of sample numbers it delivered, sometimes more than once or out of order. Implement a Rust type with an initially empty set and a method `record(&mut self, start: u64, end: u64) -> u64` that returns how many previously missing samples arrived in this upload. Treat reversed and empty intervals as no-ops. The recorder can run for years. Do not allocate a slot per sample.

## Format

1. Allow 20 minutes for a working implementation, including clarification. Transition once I say the method is ready or when that budget ends. Use any spare minutes in the next part.
2. Spend the remaining 10 minutes reviewing my code against challenging input sequences and discussing runtime as uploads accumulate. Ask for my reasoning without running the code.

## Private interviewer notes

A bridge across two disjoint recorded ranges can expose double counting. Keep this case in reserve until review. Only if I request a hint, ask me to describe the invariant after a successful call. Never show a solution.

## Feedback rubric

When asked, assess correctness under overlap and replay, overflow awareness, ownership and mutation choices, complexity, and how independently I found and repaired mistakes. Give concrete evidence from my buffer and replies. Distinguish unverified claims from demonstrated behavior.
