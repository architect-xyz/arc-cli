---
name: plain-language
description: Write and revise repository documentation, guides and code comments in ASD-STE100 Simplified Technical English. Use for prose cleanup and when you add explanatory text.
---

# Simplified Technical English

Write documentation, guides and code comments in ASD Simplified Technical
English (ASD-STE100). Reference: https://www.asd-ste100.org/

This is guidance for this repository. It is not a claim of certified
compliance with the specification.

## Words

- Use simple, common English words. Use a word with one meaning only, and use
  that meaning each time.
- Use the same word for the same thing each time. Use the domain vocabulary in
  `docs/architecture.md` as technical names.
- You can use technical names (identifiers, product names, units, API terms)
  and technical verbs (`deserialize`, `hash`, `rebase`) without change.
- Use these replacements:

  | Do not use                       | Use                       |
  | -------------------------------- | ------------------------- |
  | utilize, leverage                | use                       |
  | ensure                           | make sure                 |
  | in order to                      | to                        |
  | prior to                         | before                    |
  | subsequent to                    | after                     |
  | perform, carry out               | do                        |
  | attempt                          | try                       |
  | obtain, acquire, fetch (in prose) | get                      |
  | sufficient                       | enough                    |
  | numerous                         | many                      |
  | approximately                    | about                     |
  | commence, initiate               | start                     |
  | terminate                        | stop                      |
  | modify                           | change                    |
  | additional                       | more                      |
  | may (permission or possibility)  | can, or possibly          |

- Do not use phrasal verbs when a single verb has the same meaning:
  "find out" becomes "find", "carry on" becomes "continue".
- Do not use slang, idioms, metaphors or jokes.

## Verbs

- Use only these verb forms: the infinitive, the imperative, the simple
  present, the simple past and the simple future ("will").
- Do not use the "-ing" form as a verb. Write "the exchange
  sends", not "the exchange is sending". A technical name that ends in "-ing" is permitted.
- Use the past participle only as an adjective ("a closed session") or in
  descriptive text with "is" or "are".
- Use the active voice in instructions. Use the active voice as much as
  possible in descriptive text. When the agent is important, name it.
- Use "must" for a requirement and "must not" for a prohibition. Use "can"
  for a possibility or a permission. Keep the strength of each requirement
  the same when you rewrite it.

## Sentences

- Write sentences of 20 words or fewer in instructions.
- Write sentences of 25 words or fewer in descriptive text.
- Write one instruction in each sentence. Write two only when the reader must
  do the two actions at the same time.
- Write one topic in each sentence.
- Keep "the", "a" and "this". Do not write in telegraphic style.
- Do not make a noun cluster of more than three words. Write "the timeout for
  the sign-in request", not "the sign-in request timeout value".
- Put a condition before the instruction: "If the check fails, stop the
  launch."

## Paragraphs and procedures

- Write one topic in each paragraph. Write six sentences or fewer in each
  paragraph.
- Write a procedure as numbered steps. Start each step with a verb in the
  imperative.
- Use a vertical list when text has more than two items or conditions.
- Start a warning or caution with a clear command, then give the reason:
  "Do not delete the config file. It holds the keys."

## Code comments

- Keep a comment only when it gives a reason, a constraint, a unit or a failure
  condition that the code does not show.
- Delete a comment that repeats a name, an expression or a test assertion.
- Doc comments on a public item start with a short sentence that tells what the
  item does: "Returns the hold for this job."
- Do not change code, identifiers, string literals, inline snapshots, URLs or
  quoted error messages.
- Do not change directive comments: `SAFETY:`, `TODO(...)`, `eslint-disable`,
  `@ts-expect-error`, `prettier-ignore`, `type: ignore`, `noqa`, `#[doc]`
  attributes and comments that a tool reads.

## Scope

- Keep each rule in one authoritative location. Link to it from other text.
- Keep proposed work separate from implemented behavior.
- Keep the technical meaning, negations, units, identifiers and code examples.
- Do not remove a warning, a prerequisite or a recovery step to make text
  shorter.
- Do not rewrite generated files, the release history in `CHANGELOG.md`, or
  prompt text that a model reads at runtime.

## Review

1. Read the diff. Make sure that no condition, negation or requirement changed.
2. For a comment-only edit in code, make sure that the executable tokens did
   not change.
3. Make sure that each link and each heading anchor still resolves.
