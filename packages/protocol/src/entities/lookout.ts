import { z } from 'zod';
import { TimestampSchema } from '../common.ts';
import { AskIdSchema, LookoutIdSchema, SightingIdSchema, TaskIdSchema } from '../ids.ts';

/**
 * Why a lookout cannot see its page: it wants a sign-in, it did not load, or nobody could make
 * sense of it.
 */
export const BlindWhySchema = z.enum(['sign_in', 'not_reached', 'not_read']);
export type BlindWhy = z.infer<typeof BlindWhySchema>;

/**
 * A switch: while it is on, Quoll looks at a page every few minutes, and calls the person only for
 * what they asked to be called for. It is never done, so it is no task. Since 1.118.
 */
export const LookoutSchema = z.object({
  id: LookoutIdSchema,
  name: z.string(),
  /** The person's own words. */
  asked: z.string(),
  /** Its page; empty when `script` was given without one. */
  url: z.string(),
  /**
   * A program of the person's that prints what goes on, one thing a line; it is read instead of the
   * page. Since 1.120.
   */
  script: z.string().optional(),
  /**
   * A job outside Quoll, with a clock of its own, hands in what goes on (`lookout.report`), about every
   * `intervalSec`. Since 1.121.
   */
  reported: z.literal(true).optional(),
  /** When to call them, and what for not to, in plain words. */
  callWhen: z.string(),
  /**
   * What an agent does for each new thing: a task of its own starts at once, in place of a card. What a
   * script or a job lists is then taken at its word, without a model. Since 1.123.
   */
  then: z.string().optional(),
  /** Where to look for a cause, and where the tasks of `then` work: the directory of a repository. */
  repo: z.string().optional(),
  intervalSec: z.int(),
  on: z.boolean(),
  /** It sees nothing since then. Absent while it sees. */
  blind: z
    .object({
      since: TimestampSchema,
      why: BlindWhySchema,
      detail: z.string(),
      askId: AskIdSchema.optional(),
    })
    .optional(),
  /** The last time it saw the page. Not in events: it changes at every look. */
  lastLookedAt: TimestampSchema.optional(),
  createdAt: TimestampSchema,
  updatedAt: TimestampSchema,
});
export type Lookout = z.infer<typeof LookoutSchema>;

/** `waiting`: it may be over by itself, so it is judged again at `judgeAgainAt`. */
export const SightingStateSchema = z.enum(['waiting', 'quiet', 'called']);
export type SightingState = z.infer<typeof SightingStateSchema>;

/** What was found out about one sighting. Every field but the headline may be unknown. */
export const TriageSchema = z.object({
  headline: z.string(),
  cause: z.string().optional(),
  /** What the cause was read from. */
  evidence: z.string().optional(),
  suggest: z.string().optional(),
  unsure: z.string().optional(),
  links: z.array(z.object({ title: z.string(), url: z.string() })).optional(),
  /** Only numbers that were read somewhere, never estimated ones. */
  chart: z
    .object({
      label: z.string(),
      unit: z.string(),
      points: z.array(z.object({ at: z.string(), value: z.number() })),
      mark: z.object({ at: z.string(), text: z.string() }).optional(),
    })
    .optional(),
  /** What the person can hand to an agent with one click: the button and the job behind it. */
  job: z.object({ label: z.string(), text: z.string() }).optional(),
});
export type Triage = z.infer<typeof TriageSchema>;

/** One thing a lookout saw on its page, such as one incident. Since 1.118. */
export const SightingSchema = z.object({
  id: SightingIdSchema,
  lookoutId: LookoutIdSchema,
  /** What tells it from the others on the page, such as its number. */
  key: z.string(),
  title: z.string(),
  url: z.string().optional(),
  seenAt: TimestampSchema,
  state: SightingStateSchema,
  /** One sentence for the person: why it called, or why it did not. */
  why: z.string(),
  judgeAgainAt: TimestampSchema.optional(),
  /** The page says that it is over, or no longer shows it. */
  overAt: TimestampSchema.optional(),
  triage: TriageSchema.optional(),
  /** The card in Needs you; absent when it was quiet. */
  askId: AskIdSchema.optional(),
  /** The task that was started for it. Since 1.123. */
  taskId: TaskIdSchema.optional(),
  /**
   * It was over before the lookout was turned on: `state` says what it would have done. With `then`, also
   * what went on already: no task starts for it by itself.
   */
  earlier: z.literal(true).optional(),
  /** The person said that this kind should call them, or should not. Later ones go by it. */
  taught: z.enum(['call', 'quiet']).optional(),
  updatedAt: TimestampSchema,
});
export type Sighting = z.infer<typeof SightingSchema>;
